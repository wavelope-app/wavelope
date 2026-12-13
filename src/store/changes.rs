//! Changes to messages: where each thread is (and every message of it with it), whether a message
//! is read, the Trash emptied, and what the server is told of it (`pending_changes`, which the
//! sync in Phase 6 sends, a message's at a time).

use anyhow::{Context as _, Result, bail};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};

use super::{
    EmailId, JmapEmailId, Mailbox, Moved, Purge, Role, Store, ThreadId, ThreadState, timestamp,
};

/// A change made here that the server doesn't have yet: a row of `pending_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// Moved to this mailbox.
    Mailbox(Mailbox),
    /// In this mailbox too, or (`None`) only in its own: news put in Get back to stays in News.
    AlsoIn(Option<Mailbox>),
    /// Marked read, or unread.
    Seen(bool),
    /// Save the current revision of the draft.
    Draft,
    /// A draft sent.
    Send,
    /// Deleted for good, from the Trash: the server's message, by its id there (the row is gone,
    /// so the change keeps it). JMAP's `Email/set` `destroy`.
    Destroy(JmapEmailId),
}

impl Change {
    /// As the table has it: `mailbox=archive`, `also=news` (`also=none`), `seen=1`, `send`,
    /// `destroy=M123`. The sync reads it back (`FromStr`).
    pub(super) fn code(&self) -> String {
        match self {
            Change::Mailbox(mailbox) => format!("mailbox={}", mailbox.code()),
            Change::AlsoIn(also_in) => format!("also={}", also_in.map_or("none", Mailbox::code)),
            Change::Seen(seen) => format!("seen={}", u8::from(*seen)),
            Change::Draft => "draft".into(),
            Change::Send => "send".into(),
            Change::Destroy(jmap_id) => format!("destroy={jmap_id}"),
        }
    }
}

impl std::str::FromStr for Change {
    type Err = anyhow::Error;

    /// A change as `code` wrote it.
    fn from_str(code: &str) -> Result<Self> {
        Ok(match code.split_once('=') {
            None if code == "draft" => Change::Draft,
            None if code == "send" => Change::Send,
            Some(("mailbox", mailbox)) => Change::Mailbox(
                Mailbox::from_code(mailbox).with_context(|| format!("unknown change {code}"))?,
            ),
            Some(("also", "none")) => Change::AlsoIn(None),
            Some(("also", "news")) => Change::AlsoIn(Some(Mailbox::News)),
            Some(("seen", "1")) => Change::Seen(true),
            Some(("seen", "0")) => Change::Seen(false),
            Some(("destroy", jmap_id)) if !jmap_id.is_empty() => Change::Destroy(jmap_id.parse()?),
            _ => bail!("unknown change {code}"),
        })
    }
}

pub(super) fn read_state(row: &rusqlite::Row) -> rusqlite::Result<ThreadState> {
    let mailbox = row.get("mailbox")?;
    let trash = if mailbox == Some(Mailbox::Trash) {
        Some(super::TrashEntry {
            from: row.get("trashed_from")?,
            at: super::timestamp_column(row, "trashed_at")?,
        })
    } else {
        None
    };
    let blocked_from = if mailbox == Some(Mailbox::Blocked) {
        row.get("blocked_from")?
    } else {
        None
    };
    Ok(ThreadState {
        mailbox,
        also_in: row.get("also_in")?,
        trash,
        blocked_from,
    })
}

impl Store {
    // MARK: Changing messages

    /// Where a thread is, `None` if it's gone.
    pub fn thread_state(&self, id: ThreadId) -> Result<Option<ThreadState>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT mailbox, also_in, trashed_from, trashed_at, blocked_from FROM threads
                 WHERE id = ?1",
            )?
            .query_row([id], read_state)
            .optional()?)
    }

    /// The thread a message is in, `None` if it's gone.
    pub fn thread_of(&self, id: EmailId) -> Result<Option<ThreadId>> {
        Ok(self
            .connection
            .prepare_cached("SELECT thread_id FROM emails WHERE id = ?1")?
            .query_row([id], |row| row.get(0))
            .optional()?)
    }

    /// Moves a thread (in Get back to, maybe in News too: `also_in`), every message of it with
    /// it, noting for the server each message whose mailbox changed (`Role::mailbox_in`: mine
    /// only into and out of the Trash). A thread moved to the Trash remembers where it was
    /// (`trashed_from`) and when (`trashed_at`); out of it, it has neither. In Blocked, it keeps
    /// where it goes back to (`blocked_from`, as `state` has it); out of it, none. Sent and
    /// Drafts aren't places for a thread, and only Get back to has one in News too: refused.
    /// Returns the messages whose mailbox changed, oldest first. All of it happens, or none.
    pub fn set_thread_state(&self, id: ThreadId, state: ThreadState) -> Result<Vec<Moved>> {
        self.set_thread_state_except(id, state, None)
    }

    // An arrival is compared to its mailbox on the server, not the thread's previous one.
    pub(super) fn set_thread_state_except(
        &self,
        id: ThreadId,
        state: ThreadState,
        arriving: Option<EmailId>,
    ) -> Result<Vec<Moved>> {
        if state.mailbox.is_some_and(Mailbox::is_outgoing) {
            bail!("thread {id} can't be in {:?}", state.mailbox);
        }
        if state.also_in.is_some()
            && (state.mailbox != Some(Mailbox::Later) || state.also_in != Some(Mailbox::News))
        {
            bail!(
                "thread {id} can't be in {:?} while in {:?}",
                state.also_in,
                state.mailbox
            );
        }
        self.in_transaction(|store| {
            let Some(before) = store.thread_state(id)? else {
                bail!("thread {id} is gone");
            };
            let trash = (state.mailbox == Some(Mailbox::Trash)).then(|| {
                state
                    .trash
                    .or(before.trash)
                    .unwrap_or_else(|| super::TrashEntry {
                        from: before.mailbox,
                        at: Utc::now(),
                    })
            });
            let blocked_from = state
                .blocked_from
                .filter(|_| state.mailbox == Some(Mailbox::Blocked));
            store.connection.execute(
                "UPDATE threads SET trashed_from = ?4, trashed_at = ?5,
                     mailbox = ?2, also_in = ?3, blocked_from = ?6
                 WHERE id = ?1",
                params![
                    id,
                    state.mailbox,
                    state.also_in,
                    trash.and_then(|t| t.from),
                    trash.map(|t| timestamp(t.at)),
                    blocked_from
                ],
            )?;
            let mut moved = Vec::new();
            for (email, role) in store.roles_in(id)? {
                if Some(email) == arriving {
                    continue;
                }
                let (from, to) = (
                    role.mailbox_in(before.mailbox),
                    role.mailbox_in(state.mailbox),
                );
                if from != to {
                    store.record_change(email, Change::Mailbox(to))?;
                    moved.push(Moved {
                        id: email,
                        from,
                        to,
                    });
                }
                if role == Role::Received && before.also_in != state.also_in {
                    store.record_change(email, Change::AlsoIn(state.also_in))?;
                }
            }
            Ok(moved)
        })
    }

    /// A thread's messages and what each is, oldest first.
    pub(super) fn roles_in(&self, thread: ThreadId) -> Result<Vec<(EmailId, Role)>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, role FROM emails WHERE thread_id = ?1 ORDER BY received_at, id",
        )?;
        let rows = statement.query_map([thread], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Marks a message read, or unread, noting it for the server. Returns whether it changed.
    pub fn set_seen(&self, id: EmailId, seen: bool) -> Result<bool> {
        self.in_transaction(|store| {
            let changed = store.connection.execute(
                "UPDATE emails SET seen = ?2 WHERE id = ?1 AND seen <> ?2",
                params![id, seen],
            )?;
            if changed > 0 {
                store.record_change(id, Change::Seen(seen))?;
            }
            Ok(changed > 0)
        })
    }

    /// What `destroy_trash(purge)` deletes: the messages of the threads in the Trash that `purge`
    /// names (all of them, those there since before a time, or one), but what's waiting to be sent
    /// (its `Change::Send` still queued: the server needs it to send it). Each with its id on the
    /// server, if it has one.
    pub(super) fn doomed(&self, purge: Purge) -> Result<Vec<(EmailId, Option<JmapEmailId>)>> {
        let (before, thread) = match purge {
            Purge::All => (None, None),
            Purge::Before(before) => (Some(timestamp(before)), None),
            Purge::Thread(thread) => (None, Some(thread)),
        };
        let mut statement = self.connection.prepare_cached(
            "SELECT e.id, e.jmap_id FROM emails e JOIN threads t ON t.id = e.thread_id
             WHERE t.mailbox = 'trash' AND (?1 IS NULL OR t.trashed_at < ?1)
               AND (?3 IS NULL OR t.id = ?3)
               AND NOT EXISTS (SELECT 1 FROM pending_changes p
                               WHERE p.email_id = e.id AND p.change = ?2)
             ORDER BY e.id",
        )?;
        let rows = statement.query_map(params![before, Change::Send.code(), thread], |row| {
            Ok((row.get("id")?, row.get("jmap_id")?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many messages `destroy_trash(purge)` deletes: what's there of it but what's waiting to
    /// be sent.
    pub fn to_destroy(&self, purge: Purge) -> Result<usize> {
        Ok(self.doomed(purge)?.len())
    }

    /// Deletes threads in the Trash for good: all of them (`Purge::All`: emptying it), those that
    /// went there before a time (`TRASH_DAYS` ago, as the Trash keeps them), or one (a thread not
    /// in the Trash isn't touched); but what's waiting to be sent (`doomed`). The server is told
    /// to destroy what it has of them, in place of anything else noted about them; attachments
    /// downloaded go too, and a reply to one answers none. A thread emptied goes with its last
    /// message. Returns the message ids deleted, which no message gets again (AUTOINCREMENT).
    pub fn destroy_trash(&self, purge: Purge) -> Result<Vec<EmailId>> {
        let destroyed = self.in_transaction(|store| {
            let doomed = store.doomed(purge)?;
            let mut destroyed = Vec::with_capacity(doomed.len());
            for (id, jmap_id) in doomed {
                let attachments = store.attachments(id)?;
                store
                    .connection
                    .execute("DELETE FROM pending_changes WHERE email_id = ?1", [id])?;
                // Never on the server (written here, not sent): nothing to tell it.
                if let Some(jmap_id) = jmap_id {
                    store.record_change(id, Change::Destroy(jmap_id))?;
                }
                store
                    .connection
                    .execute("DELETE FROM emails WHERE id = ?1", [id])?;
                destroyed.push((id, attachments));
            }
            Ok(destroyed)
        })?;
        for (_, attachments) in &destroyed {
            for attachment in attachments {
                self.remove_download(attachment);
            }
        }
        Ok(destroyed.into_iter().map(|(id, _)| id).collect())
    }

    pub(super) fn record_change(&self, email_id: EmailId, change: Change) -> Result<()> {
        self.connection.execute(
            "INSERT INTO pending_changes (email_id, change, created_at) VALUES (?1, ?2, ?3)",
            params![email_id, change.code(), timestamp(Utc::now())],
        )?;
        Ok(())
    }

    pub(super) fn queued_changes(&self, email_id: EmailId) -> Result<Vec<Change>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT change FROM pending_changes WHERE email_id = ?1 ORDER BY id")?;
        let rows = statement.query_map([email_id], |row| row.get::<_, String>(0))?;
        rows.map(|code| code?.parse()).collect()
    }

    #[cfg(test)]
    pub fn pending_changes(&self, email_id: EmailId) -> Result<Vec<String>> {
        Ok(self
            .queued_changes(email_id)?
            .iter()
            .map(Change::code)
            .collect())
    }
}

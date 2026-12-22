//! Changes to messages: where each thread is (and every message of it with it), whether a message
//! is read, the Trash and Spam emptied, and what the server is told of it (`pending_changes`,
//! which the sync in Phase 6 sends, a message's at a time).

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};

use super::{
    Attachment, EmailId, JmapEmailId, Mailbox, Moved, Purge, Role, SpamCount, Store, ThreadId,
    ThreadState, timestamp,
};

/// A change made here that the server doesn't have yet: a row of `pending_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Moved to this mailbox.
    Mailbox(Mailbox),
    /// Marked read, or unread.
    Seen(bool),
    /// Save the current revision of the draft.
    Draft,
    /// A draft sent.
    Send,
    /// Deleted for good, from the Trash or Spam: the server's message, by its id there (the row
    /// is gone, so the change keeps it). JMAP's `Email/set` `destroy`.
    Destroy(JmapEmailId),
}

impl Change {
    /// As the table has it: `mailbox=archive`, `seen=1`, `send`, `destroy=M123`. The sync reads it
    /// back (`FromStr`).
    pub fn code(&self) -> String {
        match self {
            Change::Mailbox(mailbox) => format!("mailbox={}", mailbox.code()),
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
            Some(("seen", "1")) => Change::Seen(true),
            Some(("seen", "0")) => Change::Seen(false),
            Some(("destroy", jmap_id)) if !jmap_id.is_empty() => Change::Destroy(jmap_id.parse()?),
            _ => bail!("unknown change {code}"),
        })
    }
}

/// A message to delete for good, and its id on the server, if it has one.
type Doomed = (EmailId, Option<JmapEmailId>);

/// `Store::spam_doomed`: from the threads in Spam (`CROSS JOIN` keeps SQLite to that order), not
/// from all the mail that came in.
pub(super) const SPAM_DOOMED: &str = "SELECT e.id, e.jmap_id, e.thread_id
     FROM threads t CROSS JOIN emails e ON e.thread_id = t.id
     WHERE t.mailbox = 'junk' AND e.role = 'received'
       AND (t.arrived_at IS NULL OR t.arrived_at < ?1)
     ORDER BY e.id";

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
    let spam_from = if mailbox == Some(Mailbox::Junk) {
        row.get("spam_from")?
    } else {
        None
    };
    Ok(ThreadState {
        mailbox,
        trash,
        blocked_from,
        spam_from,
    })
}

impl Store {
    // MARK: Changing messages

    /// Where a thread is, `None` if it's gone.
    pub fn thread_state(&self, id: ThreadId) -> Result<Option<ThreadState>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT mailbox, trashed_from, trashed_at, blocked_from, spam_from FROM threads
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

    /// Moves a thread, every message of it with it, noting for the server each message whose
    /// mailbox changed (`Role::mailbox_in`: mine only into and out of the Trash). A thread moved
    /// to the Trash remembers where it was (`trashed_from`) and when (`trashed_at`); out of it, it
    /// has neither. In Blocked, it keeps where it goes back to (`blocked_from`, as `state` has
    /// it), and in Spam the same (`spam_from`); out of them, none. Sent and Drafts aren't places
    /// for a thread: refused. Returns the messages whose mailbox changed, oldest first. All of
    /// it happens, or none.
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
            let spam_from = state
                .spam_from
                .filter(|_| state.mailbox == Some(Mailbox::Junk));
            store.connection.execute(
                "UPDATE threads SET trashed_from = ?3, trashed_at = ?4,
                     mailbox = ?2, blocked_from = ?5, spam_from = ?6
                 WHERE id = ?1",
                params![
                    id,
                    state.mailbox,
                    trash.and_then(|t| t.from),
                    trash.map(|t| timestamp(t.at)),
                    blocked_from,
                    spam_from
                ],
            )?;
            let leaves_trash =
                before.mailbox == Some(Mailbox::Trash) && state.mailbox != Some(Mailbox::Trash);
            let mut moved = Vec::new();
            for (email, role) in store.roles_in(id)? {
                if leaves_trash {
                    store.forget_trash_date(email)?;
                }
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
            }
            Ok(moved)
        })
    }

    /// What the Trash's record says of when message `id`'s thread on the server went there
    /// (`trash_dates`), forgotten: it's out of the Trash, or gone. Put there again, it's dated
    /// then.
    pub(super) fn forget_trash_date(&self, id: EmailId) -> Result<()> {
        self.connection
            .prepare_cached(
                "DELETE FROM trash_dates
                 WHERE jmap_thread_id = (SELECT jmap_thread_id FROM emails WHERE id = ?1)",
            )?
            .execute([id])?;
        Ok(())
    }

    /// Takes a thread left with no mail that came in out of its drawer, as one of only mine is in
    /// none (not out of the Trash, which has mine too). Nothing if it's gone.
    pub(super) fn leave_drawer(&self, thread: ThreadId) -> Result<()> {
        let only_mine = (self.roles_in(thread)?.iter()).all(|(_, role)| *role != Role::Received);
        if let Some(state) = self.thread_state(thread)?
            && only_mine
            && !matches!(state.mailbox, None | Some(Mailbox::Trash))
        {
            self.set_thread_state(thread, ThreadState::default())?;
        }
        Ok(())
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
    /// names (all of them, those there since before a time, or one), mine not sent yet too (its
    /// sending is held there: `store/sync.rs`'s `HELD`). Each with its id on the server, if it
    /// has one.
    pub(super) fn doomed(&self, purge: Purge) -> Result<Vec<Doomed>> {
        let (before, thread) = match purge {
            Purge::All => (None, None),
            Purge::Before(before) => (Some(timestamp(before)), None),
            Purge::Thread(thread) => (None, Some(thread)),
        };
        let mut statement = self.connection.prepare_cached(
            "SELECT e.id, e.jmap_id FROM emails e JOIN threads t ON t.id = e.thread_id
             WHERE t.mailbox = 'trash' AND (?1 IS NULL OR t.trashed_at < ?1)
               AND (?2 IS NULL OR t.id = ?2)
             ORDER BY e.id",
        )?;
        let rows = statement.query_map(params![before, thread], |row| {
            Ok((row.get("id")?, row.get("jmap_id")?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many messages `destroy_trash(purge)` deletes.
    pub fn to_destroy(&self, purge: Purge) -> Result<usize> {
        Ok(self.doomed(purge)?.len())
    }

    /// Deletes threads in the Trash for good: all of them (`Purge::All`: emptying it), those that
    /// went there before a time (`TRASH_DAYS` ago, as the Trash keeps them), or one (a thread not
    /// in the Trash isn't touched), mine not sent yet too, never to be (`doomed`). The server is
    /// told to destroy what it has of them, in place of anything else noted about them, their
    /// sending too; attachments downloaded go too, and a reply to one answers none. A thread
    /// emptied goes with its last message. Returns the message ids deleted, which no message gets
    /// again (AUTOINCREMENT).
    pub fn destroy_trash(&self, purge: Purge) -> Result<Vec<EmailId>> {
        let destroyed = self.in_transaction(|store| store.destroy_rows(store.doomed(purge)?))?;
        Ok(self.remove_downloads(destroyed))
    }

    /// What `destroy_spam(before)` deletes: the messages that came in, in threads in Spam that
    /// came there, and last had a message come in, before then (`threads.arrived_at`; none,
    /// before it was kept). Each with its id on the server, if it has one; and those threads.
    fn spam_doomed(&self, before: DateTime<Utc>) -> Result<(Vec<Doomed>, BTreeSet<ThreadId>)> {
        let mut statement = self.connection.prepare_cached(SPAM_DOOMED)?;
        let rows = statement.query_map([timestamp(before)], |row| {
            let doomed: Doomed = (row.get("id")?, row.get("jmap_id")?);
            Ok((doomed, row.get::<_, ThreadId>("thread_id")?))
        })?;
        rows.map(|row| Ok(row?)).collect()
    }

    /// How many messages in Spam `destroy_spam(before)` deletes, and how many it leaves, come
    /// there since.
    pub fn spam_to_destroy(&self, before: DateTime<Utc>) -> Result<SpamCount> {
        let doomed = self.spam_doomed(before)?.0.len();
        let all: usize = self.connection.query_row(
            "SELECT count(*) FROM threads t CROSS JOIN emails e ON e.thread_id = t.id
             WHERE t.mailbox = 'junk' AND e.role = 'received'",
            [],
            |row| row.get(0),
        )?;
        Ok(SpamCount {
            doomed,
            kept: all - doomed,
        })
    }

    /// Empties Spam ("Permanently delete all spam"), but for what came there at or after
    /// `before` (`SPAM_GRACE_SECONDS` before it was asked for): the messages that came in, of
    /// the threads there since before then, deleted for good as `destroy_trash` deletes them,
    /// the server told to destroy them. Mine in such a thread stays in Sent, the thread in no
    /// drawer, as a thread of only mine is. Returns the message ids deleted.
    pub fn destroy_spam(&self, before: DateTime<Utc>) -> Result<Vec<EmailId>> {
        let destroyed = self.in_transaction(|store| {
            let (doomed, threads) = store.spam_doomed(before)?;
            let destroyed = store.destroy_rows(doomed)?;
            // Gone with its last message, but for mine.
            for thread in threads {
                store.leave_drawer(thread)?;
            }
            Ok(destroyed)
        })?;
        Ok(self.remove_downloads(destroyed))
    }

    /// Deletes the messages `doomed` names, in a transaction: what the server was to be told of
    /// each dropped, and told to destroy what it has instead. A thread emptied goes with its last
    /// message (`emails_after_delete`). Returns each with its attachments, for
    /// `remove_downloads` once it's committed.
    fn destroy_rows(&self, doomed: Vec<Doomed>) -> Result<Vec<(EmailId, Vec<Attachment>)>> {
        let mut destroyed = Vec::with_capacity(doomed.len());
        for (id, jmap_id) in doomed {
            let attachments = self.attachments(id)?;
            self.discard_edits(id)?;
            // Never on the server (written here, not sent): nothing to tell it.
            if let Some(jmap_id) = jmap_id {
                self.record_change(id, Change::Destroy(jmap_id))?;
            }
            self.forget_trash_date(id)?;
            self.connection
                .prepare_cached("DELETE FROM emails WHERE id = ?1")?
                .execute([id])?;
            destroyed.push((id, attachments));
        }
        Ok(destroyed)
    }

    /// The attachments downloaded of messages `destroy_rows` deleted, gone too. Returns the
    /// messages' ids.
    fn remove_downloads(&self, destroyed: Vec<(EmailId, Vec<Attachment>)>) -> Vec<EmailId> {
        for (_, attachments) in &destroyed {
            for attachment in attachments {
                self.remove_download(attachment);
            }
        }
        destroyed.into_iter().map(|(id, _)| id).collect()
    }

    /// Drop edits, preserving deletions of older draft revisions still on the server.
    pub(super) fn discard_edits(&self, id: EmailId) -> Result<()> {
        self.connection.execute(
            "DELETE FROM pending_changes WHERE email_id = ?1 AND change NOT GLOB 'destroy=*'",
            [id],
        )?;
        Ok(())
    }

    /// A server snapshot can still contain mail deleted while offline.
    pub(super) fn pending_destroy(&self, id: &JmapEmailId) -> Result<bool> {
        Ok(self
            .connection
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM pending_changes WHERE change = ?1)")?
            .query_row([Change::Destroy(id.clone()).code()], |row| row.get(0))?)
    }

    pub(super) fn record_change(&self, email_id: EmailId, change: Change) -> Result<()> {
        // Each replacement gets a fresh ID so a late acknowledgement cannot erase it.
        // Draft saves are superseded by a send. Never replace the send itself.
        let superseded = match change {
            Change::Seen(_) => Some("seen=*"),
            Change::Mailbox(_) => Some("mailbox=*"),
            Change::Draft | Change::Send => Some("draft"),
            Change::Destroy(_) => None,
        };
        if let Some(pattern) = superseded {
            self.connection
                .prepare_cached(
                    "DELETE FROM pending_changes WHERE email_id = ?1 AND change GLOB ?2",
                )?
                .execute(params![email_id, pattern])?;
        }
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

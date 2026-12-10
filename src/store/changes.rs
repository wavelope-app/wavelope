//! Changes to messages: where each is and whether it's read, the Trash emptied, and what the
//! server is told of it (`pending_changes`, which the sync in Phase 5 sends).

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};

use super::{EmailId, EmailState, Mailbox, Store, timestamp};

/// A change made here that the server doesn't have yet: a row of `pending_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// Moved to this mailbox.
    Mailbox(Mailbox),
    /// In this mailbox too, or (`None`) only in its own: news put in Get back to stays in News.
    AlsoIn(Option<Mailbox>),
    /// Marked read, or unread.
    Seen(bool),
    /// A draft sent.
    Send,
    /// Deleted for good, from the Trash: the server's message, by its id there (the row is gone,
    /// so the change keeps it). JMAP's `Email/set` `destroy`.
    Destroy(String),
}

impl Change {
    /// As the table has it: `mailbox=archive`, `also=news` (`also=none`), `seen=1`, `send`,
    /// `destroy=M123`. The sync reads it back (`FromStr`).
    pub(super) fn code(&self) -> String {
        match self {
            Change::Mailbox(mailbox) => format!("mailbox={}", mailbox.code()),
            Change::AlsoIn(also_in) => format!("also={}", also_in.map_or("none", Mailbox::code)),
            Change::Seen(seen) => format!("seen={}", u8::from(*seen)),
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
            None if code == "send" => Change::Send,
            Some(("mailbox", mailbox)) => Change::Mailbox(
                Mailbox::from_code(mailbox).with_context(|| format!("unknown change {code}"))?,
            ),
            Some(("also", "none")) => Change::AlsoIn(None),
            Some(("also", mailbox)) => Change::AlsoIn(Some(
                Mailbox::from_code(mailbox).with_context(|| format!("unknown change {code}"))?,
            )),
            Some(("seen", "1")) => Change::Seen(true),
            Some(("seen", "0")) => Change::Seen(false),
            Some(("destroy", jmap_id)) if !jmap_id.is_empty() => Change::Destroy(jmap_id.into()),
            _ => bail!("unknown change {code}"),
        })
    }
}

impl Store {
    // MARK: Changing messages

    pub fn email_state(&self, id: EmailId) -> Result<Option<EmailState>> {
        Ok(self
            .connection
            .query_row(
                "SELECT mailbox, also_in, seen FROM emails WHERE id = ?1",
                [id],
                |row| {
                    Ok(EmailState {
                        mailbox: row.get("mailbox")?,
                        also_in: row.get("also_in")?,
                        seen: row.get("seen")?,
                    })
                },
            )
            .optional()?)
    }

    /// Moves a message (in Get back to, maybe in News too: `also_in`) and marks it read or not,
    /// noting what changed for the server. A message moved to the trash remembers where it was
    /// (`trashed_from`) and when (`trashed_at`: out of it, it has no such time). Only Get back to
    /// has a message in another mailbox too: anywhere else, it's refused.
    /// The change and its note for the server happen together, or not at all.
    pub fn set_email_state(&self, id: EmailId, state: EmailState) -> Result<()> {
        if state.also_in.is_some() && state.mailbox != Mailbox::Later {
            bail!(
                "message {id} can't be in another mailbox while in {:?}",
                state.mailbox
            );
        }
        self.in_transaction(|store| {
            let Some(before) = store.email_state(id)? else {
                bail!("message {id} is gone");
            };
            let trashed_from = (state.mailbox == Mailbox::Trash
                && before.mailbox != Mailbox::Trash)
                .then_some(before.mailbox);
            store.connection.execute(
                "UPDATE emails SET mailbox = ?2, also_in = ?3, seen = ?4,
                     trashed_from = coalesce(?5, trashed_from),
                     trashed_at = CASE WHEN ?2 = 'trash' THEN coalesce(trashed_at, ?6) END
                 WHERE id = ?1",
                params![
                    id,
                    state.mailbox,
                    state.also_in,
                    state.seen,
                    trashed_from,
                    timestamp(Utc::now())
                ],
            )?;
            if before.mailbox != state.mailbox {
                store.record_change(id, Change::Mailbox(state.mailbox))?;
            }
            if before.also_in != state.also_in {
                store.record_change(id, Change::AlsoIn(state.also_in))?;
            }
            if before.seen != state.seen {
                store.record_change(id, Change::Seen(state.seen))?;
            }
            Ok(())
        })
    }

    /// What `destroy_trash(before)` deletes: what's in the Trash (since before `before`), but
    /// what's waiting to be sent (its `Change::Send` still queued: the server needs it to send
    /// it). Each with its id on the server, if it has one.
    pub(super) fn doomed(
        &self,
        before: Option<DateTime<Utc>>,
    ) -> Result<Vec<(EmailId, Option<String>)>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, jmap_id FROM emails e
             WHERE mailbox = 'trash' AND (?1 IS NULL OR trashed_at < ?1)
               AND NOT EXISTS (SELECT 1 FROM pending_changes p
                               WHERE p.email_id = e.id AND p.change = ?2)",
        )?;
        let rows = statement
            .query_map(params![before.map(timestamp), Change::Send.code()], |row| {
                Ok((row.get("id")?, row.get("jmap_id")?))
            })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many messages emptying the Trash deletes (`destroy_trash`): what's there but what's
    /// waiting to be sent.
    pub fn trash_to_empty(&self) -> Result<usize> {
        Ok(self.doomed(None)?.len())
    }

    /// Deletes messages in the Trash for good: all of it (`before` is `None`: emptying it), or
    /// what went there before `before` (`TRASH_DAYS` ago, as the Trash keeps it); but what's
    /// waiting to be sent (`doomed`). The server is told to destroy what it has of them, in place
    /// of anything else noted about them; attachments downloaded go too, and a reply to one
    /// answers none. Returns the ids deleted, which no message gets again (AUTOINCREMENT).
    pub fn destroy_trash(&self, before: Option<DateTime<Utc>>) -> Result<Vec<EmailId>> {
        let destroyed = self.in_transaction(|store| {
            let doomed = store.doomed(before)?;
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
            for attachment in attachments.iter().filter(|a| a.path.is_some()) {
                let folder = self.attachments_dir().join(attachment.id.to_string());
                if let Err(error) = std::fs::remove_dir_all(&folder)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    eprintln!("failed to remove {}: {error}", folder.display());
                }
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

    #[cfg(test)]
    pub fn pending_changes(&self, email_id: EmailId) -> Result<Vec<String>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT change FROM pending_changes WHERE email_id = ?1 ORDER BY id")?;
        let rows = statement.query_map([email_id], |row| row.get(0))?;
        let codes: Vec<String> = rows.collect::<rusqlite::Result<_>>()?;
        for code in &codes {
            assert_eq!(
                &code.parse::<Change>()?.code(),
                code,
                "reads back as written"
            );
        }
        Ok(codes)
    }
}

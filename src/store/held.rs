//! Messages held out of a thread. Spam and Blocked are about who sent a message, so a sender's
//! there, out of someone else's thread (one where another sender's mail came in), is on a thread
//! of its own (`threads.held_out_of`, the one it was written in), and that thread stays where it
//! is. `s`, or letting a blocked sender in again, puts it back.

use std::sync::LazyLock;

use anyhow::{Context as _, Result};
use rusqlite::{OptionalExtension, params};

use super::changes::Change;
use super::contacts::{theirs, written_in_by};
use super::rows::MAILBOX_OF;
use super::{
    ContactId, EmailId, HeldOut, Mailbox, Moved, PutBack, Refiled, Store, ThreadId, ThreadState,
    file_new_mail,
};

/// `Store::others_threads_with`: contact `?1`, mailbox `?2`.
pub(super) static OTHERS_THREADS_WITH: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT t.id FROM threads t
         WHERE t.mailbox = ?2 AND t.id IN ({})
           AND EXISTS (SELECT 1 FROM emails e
                       WHERE e.thread_id = t.id AND e.role = 'received' AND NOT {})
         ORDER BY t.id",
        written_in_by("?1"),
        theirs("e", "?1")
    )
});

impl Store {
    /// Whether all the mail that came in `thread` is from contact `contact`, from any of its
    /// addresses (or none did: only mine).
    pub fn is_senders_thread(&self, thread: ThreadId, contact: ContactId) -> Result<bool> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT EXISTS (SELECT 1 FROM emails e
                                WHERE e.thread_id = ?1 AND e.role = 'received' AND NOT {})",
                theirs("e", "?2")
            )
        });
        let others: bool = self
            .connection
            .prepare_cached(&SQL)?
            .query_row(params![thread, contact], |row| row.get(0))?;
        Ok(!others)
    }

    /// The messages from contact `contact` (any of its addresses) that came in `thread`, oldest
    /// first.
    pub fn senders_emails_in(&self, thread: ThreadId, contact: ContactId) -> Result<Vec<EmailId>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT e.id FROM emails e
                 WHERE e.thread_id = ?1 AND {}
                 ORDER BY e.received_at, e.id",
                theirs("e", "?2")
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(params![thread, contact], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Someone else's threads in `mailbox` where mail from contact `contact` came in too.
    pub(super) fn others_threads_with(
        &self,
        contact: ContactId,
        mailbox: Mailbox,
    ) -> Result<Vec<ThreadId>> {
        let mut statement = self.connection.prepare_cached(&OTHERS_THREADS_WITH)?;
        let rows = statement.query_map(params![contact, mailbox], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The thread mail coming in to `thread` goes in (from contact `sender`, bound for `to` on
    /// its own: Sort through, News or Blocked, by its sender; the archive or Spam, as it came,
    /// `came_for`). That one (taken where it goes: `file_new_mail`), but for a sender's mail bound
    /// for Spam or Blocked while the thread is elsewhere and someone else's: then it's held out
    /// of it, with what of the sender's is held out of it there already, or on a thread of its
    /// own. Mail with no sender (no address) goes with its thread.
    pub(super) fn thread_for_incoming(
        &self,
        thread: ThreadId,
        to: Mailbox,
        sender: Option<ContactId>,
    ) -> Result<ThreadId> {
        let place = self.thread_state(thread)?.context("the thread is gone")?;
        let held_out = match sender {
            Some(sender) => {
                matches!(to, Mailbox::Junk | Mailbox::Blocked)
                    && place.mailbox != Some(to)
                    && !self.is_senders_thread(thread, sender)?
            }
            None => false,
        };
        let Some(sender) = sender.filter(|_| held_out) else {
            return Ok(thread);
        };
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT t.id FROM threads t
                 WHERE t.held_out_of = ?1 AND t.mailbox = ?2
                   AND NOT EXISTS (SELECT 1 FROM emails e
                                   WHERE e.thread_id = t.id AND e.role = 'received'
                                     AND NOT {})
                 ORDER BY t.id LIMIT 1",
                theirs("e", "?3")
            )
        });
        let theirs: Option<ThreadId> = self
            .connection
            .prepare_cached(&SQL)?
            .query_row(params![thread, to, sender], |row| row.get(0))
            .optional()?;
        if let Some(theirs) = theirs {
            // New mail in it: put back, it takes the thread where new mail goes.
            if to == Mailbox::Blocked {
                self.set_blocked_from(theirs, None)?;
            }
            return Ok(theirs);
        }
        let held = self.new_thread(Some(to))?;
        self.set_held_out_of(held, Some(thread))?;
        Ok(held)
    }

    /// A reply, or letting one of several blocked senders in, can take a conversation out of
    /// Blocked. Keep the others out of it. A deleted message keeps its original expiry.
    pub(super) fn separate_blocked(
        &self,
        thread: ThreadId,
        state: ThreadState,
    ) -> Result<Vec<Refiled>> {
        let mut separated = Vec::new();
        while let Some(sender) = self.blocked_sender_in(thread)? {
            let ids = self.senders_emails_in(thread, sender.contact_id)?;
            let (out, _) = self.hold_out(&ids, state, None)?;
            separated.push(Refiled::HeldOut(out));
        }
        Ok(separated)
    }

    /// Holds a sender's messages (`emails`, all in one thread) out of their thread, on one of
    /// their own at `state` (`id`, if given: an undo puts it back as it was), held out of theirs.
    /// Notes for the server each message whose mailbox changed. Returns what was held out, and the
    /// messages moved.
    pub fn hold_out(
        &self,
        emails: &[EmailId],
        state: ThreadState,
        id: Option<ThreadId>,
    ) -> Result<(HeldOut, Vec<Moved>)> {
        let first = *emails.first().context("nothing to hold out")?;
        self.in_transaction(|store| {
            let of = store.thread_of(first)?.context("the message is gone")?;
            let held = match id {
                Some(id) if store.thread_state(id)?.is_some() => id,
                Some(id) => {
                    store
                        .connection
                        .execute("INSERT INTO threads (id) VALUES (?1)", [id])?;
                    id
                }
                None => store.new_thread(None)?,
            };
            store.set_held_out_of(held, Some(of))?;
            store.set_thread_state(held, state)?;
            let moved = store.move_emails(emails, held)?;
            let out = HeldOut {
                held,
                of,
                emails: emails.to_vec(),
            };
            Ok((out, moved))
        })
    }

    /// Puts what's on `held` back in the thread it was held out of, which goes where mail coming
    /// in to it goes (`file_new_mail`): to Sort through, as they're let in, but from Get back
    /// to; or stays where it is, if they were there already as its sender was blocked
    /// (`ThreadState::blocked_from`). Notes for the server each message whose mailbox changed.
    /// Returns what was put back, and the thread's own messages that moved with it; `None` if
    /// `held` isn't held out of a thread (or that one's gone, or in the Trash, which would delete
    /// what's put back by the thread's date there): it's filed on its own then.
    pub fn put_back(&self, held: ThreadId) -> Result<Option<(PutBack, Vec<Moved>)>> {
        self.in_transaction(|store| {
            let place: Option<(ThreadState, Option<ThreadId>)> = store
                .connection
                .prepare_cached(
                    "SELECT mailbox, trashed_from, trashed_at, blocked_from, spam_from,
                            held_out_of
                     FROM threads WHERE id = ?1",
                )?
                .query_row([held], |row| {
                    Ok((super::changes::read_state(row)?, row.get("held_out_of")?))
                })
                .optional()?;
            let Some((state, Some(into))) = place else {
                return Ok(None);
            };
            let before = store.thread_state(into)?.context("the thread is gone")?;
            // The original sender may have been blocked since this message was held out.
            if before.mailbox == Some(Mailbox::Trash) || store.blocked_sender_in(into)?.is_some() {
                return Ok(None);
            }
            let filed = if state.blocked_from.is_some() {
                None
            } else {
                file_new_mail(before.mailbox, Mailbox::Inbox, true)
            };
            let moved = match filed {
                Some(to) => store.set_thread_state(into, ThreadState::at(to))?,
                None => Vec::new(),
            };
            let emails: Vec<EmailId> = store
                .roles_in(held)?
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            store.move_emails(&emails, into)?;
            let back = PutBack {
                held,
                state,
                into,
                before,
                to: filed.or(before.mailbox),
                emails,
            };
            Ok(Some((back, moved)))
        })
    }

    /// Moves messages to another thread, noting for the server each one whose mailbox changed.
    /// Its own, emptied, goes (a trigger). Returns those moved.
    pub fn move_emails(&self, emails: &[EmailId], into: ThreadId) -> Result<Vec<Moved>> {
        self.in_transaction(|store| {
            store.check_join_target(into)?;
            let mut moved = Vec::new();
            for &id in emails {
                let Some(from) = store.place_of(id)? else {
                    continue;
                };
                store.move_to_thread(id, into)?;
                let to = store.place_of(id)?.context("the message is gone")?;
                if from != to {
                    if from == Mailbox::Trash {
                        store.forget_trash_date(id)?;
                    }
                    store.record_change(id, Change::Mailbox(to))?;
                    moved.push(Moved { id, from, to });
                }
            }
            Ok(moved)
        })
    }

    /// The thread `thread` is held out of (`None`: it isn't).
    fn set_held_out_of(&self, thread: ThreadId, of: Option<ThreadId>) -> Result<()> {
        self.connection.execute(
            "UPDATE threads SET held_out_of = ?2 WHERE id = ?1",
            params![thread, of],
        )?;
        Ok(())
    }

    /// A message's mailbox (`Role::mailbox_in`).
    pub(super) fn place_of(&self, id: EmailId) -> Result<Option<Mailbox>> {
        Ok(self
            .connection
            .prepare_cached(&format!(
                "SELECT {MAILBOX_OF} FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE e.id = ?1"
            ))?
            .query_row([id], |row| row.get(0))
            .optional()?)
    }

    /// Where a thread held out was written: the subject of the thread it's held out of, and the
    /// message to open it at, where it would be: the last one before it (or the first). `None` if
    /// it isn't held out of one.
    pub fn written_in(&self, held: ThreadId) -> Result<Option<(EmailId, String)>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT coalesce(
                            (SELECT e.id FROM emails e
                             WHERE e.thread_id = t.held_out_of
                               AND e.received_at <= (SELECT min(received_at) FROM emails
                                                     WHERE thread_id = t.id)
                             ORDER BY e.received_at DESC, e.id DESC LIMIT 1),
                            (SELECT e.id FROM emails e WHERE e.thread_id = t.held_out_of
                             ORDER BY e.received_at, e.id LIMIT 1)),
                        (SELECT e.subject FROM emails e WHERE e.thread_id = t.held_out_of
                         ORDER BY e.received_at, e.id LIMIT 1)
                 FROM threads t WHERE t.id = ?1 AND t.held_out_of IS NOT NULL",
            )?
            .query_row([held], |row| {
                Ok(row
                    .get::<_, Option<EmailId>>(0)?
                    .zip(row.get::<_, Option<String>>(1)?))
            })
            .optional()?
            .flatten())
    }
}

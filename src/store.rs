//! SQLite storage. Waterway is offline first: every view reads this database and every action
//! writes to it right away. Phase 5 syncs it with the server over JMAP in the background: it fills
//! the tables from `Email/get` and pushes `pending_changes`.
//!
//! Timestamps are RFC 3339 UTC strings with milliseconds (`2026-11-29T15:04:05.123Z`), so they
//! read well in `sqlite3` and sort as text.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use gpui::Global;
use rusqlite::{Connection, OptionalExtension, params};

use crate::address::{self, Address};
use crate::rich::{self, Rich};

mod changes;
mod mailbox;
mod model;
mod rows;
mod schema;
mod settings;
#[cfg(test)]
mod tests;

pub use mailbox::Mailbox;
pub use model::*;

use changes::Change;
use rows::*;
use schema::{MIGRATIONS, SCHEMA, migrate};
use settings::with_signature;

/// How long the Trash keeps a message before it's deleted for good (`Store::destroy_trash`).
pub const TRASH_DAYS: i64 = 30;

/// How much of the body a list row loads for its preview.
const PREVIEW_CHARS: usize = 300;
/// How much of the body to read for a preview: quotes are left out, so it can take more.
const PREVIEW_SOURCE_CHARS: usize = 2000;

/// A message's text for the list: one line, without quoted text (and the "… wrote:" line
/// before it) or the signature.
fn preview(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut kept = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_end();
        if trimmed == "--" {
            break;
        }
        let quoted = |line: Option<&&str>| line.is_some_and(|line| line.starts_with('>'));
        if trimmed.starts_with('>') || (trimmed.ends_with("wrote:") && quoted(lines.get(index + 1)))
        {
            continue;
        }
        kept.push(trimmed);
    }
    let text = kept.join(" ");
    let mut preview = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((cut, _)) = preview.char_indices().nth(PREVIEW_CHARS) {
        preview.truncate(cut);
    }
    preview
}

pub struct Store {
    connection: Connection,
    /// The database file; `None` in memory (tests).
    path: Option<PathBuf>,
    /// How many `in_transaction`s are running, one inside the other.
    depth: Cell<u32>,
}

impl Global for Store {}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let connection =
            Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Self::with_connection(connection, Some(path.to_path_buf()))
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::with_connection(Connection::open_in_memory()?, None)
    }

    fn with_connection(connection: Connection, path: Option<PathBuf>) -> Result<Self> {
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let latest = MIGRATIONS.len() as i64 + 1;
        if version > latest {
            bail!(
                "the database is from a newer Waterway (version {version}; this one knows {latest})"
            );
        }
        // Off while the schema changes: a step that builds a table again drops the old one,
        // which would delete what refers to it. `migrate` checks the keys after each step.
        connection.pragma_update(None, "foreign_keys", "OFF")?;
        if version < 1 {
            migrate(&connection, SCHEMA, 1)?;
        }
        for (index, migration) in MIGRATIONS.iter().enumerate() {
            let to = index as i64 + 2;
            if version < to {
                migrate(&connection, migration, to)
                    .with_context(|| format!("updating the database to version {to}"))?;
            }
        }
        connection.pragma_update(None, "foreign_keys", "ON")?;
        Ok(Self {
            connection,
            path,
            depth: Cell::new(0),
        })
    }

    /// `~/Library/Application Support/Waterway/mail.sqlite`
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME").unwrap_or_default();
        PathBuf::from(home).join("Library/Application Support/Waterway/mail.sqlite")
    }

    /// Where opened attachments are downloaded to: next to the database.
    pub fn attachments_dir(&self) -> PathBuf {
        match &self.path {
            Some(path) => path.with_file_name("Attachments"),
            None => std::env::temp_dir().join("mail-attachments"),
        }
    }

    /// Runs `f` in one transaction: all of its writes happen, or none. The outermost one takes
    /// the write lock from the start (`BEGIN IMMEDIATE`): otherwise a write from another
    /// connection (the sync's, in Phase 5) between its first read and its first write would make
    /// it fail. One inside another is a savepoint (sending a draft while the sample mail is
    /// stored).
    pub fn in_transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let (begin, commit, rollback) = if self.depth.get() == 0 {
            ("BEGIN IMMEDIATE", "COMMIT", "ROLLBACK")
        } else {
            (
                "SAVEPOINT store",
                "RELEASE store",
                "ROLLBACK TO store; RELEASE store",
            )
        };
        self.connection.execute_batch(begin)?;
        self.depth.set(self.depth.get() + 1);
        let result = f(self);
        self.depth.set(self.depth.get() - 1);
        let result = result.and_then(|value| {
            self.connection.execute_batch(commit)?;
            Ok(value)
        });
        if result.is_err() {
            self.connection.execute_batch(rollback).ok();
        }
        result
    }

    pub fn is_empty(&self) -> Result<bool> {
        Ok(!self
            .connection
            .query_row("SELECT EXISTS (SELECT 1 FROM emails)", [], |row| row.get(0))?)
    }

    // MARK: Incoming mail

    /// Stores a message that came in, and its sender if they're new. Mail from a sender in the
    /// news goes to News instead of the inbox; a blocked sender's, to Blocked.
    pub fn insert_incoming(&self, email: &Incoming) -> Result<EmailId> {
        // Mine (sent, a draft) has no sender to approve, nor has mail without an address.
        let sender = if email.mailbox.is_outgoing() || email.from.email.trim().is_empty() {
            None
        } else {
            Some(self.upsert_sender(&email.from, email.received_at)?)
        };
        let (blocked, news) = sender.map_or((false, false), |sender| (sender.blocked, sender.news));
        let mailbox = match email.mailbox {
            Mailbox::Inbox | Mailbox::News if blocked => Mailbox::Blocked,
            Mailbox::Inbox if news => Mailbox::News,
            mailbox => mailbox,
        };
        let html = (!email.html.is_empty()).then_some(email.html);
        // What the sheet shows, and as plain text, what search and quoting read.
        let shown = rich::incoming(email.text, email.html, email.format);
        let body = shown.as_ref().map(rich::Rich::to_text).unwrap_or_default();
        self.connection.execute(
            "INSERT INTO emails (mailbox, seen, from_name, from_address, reply_to, to_addresses,
                                 cc_addresses, subject, body, html, rich, preview, remote_images,
                                 received_at, trashed_at, message_id, references_header)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                mailbox,
                email.seen,
                email.from.name,
                email.from.email,
                email.reply_to,
                email.to,
                email.cc,
                email.subject,
                body,
                html,
                shown.as_ref().map(rich::Rich::to_json),
                shown
                    .as_ref()
                    .map(|shown| shown.preview(PREVIEW_CHARS))
                    .unwrap_or_default(),
                email.remote_images as i64,
                timestamp(email.received_at),
                // In the Trash already: its days there count from now.
                (mailbox == Mailbox::Trash).then(|| timestamp(Utc::now())),
                email.message_id,
                email.references,
            ],
        )?;
        Ok(EmailId(self.connection.last_insert_rowid()))
    }

    fn upsert_sender(&self, from: &Address, at: DateTime<Utc>) -> Result<Sender> {
        self.connection.execute(
            "INSERT INTO senders (address, name, first_seen_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (address) DO UPDATE SET
                 first_seen_at = min(coalesce(first_seen_at, excluded.first_seen_at),
                                     excluded.first_seen_at),
                 name = CASE WHEN excluded.name <> '' THEN excluded.name ELSE name END",
            params![from.email.to_lowercase(), from.name, timestamp(at)],
        )?;
        self.sender(&from.email)?.context("the sender is gone")
    }

    pub fn add_attachment(
        &self,
        email_id: EmailId,
        name: &str,
        mime_type: &str,
        size: u64,
        blob_id: Option<&str>,
    ) -> Result<i64> {
        self.connection.execute(
            "INSERT INTO attachments (email_id, name, mime_type, size, blob_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![email_id, name, mime_type, size as i64, blob_id],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Marks an attachment as an inline image, which the HTML refers to as `cid:<content_id>`.
    pub fn set_content_id(&self, attachment_id: i64, content_id: &str) -> Result<()> {
        self.connection.execute(
            "UPDATE attachments SET content_id = ?2 WHERE id = ?1",
            params![attachment_id, content_id],
        )?;
        Ok(())
    }

    pub fn add_mock_blob(&self, blob_id: &str, data: &[u8]) -> Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO mock_blobs (blob_id, data) VALUES (?1, ?2)",
            params![blob_id, data],
        )?;
        Ok(())
    }

    // MARK: Reading

    pub fn email(&self, id: EmailId) -> Result<Option<Email>> {
        static SQL: LazyLock<String> = LazyLock::new(|| format!("{EMAIL_SELECT} WHERE e.id = ?1"));
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let email = statement.query_row([id], email_row).optional()?;
        let Some(mut email) = email else {
            return Ok(None);
        };
        email.attachments = self.attachments(id)?;
        Ok(Some(email))
    }

    /// The HTML part of the message with `id`, as it came: none without one.
    pub fn html(&self, id: EmailId) -> Result<Option<String>> {
        let html = self
            .connection
            .prepare_cached("SELECT html FROM emails WHERE id = ?1")?
            .query_row([id], |row| row.get(0))
            .optional()?;
        Ok(html.flatten())
    }

    /// The thread of the message with `id`, whole, as `thread` lists it, oldest first: in two
    /// queries, the messages and their attachments. `None` if the message is gone.
    pub fn thread_emails(&self, id: EmailId) -> Result<Option<Vec<Email>>> {
        static EMAILS: LazyLock<String> = LazyLock::new(|| {
            format!("{EMAIL_SELECT} WHERE {IN_THREAD} ORDER BY e.received_at, e.id")
        });
        static ATTACHMENTS: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT a.id, a.email_id, a.name, a.mime_type, a.size, a.blob_id, a.path,
                        a.content_id
                 FROM attachments a JOIN emails e ON e.id = a.email_id
                 WHERE {IN_THREAD} ORDER BY a.id"
            )
        });
        let mut statement = self.connection.prepare_cached(&EMAILS)?;
        let mut emails: Vec<Email> = statement
            .query_map([id], email_row)?
            .collect::<rusqlite::Result<_>>()?;
        if emails.is_empty() {
            return Ok(None);
        }
        let mut statement = self.connection.prepare_cached(&ATTACHMENTS)?;
        for attachment in statement.query_map([id], attachment_row)? {
            let attachment = attachment?;
            if let Some(email) = emails
                .iter_mut()
                .find(|email| email.id == attachment.email_id)
            {
                email.attachments.push(attachment);
            }
        }
        Ok(Some(emails))
    }

    /// A message as a list shows it (whether its sender's approved, too).
    #[cfg(test)]
    pub fn summary(&self, id: EmailId) -> Result<Option<EmailSummary>> {
        Ok(self
            .connection
            .query_row(
                &format!("{} WHERE e.id = ?1", summary_select()),
                [id],
                summary_row,
            )
            .optional()?)
    }

    /// A mailbox's messages, newest first. (The lists page through them: `emails_after`.)
    #[cfg(test)]
    pub fn emails(&self, mailbox: Mailbox, limit: usize) -> Result<Vec<EmailSummary>> {
        self.emails_after(mailbox, None, limit)
    }

    /// The next page of a mailbox: up to `limit` messages after `after` (one already listed),
    /// newest first. A page starts where the last one ended, whatever came in meanwhile. News
    /// has what's in Get back to from it too (`EmailState::also_in`).
    pub fn emails_after(
        &self,
        mailbox: Mailbox,
        after: Option<&EmailSummary>,
        limit: usize,
    ) -> Result<Vec<EmailSummary>> {
        fn page(which: &str) -> String {
            format!(
                "{} WHERE {which} AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
                summary_select()
            )
        }
        // Only News lists more than its own: the other lists keep walking the index in order.
        static SQL: LazyLock<String> = LazyLock::new(|| page("e.mailbox = ?1"));
        static WITH_ALSO: LazyLock<String> =
            LazyLock::new(|| page("(e.mailbox = ?1 OR (e.mailbox = 'later' AND e.also_in = ?1))"));
        let sql = if mailbox == Mailbox::News {
            &WITH_ALSO
        } else {
            &SQL
        };
        let mut statement = self.connection.prepare_cached(sql)?;
        let rows = statement.query_map(
            params![
                mailbox,
                after.map(|email| timestamp(email.received_at)),
                after.map(|email| email.id),
                limit as i64
            ],
            summary_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The messages in the thread of the message with `id`, oldest first: it, and the others
    /// that aren't drafts or in the trash. Just it when it's on its own.
    pub fn thread(&self, id: EmailId) -> Result<Vec<EmailSummary>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE {IN_THREAD} ORDER BY e.received_at, e.id",
                summary_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map([id], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts the message with `id` in the thread of the one with `of` (a reply in the thread of
    /// what it answers), starting one there if it's on its own. A thread found locally is
    /// `local:<id of its first message>`; the server's thread ids replace them in Phase 5.
    /// (Which thread a message is in isn't a change to send to the server: it works that out.)
    pub fn join_thread(&self, id: EmailId, of: EmailId) -> Result<()> {
        self.connection.execute(
            "UPDATE emails SET thread_id = 'local:' || id WHERE id = ?1 AND thread_id IS NULL",
            [of],
        )?;
        let changed = self.connection.execute(
            "UPDATE emails SET thread_id = (SELECT thread_id FROM emails WHERE id = ?2)
             WHERE id = ?1",
            params![id, of],
        )?;
        if changed == 0 {
            bail!("message {id} is gone");
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn unseen_count(&self, mailbox: Mailbox) -> Result<usize> {
        let count: i64 = self.connection.query_row(
            "SELECT count(*) FROM emails WHERE mailbox = ?1 AND NOT seen",
            [mailbox],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    pub fn count(&self, mailbox: Mailbox) -> Result<usize> {
        let count: i64 = self.connection.query_row(
            "SELECT count(*) FROM emails WHERE mailbox = ?1",
            [mailbox],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    /// Messages matching every word of `query` (word prefixes, ignoring case and diacritics),
    /// best match first by BM25: the subject weighs most, then the sender, the recipients, and
    /// the body. Drafts are left out.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<EmailSummary>> {
        let Some(expression) = search_expression(query) else {
            return Ok(Vec::new());
        };
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} JOIN emails_search ON emails_search.rowid = e.id
                 WHERE emails_search MATCH ?1 AND e.mailbox <> 'drafts'
                 ORDER BY bm25(emails_search, 10.0, 4.0, 4.0, 2.0, 1.0), e.received_at DESC
                 LIMIT ?2",
                summary_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(params![expression, limit as i64], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn attachments(&self, email_id: EmailId) -> Result<Vec<Attachment>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, email_id, name, mime_type, size, blob_id, path, content_id
             FROM attachments WHERE email_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([email_id], attachment_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    #[cfg(test)]
    pub fn attachment(&self, id: i64) -> Result<Option<Attachment>> {
        Ok(self
            .connection
            .query_row(
                "SELECT id, email_id, name, mime_type, size, blob_id, path, content_id
                 FROM attachments WHERE id = ?1",
                [id],
                attachment_row,
            )
            .optional()?)
    }

    pub fn mock_blob(&self, blob_id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row(
                "SELECT data FROM mock_blobs WHERE blob_id = ?1",
                [blob_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_attachment_path(&self, id: i64, path: &Path) -> Result<()> {
        self.connection.execute(
            "UPDATE attachments SET path = ?2 WHERE id = ?1",
            params![id, path.to_string_lossy()],
        )?;
        Ok(())
    }

    // MARK: Senders

    /// Whether `email`'s remote content may load: only for my own mail, or a sender who's
    /// approved and not blocked. Anything else blocks it: a new sender, no sender at all, an
    /// error reading it.
    pub fn remote_content(&self, email: &Email) -> RemoteContent {
        if email.is_outgoing() {
            return RemoteContent::Allowed;
        }
        match self.sender(&email.from.email) {
            Ok(Some(sender)) if sender.approved && !sender.blocked => RemoteContent::Allowed,
            _ => RemoteContent::Blocked,
        }
    }

    pub fn sender(&self, address: &str) -> Result<Option<Sender>> {
        Ok(self
            .connection
            .query_row(
                "SELECT address, name, approved, news, blocked, first_seen_at
                 FROM senders WHERE address = ?1",
                [address],
                |row| {
                    let first_seen: Option<String> = row.get("first_seen_at")?;
                    Ok(Sender {
                        address: row.get("address")?,
                        name: row.get("name")?,
                        approved: row.get("approved")?,
                        news: row.get("news")?,
                        blocked: row.get("blocked")?,
                        first_seen_at: first_seen.as_deref().and_then(parse_timestamp),
                    })
                },
            )
            .optional()?)
    }

    /// Sets a sender's flags without moving their mail (for the sample mail, and an undo).
    pub fn set_sender_flags(
        &self,
        address: &str,
        approved: bool,
        news: bool,
        blocked: bool,
    ) -> Result<()> {
        self.connection.execute(
            "UPDATE senders SET approved = ?2, news = ?3, blocked = ?4 WHERE address = ?1",
            params![address, approved, news, blocked],
        )?;
        Ok(())
    }

    pub fn set_sender_approved(&self, address: &str, approved: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE senders SET approved = ?2 WHERE address = ?1",
            params![address, approved],
        )?;
        Ok(())
    }

    /// Puts a sender in the news, or takes them out: their mail in the inbox moves to News, or
    /// back (what's in Get back to from News leaves News). Returns the messages moved, each as it
    /// was before (for an undo). Their later mail follows (`insert_incoming`).
    pub fn set_sender_news(&self, address: &str, news: bool) -> Result<Vec<(EmailId, EmailState)>> {
        self.in_transaction(|store| {
            store.connection.execute(
                "UPDATE senders SET news = ?2 WHERE address = ?1",
                params![address, news],
            )?;
            let (from, to) = if news {
                (Mailbox::Inbox, Mailbox::News)
            } else {
                (Mailbox::News, Mailbox::Inbox)
            };
            store.move_senders_mail(address, &[from], to)
        })
    }

    /// Blocks a sender, or unblocks them. Blocked, they're no longer approved nor in the news,
    /// and their mail in the inbox and News moves to Blocked (what's in Get back to from News
    /// leaves News, staying in Get back to); unblocked, it's back in the inbox,
    /// a new sender's. Returns the messages moved, each as it was before (for an undo). Their
    /// later mail follows (`insert_incoming`).
    pub fn set_sender_blocked(
        &self,
        address: &str,
        blocked: bool,
    ) -> Result<Vec<(EmailId, EmailState)>> {
        self.in_transaction(|store| {
            store.set_sender_flags(address, false, false, blocked)?;
            if blocked {
                store.move_senders_mail(address, &[Mailbox::Inbox, Mailbox::News], Mailbox::Blocked)
            } else {
                store.move_senders_mail(address, &[Mailbox::Blocked], Mailbox::Inbox)
            }
        })
    }

    /// Moves a sender's mail in any of the mailboxes `from` to `to`; what's in one of them too
    /// (from Get back to: `also_in`) is only in Get back to after. Returns the messages moved,
    /// each as it was before.
    fn move_senders_mail(
        &self,
        address: &str,
        from: &[Mailbox],
        to: Mailbox,
    ) -> Result<Vec<(EmailId, EmailState)>> {
        let mut moved = Vec::new();
        for from in from {
            let ids: Vec<EmailId> = self
                .connection
                .prepare_cached(
                    "SELECT id FROM emails WHERE from_address = ?1 COLLATE NOCASE
                     AND (mailbox = ?2 OR also_in = ?2) ORDER BY id",
                )?
                .query_map(params![address, from], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                let Some(before) = self.email_state(id)? else {
                    continue;
                };
                let mailbox = if before.mailbox == *from {
                    to
                } else {
                    before.mailbox
                };
                let after = EmailState {
                    mailbox,
                    also_in: None,
                    ..before
                };
                self.set_email_state(id, after)?;
                moved.push((id, before));
            }
        }
        Ok(moved)
    }

    // MARK: Drafts and sending

    /// Saves a draft, new (`id` is `None`) or again. Returns its id.
    /// Saving one that's no longer a draft (moved to the Trash from another window meanwhile)
    /// fails, rather than lose what's written.
    pub fn save_draft(
        &self,
        id: Option<EmailId>,
        draft: &Draft,
        at: DateTime<Utc>,
    ) -> Result<EmailId> {
        let me = self.identity()?;
        match id {
            Some(id) => {
                let updated = self.connection.execute(
                    "UPDATE emails SET to_addresses = ?2, cc_addresses = ?3, subject = ?4,
                         body = ?5, language = ?6, received_at = ?7, from_name = ?8,
                         from_address = ?9, preview = ?10, rich = ?11
                     WHERE id = ?1 AND mailbox = 'drafts'",
                    params![
                        id,
                        draft.to,
                        draft.cc,
                        draft.subject,
                        draft.body,
                        draft.language,
                        timestamp(at),
                        me.name,
                        me.email,
                        preview(&draft.body),
                        draft.rich,
                    ],
                )?;
                if updated == 0 {
                    bail!("it isn't in Drafts any more");
                }
                Ok(id)
            }
            None => {
                // What it answers may be gone meanwhile (deleted for good): then it answers none.
                let in_reply_to = match draft.in_reply_to {
                    Some(original) if self.email_state(original)?.is_some() => Some(original),
                    _ => None,
                };
                self.connection.execute(
                    "INSERT INTO emails (mailbox, seen, from_name, from_address, to_addresses,
                                         cc_addresses, subject, body, language, received_at,
                                         in_reply_to, preview, rich)
                     VALUES ('drafts', 1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        me.name,
                        me.email,
                        draft.to,
                        draft.cc,
                        draft.subject,
                        draft.body,
                        draft.language,
                        timestamp(at),
                        in_reply_to,
                        preview(&draft.body),
                        draft.rich,
                    ],
                )?;
                let id = EmailId(self.connection.last_insert_rowid());
                // A reply goes in the thread of what it answers.
                if let Some(original) = in_reply_to {
                    self.join_thread(id, original)?;
                }
                Ok(id)
            }
        }
    }

    /// Deletes a draft for good (one emptied before it was closed), and what was noted for the
    /// server about it. Discarding one moves it to the trash instead (`MailAction::Delete`).
    pub fn delete_draft(&self, id: EmailId) -> Result<()> {
        self.in_transaction(|store| {
            let deleted = store.connection.execute(
                "DELETE FROM emails WHERE id = ?1 AND mailbox = 'drafts'",
                [id],
            )?;
            if deleted > 0 {
                store
                    .connection
                    .execute("DELETE FROM pending_changes WHERE email_id = ?1", [id])?;
            }
            Ok(())
        })
    }

    /// Sends a saved draft: its body gets the signature, it moves to Sent, and the language it
    /// was written in is remembered for its recipients. It gets a Message-ID of its own (so the
    /// sync can tell whether the server has it already, after a send that timed out), and a
    /// reply the References of what it answers. (Phase 5 submits it over JMAP.)
    pub fn send_draft(&self, id: EmailId, signature: &str, at: DateTime<Utc>) -> Result<()> {
        self.in_transaction(|store| {
            let Some(email) = store.email(id)? else {
                bail!("the draft is gone");
            };
            if email.mailbox != Mailbox::Drafts {
                bail!("message {id} isn't a draft");
            }
            let message_id = new_message_id(&email.from.email, id, at);
            let references = match email.in_reply_to {
                Some(original) => store.references_after(original)?,
                None => String::new(),
            };
            // Written as rich text, it goes as HTML too (our subset), and its text from that.
            let rich = email.rich.as_deref().and_then(Rich::from_json);
            let (body, html, rich) = match rich {
                Some(rich) => {
                    let rich = rich.with_signature(signature);
                    (
                        rich.to_text(),
                        Some(rich.to_html_document()),
                        Some(rich.to_json()),
                    )
                }
                None => (with_signature(&email.body, signature), None, None),
            };
            store.connection.execute(
                "UPDATE emails SET mailbox = 'sent', body = ?2, received_at = ?3, preview = ?4,
                     html = ?5, rich = ?6, message_id = ?7, references_header = ?8
                 WHERE id = ?1",
                params![
                    id,
                    body,
                    timestamp(at),
                    preview(&body),
                    html,
                    rich,
                    message_id,
                    references
                ],
            )?;
            store.record_change(id, Change::Send)?;
            if let Some(language) = email.language {
                for recipient in address::parse_list(&email.to) {
                    store.remember_language(&recipient.email, language)?;
                }
            }
            Ok(())
        })
    }

    /// The References of a reply to `original` (RFC 5322): its References, then its Message-ID.
    fn references_after(&self, original: EmailId) -> Result<String> {
        let found: Option<(Option<String>, String)> = self
            .connection
            .query_row(
                "SELECT message_id, references_header FROM emails WHERE id = ?1",
                [original],
                |row| Ok((row.get("message_id")?, row.get("references_header")?)),
            )
            .optional()?;
        let Some((message_id, references)) = found else {
            return Ok(String::new());
        };
        let ids = references.split_whitespace().chain(message_id.as_deref());
        Ok(ids.collect::<Vec<_>>().join(" "))
    }
}

/// A Message-ID for a message sent from `from`, unique without asking anyone: when, its id
/// here and a random number, at the sender's domain.
fn new_message_id(from: &str, id: EmailId, at: DateTime<Utc>) -> String {
    use std::hash::{BuildHasher, RandomState};
    let random = RandomState::new().hash_one((id, at));
    let domain = match address::domain(from) {
        domain if domain.is_empty() => "waterway.invalid".to_string(),
        domain => domain,
    };
    format!("<{}.{id}.{random:016x}@{domain}>", at.timestamp_millis())
}

/// Turns what the user typed into an FTS5 query: every word must match the start of a word
/// in the message. Returns `None` when there's nothing searchable (empty or only punctuation).
fn search_expression(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{term}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

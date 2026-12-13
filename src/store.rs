//! SQLite storage. Waterway is offline first: every view reads this database and every action
//! writes to it right away. Phase 6 syncs it with the server over JMAP in the background: it fills
//! the tables from `Email/get` and pushes `pending_changes`.
//!
//! Timestamps are RFC 3339 UTC strings with milliseconds (`2026-11-29T15:04:05.123Z`), so they
//! read well in `sqlite3` and sort as text.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use gpui::Global;
use rusqlite::{Connection, OptionalExtension, params};

use crate::address;
use crate::rich::{self, Rich};

mod changes;
mod contacts;
mod held;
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
        let store = Self { connection, path };
        store.give_faces()?;
        Ok(store)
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
    /// connection (the sync's, in Phase 6) between its first read and its first write would make
    /// it fail. One inside another is a savepoint (sending a draft while the sample mail is
    /// stored).
    pub fn in_transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        if self.connection.is_autocommit() {
            let tx = rusqlite::Transaction::new_unchecked(
                &self.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let result = f(self)?;
            tx.commit()?;
            return Ok(result);
        }

        // rusqlite's Savepoint needs a mutable connection. Keep the same rollback-on-drop
        // behavior with a shared one. SQLite resolves the name to the innermost savepoint.
        struct Nested<'a> {
            connection: &'a Connection,
            released: bool,
        }
        impl Drop for Nested<'_> {
            fn drop(&mut self) {
                if !self.released {
                    let _ = self
                        .connection
                        .execute_batch("ROLLBACK TO store; RELEASE store");
                }
            }
        }
        self.connection.execute_batch("SAVEPOINT store")?;
        let mut guard = Nested {
            connection: &self.connection,
            released: false,
        };
        let result = f(self)?;
        self.connection.execute_batch("RELEASE store")?;
        guard.released = true;
        Ok(result)
    }

    pub fn is_empty(&self) -> Result<bool> {
        Ok(!self
            .connection
            .query_row("SELECT EXISTS (SELECT 1 FROM emails)", [], |row| row.get(0))?)
    }

    // MARK: Incoming mail

    /// Stores a message that came in, and its sender if they're new. Mail from a sender in the
    /// news goes to News instead of the inbox; a blocked sender's, to Blocked, wherever it came
    /// (but the Trash), remembering where it goes as they're let in (`unblocked_place`). In a
    /// thread (`Incoming::thread`), mail that came in takes the thread where it goes
    /// (`file_new_mail`), or is held out of it, bound for Spam or Blocked (`thread_for_incoming`);
    /// mine (sent) leaves it where it is. A draft, and a message in the Trash already (deleted
    /// alone), are threads of their own. Moving the thread isn't an action to undo.
    pub fn insert_incoming(&self, email: &Incoming) -> Result<EmailId> {
        self.in_transaction(|store| store.insert_incoming_now(email))
    }

    fn insert_incoming_now(&self, email: &Incoming) -> Result<EmailId> {
        let role = match email.mailbox {
            Mailbox::Sent => Role::Sent,
            Mailbox::Drafts => Role::Draft,
            _ => Role::Received,
        };
        // Mine (sent, a draft) has no sender to approve, nor has mail without an address.
        let sender = if role != Role::Received || email.from.email.trim().is_empty() {
            None
        } else {
            Some(self.upsert_sender(&email.from, email.received_at)?)
        };
        let (blocked, news, approved) = sender.as_ref().map_or((false, false, false), |sender| {
            (sender.blocked, sender.news, sender.approved)
        });
        let mailbox = match email.mailbox {
            mailbox if blocked && Mailbox::BLOCKED_FROM.contains(&mailbox) => Mailbox::Blocked,
            Mailbox::Inbox if news => Mailbox::News,
            mailbox => mailbox,
        };
        let joins = email
            .thread
            .filter(|_| role != Role::Draft && mailbox != Mailbox::Trash);
        let thread = match joins {
            Some(thread) if role == Role::Received => self.thread_for_incoming(
                thread,
                mailbox,
                email.mailbox,
                sender.as_ref().map(|sender| sender.contact_id),
                approved,
            )?,
            Some(thread) => thread,
            None => {
                let thread = self.new_thread((role == Role::Received).then_some(mailbox))?;
                if mailbox == Mailbox::Blocked {
                    self.set_blocked_from(thread, unblocked_place(None, email.mailbox))?;
                }
                thread
            }
        };
        let html = (!email.html.is_empty()).then_some(email.html);
        // What the sheet shows, and as plain text, what search and quoting read.
        let shown = rich::incoming(email.text, email.html, email.format);
        let body = shown.as_ref().map(rich::Rich::to_text).unwrap_or_default();
        self.connection.execute(
            "INSERT INTO emails (thread_id, role, seen, from_name, from_address, from_address_id,
                                 reply_to, to_addresses, cc_addresses, subject, body, html, rich,
                                 preview, remote_images, received_at, message_id,
                                 references_header, jmap_id, bcc_addresses)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20)",
            params![
                thread,
                role,
                email.seen,
                email.from.name,
                email.from.email,
                sender.as_ref().map(|sender| sender.address_id),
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
                email.remote_images,
                timestamp(email.received_at),
                email.message_id,
                email.references,
                email.jmap_id,
                email.bcc,
            ],
        )?;
        let id = EmailId(self.connection.last_insert_rowid());
        // Filing happened before the INSERT. set_thread_state only saw the older messages.
        let state = self.thread_state(thread)?.context("the thread is gone")?;
        let filed = role.mailbox_in(state.mailbox);
        if filed != email.mailbox {
            self.record_change(id, Change::Mailbox(filed))?;
        }
        if role == Role::Received && state.also_in.is_some() {
            self.record_change(id, Change::AlsoIn(state.also_in))?;
        }
        Ok(id)
    }

    /// Takes `thread` where mail coming in to it goes (`file_new_mail`), if it goes anywhere.
    fn file_into(
        &self,
        thread: ThreadId,
        to: Mailbox,
        came_for: Mailbox,
        approved: bool,
    ) -> Result<()> {
        let before = self.thread_state(thread)?.context("the thread is gone")?;
        if to == Mailbox::Blocked {
            // A blocked sender's mail is in Blocked, from wherever its thread was; it goes back
            // where it would have gone, as they're let in.
            let was = if before.mailbox == Some(Mailbox::Blocked) {
                Some(before.blocked_from.unwrap_or(Mailbox::Inbox))
            } else {
                before.mailbox
            };
            let blocked_from = unblocked_place(was, came_for);
            if before.mailbox == Some(Mailbox::Blocked) {
                self.set_blocked_from(thread, blocked_from)?;
            } else {
                let state = ThreadState {
                    blocked_from,
                    ..ThreadState::at(Mailbox::Blocked)
                };
                self.set_thread_state(thread, state)?;
            }
        } else if let Some(to) = file_new_mail(before.mailbox, to, approved) {
            self.set_thread_state(thread, ThreadState::at(to))?;
        }
        Ok(())
    }

    /// Where a thread in Blocked goes as its sender is let in (`ThreadState::blocked_from`).
    pub(super) fn set_blocked_from(&self, thread: ThreadId, place: Option<Mailbox>) -> Result<()> {
        self.connection.execute(
            "UPDATE threads SET blocked_from = ?2 WHERE id = ?1 AND mailbox = 'blocked'",
            params![thread, place],
        )?;
        Ok(())
    }

    /// A new thread, in `mailbox` (`None`: in no drawer), with no messages yet: the first one
    /// gives it its time (`latest_at`, a trigger). In the Trash already, its days there count from
    /// now.
    fn new_thread(&self, mailbox: Option<Mailbox>) -> Result<ThreadId> {
        self.connection.execute(
            "INSERT INTO threads (mailbox, trashed_at)
             VALUES (?1, CASE WHEN ?1 = 'trash' THEN ?2 END)",
            params![mailbox, timestamp(Utc::now())],
        )?;
        Ok(ThreadId(self.connection.last_insert_rowid()))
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
            params![email_id, name, mime_type, size, blob_id],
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
        static SQL: LazyLock<String> =
            LazyLock::new(|| format!("{} WHERE e.id = ?1", email_select()));
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let email = statement.query_row([id], email_row).optional()?;
        let Some(mut email) = email else {
            return Ok(None);
        };
        email.attachments = self.attachments(id)?;
        Ok(Some(email))
    }

    /// Whether the message with `id` is a draft in Drafts: one to write on (not one in the Trash).
    pub fn in_drafts(&self, id: EmailId) -> Result<bool> {
        Ok(self
            .email(id)?
            .is_some_and(|email| email.mailbox == Mailbox::Drafts))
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

    /// A thread, whole, oldest first: in two queries, the messages and their attachments. Empty
    /// if it's gone.
    pub fn thread_emails(&self, thread: ThreadId) -> Result<Vec<Email>> {
        static EMAILS: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE e.thread_id = ?1 ORDER BY e.received_at, e.id",
                email_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&EMAILS)?;
        let mut emails: Vec<Email> = statement
            .query_map([thread], email_row)?
            .collect::<rusqlite::Result<_>>()?;
        let mut statement = self.connection.prepare_cached(
            "SELECT a.id, a.email_id, a.name, a.mime_type, a.size, a.blob_id, a.path,
                    a.content_id
             FROM attachments a JOIN emails e ON e.id = a.email_id
             WHERE e.thread_id = ?1 ORDER BY a.id",
        )?;
        let mut by_id: std::collections::HashMap<_, _> =
            emails.iter_mut().map(|email| (email.id, email)).collect();
        for attachment in statement.query_map([thread], attachment_row)? {
            let attachment = attachment?;
            if let Some(email) = by_id.get_mut(&attachment.email_id) {
                email.attachments.push(attachment);
            }
        }
        Ok(emails)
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

    /// The messages in a mailbox, each on its own (mine in Sent or Drafts: `Role::mailbox_in`; in
    /// News, what's in Get back to from it too), newest first. (The lists have a row for each
    /// thread: `emails_after`.)
    #[cfg(test)]
    pub fn emails(&self, mailbox: Mailbox, limit: usize) -> Result<Vec<EmailSummary>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE {MAILBOX_OF} = ?1
                      OR (?1 = 'news' AND e.role = 'received' AND t.also_in = 'news')
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?2",
                summary_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(params![mailbox, limit as i64], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The next page of a mailbox's list: up to `limit` rows after `after` (one already listed),
    /// newest first, a row for each thread. A page starts where the last one ended, whatever came
    /// in meanwhile.
    ///
    /// - A drawer, and News: its threads (News has those in Get back to from it too:
    ///   `ThreadState::also_in`), each by its row's message (`thread_row_select`), in the order
    ///   they were last written in.
    /// - Sent: each thread I've written in, by my latest message in it, but in the Trash.
    /// - Drafts: each draft (a thread of its own), but in the Trash.
    pub fn emails_after(
        &self,
        mailbox: Mailbox,
        after: Option<&EmailSummary>,
        limit: usize,
    ) -> Result<Vec<EmailSummary>> {
        static THREADS: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE (t.mailbox = ?1 OR (?1 = 'news' AND t.also_in = 'news'))
                   AND (?2 IS NULL OR (t.latest_at, t.id) < (?2, ?3))
                 ORDER BY t.latest_at DESC, t.id DESC LIMIT ?4",
                thread_row_select()
            )
        });
        static SENT: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT {} FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE e.role = 'sent' AND t.mailbox IS NOT 'trash'
                   AND NOT EXISTS (SELECT 1 FROM emails n
                                   WHERE n.thread_id = e.thread_id AND n.role = 'sent'
                                     AND (n.received_at, n.id) > (e.received_at, e.id))
                   AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
                summary_columns(THREAD_SUBJECT, "e.received_at")
            )
        });
        static DRAFTS: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE e.role = 'draft' AND t.mailbox IS NOT 'trash' AND ?1 = 'drafts'
                   AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
                summary_select()
            )
        });
        // Where the last page ended: a thread (by when it was last written in), or a message.
        let (sql, after_id): (&str, Option<i64>) = match mailbox {
            Mailbox::Sent => (&SENT, after.map(|email| email.id.0)),
            Mailbox::Drafts => (&DRAFTS, after.map(|email| email.id.0)),
            _ => (&THREADS, after.map(|email| email.thread_id.0)),
        };
        let mut statement = self.connection.prepare_cached(sql)?;
        let rows = statement.query_map(
            params![
                mailbox,
                after.map(|email| timestamp(email.received_at)),
                after_id,
                limit as i64
            ],
            summary_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The messages in the thread of the message with `id`, oldest first: just it when it's on
    /// its own.
    pub fn thread(&self, id: EmailId) -> Result<Vec<EmailSummary>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE e.thread_id = (SELECT thread_id FROM emails WHERE id = ?1)
                 ORDER BY e.received_at, e.id",
                summary_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map([id], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    #[cfg(test)]
    pub fn unseen_count(&self, mailbox: Mailbox) -> Result<usize> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT count(*) FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE {MAILBOX_OF} = ?1 AND NOT e.seen"
            )
        });
        let count: i64 = self
            .connection
            .query_row(&SQL, [mailbox], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// How many rows a mailbox's list has (`emails_after`'s, without News's from Get back to):
    /// threads, or drafts.
    pub fn count(&self, mailbox: Mailbox) -> Result<usize> {
        let sql = match mailbox {
            Mailbox::Sent => {
                "SELECT count(DISTINCT e.thread_id)
                 FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE e.role = 'sent' AND t.mailbox IS NOT 'trash' AND ?1 = 'sent'"
            }
            Mailbox::Drafts => {
                "SELECT count(*) FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE e.role = 'draft' AND t.mailbox IS NOT 'trash' AND ?1 = 'drafts'"
            }
            _ => "SELECT count(*) FROM threads WHERE mailbox = ?1",
        };
        let count: i64 = self
            .connection
            .prepare_cached(sql)?
            .query_row([mailbox], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// Threads with messages matching every word of `query` (word prefixes, ignoring case and
    /// diacritics), a row for each by its best match, best first by BM25: the subject weighs
    /// most, then the sender, the recipients, and the body. Drafts are left out.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<EmailSummary>> {
        let Some(expression) = search_expression(query) else {
            return Ok(Vec::new());
        };
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "WITH matches AS (
                     SELECT rowid AS id, bm25(emails_search, 10.0, 4.0, 4.0, 2.0, 1.0) AS rank
                     FROM emails_search WHERE emails_search MATCH ?1),
                 best AS (
                     SELECT m.id, m.rank, row_number() OVER (
                         PARTITION BY e.thread_id ORDER BY m.rank, e.received_at DESC, e.id DESC
                     ) AS place
                     FROM matches m JOIN emails e ON e.id = m.id WHERE e.role <> 'draft')
                 {} JOIN best b ON b.id = e.id
                 WHERE b.place = 1
                 ORDER BY b.rank, e.received_at DESC LIMIT ?2",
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
        match self.sender_of(email.id) {
            Ok(Some(sender)) if sender.approved && !sender.blocked => RemoteContent::Allowed,
            _ => RemoteContent::Blocked,
        }
    }

    /// Puts a sender in the news, or takes them out: their threads (`threads_of`) in the inbox
    /// move to News, or back (what's in Get back to from News leaves News). Returns the threads
    /// moved, each as it was before (for an undo). Their later mail follows (`insert_incoming`).
    pub fn set_sender_news(
        &self,
        contact: ContactId,
        news: bool,
    ) -> Result<Vec<(ThreadId, ThreadState)>> {
        self.in_transaction(|store| {
            store.set_contact_news_flag(contact, news)?;
            let (from, to) = if news {
                (Mailbox::Inbox, Mailbox::News)
            } else {
                (Mailbox::News, Mailbox::Inbox)
            };
            store.move_senders_threads(contact, &[from], to)
        })
    }

    /// Blocks a sender, or unblocks them. Blocked, they're no longer approved nor in the news, all
    /// their mail is in Blocked (but what's in the Trash): their threads (`threads_of`) move there
    /// from every drawer and News (`Mailbox::BLOCKED_FROM`), each remembering where it goes back
    /// to (`ThreadState::blocked_from`), and their messages in someone else's are held out of it
    /// into Blocked (`hold_out`). Unblocked, those held out are back in their threads
    /// (`put_back`), and their own threads go back from Blocked: to Get back to, the archive or
    /// Spam, where they were, and the rest (from News too) to the inbox, a new sender's.
    /// Returns what moved, each as it was before (for an undo). Their later mail follows
    /// (`insert_incoming`).
    pub fn set_sender_blocked(&self, contact: ContactId, blocked: bool) -> Result<Vec<Refiled>> {
        self.in_transaction(|store| {
            store.set_sender_flags(contact, false, false, blocked)?;
            store.file_blocked(contact, blocked)
        })
    }

    /// Files a sender's mail as being blocked (`blocked`) or not has it, their flags as they are
    /// (`set_sender_blocked`).
    fn file_blocked(&self, contact: ContactId, blocked: bool) -> Result<Vec<Refiled>> {
        self.in_transaction(|store| {
            let mut refiled = Vec::new();
            if blocked {
                let mut moved = HashSet::new();
                for place in Mailbox::BLOCKED_FROM {
                    for thread in store.threads_of(contact, place)? {
                        // In Get back to and News too, it's found twice.
                        if !moved.insert(thread) {
                            continue;
                        }
                        let Some(before) = store.thread_state(thread)? else {
                            continue;
                        };
                        let blocked_from = before
                            .mailbox
                            .filter(|place| Mailbox::GOES_BACK_TO.contains(place));
                        let after = ThreadState {
                            blocked_from,
                            ..ThreadState::at(Mailbox::Blocked)
                        };
                        store.set_thread_state(thread, after)?;
                        refiled.push(Refiled::Moved(thread, before));
                    }
                }
                for mailbox in Mailbox::BLOCKED_FROM {
                    for thread in store.others_threads_with(contact, mailbox)? {
                        let emails = store.senders_emails_in(thread, contact)?;
                        // Read where they were: put back, the thread stays where it is then.
                        let state = ThreadState {
                            blocked_from: Some(mailbox),
                            ..ThreadState::at(Mailbox::Blocked)
                        };
                        let (out, _) = store.hold_out(&emails, state, None)?;
                        refiled.push(Refiled::HeldOut(out));
                    }
                }
            } else {
                for thread in store.threads_of(contact, Mailbox::Blocked)? {
                    if let Some((back, _)) = store.put_back(thread)? {
                        refiled.push(Refiled::PutBack(back));
                    }
                }
                for thread in store.threads_of(contact, Mailbox::Blocked)? {
                    let Some(before) = store.thread_state(thread)? else {
                        continue;
                    };
                    let to = before.blocked_from.unwrap_or(Mailbox::Inbox);
                    store.set_thread_state(thread, ThreadState::at(to))?;
                    refiled.push(Refiled::Moved(thread, before));
                }
            }
            Ok(refiled)
        })
    }

    /// A contact's threads in `mailbox` (or in it too: `also_in`): those where all the mail that
    /// came in is theirs, from any of their addresses (`contacts::theirs`). (A thread of only
    /// mine is nobody's.)
    fn threads_of(&self, contact: ContactId, mailbox: Mailbox) -> Result<Vec<ThreadId>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT t.id FROM threads t
                 WHERE (t.mailbox = ?2 OR t.also_in = ?2)
                   AND EXISTS (SELECT 1 FROM emails e
                               WHERE e.thread_id = t.id AND e.role = 'received')
                   AND NOT EXISTS (SELECT 1 FROM emails e
                                   WHERE e.thread_id = t.id AND e.role = 'received'
                                     AND NOT {})
                 ORDER BY t.id",
                contacts::theirs("e", "?1")
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(params![contact, mailbox], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Files a contact's mail where their flags say, all of their addresses' (as other contacts
    /// are merged into them: `merge_contacts`): blocked, in Blocked; otherwise out of it, and in
    /// News or Sort through, as the switch on their card says.
    fn refile_contact(&self, id: ContactId) -> Result<()> {
        let Some(contact) = self.contact(id)? else {
            return Ok(());
        };
        self.file_blocked(id, contact.blocked)?;
        if !contact.blocked {
            let (from, to) = if contact.news {
                (Mailbox::Inbox, Mailbox::News)
            } else {
                (Mailbox::News, Mailbox::Inbox)
            };
            self.move_senders_threads(id, &[from], to)?;
        }
        Ok(())
    }

    /// Moves a sender's threads in any of the mailboxes `from` to `to`; one in one of them too
    /// (from Get back to: `also_in`) is only in Get back to after. Returns the threads moved, each
    /// as it was before.
    fn move_senders_threads(
        &self,
        contact: ContactId,
        from: &[Mailbox],
        to: Mailbox,
    ) -> Result<Vec<(ThreadId, ThreadState)>> {
        let mut moved = Vec::new();
        for &from in from {
            for thread in self.threads_of(contact, from)? {
                let Some(before) = self.thread_state(thread)? else {
                    continue;
                };
                let mailbox = if before.mailbox == Some(from) {
                    Some(to)
                } else {
                    before.mailbox
                };
                let after = ThreadState {
                    mailbox,
                    trash: None,
                    blocked_from: None,
                    also_in: None,
                };
                self.set_thread_state(thread, after)?;
                moved.push((thread, before));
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
                         from_address = ?9, preview = ?10, rich = ?11, bcc_addresses = ?12
                     WHERE id = ?1 AND role = 'draft'
                       AND (SELECT mailbox FROM threads WHERE id = thread_id) IS NOT 'trash'",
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
                        draft.bcc,
                    ],
                )?;
                if updated == 0 {
                    bail!("it isn't in Drafts any more");
                }
                Ok(id)
            }
            None => self.in_transaction(|store| {
                // What it answers may be gone meanwhile (deleted for good): then it answers none.
                let in_reply_to = match draft.in_reply_to {
                    Some(original) if store.thread_of(original)?.is_some() => Some(original),
                    _ => None,
                };
                // A thread of its own until it's sent (`send_draft`).
                let thread = store.new_thread(None)?;
                store.connection.execute(
                    "INSERT INTO emails (thread_id, role, seen, from_name, from_address,
                                         to_addresses, cc_addresses, subject, body, language,
                                         received_at, in_reply_to, preview, rich, bcc_addresses)
                     VALUES (?1, 'draft', 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        thread,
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
                        draft.bcc,
                    ],
                )?;
                Ok(EmailId(store.connection.last_insert_rowid()))
            }),
        }
    }

    /// Deletes a draft for good (discarded, deleted, or emptied before it was closed), its thread
    /// (its own) with it, and what was noted for the server about it; the server's copy, if it
    /// has one, is to be destroyed (`Change::Destroy`). Not one in the Trash (from before drafts
    /// were deleted for good: the Trash deletes those). Returns it as it was, for an undo
    /// (`restore_draft`); `None` if it isn't a draft there.
    pub fn delete_draft(&self, id: EmailId) -> Result<Option<DeletedDraft>> {
        self.in_transaction(|store| {
            let gone = store
                .connection
                .prepare_cached(
                    "SELECT e.thread_id, e.from_name, e.from_address, e.to_addresses,
                            e.cc_addresses, e.bcc_addresses, e.subject, e.body, e.rich,
                            e.language, e.in_reply_to, e.received_at, e.jmap_id
                     FROM emails e JOIN threads t ON t.id = e.thread_id
                     WHERE e.id = ?1 AND e.role = 'draft' AND t.mailbox IS NOT 'trash'",
                )?
                .query_row([id], |row| {
                    let saved_at: String = row.get("received_at")?;
                    Ok(DeletedDraft {
                        id,
                        thread_id: row.get("thread_id")?,
                        from: address::Address::new(
                            row.get::<_, String>("from_name")?,
                            row.get::<_, String>("from_address")?,
                        ),
                        draft: Draft {
                            to: row.get("to_addresses")?,
                            cc: row.get("cc_addresses")?,
                            bcc: row.get("bcc_addresses")?,
                            subject: row.get("subject")?,
                            body: row.get("body")?,
                            rich: row.get("rich")?,
                            language: row.get("language")?,
                            in_reply_to: row.get("in_reply_to")?,
                        },
                        saved_at: parse_timestamp(&saved_at).unwrap_or_default(),
                        jmap_id: row.get("jmap_id")?,
                    })
                })
                .optional()?;
            let Some(gone) = gone else {
                return Ok(None);
            };
            store
                .connection
                .execute("DELETE FROM pending_changes WHERE email_id = ?1", [id])?;
            if let Some(jmap_id) = &gone.jmap_id {
                store.record_change(id, Change::Destroy(jmap_id.clone()))?;
            }
            store
                .connection
                .execute("DELETE FROM emails WHERE id = ?1", [id])?;
            Ok(Some(gone))
        })
    }

    /// Puts a draft deleted for good back (an undo of `delete_draft`), as it was: under its own
    /// id, in its own thread again, in Drafts. The server's copy is still its, if it hasn't been
    /// told to destroy it yet (the change withdrawn); told, it's a new draft to the server.
    pub fn restore_draft(&self, gone: &DeletedDraft) -> Result<()> {
        self.in_transaction(|store| {
            let withdrawn = match &gone.jmap_id {
                Some(jmap_id) => {
                    store.connection.execute(
                        "DELETE FROM pending_changes WHERE email_id = ?1 AND change = ?2",
                        params![gone.id, Change::Destroy(jmap_id.clone()).code()],
                    )? > 0
                }
                None => false,
            };
            // What it answers may be gone meanwhile (deleted for good): then it answers none.
            let in_reply_to = match gone.draft.in_reply_to {
                Some(original) if store.thread_of(original)?.is_some() => Some(original),
                _ => None,
            };
            store
                .connection
                .execute("INSERT INTO threads (id) VALUES (?1)", [gone.thread_id])?;
            let draft = &gone.draft;
            store.connection.execute(
                "INSERT INTO emails (id, thread_id, role, seen, from_name, from_address,
                                     to_addresses, cc_addresses, bcc_addresses, subject, body,
                                     rich, preview, language, received_at, in_reply_to, jmap_id)
                 VALUES (?1, ?2, 'draft', 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                         ?15)",
                params![
                    gone.id,
                    gone.thread_id,
                    gone.from.name,
                    gone.from.email,
                    draft.to,
                    draft.cc,
                    draft.bcc,
                    draft.subject,
                    draft.body,
                    draft.rich,
                    preview(&draft.body),
                    draft.language,
                    timestamp(gone.saved_at),
                    in_reply_to,
                    gone.jmap_id.as_ref().filter(|_| withdrawn),
                ],
            )?;
            Ok(())
        })
    }

    /// Sends a saved draft: its body gets the signature, it's mine sent (in Sent), and the
    /// language it was written in is remembered for its recipients. A reply joins the thread of
    /// what it answers, which comes out of the Trash if it's there (back where it was). It gets a
    /// Message-ID of its own (so the sync can tell whether the server has it already, after a
    /// send that timed out), and a reply the References of what it answers. (Phase 6 submits it
    /// over JMAP.)
    pub fn send_draft(&self, id: EmailId, signature: &str, at: DateTime<Utc>) -> Result<()> {
        self.in_transaction(|store| {
            let Some(email) = store.email(id)? else {
                bail!("the draft is gone");
            };
            if email.mailbox != Mailbox::Drafts {
                bail!("message {id} isn't a draft in Drafts");
            }
            let message_id = new_message_id(&email.from.email, id, at);
            let references = match email.in_reply_to {
                Some(original) => {
                    if store
                        .email(original)?
                        .is_some_and(|e| e.role == Role::Draft)
                    {
                        bail!("can't reply to a draft");
                    }
                    store.references_after(original)?
                }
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
                "UPDATE emails SET role = 'sent', body = ?2, received_at = ?3, preview = ?4,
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
            if let Some(original) = email.in_reply_to {
                store.join_thread_of(id, original)?;
            }
            if let Some(language) = email.language {
                for recipient in address::parse_list(&email.to) {
                    store.remember_language(&recipient.email, language)?;
                }
            }
            Ok(())
        })
    }

    /// Puts the message with `id` (mine, sent) in the thread of `original`, the one it answers,
    /// bringing that thread out of the Trash (back where it was) if it's there. Nothing for the
    /// server: it works the thread out from the headers.
    fn join_thread_of(&self, id: EmailId, original: EmailId) -> Result<()> {
        let Some(thread) = self.thread_of(original)? else {
            return Ok(());
        };
        let place: Option<(Option<Mailbox>, Option<Mailbox>)> = self
            .connection
            .query_row(
                "SELECT mailbox, trashed_from FROM threads WHERE id = ?1",
                [thread],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((Some(Mailbox::Trash), back)) = place {
            self.set_thread_state(
                thread,
                ThreadState {
                    mailbox: back,
                    also_in: None,
                    trash: None,
                    blocked_from: None,
                },
            )?;
        }
        self.move_to_thread(id, thread)
    }

    /// Puts the message with `id` in `thread`, as the sample finds its threads once its mail is
    /// in: mail that came in takes the thread where its own was, as new mail does
    /// (`thread_for_incoming`: held out of it, from Spam or Blocked); mine leaves it where it is.
    pub fn join_thread(&self, id: EmailId, thread: ThreadId) -> Result<()> {
        self.in_transaction(|store| {
            let email = store.email(id)?.context("the message is gone")?;
            if email.thread_id == thread {
                return Ok(());
            }
            let into = match email.role {
                Role::Received => {
                    let sender = store.sender_of(id)?;
                    store.thread_for_incoming(
                        thread,
                        email.mailbox,
                        email.mailbox,
                        sender.as_ref().map(|sender| sender.contact_id),
                        sender.is_some_and(|sender| sender.approved),
                    )?
                }
                _ => thread,
            };
            store.move_to_thread(id, into)
        })
    }

    /// Moves a message to another thread. Its own, emptied, goes (a trigger); nothing for the
    /// server, which works threads out from the headers.
    fn move_to_thread(&self, id: EmailId, thread: ThreadId) -> Result<()> {
        self.connection.execute(
            "UPDATE emails SET thread_id = ?2 WHERE id = ?1",
            params![id, thread],
        )?;
        Ok(())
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

/// Where a thread in Blocked goes as its sender is let in (`ThreadState::blocked_from`; `None`,
/// Sort through), once mail that came for `came_for` is in it (a drawer, as it came: new mail's
/// the inbox) and it was in `was` (`None`: it's new): where it would have gone, had they not been
/// blocked (`file_new_mail`). Mail found in the archive, Get back to or Spam goes back there.
pub fn unblocked_place(was: Option<Mailbox>, came_for: Mailbox) -> Option<Mailbox> {
    let to = if Mailbox::GOES_BACK_TO.contains(&came_for) {
        came_for
    } else {
        Mailbox::Inbox
    };
    let place = match was {
        None => Some(to),
        Some(was) => file_new_mail(Some(was), to, false).or(Some(was)),
    };
    place.filter(|place| Mailbox::GOES_BACK_TO.contains(place))
}

/// Where a thread goes as a message comes in to it that goes to `to` on its own (Sort through,
/// News or Blocked, by its sender; the archive or Spam, as it came): there, wherever the thread
/// was (the archive, the Trash, Sort through, News, Blocked, or in no drawer, only mine), but
/// from Get back to, where the thread is waiting (the message unread in it), and from Spam, unless
/// the sender's approved. `None`: it stays where it is.
pub fn file_new_mail(thread: Option<Mailbox>, to: Mailbox, approved: bool) -> Option<Mailbox> {
    match thread {
        Some(Mailbox::Later) => None,
        Some(Mailbox::Junk) if !approved => None,
        Some(thread) if thread == to => None,
        _ => Some(to),
    }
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

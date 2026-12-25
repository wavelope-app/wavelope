//! SQLite storage. Wavelope is offline first: every view reads this database and every action
//! writes to it right away. Phase 6 syncs it with the server over JMAP in the background: it fills
//! the tables from `Email/get` and pushes `pending_changes`.
//!
//! Timestamps are RFC 3339 UTC strings with milliseconds (`2026-11-29T15:04:05.123Z`), so they
//! read well in `sqlite3` and sort as text.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context as _, Result, bail};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};

use crate::dmarc::{self, Dmarc, Word};
use crate::query::{self, Query};
use crate::rich;

mod attaching;
mod cache;
pub use cache::file_name;
pub mod cards;
mod changes;
mod contacts;
mod drafts;
mod held;
mod mailbox;
mod merge;
mod model;
pub(crate) mod records;
mod rows;
mod schema;
mod settings;
mod sync;
#[cfg(test)]
mod tests;

pub use mailbox::Mailbox;
pub use merge::{MergeChoice, MergeField, MergeOption, MergePick, Merging};
pub use model::*;
pub use settings::signature_block;
pub use sync::{
    Imported, MailHere, Origin, Outgoing, Pending, ServerAttachment, ServerEmail, SyncAccount,
    remote_images,
};

pub use changes::Change;
use rows::*;
use schema::{MIGRATIONS, SCHEMA, migrate};

/// How far a message's sender is trusted (`Store::trust`): what `Store::remote_content` and
/// `Store::doubt` go by.
enum Trust {
    /// Mine, or an approved sender's.
    Allowed,
    /// Neither, or it can't be known.
    Blocked,
    /// It says it's an approved sender's, or mine, and may not be; `load`: I had its remote
    /// content load.
    Doubtful { load: bool },
}

/// How long the Trash and Spam keep a thread before it's deleted for good: from when it went to
/// the Trash (`Store::destroy_trash`), or last came to Spam or had a message come in there
/// (`Store::destroy_spam`).
pub const TRASH_DAYS: i64 = 30;

/// What came into Spam this recently (`threads.arrived_at`) stays as Spam is emptied
/// (`Store::destroy_spam`): mail nobody may have seen yet, come in just before or after.
pub const SPAM_GRACE_SECONDS: i64 = 30;

/// The setting that says the spammers' mail in Sort through is still to be filed
/// (`Store::file_spammers`): migration 31 made new senders with mail in Spam spammers.
///
/// Kept in `settings` by migration 32 until it's done, so it is even if the app quits in between.
const FILE_SPAMMERS: &str = "file_spammers";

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

/// The schema's version this Wavelope knows: `SCHEMA`'s, and a step for each migration.
pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64 + 1
}

/// A connection to the database file at `path`, as every one of Wavelope's is: in WAL mode,
/// archived (`recovery::committed`, which leaves checkpoints to the archiver), never
/// checkpointing as it closes, and its log cut back to 64 MiB once it starts over. What one does
/// checkpoint, with no archiver running, is on the disk before the log may start over.
pub fn connect(path: &Path) -> Result<Connection> {
    let connection =
        Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    connection.pragma_update(None, "checkpoint_fullfsync", true)?;
    connection.pragma_update(None, "journal_size_limit", 64 << 20)?;
    never_checkpoint_on_close(&connection)?;
    connection.wal_hook(Some(crate::recovery::committed));
    Ok(connection)
}

/// The log left as it is as `connection` closes: only the archiver checkpoints it.
pub fn never_checkpoint_on_close(connection: &Connection) -> Result<()> {
    connection.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
        true,
    )?;
    Ok(())
}

/// The version of the database's schema, one this Wavelope knows.
fn known_version(connection: &Connection) -> Result<i64> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let latest = latest_version();
    if version > latest {
        bail!("the database is from a newer Wavelope (version {version}; this one knows {latest})");
    }
    Ok(version)
}

pub struct Store {
    connection: Connection,
    /// The database file; `None` in memory (tests).
    path: Option<PathBuf>,
}

impl Store {
    /// The database's file (`None`: in memory, under the tests).
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The database's pages, those free in it, and their size (what a VACUUM would give back).
    pub fn free_pages(&self) -> Result<(u64, u64, u64)> {
        let get = |pragma: &str| -> Result<u64> {
            Ok(self
                .connection
                .pragma_query_value(None, pragma, |row| row.get(0))?)
        };
        Ok((
            get("page_count")?,
            get("freelist_count")?,
            get("page_size")?,
        ))
    }
}

/// `Store::unread_to_sort`, in mailbox `?1`: from its threads (`CROSS JOIN` keeps SQLite to that
/// order), not from all the mail that came in.
const UNREAD_TO_SORT: &str = "SELECT count(*)
     FROM threads t CROSS JOIN emails e ON e.thread_id = t.id
     WHERE t.mailbox = ?1 AND e.role = 'received' AND NOT e.seen
       AND coalesce((SELECT c.approved FROM contact_addresses ca
                     JOIN contacts c ON c.id = ca.contact_id
                     WHERE ca.id = e.from_address_id), 1)";

/// `Store::threads_of`: contact `?1`, mailbox `?2`.
static THREADS_OF: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT t.id FROM threads t
         WHERE t.mailbox = ?2 AND t.id IN ({})
           AND NOT EXISTS (SELECT 1 FROM emails e
                           WHERE e.thread_id = t.id AND e.role = 'received' AND NOT {})
         ORDER BY t.id",
        contacts::written_in_by("?1"),
        contacts::theirs("e", "?1")
    )
});

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let connection = connect(path)?;
        Self::with_connection(connection, Some(path.canonicalize()?))
    }

    /// The database at `path` as it is, only to read: for a command that says something of it,
    /// with Wavelope open on it or not. One from an earlier Wavelope isn't brought up to date.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("opening {}", path.display()))?;
        never_checkpoint_on_close(&connection)?;
        let version = known_version(&connection)?;
        let latest = latest_version();
        if version < latest {
            bail!(
                "the database is from an earlier Wavelope (version {version}; this one knows \
                 {latest}): open it with this one first, which updates it"
            );
        }
        Ok(Self {
            connection,
            path: Some(path.canonicalize()?),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn open_in_memory() -> Result<Self> {
        Self::with_connection(Connection::open_in_memory()?, None)
    }

    fn with_connection(connection: Connection, path: Option<PathBuf>) -> Result<Self> {
        let version = known_version(&connection)?;
        let latest = latest_version();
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
        match version {
            0 => log::info!("made a new database, version {latest}"),
            _ if version < latest => {
                log::info!("updated the database from version {version} to {latest}")
            }
            _ => {}
        }
        let store = Self { connection, path };
        if store.setting(FILE_SPAMMERS)?.is_some() {
            store.file_spammers()?;
        }
        store.give_faces()?;
        Ok(store)
    }

    /// Every spammer's mail in Sort through to Spam (`file_spammer`), once (`FILE_SPAMMERS`).
    fn file_spammers(&self) -> Result<()> {
        self.in_transaction(|store| {
            let spammers: Vec<ContactId> = store
                .connection
                .prepare(
                    "SELECT id FROM contacts WHERE spam AND NOT approved AND NOT blocked
                     ORDER BY id",
                )?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut moved = 0;
            for contact in spammers {
                moved += store.file_spammer(contact)?.len();
            }
            if moved > 0 {
                log::info!("moved {moved} threads of spammers to spam");
            }
            store
                .connection
                .execute("DELETE FROM settings WHERE key = ?1", [FILE_SPAMMERS])?;
            Ok(())
        })
    }

    /// `~/Library/Application Support/Wavelope/mail.sqlite`
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME").unwrap_or_default();
        PathBuf::from(home).join("Library/Application Support/Wavelope/mail.sqlite")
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
    /// news goes to News instead of the inbox; a spammer's (`Contact::spam`), to Spam (where Not
    /// spam takes it to Sort through); a new sender's that came in as spam (the server's filter
    /// put it in Junk) makes them a spammer, as `x` does (`spammer_by_spam`); a blocked sender's,
    /// to Blocked, wherever it came (but the Trash), remembering where it goes as they're let in
    /// (`unblocked_place`). In a thread (`Incoming::thread`), mail that came in takes the thread
    /// where it goes (`file_new_mail`), or is held out of it, bound for Spam or Blocked
    /// (`thread_for_incoming`); mine (sent) leaves it where it is. A draft, and a message in the
    /// Trash already (deleted alone), are threads of their own. Moving the thread isn't an action
    /// to undo.
    pub fn insert_incoming(&self, email: &Incoming) -> Result<EmailId> {
        self.in_transaction(|store| store.insert_incoming_now(email))
    }

    fn insert_incoming_now(&self, email: &Incoming) -> Result<EmailId> {
        if let Some(server_id) = &email.jmap_id
            && self.pending_destroy(server_id)?
        {
            bail!("message is pending deletion");
        }
        let role = match email.mailbox {
            Mailbox::Sent => Role::Sent,
            Mailbox::Drafts => Role::Draft,
            _ => Role::Received,
        };
        // Mine (sent, a draft) has no sender to approve, nor has mail without an address.
        let sender = if role == Role::Received && crate::address::is_valid(email.from.email.trim())
        {
            Some(self.upsert_sender(&email.from, email.received_at)?)
        } else {
            None
        };
        let mailbox = match &sender {
            Some(sender) => place_from(sender, email.mailbox),
            None => email.mailbox,
        };
        // A new sender's mail come in as spam (the server's filter, `Mailbox::Junk`) makes them a
        // spammer, the rest of theirs in Sort through going to Spam with it, once it's in.
        let new_spammer = sender.as_ref().filter(|sender| {
            mailbox == Mailbox::Junk
                && !(sender.spam || sender.approved || sender.blocked || sender.me)
        });
        let joins = email
            .thread
            .filter(|_| role != Role::Draft && mailbox != Mailbox::Trash);
        if let Some(thread) = joins {
            self.check_join_target(thread)?;
        }
        let thread = match joins {
            Some(thread) if role == Role::Received => self.thread_for_incoming(
                thread,
                mailbox,
                sender.as_ref().map(|sender| sender.contact_id),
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
        let address = sender.as_ref().map(|sender| sender.address_id);
        let id = self.insert_row(email, thread, role, address)?;
        // Insert first so holding out every earlier message cannot delete the thread.
        if role == Role::Received && joins == Some(thread) {
            let approved = sender.as_ref().is_some_and(|sender| sender.approved);
            self.file_into(thread, id, mailbox, email.mailbox, approved)?;
        }
        self.queue_filing(id, email.mailbox)?;
        if let Some(sender) = new_spammer {
            self.spammer_by_spam(sender)?;
        }
        Ok(id)
    }

    /// Writes the row of message `email`, in `thread`, from the address `from` (none for mine).
    fn insert_row(
        &self,
        email: &Incoming,
        thread: ThreadId,
        role: Role,
        from: Option<AddressId>,
    ) -> Result<EmailId> {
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
                from,
                email.reply_to,
                email.to,
                email.cc,
                email.subject,
                body,
                html,
                shown.as_ref().map(rich::Rich::to_json),
                shown
                    .as_ref()
                    .map(|shown| shown.message_preview(email.subject, PREVIEW_CHARS))
                    .unwrap_or_default(),
                email.remote_images,
                timestamp(email.received_at),
                email.message_id,
                email.references,
                email.jmap_id,
                email.bcc,
            ],
        )?;
        Ok(EmailId(self.connection.last_insert_rowid()))
    }

    fn queue_filing(&self, id: EmailId, before: Mailbox) -> Result<()> {
        let filed = self.place_of(id)?.context("the message is gone")?;
        if filed != before {
            self.record_change(id, Change::Mailbox(filed))?;
        }
        Ok(())
    }

    fn check_join_target(&self, thread: ThreadId) -> Result<()> {
        let draft: bool = self
            .connection
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM emails WHERE thread_id = ?1 AND role = 'draft')",
            )?
            .query_row([thread], |row| row.get(0))?;
        if draft {
            bail!("a draft needs its own thread");
        }
        Ok(())
    }

    /// Takes `thread` where mail coming in to it goes (`file_new_mail`), if it goes anywhere.
    fn file_into(
        &self,
        thread: ThreadId,
        arriving: EmailId,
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
                self.set_thread_state_except(thread, state, Some(arriving))?;
            }
        } else if let Some(to) = file_new_mail(before.mailbox, to, approved)
            && !self.has_newer_mail(thread, arriving)?
        {
            match before.mailbox {
                Some(Mailbox::Trash) => {
                    self.separate_blocked(thread, before)?;
                }
                Some(Mailbox::Blocked) => {
                    self.separate_blocked(
                        thread,
                        ThreadState {
                            blocked_from: Some(to),
                            ..before
                        },
                    )?;
                }
                _ => {}
            }
            self.set_thread_state_except(thread, ThreadState::at(to), Some(arriving))?;
        }
        Ok(())
    }

    /// Whether mail came in to `thread` after `arriving` did: then the thread stays where that
    /// took it (older mail brought in from the server doesn't move it).
    fn has_newer_mail(&self, thread: ThreadId, arriving: EmailId) -> Result<bool> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM emails
                                WHERE thread_id = ?1 AND role = 'received' AND id <> ?2
                                  AND received_at > (SELECT received_at FROM emails
                                                     WHERE id = ?2))",
            )?
            .query_row(params![thread, arriving], |row| row.get(0))?)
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
        let summary = self
            .connection
            .query_row(
                &format!("{} WHERE e.id = ?1", summary_select()),
                [id],
                summary_row,
            )
            .optional()?;
        Ok(self.with_recipients(summary.into_iter().collect())?.pop())
    }

    /// `rows` with mine by whom they're to, as Writings' lists show them: each one's contact its
    /// first recipient's (`EmailSummary::contact`; a list's rows have the sender's from their
    /// query). None to anyone, or to an address no contact has: none.
    fn with_recipients(&self, mut rows: Vec<EmailSummary>) -> Result<Vec<EmailSummary>> {
        for row in rows.iter_mut().filter(|row| row.is_outgoing()) {
            row.contact = match crate::address::parse_list(&row.to).first() {
                Some(first) => self.contact_of(&first.email)?,
                None => None,
            };
        }
        Ok(rows)
    }

    /// The messages in a mailbox, each on its own (mine in Sent or Drafts: `Role::mailbox_in`),
    /// newest first. (The lists have a row for each
    /// thread: `emails_after`.)
    #[cfg(any(test, feature = "test-support"))]
    pub fn emails(&self, mailbox: Mailbox, limit: usize) -> Result<Vec<EmailSummary>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "{} WHERE {MAILBOX_OF} = ?1
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?2",
                summary_select()
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(params![mailbox, limit as i64], summary_row)?;
        self.with_recipients(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The next page of a mailbox's list: up to `limit` rows after `after` (one already listed),
    /// newest first, a row for each thread. A page starts where the last one ended, whatever came
    /// in meanwhile.
    ///
    /// - A drawer, the Inbox's or News's: its threads, each by its row's message
    ///   (`thread_row_select`), in the order they were last written in.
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
                "{} WHERE t.mailbox = ?1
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
        self.with_recipients(rows.collect::<rusqlite::Result<_>>()?)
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
        self.with_recipients(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All an action can change, a line for each thread (where it is), message (its thread, and
    /// whether it's read) and contact (their flags): for a test to tell whether it's as it was.
    #[cfg(test)]
    pub fn filed(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (table, columns) in [
            (
                "threads",
                "id, mailbox, trashed_from, trashed_at, blocked_from, spam_from, held_out_of",
            ),
            ("emails", "id, thread_id, role, seen, subject"),
            ("contacts", "id, approved, news, blocked, spam"),
        ] {
            let select = format!("SELECT {columns} FROM {table} ORDER BY id");
            let mut statement = self.connection.prepare_cached(&select).unwrap();
            let count = statement.column_count();
            let rows = statement.query_map([], |row| {
                let values = (0..count).map(|column| row.get::<_, rusqlite::types::Value>(column));
                Ok(format!(
                    "{table}: {:?}",
                    values.collect::<rusqlite::Result<Vec<_>>>()?
                ))
            });
            lines.extend(rows.unwrap().map(Result::unwrap));
        }
        lines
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

    /// How many rows a mailbox's list has (`emails_after`'s): threads, or drafts.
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

    /// The Dock's badge (`dock.rs`): how many messages that came in are unread in Sort through,
    /// a new sender's left out (the question mark before their name says it). Messages, not
    /// threads, as Mail's badge counts them; a message whose sender has no contact (its address
    /// malformed) counts, as its row isn't a new sender's either.
    pub fn unread_to_sort(&self) -> Result<usize> {
        let count: i64 = self
            .connection
            .prepare_cached(UNREAD_TO_SORT)?
            .query_row([Mailbox::Inbox], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// Threads with messages matching `query` (`search_expression`: every word's start, ignoring
    /// case and diacritics; phrases in quotes, `OR`, brackets), a row for each by its best match,
    /// best first by BM25: the subject weighs most, then the sender, the recipients, and the body.
    /// Drafts are left out.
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
        self.with_recipients(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn attachments(&self, email_id: EmailId) -> Result<Vec<Attachment>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, email_id, name, mime_type, size, blob_id, path, content_id
             FROM attachments WHERE email_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([email_id], attachment_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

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

    // MARK: Senders

    /// Whether `email`'s remote content may load: only for my own mail, or a sender who's
    /// approved and not blocked, out of Spam. Anything else blocks it: a new sender, no sender at
    /// all, anything in Spam (spam goes before who sent it: a known sender's name on it may be
    /// a lie), an error reading it. Anyone can write their address, or mine, on theirs: mail that
    /// may not be from who it says (`doubt`) loads nothing until I say so (`load_remote`).
    pub fn remote_content(&self, email: &Email) -> RemoteContent {
        match self.trust(email) {
            Trust::Allowed | Trust::Doubtful { load: true } => RemoteContent::Allowed,
            Trust::Blocked | Trust::Doubtful { load: false } => RemoteContent::Blocked,
        }
    }

    /// Whether `email`, from an approved sender's address or mine, may not be from them, by the
    /// server's word (`dmarc::theirs`); and whether its remote content loads all the same.
    pub fn doubt(&self, email: &Email) -> Option<RemoteContent> {
        match self.trust(email) {
            Trust::Doubtful { load: true } => Some(RemoteContent::Allowed),
            Trust::Doubtful { load: false } => Some(RemoteContent::Blocked),
            Trust::Allowed | Trust::Blocked => None,
        }
    }

    /// Lets message `id`'s remote content load though it may not be from who it says (`doubt`):
    /// Load images, in the band over it. Its sender blocked, or it in Spam, it still doesn't.
    pub fn load_remote(&self, id: EmailId) -> Result<()> {
        self.connection
            .execute("UPDATE emails SET load_remote = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    fn trust(&self, email: &Email) -> Trust {
        // Read role, filing, trust, the headers and the server in one snapshot, even with a
        // concurrent sync.
        let read = self
            .connection
            .prepare_cached(
                "SELECT e.role IN ('sent', 'draft') AS mine,
                    coalesce(e.role = 'received' AND t.mailbox IS NOT 'junk'
                             AND c.approved AND NOT c.blocked, 0) AS trusted,
                    coalesce(c.me, 0) AS me, e.headers, e.jmap_id IS NOT NULL AS on_server,
                    e.load_remote,
                    (SELECT value FROM sync_state WHERE key = 'server') AS server
             FROM emails e JOIN threads t ON t.id = e.thread_id
             LEFT JOIN contact_addresses a ON a.id = e.from_address_id
             LEFT JOIN contacts c ON c.id = a.contact_id
             WHERE e.id = ?1 AND e.from_address = ?2",
            )
            .and_then(|mut statement| {
                statement.query_row(params![email.id, email.from.email], |row| {
                    if row.get("mine")? {
                        return Ok(Trust::Allowed);
                    }
                    if !row.get::<_, bool>("trusted")? {
                        return Ok(Trust::Blocked);
                    }
                    let me: bool = row.get("me")?;
                    let headers: Option<String> = row.get("headers")?;
                    let server: Option<String> = row.get("server")?;
                    let synced = server.is_some();
                    let (Some(headers), Some(server)) = (headers, server) else {
                        // No server's word on it. Or its headers aren't here yet, brought in by
                        // an older Wavelope: nothing loads till they are.
                        let waits = me || (synced && row.get("on_server")?);
                        return Ok(if waits {
                            Trust::Blocked
                        } else {
                            Trust::Allowed
                        });
                    };
                    let from = &email.from.email;
                    if let Word::Doubtful(_) = dmarc::theirs(&headers, &server, from) {
                        let load = row.get("load_remote")?;
                        return Ok(Trust::Doubtful { load });
                    }
                    let passed = || dmarc::verdict(&headers, &server, from) == Dmarc::Pass;
                    Ok(if !me || passed() {
                        Trust::Allowed
                    } else {
                        Trust::Blocked
                    })
                })
            });
        read.unwrap_or(Trust::Blocked)
    }

    /// Puts a sender in the news, or takes them out: their threads (`threads_of`) in Sort through
    /// move to the latest news, or back (News's archive and Read later keep theirs). Returns the
    /// threads moved, each as it was before (for an undo). Their later mail follows
    /// (`insert_incoming`).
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
            store.move_senders_threads(contact, from, ThreadState::at(to))
        })
    }

    /// A spammer's threads (`threads_of`) in Sort through, to Spam, each to go back there as it's
    /// not spam (`ThreadState::spam_from`): one of their messages marked spam, here (`x`) or
    /// elsewhere, or come in as spam. Returns the threads moved, each as it was before (for an
    /// undo). Their later mail follows (`insert_incoming`).
    pub fn file_spammer(&self, contact: ContactId) -> Result<Vec<(ThreadId, ThreadState)>> {
        let spam = ThreadState {
            spam_from: Some(Mailbox::Inbox),
            ..ThreadState::at(Mailbox::Junk)
        };
        self.in_transaction(|store| store.move_senders_threads(contact, Mailbox::Inbox, spam))
    }

    /// A new sender's mail marked spam by the server's filter (come in to Junk) or by another app
    /// (moved there): they're a spammer, as `x` makes them (`mail::mark_spammer`), and the rest
    /// of theirs in Sort through goes to Spam (`file_spammer`). Nothing to undo: Not spam (`q`)
    /// makes them a new sender again.
    pub(crate) fn spammer_by_spam(&self, sender: &Sender) -> Result<()> {
        self.in_transaction(|store| {
            let address = &sender.address;
            if !sender.spam {
                store.set_sender_spam(sender.contact_id, true)?;
                log::info!("marked sender {address} spammer");
            }
            for (thread, _) in store.file_spammer(sender.contact_id)? {
                log::info!("moved thread {thread} of spammer {address} to spam");
            }
            Ok(())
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
            if blocked {
                store.file_as_blocked(contact)
            } else {
                store.file_as_unblocked(contact)
            }
        })
    }

    /// Files a sender's mail as being blocked has it, their flags as they are
    /// (`set_sender_blocked`).
    fn file_as_blocked(&self, contact: ContactId) -> Result<Vec<Refiled>> {
        self.in_transaction(|store| {
            let mut refiled = Vec::new();
            for place in Mailbox::BLOCKED_FROM {
                let blocked_from = Some(place).filter(|at| Mailbox::GOES_BACK_TO.contains(at));
                let after = ThreadState {
                    blocked_from,
                    ..ThreadState::at(Mailbox::Blocked)
                };
                refiled.extend(
                    (store
                        .move_senders_threads(contact, place, after)?
                        .into_iter())
                    .map(|(thread, before)| Refiled::Moved(thread, before)),
                );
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
            Ok(refiled)
        })
    }

    /// Files a sender's mail as no longer being blocked has it, their flags as they are
    /// (`set_sender_blocked`).
    fn file_as_unblocked(&self, contact: ContactId) -> Result<Vec<Refiled>> {
        self.in_transaction(|store| {
            let mut refiled = Vec::new();
            for thread in store.others_threads_with(contact, Mailbox::Blocked)? {
                let before = store.thread_state(thread)?.context("the thread is gone")?;
                refiled.extend(store.separate_blocked(thread, before)?);
            }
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
            Ok(refiled)
        })
    }

    /// A contact's threads in `mailbox`: those where all the mail that came in is theirs, from any
    /// of their addresses (`contacts::theirs`). (A thread of only mine is nobody's.)
    fn threads_of(&self, contact: ContactId, mailbox: Mailbox) -> Result<Vec<ThreadId>> {
        let mut statement = self.connection.prepare_cached(&THREADS_OF)?;
        let rows = statement.query_map(params![contact, mailbox], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Files a contact's mail where their flags say, all of their addresses' (as other contacts
    /// are merged into them: `merge_contacts`): blocked, in Blocked; otherwise out of it, and in
    /// News or Sort through, as the switch on their card says; a spammer's in Sort through, in
    /// Spam.
    fn refile_contact(&self, id: ContactId) -> Result<()> {
        let Some(contact) = self.contact(id)? else {
            return Ok(());
        };
        if contact.blocked {
            self.file_as_blocked(id)?;
            return Ok(());
        }
        self.file_as_unblocked(id)?;
        let (from, to) = if contact.news {
            (Mailbox::Inbox, Mailbox::News)
        } else {
            (Mailbox::News, Mailbox::Inbox)
        };
        self.move_senders_threads(id, from, ThreadState::at(to))?;
        if contact.status() == ContactStatus::Spammer {
            self.file_spammer(id)?;
        }
        Ok(())
    }

    /// Moves a sender's threads (`threads_of`) in `from` to `to`. Returns the threads moved, each
    /// as it was before.
    fn move_senders_threads(
        &self,
        contact: ContactId,
        from: Mailbox,
        to: ThreadState,
    ) -> Result<Vec<(ThreadId, ThreadState)>> {
        let mut moved = Vec::new();
        for thread in self.threads_of(contact, from)? {
            let Some(before) = self.thread_state(thread)? else {
                continue;
            };
            self.set_thread_state(thread, to)?;
            moved.push((thread, before));
        }
        Ok(moved)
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
            store.check_join_target(thread)?;
            if email.role == Role::Sent {
                store.move_to_thread(id, thread)?;
                return store.queue_filing(id, email.mailbox);
            }
            let sender = store.sender_of(id)?;
            let into = store.thread_for_incoming(
                thread,
                email.mailbox,
                sender.as_ref().map(|sender| sender.contact_id),
            )?;
            store.move_to_thread(id, into)?;
            if into == thread {
                store.file_into(
                    thread,
                    id,
                    email.mailbox,
                    email.mailbox,
                    sender.is_some_and(|sender| sender.approved),
                )?;
            }
            store.queue_filing(id, email.mailbox)
        })
    }

    /// Moves a message to another thread. Its own, emptied, goes (a trigger); nothing for the
    /// server, which works threads out from the headers.
    fn move_to_thread(&self, id: EmailId, thread: ThreadId) -> Result<()> {
        let moved = self.connection.execute(
            "UPDATE emails SET thread_id = ?2 WHERE id = ?1 AND role <> 'draft'",
            params![id, thread],
        )?;
        if moved == 0 {
            bail!("cannot move a draft or missing message to another thread");
        }
        Ok(())
    }
}

/// Where mail from `sender` that came for `mailbox` goes: a blocked sender's to Blocked (but in
/// the Trash), and what came for the inbox, a spammer's to Spam and a newsletter's to News.
fn place_from(sender: &Sender, mailbox: Mailbox) -> Mailbox {
    let spammer = sender.spam && !sender.approved && !sender.blocked;
    match mailbox {
        mailbox if sender.blocked && Mailbox::BLOCKED_FROM.contains(&mailbox) => Mailbox::Blocked,
        Mailbox::Inbox if spammer => Mailbox::Junk,
        Mailbox::Inbox if sender.news => Mailbox::News,
        mailbox => mailbox,
    }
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
/// was (the archive, News's archive, the Trash, Sort through, News, Blocked, or in no drawer,
/// only mine), but from Get back to and Read later, where the thread is waiting (the message
/// unread in it), and from Spam, unless the sender's approved. `None`: it stays where it is.
pub fn file_new_mail(thread: Option<Mailbox>, to: Mailbox, approved: bool) -> Option<Mailbox> {
    match thread {
        Some(Mailbox::Later | Mailbox::ReadLater) => None,
        Some(Mailbox::Junk) if !approved => None,
        Some(thread) if thread == to => None,
        _ => Some(to),
    }
}

/// Turns what the user typed (`query::parse`) into an FTS5 query: a word matches the start of
/// a word in the message (each run of its letters and digits does: `z.com`, `z` and `com`), a
/// phrase its words one after the other (the last a word's start while its quote is open), words
/// side by side all of them, `OR` any. Returns `None` when there's nothing searchable (empty, or
/// only punctuation and `OR`s).
fn search_expression(typed: &str) -> Option<String> {
    fts5(&query::parse(typed)?)
}

/// `query` in FTS5's syntax, every term quoted (so nothing typed is taken for its operators or
/// columns), groups bracketed. `None` if nothing in it is searchable.
fn fts5(query: &Query) -> Option<String> {
    let terms = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|term| !term.is_empty())
            .map(str::to_string)
            .collect()
    };
    let joined = |parts: Vec<String>, operator: &str| match parts.len() {
        0 => None,
        1 => parts.into_iter().next(),
        _ => Some(format!("({})", parts.join(operator))),
    };
    match query {
        Query::Word(word) => joined(
            terms(word)
                .iter()
                .map(|term| format!("\"{term}\"*"))
                .collect(),
            " AND ",
        ),
        Query::Phrase { text, open } => {
            let words = terms(text);
            let prefix = if *open { "*" } else { "" };
            (!words.is_empty()).then(|| format!("\"{}\"{prefix}", words.join(" ")))
        }
        Query::All(queries) => joined(queries.iter().filter_map(fts5).collect(), " AND "),
        Query::Any(queries) => joined(queries.iter().filter_map(fts5).collect(), " OR "),
    }
}

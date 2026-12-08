//! SQLite storage. Waterway is offline first: every view reads this database and every action
//! writes to it right away. Phase 5 syncs it with the server over JMAP in the background: it fills
//! the tables from `Email/get` and pushes `pending_changes`.
//!
//! Timestamps are RFC 3339 UTC strings with milliseconds (`2026-11-29T15:04:05.123Z`), so they
//! read well in `sqlite3` and sort as text.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};
use gpui::Global;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};

use crate::address::{self, Address};
use crate::languages::{self, Rule};
use crate::rich::{self, Rich, TextFormat};
use crate::spelling::{Language, WordList};

/// The first version of the schema. A new database gets it, and then every migration.
const SCHEMA: &str = r#"
-- A message's mailbox is its role. Phase 3 maps each role to the server's mailbox id.
CREATE TABLE mailboxes (
    role    TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    jmap_id TEXT UNIQUE
);
INSERT INTO mailboxes (role, name) VALUES
    ('inbox', 'Inbox'), ('news', 'News'), ('archive', 'Archive'),
    ('sent', 'Sent'), ('drafts', 'Drafts'), ('junk', 'Spam');

-- Everyone who has written. Mail from a sender who isn't approved yet is marked as new in the
-- inbox, and its images and other remote content never load. A sender in the news has their
-- mail filed in News instead of the inbox.
CREATE TABLE senders (
    address       TEXT PRIMARY KEY COLLATE NOCASE,
    name          TEXT NOT NULL DEFAULT '',
    approved      INTEGER NOT NULL DEFAULT 0,
    news          INTEGER NOT NULL DEFAULT 0,
    first_seen_at TEXT
);

CREATE TABLE emails (
    id            INTEGER PRIMARY KEY,
    jmap_id       TEXT UNIQUE,              -- NULL until the server has it
    thread_id     TEXT,
    mailbox       TEXT NOT NULL,            -- a role in mailboxes
    seen          INTEGER NOT NULL DEFAULT 0,
    from_name     TEXT NOT NULL DEFAULT '',
    from_address  TEXT NOT NULL DEFAULT '',
    reply_to      TEXT NOT NULL DEFAULT '', -- an address list, as written
    to_addresses  TEXT NOT NULL DEFAULT '',
    cc_addresses  TEXT NOT NULL DEFAULT '',
    subject       TEXT NOT NULL DEFAULT '',
    body          TEXT NOT NULL DEFAULT '', -- text/plain
    remote_images INTEGER NOT NULL DEFAULT 0, -- remote images and assets its HTML refers to
    language      TEXT,                     -- what a draft or sent message is written in
    received_at   TEXT NOT NULL,            -- sent: when it went; drafts: last saved
    in_reply_to   INTEGER                   -- the message a draft answers
);
CREATE INDEX emails_by_mailbox ON emails (mailbox, received_at DESC, id DESC);
CREATE INDEX emails_by_sender ON emails (from_address COLLATE NOCASE);

-- Full-text search, ranked with BM25. Prefix matches, ignoring case and diacritics.
CREATE VIRTUAL TABLE emails_search USING fts5(
    subject, from_name, from_address, to_addresses, body,
    content = 'emails', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER emails_after_insert AFTER INSERT ON emails BEGIN
    INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
    VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses, new.body);
END;
CREATE TRIGGER emails_after_delete AFTER DELETE ON emails BEGIN
    INSERT INTO emails_search
        (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
    VALUES ('delete', old.id, old.subject, old.from_name, old.from_address, old.to_addresses,
            old.body);
END;
CREATE TRIGGER emails_after_update
AFTER UPDATE OF subject, from_name, from_address, to_addresses, body ON emails BEGIN
    INSERT INTO emails_search
        (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
    VALUES ('delete', old.id, old.subject, old.from_name, old.from_address, old.to_addresses,
            old.body);
    INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
    VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses, new.body);
END;

-- Attachments are only described here. Their content is downloaded when one is opened, to
-- `path` (in the Attachments folder next to the database).
CREATE TABLE attachments (
    id        INTEGER PRIMARY KEY,
    email_id  INTEGER NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
    name      TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size      INTEGER NOT NULL,
    blob_id   TEXT,
    path      TEXT
);
CREATE INDEX attachments_by_email ON attachments (email_id);

-- Stands in for the server's blob store until Phase 3: the sample attachments' content.
CREATE TABLE mock_blobs (
    blob_id TEXT PRIMARY KEY,
    data    BLOB NOT NULL
);

-- The language a message starts in, for its first recipient (languages.rs).
CREATE TABLE language_rules (
    pattern  TEXT PRIMARY KEY COLLATE NOCASE,
    language TEXT NOT NULL
);
INSERT INTO language_rules (pattern, language) VALUES ('.sk', 'sk_SK');

CREATE TABLE signatures (
    language TEXT PRIMARY KEY,
    body     TEXT NOT NULL
);

-- Changes made here that the server doesn't have yet, oldest first. Phase 3 sends them.
CREATE TABLE pending_changes (
    id         INTEGER PRIMARY KEY,
    email_id   INTEGER NOT NULL,
    change     TEXT NOT NULL,               -- mailbox=archive, seen=1, send
    created_at TEXT NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE learned_words (
    language TEXT NOT NULL,
    word     TEXT NOT NULL,
    PRIMARY KEY (language, word)
);
CREATE TABLE ignored_words (word TEXT PRIMARY KEY);
"#;

/// The changes since `SCHEMA`, in order: the first takes version 1 to 2, and so on. Add a new
/// one at the end; never change one that has shipped.
const MIGRATIONS: &[&str] = &[
    // 2: Trash, for deleted messages and drafts, and where each was, to put it back.
    "INSERT INTO mailboxes (role, name) VALUES ('trash', 'Trash');
     ALTER TABLE emails ADD COLUMN trashed_from TEXT;",
    // 3: Threads. A reply joins the thread of the message it answers (`join_thread`); the
    // messages answered so far get one, the first of each its own (`local:<id>`), in order, so
    // a reply to a reply finds its thread already set.
    "CREATE INDEX emails_by_thread ON emails (thread_id);
     UPDATE emails SET thread_id = 'local:' || id
     WHERE thread_id IS NULL AND in_reply_to IS NULL
       AND id IN (SELECT in_reply_to FROM emails);
     UPDATE emails SET thread_id = (SELECT o.thread_id FROM emails o WHERE o.id = emails.in_reply_to)
     WHERE thread_id IS NULL AND in_reply_to IS NOT NULL;
     UPDATE emails SET thread_id = 'local:' || in_reply_to
     WHERE thread_id IS NULL AND in_reply_to IN (SELECT id FROM emails);",
    // 4: Blocked senders: their mail goes to Blocked (in the ⋮ menu), not the inbox or News.
    "INSERT INTO mailboxes (role, name) VALUES ('blocked', 'Blocked');
     ALTER TABLE senders ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0;",
    // 5: A message's parts. `html`: its HTML part as it came, for the original's window. `rich`:
    // what its sheet shows, as `Rich::to_json` writes it (NULL: its body, as text). `preview`: the
    // line a list shows (NULL: cut from the body when it's listed). `body` is the plain text of
    // what's shown: search and quoting read it. An attachment's `content_id`: an inline image's,
    // which the HTML refers to as `cid:`.
    "ALTER TABLE emails ADD COLUMN html TEXT;
     ALTER TABLE emails ADD COLUMN rich TEXT;
     ALTER TABLE emails ADD COLUMN preview TEXT;
     ALTER TABLE attachments ADD COLUMN content_id TEXT;",
    // 6: Get back to: mail to deal with later, out of the inbox (`E`; `I` puts it back).
    "INSERT INTO mailboxes (role, name) VALUES ('later', 'Get back to');",
    // 7: When a message went to the Trash, which deletes it for good `TRASH_DAYS` after. What's
    // there already has them from now.
    "ALTER TABLE emails ADD COLUMN trashed_at TEXT;
     UPDATE emails SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE mailbox = 'trash';",
    // 8: For the sync, `emails` again. A message's id is never given to another once it's gone
    // (AUTOINCREMENT): a change for the server, an undo and a thread name it. Its mailbox, and
    // where it was before the Trash, are ones `mailboxes` has; what it answers is a message here
    // (gone, it answers none). `message_id` and `references_header`: its Message-ID and
    // References headers (JMAP's `messageId`, `references`), which a reply to it goes on from.
    // The changes for the server, by message.
    "CREATE TABLE emails_new (
         id                INTEGER PRIMARY KEY AUTOINCREMENT,
         jmap_id           TEXT UNIQUE,
         thread_id         TEXT,
         mailbox           TEXT NOT NULL REFERENCES mailboxes (role),
         seen              INTEGER NOT NULL DEFAULT 0,
         from_name         TEXT NOT NULL DEFAULT '',
         from_address      TEXT NOT NULL DEFAULT '',
         reply_to          TEXT NOT NULL DEFAULT '',
         to_addresses      TEXT NOT NULL DEFAULT '',
         cc_addresses      TEXT NOT NULL DEFAULT '',
         subject           TEXT NOT NULL DEFAULT '',
         body              TEXT NOT NULL DEFAULT '',
         remote_images     INTEGER NOT NULL DEFAULT 0,
         language          TEXT,
         received_at       TEXT NOT NULL,
         in_reply_to       INTEGER REFERENCES emails (id) ON DELETE SET NULL,
         trashed_from      TEXT REFERENCES mailboxes (role),
         html              TEXT,
         rich              TEXT,
         preview           TEXT,
         trashed_at        TEXT,
         message_id        TEXT,
         references_header TEXT NOT NULL DEFAULT ''
     );
     INSERT INTO emails_new
         (id, jmap_id, thread_id, mailbox, seen, from_name, from_address, reply_to, to_addresses,
          cc_addresses, subject, body, remote_images, language, received_at, in_reply_to,
          trashed_from, html, rich, preview, trashed_at)
     SELECT id, jmap_id, thread_id, mailbox, seen, from_name, from_address, reply_to,
            to_addresses, cc_addresses, subject, body, remote_images, language, received_at,
            CASE WHEN in_reply_to IN (SELECT id FROM emails) THEN in_reply_to END,
            trashed_from, html, rich, preview, trashed_at
     FROM emails;
     DROP TABLE emails;
     ALTER TABLE emails_new RENAME TO emails;
     DELETE FROM sqlite_sequence WHERE name = 'emails';
     INSERT INTO sqlite_sequence (name, seq) VALUES ('emails', max(
         (SELECT coalesce(max(id), 0) FROM emails),
         (SELECT coalesce(max(email_id), 0) FROM pending_changes)));
     CREATE INDEX emails_by_mailbox ON emails (mailbox, received_at DESC, id DESC);
     CREATE INDEX emails_by_sender ON emails (from_address COLLATE NOCASE);
     CREATE INDEX emails_by_thread ON emails (thread_id);
     CREATE TRIGGER emails_after_insert AFTER INSERT ON emails BEGIN
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
     END;
     CREATE TRIGGER emails_after_delete AFTER DELETE ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
     END;
     CREATE TRIGGER emails_after_update
     AFTER UPDATE OF subject, from_name, from_address, to_addresses, body ON emails BEGIN
         INSERT INTO emails_search
             (emails_search, rowid, subject, from_name, from_address, to_addresses, body)
         VALUES ('delete', old.id, old.subject, old.from_name, old.from_address,
                 old.to_addresses, old.body);
         INSERT INTO emails_search (rowid, subject, from_name, from_address, to_addresses, body)
         VALUES (new.id, new.subject, new.from_name, new.from_address, new.to_addresses,
                 new.body);
     END;
     CREATE INDEX pending_changes_by_email ON pending_changes (email_id, id);",
];

/// Takes the database to version `to` with `sql`, in one transaction, which it commits only if
/// every foreign key still finds its row.
fn migrate(connection: &Connection, sql: &str, to: i64) -> Result<()> {
    connection.execute_batch("BEGIN")?;
    let result = connection
        .execute_batch(&format!("{sql} PRAGMA user_version = {to};"))
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            let broken: i64 = connection.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |row| row.get(0),
            )?;
            if broken > 0 {
                bail!("{broken} rows refer to rows that aren't there");
            }
            Ok(())
        });
    match result {
        Ok(()) => Ok(connection.execute_batch("COMMIT")?),
        Err(error) => {
            connection.execute_batch("ROLLBACK").ok();
            Err(error)
        }
    }
}

/// How long the Trash keeps a message before it's deleted for good (`Store::destroy_trash`).
pub const TRASH_DAYS: i64 = 30;

/// How much of the body a list row loads for its preview.
pub const PREVIEW_CHARS: usize = 300;
/// How much of the body to read for a preview: quotes are left out, so it can take more.
const PREVIEW_SOURCE_CHARS: usize = 2000;

/// A message's text for the list: one line, without quoted text (and the "… wrote:" line
/// before it) or the signature.
pub fn preview(body: &str) -> String {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mailbox {
    Inbox,
    News,
    Archive,
    Sent,
    Drafts,
    Junk,
    Trash,
    /// Blocked senders' mail.
    Blocked,
    /// Get back to: mail to deal with later, out of the inbox.
    Later,
}

impl Mailbox {
    /// Every mailbox: first those with a digit, in their order (`NUMBERED`), then Get back to.
    pub const ALL: [Mailbox; 9] = [
        Mailbox::Inbox,
        Mailbox::Sent,
        Mailbox::News,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::Drafts,
        Mailbox::Trash,
        Mailbox::Blocked,
        Mailbox::Later,
    ];
    /// The mailboxes ⌘1…⌘8 show.
    pub const NUMBERED: [Mailbox; 8] = [
        Mailbox::Inbox,
        Mailbox::Sent,
        Mailbox::News,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::Drafts,
        Mailbox::Trash,
        Mailbox::Blocked,
    ];
    /// The tabs on the toolbar, Drafts last. Get back to, the archive, Spam, Blocked and the Trash
    /// are drawers of the inbox's (`DRAWERS`).
    pub const TABS: [Mailbox; 4] = [
        Mailbox::Inbox,
        Mailbox::Sent,
        Mailbox::News,
        Mailbox::Drafts,
    ];
    /// The inbox's drawers, along the bottom of its page: Sort through (the inbox itself), Get
    /// back to and the archive, by name; then Spam, Blocked and the Trash, each an icon.
    pub const DRAWERS: [Mailbox; 6] = [
        Mailbox::Inbox,
        Mailbox::Later,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::Blocked,
        Mailbox::Trash,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Mailbox::Inbox => "inbox",
            Mailbox::News => "news",
            Mailbox::Archive => "archive",
            Mailbox::Sent => "sent",
            Mailbox::Drafts => "drafts",
            Mailbox::Junk => "junk",
            Mailbox::Trash => "trash",
            Mailbox::Blocked => "blocked",
            Mailbox::Later => "later",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mailbox::Inbox => "Inbox",
            Mailbox::News => "News",
            Mailbox::Archive => "Archive",
            Mailbox::Sent => "Sent",
            Mailbox::Drafts => "Drafts",
            Mailbox::Junk => "Spam",
            Mailbox::Trash => "Trash",
            Mailbox::Blocked => "Blocked",
            Mailbox::Later => "Get back to",
        }
    }

    /// One of the inbox's drawers (`DRAWERS`).
    pub fn is_drawer(self) -> bool {
        Self::DRAWERS.contains(&self)
    }

    /// The drawers show over its list and its messages: everywhere but the Drafts, whose drafts go
    /// into none (they're sent, or discarded). The Trash is a drawer itself.
    pub fn has_drawers(self) -> bool {
        self != Mailbox::Drafts
    }

    /// Its drawer has its name on it: Sort through, Get back to and the archive. Spam, Blocked
    /// and the Trash have only an icon.
    pub fn named_drawer(self) -> bool {
        matches!(self, Mailbox::Inbox | Mailbox::Later | Mailbox::Archive)
    }

    /// Tab (`forward`) or ⇧Tab from this mailbox: the next drawer, or the one before, around;
    /// from anywhere else, Sort through, where the drawers start.
    pub fn step_drawer(self, forward: bool) -> Mailbox {
        let drawers = Self::DRAWERS;
        let Some(index) = drawers.iter().position(|drawer| *drawer == self) else {
            return Mailbox::Inbox;
        };
        let step = if forward { 1 } else { drawers.len() - 1 };
        drawers[(index + step) % drawers.len()]
    }

    /// Its drawer says how many messages it holds (a check when it's empty): Sort through and
    /// Get back to, which are emptied. Not the archive, which only fills up.
    pub fn counted(self) -> bool {
        matches!(self, Mailbox::Inbox | Mailbox::Later)
    }

    /// The name on its drawer, and over its list: the inbox's is Sort through.
    pub fn drawer_name(self) -> &'static str {
        match self {
            Mailbox::Inbox => "Sort through",
            mailbox => mailbox.name(),
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mailbox| mailbox.code() == code)
    }

    /// Sent mail and drafts are listed by whom they're to, not whom they're from.
    pub fn is_outgoing(self) -> bool {
        matches!(self, Mailbox::Sent | Mailbox::Drafts)
    }
}

/// A mailbox goes into the database as its code, and comes out of it as itself; an unknown code
/// is an error (`mailboxes` lists the codes there are).
impl ToSql for Mailbox {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.code().into())
    }
}

impl FromSql for Mailbox {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let code = value.as_str()?;
        Mailbox::from_code(code)
            .ok_or_else(|| FromSqlError::Other(format!("unknown mailbox {code}").into()))
    }
}

/// A language goes into the database as its code (`en_US`), as a mailbox does.
impl ToSql for Language {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.code().into())
    }
}

impl FromSql for Language {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let code = value.as_str()?;
        Language::from_code(code)
            .ok_or_else(|| FromSqlError::Other(format!("unknown language {code}").into()))
    }
}

/// A list row: the message with only the start of its body.
#[derive(Clone, Debug, PartialEq)]
pub struct EmailSummary {
    pub id: i64,
    pub mailbox: Mailbox,
    pub seen: bool,
    pub from: Address,
    pub to: String,
    pub subject: String,
    pub preview: String,
    pub received_at: DateTime<Utc>,
    pub attachments: usize,
    /// Whether its sender is approved (always for mail without a sender, like drafts).
    pub sender_approved: bool,
    /// In the trash: where it was.
    pub trashed_from: Option<Mailbox>,
    /// How many messages its thread shows (`Store::thread`): 1 for a message on its own.
    pub thread_size: usize,
}

impl EmailSummary {
    /// Sent mail and drafts, in the trash too: listed by whom they're to.
    pub fn is_outgoing(&self) -> bool {
        is_outgoing(self.mailbox, self.trashed_from)
    }
}

fn is_outgoing(mailbox: Mailbox, trashed_from: Option<Mailbox>) -> bool {
    mailbox.is_outgoing()
        || (mailbox == Mailbox::Trash && trashed_from.is_some_and(Mailbox::is_outgoing))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Email {
    pub id: i64,
    pub mailbox: Mailbox,
    pub seen: bool,
    pub from: Address,
    pub reply_to: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    /// The plain text of what its sheet shows.
    pub body: String,
    /// Its HTML part as it came: what the original's window shows.
    pub html: Option<String>,
    /// What its sheet shows, as `rich::to_html` writes it; `None`: its body, as text.
    pub rich: Option<String>,
    pub remote_images: usize,
    pub language: Option<Language>,
    pub received_at: DateTime<Utc>,
    pub in_reply_to: Option<i64>,
    pub attachments: Vec<Attachment>,
    /// In the trash: where it was.
    pub trashed_from: Option<Mailbox>,
}

impl Email {
    /// Sent mail and drafts, in the trash too: from me, not someone to approve.
    pub fn is_outgoing(&self) -> bool {
        is_outgoing(self.mailbox, self.trashed_from)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub id: i64,
    pub email_id: i64,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    pub blob_id: Option<String>,
    /// Where it was downloaded to, once it's been opened.
    pub path: Option<PathBuf>,
    /// An inline image's, which the HTML refers to as `cid:`.
    pub content_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub address: String,
    pub name: String,
    pub approved: bool,
    pub news: bool,
    /// Blocked: their mail goes to Blocked. (Never approved nor in the news meanwhile.)
    pub blocked: bool,
    pub first_seen_at: Option<DateTime<Utc>>,
}

/// Whether a message's remote content (images, fonts and styles from the web, in its original:
/// `original.rs`) may load: `Store::remote_content`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteContent {
    Allowed,
    Blocked,
}

/// Where a message is and whether it's been read: what an action changes and its undo puts back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmailState {
    pub mailbox: Mailbox,
    pub seen: bool,
}

/// A change made here that the server doesn't have yet: a row of `pending_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    /// Moved to this mailbox.
    Mailbox(Mailbox),
    /// Marked read, or unread.
    Seen(bool),
    /// A draft sent.
    Send,
    /// Deleted for good, from the Trash: the server's message, by its id there (the row is gone,
    /// so the change keeps it). JMAP's `Email/set` `destroy`.
    Destroy(String),
}

impl Change {
    /// As the table has it: `mailbox=archive`, `seen=1`, `send`, `destroy=M123`. The sync reads
    /// it back (`FromStr`).
    fn code(&self) -> String {
        match self {
            Change::Mailbox(mailbox) => format!("mailbox={}", mailbox.code()),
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
            Some(("seen", "1")) => Change::Seen(true),
            Some(("seen", "0")) => Change::Seen(false),
            Some(("destroy", jmap_id)) if !jmap_id.is_empty() => Change::Destroy(jmap_id.into()),
            _ => bail!("unknown change {code}"),
        })
    }
}

/// A message being written. The signature isn't part of the body: it's added when it's sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub to: String,
    pub cc: String,
    pub subject: String,
    /// What's written, as text (`Rich::to_text`): searched, and what a list shows.
    pub body: String,
    /// What's written, as rich text (`Rich::to_json`). None: `body` is all of it.
    pub rich: Option<String>,
    pub language: Language,
    pub in_reply_to: Option<i64>,
}

/// A message coming in (sample mail now, the server's in Phase 5).
pub struct Incoming<'a> {
    pub mailbox: Mailbox,
    pub seen: bool,
    pub from: Address,
    pub reply_to: &'a str,
    pub to: &'a str,
    pub cc: &'a str,
    pub subject: &'a str,
    /// Its text/plain part; empty when it has none.
    pub text: &'a str,
    /// Its text/html part; empty when it has none.
    pub html: &'a str,
    /// How its text part is written (`format=flowed`).
    pub format: TextFormat,
    pub remote_images: usize,
    pub received_at: DateTime<Utc>,
    /// Its Message-ID header, as it came (`<…@…>`), if it had one.
    pub message_id: Option<&'a str>,
    /// Its References header: the Message-IDs of what it answers, oldest first.
    pub references: &'a str,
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
    pub fn insert_incoming(&self, email: &Incoming) -> Result<i64> {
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
        Ok(self.connection.last_insert_rowid())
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
        email_id: i64,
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

    pub fn email(&self, id: i64) -> Result<Option<Email>> {
        let sql = format!("{EMAIL_SELECT} WHERE e.id = ?1");
        let email = self
            .connection
            .query_row(&sql, [id], email_row)
            .optional()?;
        let Some(mut email) = email else {
            return Ok(None);
        };
        email.attachments = self.attachments(id)?;
        Ok(Some(email))
    }

    /// The thread of the message with `id`, whole, as `thread` lists it, oldest first: in two
    /// queries, the messages and their attachments. `None` if the message is gone.
    pub fn thread_emails(&self, id: i64) -> Result<Option<Vec<Email>>> {
        let sql = format!("{EMAIL_SELECT} WHERE {IN_THREAD} ORDER BY e.received_at, e.id");
        let mut statement = self.connection.prepare_cached(&sql)?;
        let mut emails: Vec<Email> = statement
            .query_map([id], email_row)?
            .collect::<rusqlite::Result<_>>()?;
        if emails.is_empty() {
            return Ok(None);
        }
        let sql = format!(
            "SELECT a.id, a.email_id, a.name, a.mime_type, a.size, a.blob_id, a.path, a.content_id
             FROM attachments a JOIN emails e ON e.id = a.email_id
             WHERE {IN_THREAD} ORDER BY a.id"
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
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
    pub fn summary(&self, id: i64) -> Result<Option<EmailSummary>> {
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
    /// newest first. A page starts where the last one ended, whatever came in meanwhile.
    pub fn emails_after(
        &self,
        mailbox: Mailbox,
        after: Option<&EmailSummary>,
        limit: usize,
    ) -> Result<Vec<EmailSummary>> {
        let sql = format!(
            "{} WHERE e.mailbox = ?1 AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
             ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
            summary_select()
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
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
    pub fn thread(&self, id: i64) -> Result<Vec<EmailSummary>> {
        let sql = format!(
            "{} WHERE {IN_THREAD} ORDER BY e.received_at, e.id",
            summary_select()
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
        let rows = statement.query_map([id], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts the message with `id` in the thread of the one with `of` (a reply in the thread of
    /// what it answers), starting one there if it's on its own. A thread found locally is
    /// `local:<id of its first message>`; the server's thread ids replace them in Phase 5.
    /// (Which thread a message is in isn't a change to send to the server: it works that out.)
    pub fn join_thread(&self, id: i64, of: i64) -> Result<()> {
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
        let sql = format!(
            "{} JOIN emails_search ON emails_search.rowid = e.id
             WHERE emails_search MATCH ?1 AND e.mailbox <> 'drafts'
             ORDER BY bm25(emails_search, 10.0, 4.0, 4.0, 2.0, 1.0), e.received_at DESC
             LIMIT ?2",
            summary_select()
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
        let rows = statement.query_map(params![expression, limit as i64], summary_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn attachments(&self, email_id: i64) -> Result<Vec<Attachment>> {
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
    /// back. Returns the messages moved, each as it was before (for an undo). Their later mail
    /// follows (`insert_incoming`).
    pub fn set_sender_news(&self, address: &str, news: bool) -> Result<Vec<(i64, EmailState)>> {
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
    /// and their mail in the inbox and News moves to Blocked; unblocked, it's back in the inbox,
    /// a new sender's. Returns the messages moved, each as it was before (for an undo). Their
    /// later mail follows (`insert_incoming`).
    pub fn set_sender_blocked(
        &self,
        address: &str,
        blocked: bool,
    ) -> Result<Vec<(i64, EmailState)>> {
        self.in_transaction(|store| {
            store.set_sender_flags(address, false, false, blocked)?;
            if blocked {
                store.move_senders_mail(address, &[Mailbox::Inbox, Mailbox::News], Mailbox::Blocked)
            } else {
                store.move_senders_mail(address, &[Mailbox::Blocked], Mailbox::Inbox)
            }
        })
    }

    /// Moves a sender's mail in any of the mailboxes `from` to `to`. Returns the messages
    /// moved, each as it was before.
    fn move_senders_mail(
        &self,
        address: &str,
        from: &[Mailbox],
        to: Mailbox,
    ) -> Result<Vec<(i64, EmailState)>> {
        let mut moved = Vec::new();
        for from in from {
            let ids: Vec<i64> = self
                .connection
                .prepare_cached(
                    "SELECT id FROM emails WHERE from_address = ?1 COLLATE NOCASE
                     AND mailbox = ?2 ORDER BY id",
                )?
                .query_map(params![address, from], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                let Some(before) = self.email_state(id)? else {
                    continue;
                };
                self.set_email_state(
                    id,
                    EmailState {
                        mailbox: to,
                        ..before
                    },
                )?;
                moved.push((id, before));
            }
        }
        Ok(moved)
    }

    // MARK: Changing messages

    pub fn email_state(&self, id: i64) -> Result<Option<EmailState>> {
        Ok(self
            .connection
            .query_row(
                "SELECT mailbox, seen FROM emails WHERE id = ?1",
                [id],
                |row| {
                    Ok(EmailState {
                        mailbox: row.get("mailbox")?,
                        seen: row.get("seen")?,
                    })
                },
            )
            .optional()?)
    }

    /// Moves a message and marks it read or not, noting what changed for the server. A message
    /// moved to the trash remembers where it was (`trashed_from`) and when (`trashed_at`: out of
    /// it, it has no such time).
    /// The change and its note for the server happen together, or not at all.
    pub fn set_email_state(&self, id: i64, state: EmailState) -> Result<()> {
        self.in_transaction(|store| {
            let Some(before) = store.email_state(id)? else {
                bail!("message {id} is gone");
            };
            let trashed_from = (state.mailbox == Mailbox::Trash
                && before.mailbox != Mailbox::Trash)
                .then_some(before.mailbox);
            store.connection.execute(
                "UPDATE emails SET mailbox = ?2, seen = ?3,
                     trashed_from = coalesce(?4, trashed_from),
                     trashed_at = CASE WHEN ?2 = 'trash' THEN coalesce(trashed_at, ?5) END
                 WHERE id = ?1",
                params![
                    id,
                    state.mailbox,
                    state.seen,
                    trashed_from,
                    timestamp(Utc::now())
                ],
            )?;
            if before.mailbox != state.mailbox {
                store.record_change(id, Change::Mailbox(state.mailbox))?;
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
    fn doomed(&self, before: Option<DateTime<Utc>>) -> Result<Vec<(i64, Option<String>)>> {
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
    pub fn destroy_trash(&self, before: Option<DateTime<Utc>>) -> Result<Vec<i64>> {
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

    fn record_change(&self, email_id: i64, change: Change) -> Result<()> {
        self.connection.execute(
            "INSERT INTO pending_changes (email_id, change, created_at) VALUES (?1, ?2, ?3)",
            params![email_id, change.code(), timestamp(Utc::now())],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn pending_changes(&self, email_id: i64) -> Result<Vec<String>> {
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

    // MARK: Drafts and sending

    /// Saves a draft, new (`id` is `None`) or again. Returns its id.
    /// Saving one that's no longer a draft (moved to the Trash from another window meanwhile)
    /// fails, rather than lose what's written.
    pub fn save_draft(&self, id: Option<i64>, draft: &Draft, at: DateTime<Utc>) -> Result<i64> {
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
                let id = self.connection.last_insert_rowid();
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
    pub fn delete_draft(&self, id: i64) -> Result<()> {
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
    pub fn send_draft(&self, id: i64, signature: &str, at: DateTime<Utc>) -> Result<()> {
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
    fn references_after(&self, original: i64) -> Result<String> {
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

    // MARK: Languages and signatures

    pub fn language_rules(&self) -> Result<Vec<Rule>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT pattern, language FROM language_rules ORDER BY pattern")?;
        let rows = statement.query_map([], |row| {
            Ok(Rule {
                pattern: row.get("pattern")?,
                language: row.get("language")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_language_rule(&self, pattern: &str, language: Language) -> Result<()> {
        self.connection.execute(
            "INSERT INTO language_rules (pattern, language) VALUES (?1, ?2)
             ON CONFLICT (pattern) DO UPDATE SET language = excluded.language",
            params![pattern, language],
        )?;
        Ok(())
    }

    pub fn remove_language_rule(&self, pattern: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM language_rules WHERE pattern = ?1", [pattern])?;
        Ok(())
    }

    /// The language of the rule for `email`, if one matches it.
    pub fn language_rule_for(&self, email: &str) -> Result<Option<Language>> {
        Ok(languages::language_for(email, &self.language_rules()?))
    }

    /// After writing to `email` in `language`: a rule for the address, unless the rules already
    /// give that language.
    fn remember_language(&self, email: &str, language: Language) -> Result<()> {
        let email = email.trim().to_lowercase();
        // A rule only for what isn't English: with no rule, it's that.
        let was = self
            .language_rule_for(&email)?
            .unwrap_or(Language::EnglishUs);
        if address::is_valid(&email) && was != language {
            self.set_language_rule(&email, language)?;
        }
        Ok(())
    }

    /// The signature for messages in `language`; empty when there's none.
    pub fn signature(&self, language: Language) -> Result<String> {
        Ok(self
            .connection
            .query_row(
                "SELECT body FROM signatures WHERE language = ?1",
                [language],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn set_signature(&self, language: Language, body: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO signatures (language, body) VALUES (?1, ?2)
             ON CONFLICT (language) DO UPDATE SET body = excluded.body",
            params![language, body],
        )?;
        Ok(())
    }

    /// Who mail is sent as. (Phase 5 takes it from the server's identities.)
    pub fn identity(&self) -> Result<Address> {
        Ok(Address::new(
            self.setting("identity_name")?
                .unwrap_or_else(|| "Me".into()),
            self.setting("identity_email")?
                .unwrap_or_else(|| "me@example.com".into()),
        ))
    }

    // MARK: Settings

    /// A setting, `None` when it's never been set. A preference with a default anyway can read
    /// an error as `None` (`.ok().flatten()`); what matters more shouldn't.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .with_context(|| format!("saving setting {key}"))?;
        Ok(())
    }

    // MARK: Learned and ignored words

    pub fn words(&self, list: WordList) -> Result<HashSet<String>> {
        let words = match list {
            WordList::Learned(language) => self
                .connection
                .prepare_cached("SELECT word FROM learned_words WHERE language = ?1")?
                .query_map([language], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
            WordList::Ignored => self
                .connection
                .prepare_cached("SELECT word FROM ignored_words")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
        };
        Ok(words)
    }

    pub fn add_word(&self, list: WordList, word: &str) -> Result<()> {
        match list {
            WordList::Learned(language) => self.connection.execute(
                "INSERT OR IGNORE INTO learned_words (language, word) VALUES (?1, ?2)",
                params![language, word],
            )?,
            WordList::Ignored => self.connection.execute(
                "INSERT OR IGNORE INTO ignored_words (word) VALUES (?1)",
                [word],
            )?,
        };
        Ok(())
    }

    #[expect(
        dead_code,
        reason = "for a spelling page, as Self has (`Spelling::remove`)"
    )]
    pub fn remove_word(&self, list: WordList, word: &str) -> Result<()> {
        match list {
            WordList::Learned(language) => self.connection.execute(
                "DELETE FROM learned_words WHERE language = ?1 AND word = ?2",
                params![language, word],
            )?,
            WordList::Ignored => self
                .connection
                .execute("DELETE FROM ignored_words WHERE word = ?1", [word])?,
        };
        Ok(())
    }
}

/// The body with the signature under the usual `-- ` separator (none without a signature).
pub fn with_signature(body: &str, signature: &str) -> String {
    let body = body.trim_end();
    let signature = signature.trim();
    if signature.is_empty() {
        body.to_string()
    } else {
        format!("{body}\n\n-- \n{signature}")
    }
}

/// The message `?1` and what's in its thread with it, as `e`: not drafts, nor the trash (but
/// itself).
const IN_THREAD: &str = "(e.id = ?1
    OR (e.thread_id = (SELECT thread_id FROM emails WHERE id = ?1)
        AND e.mailbox NOT IN ('drafts', 'trash')))";

/// A whole message (`email_row`), as `e`, without its attachments.
const EMAIL_SELECT: &str =
    "SELECT e.id, e.mailbox, e.seen, e.from_name, e.from_address, e.reply_to,
        e.to_addresses, e.cc_addresses, e.subject, e.body, e.remote_images, e.language,
        e.received_at, e.in_reply_to, e.trashed_from, e.html, e.rich
     FROM emails e";

fn email_row(row: &Row) -> rusqlite::Result<Email> {
    Ok(Email {
        id: row.get("id")?,
        mailbox: row.get("mailbox")?,
        seen: row.get("seen")?,
        from: Address::new(
            row.get::<_, String>("from_name")?,
            row.get::<_, String>("from_address")?,
        ),
        reply_to: row.get("reply_to")?,
        to: row.get("to_addresses")?,
        cc: row.get("cc_addresses")?,
        subject: row.get("subject")?,
        body: row.get("body")?,
        remote_images: row.get::<_, i64>("remote_images")? as usize,
        language: row.get("language")?,
        received_at: timestamp_column(row, "received_at")?,
        in_reply_to: row.get("in_reply_to")?,
        attachments: Vec::new(),
        trashed_from: row.get("trashed_from")?,
        html: row.get("html")?,
        rich: row.get("rich")?,
    })
}

/// `substr` counts characters, so the preview never splits a multi-byte character.
fn summary_select() -> String {
    format!(
        "SELECT e.id, e.mailbox, e.seen, e.from_name, e.from_address, e.to_addresses, e.subject,
                CASE WHEN e.preview IS NULL THEN substr(e.body, 1, {PREVIEW_SOURCE_CHARS}) END
                    AS body_start,
                e.received_at,
                (SELECT count(*) FROM attachments a WHERE a.email_id = e.id) AS attachment_count,
                coalesce((SELECT s.approved FROM senders s WHERE s.address = e.from_address), 1)
                    AS sender_approved,
                e.trashed_from,
                CASE WHEN e.thread_id IS NULL THEN 1
                     ELSE (SELECT count(*) FROM emails t WHERE t.thread_id = e.thread_id
                           AND (t.id = e.id OR t.mailbox NOT IN ('drafts', 'trash')))
                END AS thread_size,
                e.preview
         FROM emails e"
    )
}

fn summary_row(row: &Row) -> rusqlite::Result<EmailSummary> {
    Ok(EmailSummary {
        id: row.get("id")?,
        mailbox: row.get("mailbox")?,
        seen: row.get("seen")?,
        from: Address::new(
            row.get::<_, String>("from_name")?,
            row.get::<_, String>("from_address")?,
        ),
        to: row.get("to_addresses")?,
        subject: row.get("subject")?,
        preview: match row.get::<_, Option<String>>("preview")? {
            Some(preview) => preview,
            None => preview(
                &row.get::<_, Option<String>>("body_start")?
                    .unwrap_or_default(),
            ),
        },
        received_at: timestamp_column(row, "received_at")?,
        attachments: row.get::<_, i64>("attachment_count")? as usize,
        sender_approved: row.get("sender_approved")?,
        trashed_from: row.get("trashed_from")?,
        thread_size: row.get::<_, i64>("thread_size")? as usize,
    })
}

fn attachment_row(row: &Row) -> rusqlite::Result<Attachment> {
    let path: Option<String> = row.get("path")?;
    Ok(Attachment {
        id: row.get("id")?,
        email_id: row.get("email_id")?,
        name: row.get("name")?,
        mime_type: row.get("mime_type")?,
        size: row.get::<_, i64>("size")? as u64,
        blob_id: row.get("blob_id")?,
        path: path.map(PathBuf::from),
        content_id: row.get("content_id")?,
    })
}

/// A timestamp column (`timestamp` wrote it), by name.
fn timestamp_column(row: &Row, name: &str) -> rusqlite::Result<DateTime<Utc>> {
    let text: String = row.get(name)?;
    parse_timestamp(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            row.as_ref().column_index(name).unwrap_or_default(),
            rusqlite::types::Type::Text,
            format!("bad timestamp {text}").into(),
        )
    })
}

fn parse_timestamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

pub fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// A Message-ID for a message sent from `from`, unique without asking anyone: when, its id
/// here and a random number, at the sender's domain.
fn new_message_id(from: &str, id: i64, at: DateTime<Utc>) -> String {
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
pub fn search_expression(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{term}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap() + Duration::minutes(minutes)
    }

    #[test]
    fn remote_content_loads_only_for_my_own_mail_and_approved_senders() {
        let store = Store::open_in_memory().unwrap();
        crate::sample::seed_at(&store, Utc::now()).unwrap();
        let from = |address: &str| {
            let id: i64 = store
                .connection
                .query_row(
                    "SELECT id FROM emails WHERE from_address = ?1 LIMIT 1",
                    [address],
                    |row| row.get(0),
                )
                .unwrap();
            store.email(id).unwrap().unwrap()
        };
        let remote = |email: &Email| store.remote_content(email);
        assert_eq!(
            remote(&from("maria@acme-design.com")),
            RemoteContent::Allowed
        );
        // A new sender, a blocked one.
        assert_eq!(remote(&from("emma@talenthub.io")), RemoteContent::Blocked);
        assert_eq!(
            remote(&from("kevin@growthloop-mail.com")),
            RemoteContent::Blocked
        );
        // No sender row at all: blocked too.
        let mut stranger = from("emma@talenthub.io");
        stranger.from = Address::new("", "nobody@example.org");
        assert_eq!(remote(&stranger), RemoteContent::Blocked);
        // Mine.
        let sent = store.emails(Mailbox::Sent, 1).unwrap()[0].id;
        assert_eq!(
            remote(&store.email(sent).unwrap().unwrap()),
            RemoteContent::Allowed
        );
    }

    fn incoming<'a>(from: &str, subject: &'a str, body: &'a str, minutes: i64) -> Incoming<'a> {
        Incoming {
            mailbox: Mailbox::Inbox,
            seen: false,
            from: Address::new("", from),
            reply_to: "",
            to: "me@example.com",
            cc: "",
            subject,
            text: body,
            html: "",
            format: TextFormat::default(),
            remote_images: 0,
            received_at: at(minutes),
            message_id: None,
            references: "",
        }
    }

    fn subjects(emails: &[EmailSummary]) -> Vec<&str> {
        emails.iter().map(|email| email.subject.as_str()).collect()
    }

    #[test]
    fn lists_a_mailbox_newest_first_with_attachments_and_sender_state() {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .insert_incoming(&incoming("a@x.com", "First", "one", 0))
            .unwrap();
        store
            .insert_incoming(&incoming("b@y.sk", "Second", "two", 5))
            .unwrap();
        store
            .add_attachment(first, "plan.pdf", "application/pdf", 2048, None)
            .unwrap();
        store.set_sender_approved("A@X.com", true).unwrap();

        let inbox = store.emails(Mailbox::Inbox, 10).unwrap();
        assert_eq!(subjects(&inbox), ["Second", "First"]);
        assert_eq!(inbox[1].attachments, 1);
        assert!(inbox[1].sender_approved);
        assert!(!inbox[0].sender_approved);
        assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 2);
        // Read, it isn't counted, a new sender's no more than an approved sender's.
        let seen = EmailState {
            mailbox: Mailbox::Inbox,
            seen: true,
        };
        store.set_email_state(inbox[0].id, seen).unwrap();
        assert_eq!(store.unseen_count(Mailbox::Inbox).unwrap(), 1);

        let email = store.email(first).unwrap().unwrap();
        assert_eq!(email.attachments[0].name, "plan.pdf");
        assert_eq!(email.attachments[0].size, 2048);
        let sender = store.sender("a@x.com").unwrap().unwrap();
        assert_eq!(sender.first_seen_at, Some(at(0)));
    }

    #[test]
    fn state_changes_are_queued_for_the_server_and_can_be_put_back() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
            .unwrap();
        let before = store.email_state(id).unwrap().unwrap();
        let archived = EmailState {
            mailbox: Mailbox::Archive,
            seen: true,
        };
        store.set_email_state(id, archived).unwrap();
        assert_eq!(store.email_state(id).unwrap(), Some(archived));
        store.set_email_state(id, before).unwrap();
        assert_eq!(store.email_state(id).unwrap(), Some(before));
        assert_eq!(
            store.pending_changes(id).unwrap(),
            ["mailbox=archive", "seen=1", "mailbox=inbox", "seen=0"]
        );
    }

    #[test]
    fn a_failed_transaction_changes_nothing_even_inside_another() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
            .unwrap();
        let archived = EmailState {
            mailbox: Mailbox::Archive,
            seen: true,
        };
        let result: Result<()> = store.in_transaction(|store| {
            store.in_transaction(|store| store.set_email_state(id, archived))?;
            bail!("something went wrong")
        });
        assert!(result.is_err());
        assert_eq!(
            store.email_state(id).unwrap().unwrap().mailbox,
            Mailbox::Inbox
        );
        assert!(store.pending_changes(id).unwrap().is_empty());
        // And the next one works.
        store.set_email_state(id, archived).unwrap();
        assert_eq!(
            store.pending_changes(id).unwrap(),
            ["mailbox=archive", "seen=1"]
        );
    }

    #[test]
    fn a_sender_in_the_news_has_their_mail_filed_there() {
        let store = Store::open_in_memory().unwrap();
        let old = store
            .insert_incoming(&incoming("news@paper.sk", "Monday", "", 0))
            .unwrap();
        let ids = |moved: Vec<(i64, EmailState)>| -> Vec<i64> {
            moved.into_iter().map(|(id, _)| id).collect()
        };
        let moved = store.set_sender_news("news@paper.sk", true).unwrap();
        let inbox = EmailState {
            mailbox: Mailbox::Inbox,
            seen: false,
        };
        assert_eq!(moved, [(old, inbox)]);
        let later = store
            .insert_incoming(&incoming("News@Paper.sk", "Tuesday", "", 10))
            .unwrap();
        assert_eq!(
            subjects(&store.emails(Mailbox::News, 10).unwrap()),
            ["Tuesday", "Monday"]
        );
        assert!(store.emails(Mailbox::Inbox, 10).unwrap().is_empty());

        let back = store.set_sender_news("news@paper.sk", false).unwrap();
        assert_eq!(ids(back), [old, later]);
        assert_eq!(store.count(Mailbox::Inbox).unwrap(), 2);
    }

    #[test]
    fn a_blocked_sender_has_their_mail_filed_in_blocked() {
        let store = Store::open_in_memory().unwrap();
        let inbox = store
            .insert_incoming(&incoming("offers@spammy.biz", "Deal", "", 0))
            .unwrap();
        let news = store
            .insert_incoming(&incoming("offers@spammy.biz", "Digest", "", 5))
            .unwrap();
        store.set_sender_news("offers@spammy.biz", true).unwrap();
        store
            .set_sender_approved("offers@spammy.biz", true)
            .unwrap();
        store
            .set_email_state(
                inbox,
                EmailState {
                    mailbox: Mailbox::Inbox,
                    seen: false,
                },
            )
            .unwrap();

        // Blocked: no longer approved nor in the news, their mail in the inbox and News moves.
        let moved = store.set_sender_blocked("Offers@Spammy.biz", true).unwrap();
        let ids: Vec<i64> = moved.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [inbox, news]);
        assert_eq!(moved[1].1.mailbox, Mailbox::News);
        let sender = store.sender("offers@spammy.biz").unwrap().unwrap();
        assert!(sender.blocked && !sender.approved && !sender.news);
        assert_eq!(store.count(Mailbox::Blocked).unwrap(), 2);
        // Their later mail goes there too.
        let later = store
            .insert_incoming(&incoming("offers@spammy.biz", "Again", "", 10))
            .unwrap();
        assert_eq!(
            subjects(&store.emails(Mailbox::Blocked, 10).unwrap()),
            ["Again", "Digest", "Deal"]
        );
        assert_eq!(
            store.pending_changes(news).unwrap().last().unwrap(),
            "mailbox=blocked"
        );

        // Unblocked, it's all in the inbox, a new sender's.
        let back = store
            .set_sender_blocked("offers@spammy.biz", false)
            .unwrap();
        assert_eq!(back.len(), 3);
        assert_eq!(store.count(Mailbox::Inbox).unwrap(), 3);
        assert!(!store.summary(later).unwrap().unwrap().sender_approved);
        let sender = store.sender("offers@spammy.biz").unwrap().unwrap();
        assert!(!sender.blocked && !sender.approved);
    }

    #[test]
    fn search_ranks_subject_matches_first_and_ignores_diacritics() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_incoming(&incoming(
                "a@x.com",
                "Weekly digest",
                "about the faktúra",
                0,
            ))
            .unwrap();
        store
            .insert_incoming(&incoming("b@y.sk", "Faktúra 2026/11", "please pay", 5))
            .unwrap();
        store
            .insert_incoming(&incoming("c@z.com", "Lunch", "nothing here", 10))
            .unwrap();
        let results = store.search("faktura", 10).unwrap();
        assert_eq!(subjects(&results), ["Faktúra 2026/11", "Weekly digest"]);
        assert_eq!(
            subjects(&store.search("fakt pay", 10).unwrap()),
            ["Faktúra 2026/11"]
        );
        assert!(store.search("  ", 10).unwrap().is_empty());
        // The sender's address is searchable too.
        assert_eq!(subjects(&store.search("z.com", 10).unwrap()), ["Lunch"]);
    }

    #[test]
    fn drafts_are_saved_then_sent_with_the_signature_and_language_remembered() {
        let store = Store::open_in_memory().unwrap();
        store
            .set_signature(Language::Slovak, "S pozdravom\nJa")
            .unwrap();
        let mut draft = Draft {
            to: "Jana <jana@example.com>".into(),
            cc: String::new(),
            subject: "Ahoj".into(),
            body: "Ako sa máš?".into(),
            rich: None,
            language: Language::Slovak,
            in_reply_to: None,
        };
        let id = store.save_draft(None, &draft, at(0)).unwrap();
        draft.body = "Ako sa máš?\n".into();
        assert_eq!(store.save_draft(Some(id), &draft, at(1)).unwrap(), id);
        // Moved to the Trash from another window, it isn't saved over (nor lost quietly).
        let trashed = store.save_draft(None, &draft, at(2)).unwrap();
        store
            .set_email_state(
                trashed,
                EmailState {
                    mailbox: Mailbox::Trash,
                    seen: true,
                },
            )
            .unwrap();
        assert!(store.save_draft(Some(trashed), &draft, at(3)).is_err());
        // Put back and emptied, it's deleted with what was noted for the server about it.
        store
            .set_email_state(
                trashed,
                EmailState {
                    mailbox: Mailbox::Drafts,
                    seen: true,
                },
            )
            .unwrap();
        store.delete_draft(trashed).unwrap();
        assert!(store.email(trashed).unwrap().is_none());
        assert!(store.pending_changes(trashed).unwrap().is_empty());
        assert_eq!(store.count(Mailbox::Drafts).unwrap(), 1);
        // Drafts don't turn up in searches.
        assert!(store.search("ahoj", 10).unwrap().is_empty());

        assert_eq!(store.language_rule_for("jana@example.com").unwrap(), None);
        store.send_draft(id, "S pozdravom\nJa", at(2)).unwrap();
        let sent = store.email(id).unwrap().unwrap();
        assert_eq!(sent.mailbox, Mailbox::Sent);
        assert_eq!(sent.body, "Ako sa máš?\n\n-- \nS pozdravom\nJa");
        assert_eq!(sent.received_at, at(2));
        assert_eq!(
            store.language_rule_for("jana@example.com").unwrap(),
            Some(Language::Slovak)
        );
        // .sk addresses are Slovak by default; writing to one in Slovak adds no rule.
        assert_eq!(
            store.language_rule_for("peter@zoznam.sk").unwrap(),
            Some(Language::Slovak)
        );
        assert_eq!(store.language_rules().unwrap().len(), 2);
    }

    #[test]
    fn pages_through_a_mailbox_newest_first() {
        let store = Store::open_in_memory().unwrap();
        // Two at the same time: the id breaks the tie, so neither is skipped or repeated.
        for (subject, minutes) in [("a", 0), ("b", 1), ("c", 1), ("d", 2), ("e", 3)] {
            store
                .insert_incoming(&incoming("a@x.com", subject, "", minutes))
                .unwrap();
        }
        let first = store.emails_after(Mailbox::Inbox, None, 2).unwrap();
        assert_eq!(subjects(&first), ["e", "d"]);
        let second = store.emails_after(Mailbox::Inbox, first.last(), 2).unwrap();
        assert_eq!(subjects(&second), ["c", "b"]);
        let third = store
            .emails_after(Mailbox::Inbox, second.last(), 2)
            .unwrap();
        assert_eq!(subjects(&third), ["a"]);
        assert!(
            store
                .emails_after(Mailbox::Inbox, third.last(), 2)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn the_trash_remembers_where_a_message_was() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .insert_incoming(&incoming("a@x.com", "Hi", "", 0))
            .unwrap();
        let trashed = EmailState {
            mailbox: Mailbox::Trash,
            seen: false,
        };
        store.set_email_state(id, trashed).unwrap();
        let email = store.email(id).unwrap().unwrap();
        assert_eq!(email.trashed_from, Some(Mailbox::Inbox));
        assert!(!email.is_outgoing());
        assert_eq!(store.pending_changes(id).unwrap(), ["mailbox=trash"]);

        let draft = Draft {
            to: "b@y.com".into(),
            cc: String::new(),
            subject: "Draft".into(),
            body: String::new(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        let draft = store.save_draft(None, &draft, at(1)).unwrap();
        store
            .set_email_state(
                draft,
                EmailState {
                    seen: true,
                    ..trashed
                },
            )
            .unwrap();
        let trash = store.emails(Mailbox::Trash, 10).unwrap();
        assert_eq!(subjects(&trash), ["Draft", "Hi"]);
        assert_eq!(trash[0].trashed_from, Some(Mailbox::Drafts));
        assert!(trash[0].is_outgoing());
    }

    #[test]
    fn a_reply_goes_into_the_thread_of_what_it_answers() {
        let store = Store::open_in_memory().unwrap();
        let first = store
            .insert_incoming(&incoming("a@x.com", "Plans", "Shall we?", 0))
            .unwrap();
        let other = store
            .insert_incoming(&incoming("b@y.com", "Other", "", 1))
            .unwrap();
        // On its own: a thread of one.
        assert_eq!(store.thread(first).unwrap().len(), 1);
        assert_eq!(store.summary(first).unwrap().unwrap().thread_size, 1);

        let reply = |to: i64, minutes: i64| {
            let draft = Draft {
                to: "a@x.com".into(),
                cc: String::new(),
                subject: "Re: Plans".into(),
                body: "Yes".into(),
                rich: None,
                language: Language::EnglishUs,
                in_reply_to: Some(to),
            };
            store.save_draft(None, &draft, at(minutes)).unwrap()
        };
        let draft = reply(first, 2);
        // A draft isn't shown in the thread (but for itself).
        assert_eq!(store.thread(first).unwrap().len(), 1);
        assert_eq!(store.thread(draft).unwrap().len(), 2);
        store.send_draft(draft, "", at(3)).unwrap();
        let answer = store
            .insert_incoming(&incoming("a@x.com", "Re: Plans", "Great", 4))
            .unwrap();
        store.join_thread(answer, draft).unwrap();
        // A reply to the reply is in the same thread.
        let again = reply(answer, 5);
        store.send_draft(again, "", at(6)).unwrap();

        let ids = |id: i64| -> Vec<i64> {
            store
                .thread(id)
                .unwrap()
                .iter()
                .map(|email| email.id)
                .collect()
        };
        assert_eq!(ids(first), [first, draft, answer, again], "oldest first");
        assert_eq!(ids(again), ids(first));
        assert_eq!(store.summary(answer).unwrap().unwrap().thread_size, 4);
        assert_eq!(ids(other), [other]);
        // In the trash, it leaves the thread (but for itself).
        store
            .set_email_state(
                answer,
                EmailState {
                    mailbox: Mailbox::Trash,
                    seen: true,
                },
            )
            .unwrap();
        assert_eq!(ids(first), [first, draft, again]);
        assert_eq!(ids(answer).len(), 4);
    }

    #[test]
    fn a_version_2_database_gets_threads_for_the_replies_it_has() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} PRAGMA user_version = 2;",
                MIGRATIONS[0]
            ))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO emails (id, mailbox, subject, received_at)
                 VALUES (1, 'inbox', 'Plans', '2026-01-01T09:00:00.000Z'),
                        (2, 'inbox', 'Alone', '2026-01-01T09:01:00.000Z');
                 INSERT INTO emails (id, mailbox, subject, received_at, in_reply_to)
                 VALUES (3, 'sent', 'Re: Plans', '2026-01-01T09:02:00.000Z', 1),
                        (4, 'drafts', 'Re: Re: Plans', '2026-01-01T09:03:00.000Z', 3);",
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let ids = |id: i64| -> Vec<i64> {
            store
                .thread(id)
                .unwrap()
                .iter()
                .map(|email| email.id)
                .collect()
        };
        assert_eq!(ids(1), [1, 3]);
        assert_eq!(ids(4), [1, 3, 4]);
        assert_eq!(ids(2), [2]);
    }

    #[test]
    fn a_version_3_database_gets_blocked_senders() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} {} PRAGMA user_version = 3;",
                MIGRATIONS[0], MIGRATIONS[1]
            ))
            .unwrap();
        connection
            .execute(
                "INSERT INTO senders (address, approved) VALUES ('a@x.com', 1)",
                [],
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let sender = store.sender("a@x.com").unwrap().unwrap();
        assert!(sender.approved && !sender.blocked);
        assert_eq!(store.count(Mailbox::Blocked).unwrap(), 0);
        let blocked: String = store
            .connection
            .query_row(
                "SELECT name FROM mailboxes WHERE role = 'blocked'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(blocked, "Blocked");
    }

    #[test]
    fn a_version_1_database_gets_the_trash() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!("{SCHEMA} PRAGMA user_version = 1;"))
            .unwrap();
        connection
            .execute(
                "INSERT INTO emails (mailbox, subject, received_at)
                 VALUES ('inbox', 'Old', '2026-01-01T09:00:00.000Z')",
                [],
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let version: i64 = store
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1 + MIGRATIONS.len() as i64);
        let id = store.emails(Mailbox::Inbox, 1).unwrap()[0].id;
        store
            .set_email_state(
                id,
                EmailState {
                    mailbox: Mailbox::Trash,
                    seen: false,
                },
            )
            .unwrap();
        assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
    }

    #[test]
    fn a_version_4_database_gets_the_parts_of_messages() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} {} {} PRAGMA user_version = 4;",
                MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2]
            ))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO emails (id, mailbox, subject, body, received_at)
                 VALUES (1, 'inbox', 'Old', 'Hi,\n\nIt came before.', '2026-01-01T09:00:00.000Z');
                 INSERT INTO attachments (email_id, name, mime_type, size)
                 VALUES (1, 'a.pdf', 'application/pdf', 3);",
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        // No parts and no preview: its body is all it has, and the list cuts its preview.
        let old = store.email(1).unwrap().unwrap();
        assert_eq!((old.html, old.rich), (None, None));
        assert_eq!(old.attachments[0].content_id, None);
        assert_eq!(
            store.summary(1).unwrap().unwrap().preview,
            "Hi, It came before."
        );
        let mut new = incoming("a@x.com", "New", "Plain.", 1);
        new.html = "<p>Rich.</p>";
        let id = store.insert_incoming(&new).unwrap();
        let email = store.email(id).unwrap().unwrap();
        assert_eq!(email.html.as_deref(), Some("<p>Rich.</p>"));
        // The HTML has text: it's what shows.
        assert_eq!(rich::shown(&email).text, "Rich.");
        assert_eq!(email.body, "Rich.");
        let id = store
            .insert_incoming(&incoming("a@x.com", "Text", "Plain.", 2))
            .unwrap();
        assert_eq!(store.email(id).unwrap().unwrap().html, None);
        let attachment = store
            .add_attachment(id, "logo.png", "image/png", 4, None)
            .unwrap();
        store.set_content_id(attachment, "logo@x").unwrap();
        let attachments = store.attachments(id).unwrap();
        assert_eq!(attachments[0].content_id.as_deref(), Some("logo@x"));
    }

    #[test]
    fn tab_and_shift_tab_go_from_drawer_to_drawer_around() {
        use Mailbox::{Archive, Blocked, Inbox, Junk, Later, Trash};
        assert_eq!(Inbox.step_drawer(true), Later);
        assert_eq!(Later.step_drawer(true), Archive);
        assert_eq!(Archive.step_drawer(true), Junk);
        assert_eq!(Junk.step_drawer(true), Blocked);
        assert_eq!(Blocked.step_drawer(true), Trash);
        assert_eq!(Trash.step_drawer(true), Inbox);
        assert_eq!(Inbox.step_drawer(false), Trash);
        assert_eq!(Junk.step_drawer(false), Archive);
        assert_eq!(Later.step_drawer(false), Inbox);
        // From another tab, either way to Sort through.
        for mailbox in [Mailbox::Sent, Mailbox::News, Mailbox::Drafts] {
            assert_eq!(mailbox.step_drawer(true), Inbox);
            assert_eq!(mailbox.step_drawer(false), Inbox);
        }
    }

    #[test]
    fn the_archive_drawer_has_no_count() {
        let counted: Vec<_> = Mailbox::DRAWERS
            .into_iter()
            .filter(|mailbox| mailbox.counted())
            .collect();
        assert_eq!(counted, [Mailbox::Inbox, Mailbox::Later]);
    }

    #[test]
    fn the_drawers_show_wherever_mail_can_go_into_one() {
        use Mailbox::*;
        for mailbox in [Inbox, Later, Archive, Sent, News, Junk, Blocked, Trash] {
            assert!(mailbox.has_drawers(), "{mailbox:?}");
        }
        // Not a draft: it's sent or discarded.
        assert!(!Drafts.has_drawers());
        // Spam, Blocked and the Trash are drawers, with an icon for a name; not tabs.
        let named: Vec<_> = Mailbox::DRAWERS
            .into_iter()
            .filter(|mailbox| mailbox.named_drawer())
            .collect();
        assert_eq!(named, [Inbox, Later, Archive]);
        for mailbox in [Junk, Blocked, Trash] {
            assert!(mailbox.is_drawer() && !Mailbox::TABS.contains(&mailbox));
            assert!(!mailbox.counted());
        }
        // Every mailbox is a tab or a drawer (the inbox both, Sort through under its tab), Drafts
        // the last tab.
        for mailbox in Mailbox::ALL {
            let tab = Mailbox::TABS.contains(&mailbox);
            assert!(tab || mailbox.is_drawer(), "{mailbox:?}");
            assert!(
                !(tab && mailbox.is_drawer()) || mailbox == Inbox,
                "{mailbox:?}"
            );
        }
        assert_eq!(Mailbox::TABS.last(), Some(&Drafts));
    }

    #[test]
    fn a_version_5_database_gets_get_back_to() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} {} {} {} PRAGMA user_version = 5;",
                MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], MIGRATIONS[3]
            ))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO emails (id, mailbox, subject, received_at)
                 VALUES (1, 'inbox', 'Old', '2026-01-01T09:00:00.000Z');",
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let name: String = store
            .connection
            .query_row(
                "SELECT name FROM mailboxes WHERE role = 'later'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(name, "Get back to");
        let later = EmailState {
            mailbox: Mailbox::Later,
            seen: false,
        };
        store.set_email_state(1, later).unwrap();
        assert_eq!(store.count(Mailbox::Later).unwrap(), 1);
        assert_eq!(store.emails(Mailbox::Later, 10).unwrap()[0].subject, "Old");
        assert_eq!(store.pending_changes(1).unwrap(), ["mailbox=later"]);
    }

    #[test]
    fn a_version_6_database_keeps_whats_in_the_trash_its_days_from_now() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} {} {} {} {} PRAGMA user_version = 6;",
                MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], MIGRATIONS[3], MIGRATIONS[4]
            ))
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO emails (id, mailbox, subject, received_at)
                 VALUES (1, 'trash', 'Old', '2026-01-01T09:00:00.000Z'),
                        (2, 'inbox', 'Kept', '2026-01-01T09:00:00.000Z');",
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let trashed_at = |id: i64| -> Option<String> {
            store
                .connection
                .query_row("SELECT trashed_at FROM emails WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        let at = parse_timestamp(&trashed_at(1).unwrap()).unwrap();
        assert!((Utc::now() - at).num_seconds().abs() < 60, "{at}");
        assert_eq!(trashed_at(2), None);
        // Not 30 days yet: nothing goes.
        let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
        assert!(store.destroy_trash(Some(cutoff)).unwrap().is_empty());
    }

    #[test]
    fn the_trash_deletes_for_good_after_its_days_or_all_at_once_telling_the_server() {
        let store = Store::open_in_memory().unwrap();
        let mut ids = Vec::new();
        for n in 0..3 {
            ids.push(
                store
                    .insert_incoming(&incoming("a@x.com", "A", "Hi", n))
                    .unwrap(),
            );
        }
        let (old, recent, restored) = (ids[0], ids[1], ids[2]);
        store
            .connection
            .execute("UPDATE emails SET jmap_id = 'M1' WHERE id = ?1", [old])
            .unwrap();
        let trash = EmailState {
            mailbox: Mailbox::Trash,
            seen: true,
        };
        for id in &ids {
            store.set_email_state(*id, trash).unwrap();
        }
        // Put back: no time in the Trash any more.
        let inbox = EmailState {
            mailbox: Mailbox::Inbox,
            seen: true,
        };
        store.set_email_state(restored, inbox).unwrap();
        let trashed_at = |id: i64| -> Option<String> {
            store
                .connection
                .query_row("SELECT trashed_at FROM emails WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        assert!(trashed_at(recent).is_some());
        assert_eq!(trashed_at(restored), None);
        // Marked read in the Trash: still the time it went there.
        let before = trashed_at(recent);
        store
            .set_email_state(
                recent,
                EmailState {
                    seen: false,
                    ..trash
                },
            )
            .unwrap();
        assert_eq!(trashed_at(recent), before);
        let long_ago = timestamp(Utc::now() - chrono::Duration::days(TRASH_DAYS + 1));
        store
            .connection
            .execute(
                "UPDATE emails SET trashed_at = ?2 WHERE id = ?1",
                params![old, long_ago],
            )
            .unwrap();
        let cutoff = Utc::now() - chrono::Duration::days(TRASH_DAYS);
        assert_eq!(store.destroy_trash(Some(cutoff)).unwrap(), [old]);
        assert!(store.email(old).unwrap().is_none());
        // The server's told to destroy it, and nothing else about it.
        assert_eq!(store.pending_changes(old).unwrap(), ["destroy=M1"]);
        assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
        // Emptying it takes the rest; one never on the server leaves nothing to tell it.
        assert_eq!(store.destroy_trash(None).unwrap(), [recent]);
        assert!(store.pending_changes(recent).unwrap().is_empty());
        assert_eq!(store.count(Mailbox::Trash).unwrap(), 0);
        assert!(store.email(restored).unwrap().is_some());
        // Nor can search find what's gone.
        assert!(
            store
                .search("Hi", 10)
                .unwrap()
                .iter()
                .all(|email| email.id == restored)
        );
    }

    #[test]
    fn mail_that_comes_in_is_tidied_and_its_body_is_what_shows() {
        let store = Store::open_in_memory().unwrap();
        let text = "Read more ( https://x.com/a )\r\nTom&#8217;s \r\nflowed.";
        let mut email = incoming("a@x.com", "News", text, 1);
        email.format = TextFormat {
            flowed: true,
            delsp: false,
        };
        let id = store.insert_incoming(&email).unwrap();
        let email = store.email(id).unwrap().unwrap();
        assert_eq!(
            email.body,
            "Read more <https://x.com/a>\nTom\u{2019}s flowed."
        );
        let shown = rich::shown(&email);
        assert_eq!(shown.text, "Read more\nTom\u{2019}s flowed.");
        assert_eq!(store.search("flowed", 10).unwrap().len(), 1);
        // Links as their text.
        assert_eq!(
            store.summary(id).unwrap().unwrap().preview,
            "Read more Tom\u{2019}s flowed."
        );
    }

    #[test]
    fn a_draft_keeps_its_preview_up_to_date() {
        let store = Store::open_in_memory().unwrap();
        let mut draft = Draft {
            to: "a@x.com".into(),
            cc: String::new(),
            subject: "Plans".into(),
            body: "First go.".into(),
            rich: None,
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        let id = store.save_draft(None, &draft, at(0)).unwrap();
        assert_eq!(store.summary(id).unwrap().unwrap().preview, "First go.");
        draft.body = "Second go.\n\nOn Friday, A wrote:\n> Hi".into();
        store.save_draft(Some(id), &draft, at(1)).unwrap();
        assert_eq!(store.summary(id).unwrap().unwrap().preview, "Second go.");
        store.send_draft(id, "Me", at(2)).unwrap();
        assert_eq!(store.summary(id).unwrap().unwrap().preview, "Second go.");
    }

    #[test]
    fn a_draft_written_as_rich_text_goes_as_html_too() {
        let store = Store::open_in_memory().unwrap();
        let mut body = Rich::plain("Hi,\nmilk\nbread");
        body.toggle_style(0..2, rich::Style::Bold);
        for paragraph in &mut body.paragraphs[1..] {
            paragraph.kind = rich::Kind::Item {
                depth: 0,
                numbered: false,
                continued: false,
            };
        }
        let draft = Draft {
            to: "a@x.com".into(),
            cc: String::new(),
            subject: "Shopping".into(),
            body: body.to_text(),
            rich: Some(body.to_json()),
            language: Language::EnglishUs,
            in_reply_to: None,
        };
        let id = store.save_draft(None, &draft, at(0)).unwrap();
        assert_eq!(store.email(id).unwrap().unwrap().rich, draft.rich);
        store.send_draft(id, "Me", at(1)).unwrap();
        let sent = store.email(id).unwrap().unwrap();
        assert_eq!(sent.body, "Hi,\n- milk\n- bread\n\n-- \nMe");
        let html = sent.html.unwrap();
        assert!(html.contains("<p><b>Hi</b>,</p>"), "{html}");
        assert!(html.contains("<li>milk</li>"), "{html}");
        assert!(html.contains("<p>-- <br>Me</p>"), "{html}");
        // Its signature is in its rich text too, outside the list.
        let rich = Rich::from_json(&sent.rich.unwrap()).unwrap();
        assert_eq!(rich.paragraphs.last().unwrap().kind, rich::Kind::Text);
    }

    #[test]
    fn a_database_from_a_newer_waterway_isnt_opened() {
        let connection = Connection::open_in_memory().unwrap();
        let newer = MIGRATIONS.len() + 2;
        connection
            .execute_batch(&format!("PRAGMA user_version = {newer};"))
            .unwrap();
        let error = Store::with_connection(connection, None).err().unwrap();
        assert!(error.to_string().contains("newer Waterway"), "{error}");
    }

    #[test]
    fn a_version_7_database_never_gives_an_id_again_and_checks_what_rows_name() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(&format!(
                "{SCHEMA} {} PRAGMA user_version = 7;",
                MIGRATIONS[..6].join(" ")
            ))
            .unwrap();
        // 5 was deleted for good (its destroy still queued), and 4 answers a message that's
        // gone.
        connection
            .execute_batch(
                "INSERT INTO emails (id, mailbox, subject, body, received_at, in_reply_to)
                 VALUES (1, 'inbox', 'Hello', 'Kale soup', '2026-01-01T09:00:00.000Z', NULL),
                        (2, 'sent', 'Re: Hello', 'Thanks', '2026-01-01T10:00:00.000Z', 1),
                        (4, 'drafts', 'Re: Gone', '', '2026-01-01T11:00:00.000Z', 99);
                 INSERT INTO pending_changes (email_id, change, created_at)
                 VALUES (5, 'destroy=M5', '2026-01-02T09:00:00.000Z');",
            )
            .unwrap();
        let store = Store::with_connection(connection, None).unwrap();
        let in_reply_to = |id: i64| -> Option<i64> {
            store
                .connection
                .query_row(
                    "SELECT in_reply_to FROM emails WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert_eq!(in_reply_to(2), Some(1));
        assert_eq!(in_reply_to(4), None, "what it answered isn't there");
        // Search still finds what was there, and what comes in.
        assert_eq!(subjects(&store.search("kale", 10).unwrap()), ["Hello"]);
        let new = store
            .insert_incoming(&incoming("a@x.com", "Leek", "Leek soup", 0))
            .unwrap();
        assert!(new > 5, "not an id a change for the server names: {new}");
        assert_eq!(subjects(&store.search("leek", 10).unwrap()), ["Leek"]);
        // A mailbox there isn't is refused.
        let refused = store
            .connection
            .execute("UPDATE emails SET mailbox = 'folder' WHERE id = ?1", [new]);
        assert!(refused.is_err());
        // Deleted, the newest's id isn't given to the next.
        store
            .set_email_state(
                new,
                EmailState {
                    mailbox: Mailbox::Trash,
                    seen: true,
                },
            )
            .unwrap();
        assert_eq!(store.destroy_trash(None).unwrap(), [new]);
        let next = store
            .insert_incoming(&incoming("a@x.com", "Next", "", 1))
            .unwrap();
        assert!(next > new);
    }

    #[test]
    fn a_message_waiting_to_be_sent_stays_in_the_trash_until_its_gone() {
        let store = Store::open_in_memory().unwrap();
        let draft = Draft {
            to: "jana@example.com".into(),
            cc: String::new(),
            subject: "Ahoj".into(),
            body: "Ako sa máš?".into(),
            rich: None,
            language: Language::Slovak,
            in_reply_to: None,
        };
        let sent = store.save_draft(None, &draft, at(0)).unwrap();
        store.send_draft(sent, "", at(1)).unwrap();
        let other = store
            .insert_incoming(&incoming("a@x.com", "A", "Hi", 2))
            .unwrap();
        let trash = EmailState {
            mailbox: Mailbox::Trash,
            seen: true,
        };
        store.set_email_state(sent, trash).unwrap();
        store.set_email_state(other, trash).unwrap();
        assert_eq!(store.trash_to_empty().unwrap(), 1);
        assert_eq!(store.destroy_trash(None).unwrap(), [other]);
        assert_eq!(store.count(Mailbox::Trash).unwrap(), 1);
        assert_eq!(store.pending_changes(sent).unwrap()[0], "send");
        // Sent (the sync clears its changes), it goes too.
        store
            .connection
            .execute("DELETE FROM pending_changes WHERE email_id = ?1", [sent])
            .unwrap();
        assert_eq!(store.destroy_trash(None).unwrap(), [sent]);
    }

    #[test]
    fn mail_sent_has_a_message_id_and_a_reply_the_references_of_what_it_answers() {
        let store = Store::open_in_memory().unwrap();
        let original = store
            .insert_incoming(&Incoming {
                message_id: Some("<2@b.sk>"),
                references: "<1@b.sk>",
                ..incoming("jana@b.sk", "Chata", "Ideme?", 0)
            })
            .unwrap();
        let reply = Draft {
            to: "jana@b.sk".into(),
            cc: String::new(),
            subject: "Re: Chata".into(),
            body: "Áno".into(),
            rich: None,
            language: Language::Slovak,
            in_reply_to: Some(original),
        };
        let id = store.save_draft(None, &reply, at(1)).unwrap();
        store.send_draft(id, "", at(2)).unwrap();
        let (message_id, references): (String, String) = store
            .connection
            .query_row(
                "SELECT message_id, references_header FROM emails WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(message_id.starts_with('<') && message_id.ends_with("@example.com>"));
        assert_eq!(references, "<1@b.sk> <2@b.sk>");
        // Another one sent: another id.
        let new = store
            .save_draft(
                None,
                &Draft {
                    in_reply_to: None,
                    ..reply
                },
                at(3),
            )
            .unwrap();
        store.send_draft(new, "", at(4)).unwrap();
        let other: String = store
            .connection
            .query_row(
                "SELECT message_id FROM emails WHERE id = ?1",
                [new],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(other, message_id);
    }

    #[test]
    fn my_own_mail_and_mail_without_an_address_make_no_sender() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_incoming(&Incoming {
                mailbox: Mailbox::Sent,
                ..incoming("me@example.com", "Sent", "", 0)
            })
            .unwrap();
        let nobody = store
            .insert_incoming(&incoming("", "No one", "", 1))
            .unwrap();
        assert!(store.sender("me@example.com").unwrap().is_none());
        assert!(store.sender("").unwrap().is_none());
        // Listed as anyone approved's (nothing to approve), but nothing remote loads for it.
        assert!(store.summary(nobody).unwrap().unwrap().sender_approved);
        let email = store.email(nobody).unwrap().unwrap();
        assert_eq!(store.remote_content(&email), RemoteContent::Blocked);
    }

    #[test]
    fn a_change_reads_back_as_it_was_written() {
        let changes = [
            Change::Mailbox(Mailbox::Archive),
            Change::Seen(true),
            Change::Seen(false),
            Change::Send,
            Change::Destroy("M123".into()),
        ];
        for change in changes {
            assert_eq!(change.code().parse::<Change>().unwrap(), change);
        }
        for bad in ["mailbox=folder", "seen=2", "destroy=", "sent", ""] {
            assert!(bad.parse::<Change>().is_err(), "{bad}");
        }
    }

    #[test]
    fn mailboxes_and_languages_are_stored_as_their_codes() {
        // The queries name some of them ('drafts', 'trash'): these must not change.
        let codes = Mailbox::ALL.map(Mailbox::code);
        assert_eq!(
            codes,
            [
                "inbox", "sent", "news", "archive", "junk", "drafts", "trash", "blocked", "later"
            ]
        );
        let store = Store::open_in_memory().unwrap();
        let roles: Vec<String> = store
            .connection
            .prepare("SELECT role FROM mailboxes ORDER BY role")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let mut sorted = codes.to_vec();
        sorted.sort();
        assert_eq!(roles, sorted, "every mailbox has its row in `mailboxes`");
        for mailbox in Mailbox::ALL {
            let read: Mailbox = store
                .connection
                .query_row("SELECT ?1", [mailbox], |row| row.get(0))
                .unwrap();
            assert_eq!(read, mailbox);
        }
        let read: Language = store
            .connection
            .query_row("SELECT ?1", [Language::Slovak], |row| row.get(0))
            .unwrap();
        assert_eq!(read, Language::Slovak);
        // An unknown code is an error, not another mailbox (nor none).
        let unknown = store.connection.query_row("SELECT 'folder'", [], |row| {
            row.get::<_, Option<Mailbox>>(0)
        });
        assert!(unknown.is_err());
    }

    #[test]
    fn previews_leave_out_quotes_and_signatures() {
        let body = "Thanks!\n\nOn Friday, Maria wrote:\n> Hi,\n>\n> The contract.\n\n-- \nMe";
        assert_eq!(preview(body), "Thanks!");
        assert_eq!(preview("Line one\n  line two\n\n"), "Line one line two");
        assert_eq!(preview(&"word ".repeat(100)).chars().count(), PREVIEW_CHARS);
    }

    #[test]
    fn signature_separator_only_with_a_signature() {
        assert_eq!(with_signature("Hi\n\n", ""), "Hi");
        assert_eq!(with_signature("Hi", "Bob\n"), "Hi\n\n-- \nBob");
    }
}

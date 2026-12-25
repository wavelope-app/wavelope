//! Records (Phase 7.5, doc/remote-sync.md): what only this database had, kept on the server too,
//! a message each in a mailbox of Wavelope's own ("Wavelope"), its fields gzipped JSON in an
//! attachment (`RecordFile`), a contact's picture in another. A contact with anything mail can't
//! give again has one, by a `uid` of its own (approved, in the news, blocked, a spammer, me, a
//! picture; edited or merged: `Store::keep_contact`), a tombstone once it's gone; and there's one
//! each for my signatures, the language rules, the words, the settings that aren't the Mac's and
//! the Trash's dates.
//!
//! `records` has each one's revision, the server's message and the fields as last written or
//! read. Triggers (`schema.rs`, 26) count every change to what a record is made of, so the sync
//! looks at those (`Store::records_to_write`) and writes the ones whose fields came out
//! otherwise, the next revision replacing the last. A record from the server
//! (`Store::judge_record`) is current, stale, the next one, or loses to a change here not written
//! yet; one that's the next is applied (`Store::apply_record`), changing what it's made of here
//! and nothing else: the mail it filed comes as another app's moves do.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};

use anyhow::{Context as _, Result, anyhow, bail};
use chrono::{DateTime, Duration, SubsecRound as _, Utc};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::rows::{parse_timestamp, timestamp};
use super::{ContactId, EmailId, Store};
use crate::spelling::Language;

/// The server's mailbox the records are in, made by its name (unsubscribed).
pub const MAILBOX: &str = "Wavelope";
/// The header that says a message is a record, which one and its revision (`RecordHeader`).
pub const HEADER: &str = "X-Wavelope-Record";
/// What the mailbox and the header were called while the app was Waterway (until December 2026).
/// The mailbox is renamed (`Engine::refresh_mailboxes`); a record keeps its header till it's next
/// written.
pub const EARLIER_MAILBOX: &str = "Waterway";
pub const EARLIER_HEADER: &str = "X-Waterway-Record";
/// Every record's subject: it names no one.
pub const SUBJECT: &str = "Wavelope record";
/// Every record's text.
pub const TEXT: &str = "Wavelope keeps its contacts and settings in this folder, a message for \
                        each, so that every Mac it runs on has them. Leave them here: Wavelope \
                        replaces them as they change.";
/// The record's JSON, gzipped.
pub const FILE_NAME: &str = "record.json.gz";
pub const FILE_TYPE: &str = "application/gzip";
/// A contact's picture, beside it.
pub const PICTURE_NAME: &str = "picture.png";
pub const PICTURE_TYPE: &str = "image/png";
/// The JSON's version: a later Wavelope reads an earlier one's.
pub const FORMAT: u32 = 1;
/// How long a tombstone is kept on the server, for every Mac to apply.
pub const TOMBSTONE_DAYS: i64 = 90;
/// The settings a record keeps: diacritics as you type (`spelling.rs`), full dates
/// (`email_view.rs`) and up to how big square images are left out (`images::small_squares`). The
/// theme and the window's place are the Mac's. The triggers on `settings` name them too
/// (`schema.rs`, 26 and 29).
pub const SETTINGS: [&str; 3] = ["add_diacritics", "full_dates", "small_squares"];
/// Which database wrote a record (`RecordFile::database`), in `settings`.
const DATABASE_ID: &str = "database_id";

/// SQL for a new contact's `uid`: a random (version 4) UUID's URN.
const NEW_UID: &str = "'urn:uuid:' || lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) ||
     '-4' || substr(hex(randomblob(2)), 2) || '-' || substr('89ab', 1 + (random() & 3), 1) ||
     substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))";

/// What a record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Contact,
    /// A contact gone: merged into another (`merged_into`) or not.
    Tombstone,
    Signatures,
    LanguageRules,
    Words,
    Settings,
    /// When each thread in the Trash went there, by its thread on the server.
    Trash,
}

impl RecordKind {
    const ALL: [RecordKind; 7] = [
        RecordKind::Contact,
        RecordKind::Tombstone,
        RecordKind::Signatures,
        RecordKind::LanguageRules,
        RecordKind::Words,
        RecordKind::Settings,
        RecordKind::Trash,
    ];

    pub fn code(self) -> &'static str {
        match self {
            RecordKind::Contact => "contact",
            RecordKind::Tombstone => "tombstone",
            RecordKind::Signatures => "signatures",
            RecordKind::LanguageRules => "language_rules",
            RecordKind::Words => "words",
            RecordKind::Settings => "settings",
            RecordKind::Trash => "trash",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// One of a kind, its `uid` its kind's code.
    pub fn single(self) -> bool {
        !matches!(self, RecordKind::Contact | RecordKind::Tombstone)
    }
}

/// What a record's header says: `contact urn:uuid:…; rev=7`, or a single one's
/// `signatures; rev=3`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordHeader {
    pub kind: RecordKind,
    pub uid: String,
    pub revision: i64,
}

impl RecordHeader {
    pub fn format(&self) -> String {
        if self.kind.single() {
            format!("{}; rev={}", self.kind.code(), self.revision)
        } else {
            format!("{} {}; rev={}", self.kind.code(), self.uid, self.revision)
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (what, revision) = text.trim().split_once(';')?;
        let revision = revision.trim().strip_prefix("rev=")?.trim().parse().ok()?;
        // Far from where the next would overflow: no Mac gets there by writing them.
        if !(1..=i64::MAX / 2).contains(&revision) {
            return None;
        }
        let mut words = what.split_whitespace();
        let kind = RecordKind::from_code(words.next()?)?;
        let uid = match words.next() {
            Some(uid) if !kind.single() => uid.to_string(),
            None if kind.single() => kind.code().to_string(),
            _ => return None,
        };
        if words.next().is_some() {
            return None;
        }
        Some(RecordHeader {
            kind,
            uid,
            revision,
        })
    }

    /// The Message-ID of its message (without the brackets), each revision's its own:
    /// `contact-<uuid>-7@wavelope.invalid`.
    pub fn message_id(&self) -> String {
        let uid = self.uid.strip_prefix("urn:uuid:").unwrap_or(&self.uid);
        if self.kind.single() {
            format!("{}-{}@wavelope.invalid", self.kind.code(), self.revision)
        } else {
            format!(
                "{}-{uid}-{}@wavelope.invalid",
                self.kind.code(),
                self.revision
            )
        }
    }
}

/// A record as the server keeps it: this, as JSON, gzipped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordFile {
    /// The format's version (`FORMAT`).
    pub wavelope: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub uid: String,
    pub revision: i64,
    /// When it was written.
    pub updated: DateTime<Utc>,
    /// Which database wrote it (`settings`, `database_id`).
    pub database: String,
    pub fields: Value,
}

impl RecordFile {
    pub fn kind(&self) -> Option<RecordKind> {
        RecordKind::from_code(&self.kind)
    }

    pub fn header(&self) -> Option<RecordHeader> {
        Some(RecordHeader {
            kind: self.kind()?,
            uid: self.uid.clone(),
            revision: self.revision,
        })
    }

    /// Gzipped JSON, as the attachment holds it.
    pub fn pack(&self) -> Result<Vec<u8>> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(&serde_json::to_vec(self)?)?;
        Ok(encoder.finish()?)
    }

    pub fn unpack(gzipped: &[u8]) -> Result<Self> {
        let mut json = Vec::new();
        flate2::read::GzDecoder::new(gzipped)
            .take(64 << 20)
            .read_to_end(&mut json)
            // The record's fault, not the connection's: no `io::Error` (`jmap::unreachable`).
            .map_err(|error| anyhow!("ungzipping a record: {error}"))?;
        let file: RecordFile = serde_json::from_slice(&json).context("reading a record")?;
        if file.wavelope > FORMAT {
            bail!(
                "record {} is in a later format ({}) than this Wavelope reads ({FORMAT})",
                file.uid,
                file.wavelope
            );
        }
        Ok(file)
    }
}

/// A picture's digest, which a contact's fields name (FNV-1a, 64 bits, in hex): changed, it's
/// uploaded again.
pub fn digest(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// A record here (`records`).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordRow {
    pub uid: String,
    pub kind: RecordKind,
    /// A contact's (`None`: a tombstone, or one of a kind).
    pub contact_id: Option<ContactId>,
    /// The last written or read.
    pub revision: i64,
    /// The server's message for it (`None`: never written, nor read).
    pub jmap_id: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
    /// Its fields as last written or read, JSON (`None`: never).
    pub fields: Option<String>,
    /// A contact's picture on the server: its digest and blob.
    pub picture: Option<(String, String)>,
    /// How many changes were made to it here since it was last written or read: none, nothing
    /// to look at.
    pub changed: i64,
    pub merged_into: Option<String>,
    pub gone_at: Option<DateTime<Utc>>,
}

impl RecordRow {
    /// Written or read: it's the account's, not only this database's.
    pub fn synced(&self) -> bool {
        self.jmap_id.is_some() || self.revision > 0
    }
}

const ROW_COLUMNS: &str = "uid, kind, contact_id, revision, jmap_id, updated_at, fields, picture,
     changed, merged_into, gone_at";

fn record_row(row: &Row) -> rusqlite::Result<RecordRow> {
    let kind: String = row.get("kind")?;
    let picture: Option<String> = row.get("picture")?;
    let time = |name: &str| -> rusqlite::Result<Option<DateTime<Utc>>> {
        Ok(row
            .get::<_, Option<String>>(name)?
            .as_deref()
            .and_then(parse_timestamp))
    };
    Ok(RecordRow {
        uid: row.get("uid")?,
        kind: RecordKind::from_code(&kind).unwrap_or(RecordKind::Tombstone),
        contact_id: row.get("contact_id")?,
        revision: row.get("revision")?,
        jmap_id: row.get("jmap_id")?,
        updated_at: time("updated_at")?,
        fields: row.get("fields")?,
        picture: picture.and_then(|picture| {
            let (digest, blob) = picture.split_once(' ')?;
            Some((digest.to_string(), blob.to_string()))
        }),
        changed: row.get("changed")?,
        merged_into: row.get("merged_into")?,
        gone_at: time("gone_at")?,
    })
}

/// A record as this database has it now: its fields, and a contact's picture.
#[derive(Clone, Debug)]
pub struct Current {
    pub fields: Value,
    pub picture: Option<Vec<u8>>,
}

impl Current {
    /// Its fields as `records.fields` keeps them.
    pub fn text(&self) -> String {
        self.fields.to_string()
    }
}

/// A record to write (`Store::records_to_write`): the next revision, or a tombstone's time up.
#[derive(Clone, Debug)]
pub struct ToWrite {
    pub row: RecordRow,
    pub file: RecordFile,
    pub picture: Option<Vec<u8>>,
    /// A tombstone kept long enough: destroyed on the server, and here.
    pub expired: bool,
}

/// What a record the server has is to this database (`Store::judge_record`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The one it wrote or read last: nothing to do.
    Current,
    /// An earlier revision, or one that lost: to destroy.
    Stale,
    /// A later one, or one this database never had: to read and apply.
    Apply,
    /// The same revision as the one it has, another message (two Macs wrote it at once): to read,
    /// the later winning (`Store::record_wins_tie`).
    Tie,
    /// A later one, while a change here isn't written yet: that goes as the revision after it,
    /// and replaces it.
    Superseded,
}

/// A contact's fields.
#[derive(Clone, Debug, Default, Deserialize)]
struct ContactFields {
    #[serde(default)]
    name: String,
    #[serde(default)]
    company: String,
    #[serde(default)]
    addresses: Vec<String>,
    #[serde(default)]
    approved: bool,
    #[serde(default)]
    news: bool,
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    spam: bool,
    #[serde(default)]
    me: bool,
    #[serde(default)]
    face: Option<(u16, u16)>,
    #[serde(default)]
    picture: Option<String>,
}

/// A tombstone's fields.
#[derive(Clone, Debug, Default, Deserialize)]
struct TombstoneFields {
    #[serde(default)]
    merged_into: Option<String>,
}

impl Store {
    // MARK: Records here

    /// This database's id, made the first time it's asked for: which database wrote a record.
    pub fn database_id(&self) -> Result<String> {
        if let Some(id) = self.setting(DATABASE_ID)? {
            return Ok(id);
        }
        let id: String =
            (self.connection).query_row(&format!("SELECT {NEW_UID}"), [], |row| row.get(0))?;
        let id = id.trim_start_matches("urn:uuid:").to_string();
        self.set_setting(DATABASE_ID, &id)?;
        Ok(id)
    }

    pub fn record_rows(&self) -> Result<Vec<RecordRow>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {ROW_COLUMNS} FROM records ORDER BY kind = 'contact', kind, uid"
        ))?;
        let rows = statement.query_map([], record_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn record_row(&self, uid: &str) -> Result<Option<RecordRow>> {
        Ok(self
            .connection
            .prepare_cached(&format!("SELECT {ROW_COLUMNS} FROM records WHERE uid = ?1"))?
            .query_row([uid], record_row)
            .optional()?)
    }

    /// Contact `id`'s record, if they have one.
    pub fn record_of(&self, id: ContactId) -> Result<Option<RecordRow>> {
        Ok(self
            .connection
            .prepare_cached(&format!(
                "SELECT {ROW_COLUMNS} FROM records WHERE contact_id = ?1"
            ))?
            .query_row([id], record_row)
            .optional()?)
    }

    /// The server's message `jmap_id` was destroyed there (by another app, or with the folder):
    /// if it's a record's, that's written again with the next pass, as it is here. Only its id is
    /// forgotten, nothing marked changed, so a later revision from another Mac (which destroyed
    /// it) is applied as ever. Whether it was a record's.
    pub fn record_message_gone(&self, jmap_id: &str) -> Result<bool> {
        self.connection
            .execute("DELETE FROM stale_records WHERE jmap_id = ?1", [jmap_id])?;
        let forgotten = self.connection.execute(
            "UPDATE records SET jmap_id = NULL WHERE jmap_id = ?1",
            [jmap_id],
        )?;
        Ok(forgotten > 0)
    }

    /// The uid of the record whose message on the server is `jmap_id`, if one's is.
    pub fn record_by_jmap_id(&self, jmap_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT uid FROM records WHERE jmap_id = ?1",
                [jmap_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Whether any record here is on the server.
    pub fn has_records_on_server(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM records WHERE jmap_id IS NOT NULL)",
            [],
            |row| row.get(0),
        )?)
    }

    /// Whether the server's message `jmap_id` is known here as a record's: the one written or read
    /// last, or one replaced since and still to destroy.
    pub fn is_record_message(&self, jmap_id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM records WHERE jmap_id = ?1)
                 OR EXISTS (SELECT 1 FROM stale_records WHERE jmap_id = ?1)",
            [jmap_id],
            |row| row.get(0),
        )?)
    }

    /// Contact `id` has a record from now on (edited, merged), if they hadn't one. Its `uid`.
    pub(super) fn keep_contact(&self, id: ContactId) -> Result<String> {
        self.connection.execute(
            &format!(
                "INSERT INTO records (uid, kind, contact_id)
                 SELECT {NEW_UID}, 'contact', ?1
                 WHERE NOT EXISTS (SELECT 1 FROM records WHERE contact_id = ?1)"
            ),
            [id],
        )?;
        self.record_of(id)?
            .map(|row| row.uid)
            .context("the contact's record is gone")
    }

    /// The records whose messages on the server were replaced, to destroy there.
    pub fn stale_records(&self) -> Result<Vec<String>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT jmap_id FROM stale_records ORDER BY jmap_id")?;
        let ids = statement.query_map([], |row| row.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    fn add_stale(&self, jmap_id: &str) -> Result<()> {
        self.connection.execute(
            "INSERT OR IGNORE INTO stale_records (jmap_id) VALUES (?1)",
            [jmap_id],
        )?;
        Ok(())
    }

    /// A stale record's message is gone from the server.
    pub fn stale_destroyed(&self, jmap_id: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM stale_records WHERE jmap_id = ?1", [jmap_id])?;
        Ok(())
    }

    // MARK: What a record is now

    /// Record `row` as this database has it now. A contact's that's gone is a tombstone.
    pub fn current_record(&self, row: &RecordRow) -> Result<Current> {
        let mut picture = None;
        let fields = match row.kind {
            RecordKind::Contact | RecordKind::Tombstone => {
                match row.contact_id.filter(|_| row.kind == RecordKind::Contact) {
                    Some(id) => match self.contact_fields(id)? {
                        Some((fields, bytes)) => {
                            picture = bytes;
                            fields
                        }
                        None => tombstone_fields(row),
                    },
                    None => tombstone_fields(row),
                }
            }
            RecordKind::Signatures => {
                let mut signatures = BTreeMap::new();
                let mut statement =
                    (self.connection).prepare_cached("SELECT language, body FROM signatures")?;
                let rows = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (language, body) = row?;
                    if !body.trim().is_empty() {
                        signatures.insert(language, body);
                    }
                }
                json!({ "signatures": signatures })
            }
            RecordKind::LanguageRules => {
                let rules: BTreeMap<String, String> = (self.language_rules()?.into_iter())
                    .map(|rule| {
                        (
                            rule.pattern.to_lowercase(),
                            rule.language.code().to_string(),
                        )
                    })
                    .collect();
                json!({ "rules": rules })
            }
            RecordKind::Words => {
                let mut learned: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                let mut statement =
                    (self.connection).prepare_cached("SELECT language, word FROM learned_words")?;
                let rows = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (language, word) = row?;
                    learned.entry(language).or_default().insert(word);
                }
                let ignored: BTreeSet<String> = (self.connection)
                    .prepare_cached("SELECT word FROM ignored_words")?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                json!({ "learned": learned, "ignored": ignored })
            }
            RecordKind::Settings => {
                let mut settings = BTreeMap::new();
                for key in SETTINGS {
                    if let Some(value) = self.setting(key)? {
                        settings.insert(key, value);
                    }
                }
                json!(settings)
            }
            RecordKind::Trash => {
                let mut threads: BTreeMap<String, String> = BTreeMap::new();
                let mut statement = self.connection.prepare_cached(
                    "SELECT DISTINCT e.jmap_thread_id, t.trashed_at
                     FROM threads t JOIN emails e ON e.thread_id = t.id
                     WHERE t.mailbox = 'trash' AND t.trashed_at IS NOT NULL
                       AND e.jmap_thread_id IS NOT NULL",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (thread, at) = row?;
                    let earliest = threads.entry(thread).or_insert_with(|| at.clone());
                    if at < *earliest {
                        *earliest = at;
                    }
                }
                // And those read for mail that isn't here yet, as the server's record has them:
                // a Mac new to the account doesn't write them away.
                let mut statement = self.connection.prepare_cached(
                    "SELECT jmap_thread_id, trashed_at FROM trash_dates d
                     WHERE NOT EXISTS (SELECT 1 FROM emails e
                                       WHERE e.jmap_thread_id = d.jmap_thread_id)",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (thread, at) = row?;
                    threads.entry(thread).or_insert(at);
                }
                json!({ "threads": threads })
            }
        };
        Ok(Current { fields, picture })
    }

    /// Contact `id`'s fields, and their picture (`None`: they're gone).
    fn contact_fields(&self, id: ContactId) -> Result<Option<(Value, Option<Vec<u8>>)>> {
        let Some(contact) = self.contact(id)? else {
            return Ok(None);
        };
        let picture = self.contact_picture(id)?;
        let face = self
            .contact_face(id)?
            .map(|face| json!([face.background, face.shirt]));
        let fields = json!({
            "name": contact.name,
            "company": contact.company,
            "addresses": contact.addresses,
            "approved": contact.approved,
            "news": contact.news,
            "blocked": contact.blocked,
            "spam": contact.spam,
            "me": contact.me,
            "face": face,
            "picture": picture.as_deref().map(digest),
        });
        Ok(Some((fields, picture)))
    }

    // MARK: Writing them

    /// The records to write to the server: each one changed here whose fields came out otherwise
    /// than as it was last written or read (a change that's been undone writes nothing), or
    /// that's never been written, as its next revision, written by `database` at `now`; and the
    /// tombstones kept long enough. Those that came out the same are looked at no more.
    pub fn records_to_write(&self, database: &str, now: DateTime<Utc>) -> Result<Vec<ToWrite>> {
        let mut writes = Vec::new();
        for row in self.record_rows()? {
            let Some(revision) = row.revision.checked_add(1) else {
                log::error!("record {} has no revision after its last", row.uid);
                continue;
            };
            // A contact gone before its record ever left this database: no one else knows it.
            if row.kind == RecordKind::Tombstone && !row.synced() {
                self.connection
                    .execute("DELETE FROM records WHERE uid = ?1", [&row.uid])?;
                continue;
            }
            let expired = row.kind == RecordKind::Tombstone
                && row
                    .gone_at
                    .is_some_and(|gone| now - gone > Duration::days(TOMBSTONE_DAYS));
            if expired {
                writes.push(ToWrite {
                    file: self.file_of(&row, revision, Value::Null, database, now),
                    row,
                    picture: None,
                    expired: true,
                });
                continue;
            }
            if row.changed == 0 && row.jmap_id.is_some() {
                continue;
            }
            let current = self.current_record(&row)?;
            let theirs = (row.fields.as_deref()).and_then(|text| serde_json::from_str(text).ok());
            if row.jmap_id.is_some() && theirs.as_ref() == Some(&current.fields) {
                self.connection.execute(
                    "UPDATE records SET changed = 0 WHERE uid = ?1 AND changed = ?2",
                    params![row.uid, row.changed],
                )?;
                continue;
            }
            writes.push(ToWrite {
                file: self.file_of(&row, revision, current.fields, database, now),
                row,
                picture: current.picture,
                expired: false,
            });
        }
        Ok(writes)
    }

    /// Record `row`'s next `revision`, with `fields`.
    fn file_of(
        &self,
        row: &RecordRow,
        revision: i64,
        fields: Value,
        database: &str,
        now: DateTime<Utc>,
    ) -> RecordFile {
        let kind = match row.kind {
            RecordKind::Contact if row.contact_id.is_none() => RecordKind::Tombstone,
            kind => kind,
        };
        RecordFile {
            wavelope: FORMAT,
            kind: kind.code().to_string(),
            uid: row.uid.clone(),
            revision,
            // As exactly as the database keeps it, so every Mac compares the same two times.
            updated: now.trunc_subsecs(3),
            database: database.to_string(),
            fields,
        }
    }

    /// Record `write` is on the server as `jmap_id` (the message before it destroyed), its
    /// picture as `picture_blob`. Changes made to it here since it was read for writing are
    /// still to look at.
    pub fn record_written(
        &self,
        write: &ToWrite,
        jmap_id: &str,
        picture_blob: Option<&str>,
    ) -> Result<()> {
        let picture = (write.file.fields.get("picture"))
            .and_then(Value::as_str)
            .zip(picture_blob)
            .map(|(digest, blob)| format!("{digest} {blob}"));
        let fields = write.file.fields.to_string();
        self.in_transaction(|store| {
            if write.row.kind == RecordKind::Trash {
                // The dates read before (`apply_trash`) that the server's record no longer has.
                store.connection.execute(
                    "DELETE FROM trash_dates
                     WHERE jmap_thread_id NOT IN (SELECT key FROM json_each(?1, '$.threads'))",
                    [&fields],
                )?;
            }
            store.connection.execute(
                "UPDATE records SET revision = ?2, jmap_id = ?3, updated_at = ?4, fields = ?5,
                     picture = ?6,
                     changed = CASE WHEN changed = ?7 THEN 0 ELSE changed END
                 WHERE uid = ?1",
                params![
                    write.row.uid,
                    write.file.revision,
                    jmap_id,
                    timestamp(write.file.updated),
                    fields,
                    picture,
                    write.row.changed,
                ],
            )?;
            Ok(())
        })
    }

    /// A tombstone kept long enough is gone from the server: gone here too.
    pub fn record_expired(&self, uid: &str) -> Result<()> {
        self.connection.execute(
            "DELETE FROM records WHERE uid = ?1 AND kind = 'tombstone'",
            [uid],
        )?;
        Ok(())
    }

    // MARK: Reading them

    /// What record `header`, the server's message `jmap_id`, is to this database.
    pub fn judge_record(&self, header: &RecordHeader, jmap_id: &str) -> Result<Verdict> {
        let Some(row) = self.record_row(&header.uid)? else {
            return Ok(Verdict::Apply);
        };
        Ok(if row.jmap_id.as_deref() == Some(jmap_id) {
            Verdict::Current
        } else if !row.synced() {
            // A database that never wrote nor read it takes the account's.
            Verdict::Apply
        } else if header.revision < row.revision {
            Verdict::Stale
        } else if header.revision == row.revision {
            if row.changed > 0 {
                // What's here goes as the next one, replacing both.
                Verdict::Stale
            } else {
                Verdict::Tie
            }
        } else if row.changed > 0 {
            Verdict::Superseded
        } else {
            Verdict::Apply
        })
    }

    /// Record `header`'s message `jmap_id` is a later revision than the one here, which has a
    /// change not written yet: that's written as the revision after it, replacing it (the
    /// message here, superseded, to destroy).
    pub fn supersede_record(&self, header: &RecordHeader, jmap_id: &str) -> Result<()> {
        self.in_transaction(|store| {
            let row = store
                .record_row(&header.uid)?
                .context("the record is gone")?;
            if let Some(old) = &row.jmap_id {
                store.add_stale(old)?;
            }
            store.connection.execute(
                "UPDATE records SET revision = ?2, jmap_id = ?3, changed = max(changed, 1)
                 WHERE uid = ?1",
                params![header.uid, header.revision, jmap_id],
            )?;
            Ok(())
        })
    }

    /// Whether what's here of `file`'s record is what it says: a change here not written yet
    /// that came to the same (a merge another Mac made too, its tombstone read first) doesn't
    /// supersede it.
    pub fn record_agrees(&self, file: &RecordFile) -> Result<bool> {
        let Some(row) = self.record_row(&file.uid)? else {
            return Ok(false);
        };
        Ok(row.kind.code() == file.kind && self.current_record(&row)?.fields == file.fields)
    }

    /// The server's message `jmap_id` is a record that lost: to destroy.
    pub fn record_is_stale(&self, jmap_id: &str) -> Result<()> {
        self.add_stale(jmap_id)
    }

    /// Two messages of the same revision of a record: whether `file` (the server's other one)
    /// wins over the one here, the later written, then the greater database's id.
    pub fn record_wins_tie(&self, file: &RecordFile) -> Result<bool> {
        let Some(row) = self.record_row(&file.uid)? else {
            return Ok(true);
        };
        let ours = (row.updated_at, self.database_id()?);
        Ok((Some(file.updated), file.database.clone()) > ours)
    }

    /// Applies record `file`, the server's message `jmap_id` (a contact's picture beside it,
    /// `picture`, downloaded if it isn't the one here, as `picture_blob`): what it's made of here
    /// is as it says, and it's the one this database has. Where it couldn't all be (an address
    /// another record has under a lower `uid`), what's here is the next revision to write.
    pub fn apply_record(
        &self,
        file: &RecordFile,
        jmap_id: &str,
        picture: Option<&[u8]>,
        picture_blob: Option<&str>,
    ) -> Result<()> {
        let kind = file
            .kind()
            .with_context(|| format!("a record of an unknown type, {}", file.kind))?;
        if kind.single() && file.uid != kind.code() {
            bail!("record {} isn't one of its type's", file.uid);
        }
        self.in_transaction(|store| {
            let before = store.record_row(&file.uid)?;
            let applied = match kind {
                RecordKind::Contact => store.apply_contact(file, picture)?,
                RecordKind::Tombstone => store.apply_tombstone(file)?,
                RecordKind::Signatures => store.apply_signatures(&file.fields)?,
                RecordKind::LanguageRules => store.apply_rules(&file.fields)?,
                RecordKind::Words => store.apply_words(&file.fields)?,
                RecordKind::Settings => store.apply_settings(&file.fields)?,
                RecordKind::Trash => store.apply_trash(&file.fields)?,
            };
            let merged_into = match applied {
                // The server's message goes; what this database has instead is written.
                Applied::Lost => return store.add_stale(jmap_id),
                Applied::Kept(merged_into) => merged_into,
            };
            if let Some(old) = before.as_ref().and_then(|row| row.jmap_id.as_deref())
                && old != jmap_id
            {
                store.add_stale(old)?;
            }
            let row = store.record_row(&file.uid)?.unwrap_or_else(|| RecordRow {
                uid: file.uid.clone(),
                kind,
                contact_id: None,
                revision: 0,
                jmap_id: None,
                updated_at: None,
                fields: None,
                picture: None,
                changed: 0,
                merged_into: None,
                gone_at: None,
            });
            let kind = if row.contact_id.is_some() {
                RecordKind::Contact
            } else if kind == RecordKind::Contact {
                RecordKind::Tombstone
            } else {
                kind
            };
            // A tombstone's moment is the one it gives, wherever the contact went.
            let gone_at = (kind == RecordKind::Tombstone).then(|| {
                (file.fields.get("gone_at"))
                    .and_then(Value::as_str)
                    .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
                    .map(|at| at.with_timezone(&Utc))
                    .or(row.gone_at)
                    .unwrap_or_else(Utc::now)
            });
            let row = RecordRow {
                kind,
                merged_into: merged_into.or(row.merged_into),
                gone_at,
                ..row
            };
            let current = store.current_record(&row)?;
            let same = current.fields == file.fields;
            let picture = (file.fields.get("picture"))
                .and_then(Value::as_str)
                .zip(picture_blob)
                .map(|(digest, blob)| format!("{digest} {blob}"));
            store.connection.execute(
                "INSERT INTO records (uid, kind, contact_id, revision, jmap_id, updated_at, fields,
                                      picture, changed, merged_into, gone_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT (uid) DO UPDATE SET kind = excluded.kind,
                     contact_id = excluded.contact_id, revision = excluded.revision,
                     jmap_id = excluded.jmap_id, updated_at = excluded.updated_at,
                     fields = excluded.fields, picture = excluded.picture,
                     changed = excluded.changed, merged_into = excluded.merged_into,
                     gone_at = excluded.gone_at",
                params![
                    row.uid,
                    row.kind.code(),
                    row.contact_id,
                    file.revision,
                    jmap_id,
                    timestamp(file.updated),
                    file.fields.to_string(),
                    picture,
                    i64::from(!same),
                    row.merged_into,
                    row.gone_at.map(timestamp),
                ],
            )?;
            Ok(())
        })
    }

    /// A contact's record: the contact here with its `uid`, or with any of its addresses (me, for
    /// mine), made to be as it says; one made for it if none is. A contact here with a record of
    /// its own written later (or at once, under a lower `uid`) keeps them, and this one's a
    /// tombstone merged into it, its addresses no one has here theirs. The others are merged into
    /// it.
    fn apply_contact(&self, file: &RecordFile, picture: Option<&[u8]>) -> Result<Applied> {
        let fields: ContactFields =
            serde_json::from_value(file.fields.clone()).context("reading a contact's record")?;
        let uid = file.uid.as_str();
        let mut addresses: Vec<String> = Vec::new();
        for address in &fields.addresses {
            let address = address.trim().to_lowercase();
            if !address.is_empty() && !addresses.contains(&address) {
                addresses.push(address);
            }
        }
        let me = self.me()?.map(|me| me.id);
        let mut target = self.record_row(uid)?.and_then(|row| row.contact_id);
        // The others here it's for: with its addresses, or me for mine.
        let mut others: Vec<ContactId> = Vec::new();
        if fields.me
            && let Some(me) = me
        {
            others.push(me);
        }
        for address in &addresses {
            if let Some(owner) = self.contact_of(address)?
                && !others.contains(&owner)
            {
                others.push(owner);
            }
        }
        others.retain(|other| Some(*other) != target);
        // Those with a record of their own the account has: whichever was written later keeps
        // them (merged on another Mac, the merge; approved on two at once, the later), the
        // lower uid if both were at once, as every Mac sees it.
        let mut rivals: Vec<(ContactId, String, Option<DateTime<Utc>>)> = Vec::new();
        let mut free: Vec<ContactId> = Vec::new();
        for other in others {
            match self.record_of(other)? {
                Some(row) if row.synced() && row.uid != uid => {
                    rivals.push((other, row.uid, row.updated_at))
                }
                _ => free.push(other),
            }
        }
        let wins = |updated: &Option<DateTime<Utc>>, rival: &str| {
            (*updated, std::cmp::Reverse(rival)) > (Some(file.updated), std::cmp::Reverse(uid))
        };
        let keeper = (rivals.iter())
            .filter(|(_, rival, updated)| wins(updated, rival))
            .max_by(|a, b| (a.2, std::cmp::Reverse(&a.1)).cmp(&(b.2, std::cmp::Reverse(&b.1))))
            .map(|(keeper, rival, _)| (*keeper, rival.clone()));
        if let Some((keeper, keeper_uid)) = keeper {
            // Someone here has them, and keeps them: this one is merged into theirs.
            for address in &addresses {
                if self.contact_of(address)?.is_none() {
                    self.append_address(keeper, address)?;
                }
            }
            if let Some(target) = target.filter(|target| *target != keeper) {
                self.merge_contacts(&[keeper, target])?;
            }
            self.connection.execute(
                "INSERT INTO records (uid, kind, revision, jmap_id, updated_at, fields,
                                      changed, merged_into, gone_at)
                 VALUES (?1, 'tombstone', ?2, NULL, ?3, NULL, 1, ?4, ?3)
                 ON CONFLICT (uid) DO UPDATE SET kind = 'tombstone', contact_id = NULL,
                     revision = excluded.revision, changed = changed + 1,
                     merged_into = excluded.merged_into, gone_at = excluded.gone_at",
                params![uid, file.revision, timestamp(Utc::now()), keeper_uid],
            )?;
            return Ok(Applied::Lost);
        }
        // This record keeps them. The contact here that's it: its own, mine for mine, one with
        // its addresses and no record (a new sender), or one whose record goes.
        if target.is_none() {
            target = if fields.me { me } else { None }
                .or_else(|| free.first().copied())
                .or_else(|| rivals.first().map(|(rival, _, _)| *rival));
        }
        let target = match target {
            Some(target) => target,
            None => {
                if addresses.is_empty() {
                    bail!("contact {uid}'s record has no address");
                }
                self.connection.execute(
                    "INSERT INTO contacts (name, company) VALUES (?1, ?2)",
                    params![fields.name.trim(), fields.company.trim()],
                )?;
                ContactId(self.connection.last_insert_rowid())
            }
        };
        // Its record is this one, whatever it had.
        if let Some(row) = self.record_of(target)?
            && row.uid != uid
        {
            self.connection.execute(
                "UPDATE records SET kind = 'tombstone', contact_id = NULL, merged_into = ?2,
                     changed = changed + 1, gone_at = ?3
                 WHERE uid = ?1",
                params![row.uid, uid, timestamp(Utc::now())],
            )?;
        }
        self.connection.execute(
            "INSERT INTO records (uid, kind, contact_id, changed) VALUES (?1, 'contact', ?2, 0)
             ON CONFLICT (uid) DO UPDATE SET kind = 'contact', contact_id = excluded.contact_id,
                 merged_into = NULL, gone_at = NULL",
            params![uid, target],
        )?;
        let is_me = Some(target) == me;
        if is_me {
            self.connection.execute(
                "UPDATE contacts SET name = ?2, company = ?3 WHERE id = ?1",
                params![target, fields.name.trim(), fields.company.trim()],
            )?;
        } else {
            self.connection.execute(
                "UPDATE contacts SET name = ?2, company = ?3, approved = ?4, news = ?5,
                     blocked = ?6, spam = ?7
                 WHERE id = ?1",
                params![
                    target,
                    fields.name.trim(),
                    fields.company.trim(),
                    fields.approved,
                    fields.news,
                    fields.blocked,
                    fields.spam,
                ],
            )?;
        }
        if let Some((background, shirt)) = fields.face {
            self.take_face(target, background, shirt)?;
        } else if self.contact_face(target)?.is_none() {
            self.give_face(target)?;
        }
        let here = self.contact_picture(target)?;
        match (&fields.picture, picture) {
            (None, _) => {
                if here.is_some() {
                    self.connection
                        .execute("UPDATE contacts SET picture = NULL WHERE id = ?1", [target])?;
                }
            }
            (Some(wanted), _) if here.as_deref().map(digest).as_ref() == Some(wanted) => {}
            (Some(wanted), Some(bytes)) if digest(bytes) == *wanted => {
                self.connection.execute(
                    "UPDATE contacts SET picture = ?2 WHERE id = ?1",
                    params![target, bytes],
                )?;
            }
            // Not downloaded: it stays as it is here, and comes out otherwise (written again).
            (Some(_), _) => {}
        }
        // Its addresses, in their order: those others had are its now (their mail with them),
        // and one of theirs left with none goes, merged into it. Mine stay mine.
        for (position, address) in addresses.iter().enumerate() {
            match self.contact_of(address)? {
                Some(owner) if owner == target => {
                    self.connection.execute(
                        "UPDATE contact_addresses SET position = ?2 WHERE address = ?1",
                        params![address, position as i64],
                    )?;
                }
                Some(owner) if Some(owner) == me => {}
                Some(owner) => {
                    self.connection.execute(
                        "UPDATE contact_addresses SET contact_id = ?2, position = ?3
                         WHERE address = ?1",
                        params![address, target, position as i64],
                    )?;
                    let left: i64 = self.connection.query_row(
                        "SELECT count(*) FROM contact_addresses WHERE contact_id = ?1",
                        [owner],
                        |row| row.get(0),
                    )?;
                    if left == 0 {
                        let theirs = self.record_of(owner)?.map(|row| row.uid);
                        self.connection
                            .execute("DELETE FROM contacts WHERE id = ?1", [owner])?;
                        if let Some(theirs) = theirs {
                            self.connection.execute(
                                "UPDATE records SET merged_into = ?2 WHERE uid = ?1",
                                params![theirs, uid],
                            )?;
                        }
                    }
                }
                None => {
                    self.connection.execute(
                        "INSERT INTO contact_addresses (address, contact_id, position)
                         VALUES (?1, ?2, ?3)",
                        params![address, target, position as i64],
                    )?;
                }
            }
        }
        // Those it no longer has: each a contact of its own again, as the editor makes them.
        if !addresses.is_empty() {
            let had = self
                .contact(target)?
                .map(|contact| contact.addresses)
                .unwrap_or_default();
            for address in had.iter().filter(|address| !addresses.contains(address)) {
                self.split_off(target, address)?;
            }
        }
        Ok(Applied::Kept(None))
    }

    /// A tombstone: the contact here with its `uid` goes, merged into the one it names if that's
    /// here, or deleted if it has no mail (one that has stays, without a record).
    fn apply_tombstone(&self, file: &RecordFile) -> Result<Applied> {
        let fields: TombstoneFields =
            serde_json::from_value(file.fields.clone()).context("reading a tombstone")?;
        if let Some(contact) = self.record_row(&file.uid)?.and_then(|row| row.contact_id) {
            let into = match &fields.merged_into {
                Some(into) => self.record_row(into)?.and_then(|row| row.contact_id),
                None => None,
            };
            match into {
                Some(into) if into != contact => {
                    let changed = self.record_of(into)?.map_or(0, |row| row.changed);
                    self.merge_contacts(&[into, contact])?;
                    // The merge is the other Mac's, and so is what it kept of theirs (the name
                    // picked, say): that comes with the record of the one merged into, which
                    // what's kept here meanwhile mustn't go over as a change of this Mac's.
                    if changed == 0 {
                        self.connection.execute(
                            "UPDATE records SET changed = 0 WHERE contact_id = ?1",
                            [into],
                        )?;
                    }
                }
                _ => {
                    let mine = self.me()?.is_some_and(|me| me.id == contact);
                    let has_mail: bool = self.connection.query_row(
                        "SELECT EXISTS (SELECT 1 FROM emails e
                                        JOIN contact_addresses a ON a.id = e.from_address_id
                                        WHERE a.contact_id = ?1)",
                        [contact],
                        |row| row.get(0),
                    )?;
                    if has_mail || mine {
                        self.connection.execute(
                            "UPDATE records SET contact_id = NULL WHERE contact_id = ?1",
                            [contact],
                        )?;
                    } else {
                        self.connection
                            .execute("DELETE FROM contacts WHERE id = ?1", [contact])?;
                    }
                }
            }
        }
        self.connection.execute(
            "UPDATE records SET contact_id = NULL WHERE uid = ?1",
            [&file.uid],
        )?;
        Ok(Applied::Kept(fields.merged_into))
    }

    fn apply_signatures(&self, fields: &Value) -> Result<Applied> {
        let signatures: BTreeMap<String, String> =
            serde_json::from_value(fields.get("signatures").cloned().unwrap_or(json!({})))?;
        self.connection.execute("DELETE FROM signatures", [])?;
        for (language, body) in signatures {
            if let Some(language) = Language::from_code(&language) {
                self.set_signature(language, &body)?;
            }
        }
        Ok(Applied::Kept(None))
    }

    fn apply_rules(&self, fields: &Value) -> Result<Applied> {
        let rules: BTreeMap<String, String> =
            serde_json::from_value(fields.get("rules").cloned().unwrap_or(json!({})))?;
        self.connection.execute("DELETE FROM language_rules", [])?;
        for (pattern, language) in rules {
            if let Some(language) = Language::from_code(&language) {
                self.set_language_rule(&pattern, language)?;
            }
        }
        Ok(Applied::Kept(None))
    }

    fn apply_words(&self, fields: &Value) -> Result<Applied> {
        let learned: BTreeMap<String, Vec<String>> =
            serde_json::from_value(fields.get("learned").cloned().unwrap_or(json!({})))?;
        let ignored: Vec<String> =
            serde_json::from_value(fields.get("ignored").cloned().unwrap_or(json!([])))?;
        self.connection
            .execute_batch("DELETE FROM learned_words; DELETE FROM ignored_words;")?;
        for (language, words) in learned {
            let Some(language) = Language::from_code(&language) else {
                continue;
            };
            for word in words {
                self.add_word(crate::spelling::WordList::Learned(language), &word)?;
            }
        }
        for word in ignored {
            self.add_word(crate::spelling::WordList::Ignored, &word)?;
        }
        Ok(Applied::Kept(None))
    }

    fn apply_settings(&self, fields: &Value) -> Result<Applied> {
        for key in SETTINGS {
            match fields.get(key).and_then(Value::as_str) {
                Some(value) => self.set_setting(key, value)?,
                None => {
                    self.connection
                        .execute("DELETE FROM settings WHERE key = ?1", [key])?;
                }
            }
        }
        Ok(Applied::Kept(None))
    }

    /// The Trash's dates: kept by server thread for mail still to come in (`trash_dates`), and
    /// given to the threads in the Trash here that are those.
    fn apply_trash(&self, fields: &Value) -> Result<Applied> {
        let threads: BTreeMap<String, String> =
            serde_json::from_value(fields.get("threads").cloned().unwrap_or(json!({})))?;
        self.connection.execute("DELETE FROM trash_dates", [])?;
        for (thread, at) in &threads {
            if parse_timestamp(at).is_none() {
                continue;
            }
            self.connection.execute(
                "INSERT INTO trash_dates (jmap_thread_id, trashed_at) VALUES (?1, ?2)",
                params![thread, at],
            )?;
        }
        self.connection.execute(
            "UPDATE threads SET trashed_at = (
                 SELECT min(d.trashed_at) FROM trash_dates d
                 JOIN emails e ON e.jmap_thread_id = d.jmap_thread_id
                 WHERE e.thread_id = threads.id)
             WHERE mailbox = 'trash' AND EXISTS (
                 SELECT 1 FROM trash_dates d JOIN emails e ON e.jmap_thread_id = d.jmap_thread_id
                 WHERE e.thread_id = threads.id)",
            [],
        )?;
        Ok(Applied::Kept(None))
    }

    /// When message `id`'s thread went to the Trash, if the Trash's record says: moved there
    /// on the server, it's dated as the Mac that moved it dated it.
    pub(super) fn trash_date_of_email(&self, id: EmailId) -> Result<Option<DateTime<Utc>>> {
        let thread: Option<String> = self
            .connection
            .query_row(
                "SELECT jmap_thread_id FROM emails WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(match thread {
            Some(thread) => self
                .trash_date_of(&thread)?
                .as_deref()
                .and_then(parse_timestamp),
            None => None,
        })
    }

    /// When the thread `thread`, come in to the Trash as a message of `jmap_thread_id` on the
    /// server, went there, if the Trash's record says.
    pub(super) fn trash_date_of(&self, jmap_thread_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .prepare_cached("SELECT trashed_at FROM trash_dates WHERE jmap_thread_id = ?1")?
            .query_row([jmap_thread_id], |row| row.get(0))
            .optional()?)
    }

    /// Adds `address` to contact `id`, after their others.
    fn append_address(&self, id: ContactId, address: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO contact_addresses (address, contact_id, position)
             SELECT ?2, ?1, coalesce(max(position), -1) + 1 FROM contact_addresses
             WHERE contact_id = ?1",
            params![id, address],
        )?;
        Ok(())
    }

    /// Gives contact `id` the face a record has for them; one who has it here gets another.
    fn take_face(&self, id: ContactId, background: u16, shirt: u16) -> Result<()> {
        let holder: Option<ContactId> = self
            .connection
            .query_row(
                "SELECT id FROM contacts WHERE face_background = ?1 AND face_shirt = ?2",
                params![background, shirt],
                |row| row.get(0),
            )
            .optional()?;
        if holder == Some(id) {
            return Ok(());
        }
        if let Some(holder) = holder {
            self.connection.execute(
                "UPDATE contacts SET face_background = NULL, face_shirt = NULL WHERE id = ?1",
                [holder],
            )?;
        }
        self.connection.execute(
            "UPDATE contacts SET face_background = ?2, face_shirt = ?3 WHERE id = ?1",
            params![id, background, shirt],
        )?;
        if let Some(holder) = holder {
            self.give_face(holder)?;
        }
        Ok(())
    }

    // MARK: For looking at

    /// Every record as the server has it once it's written: its next revision if it has changes
    /// to write (`--records`), with the server's message for the last one.
    pub fn record_files(&self) -> Result<Vec<(RecordFile, Option<String>)>> {
        let database = self.setting(DATABASE_ID)?.unwrap_or_default();
        let mut files = Vec::new();
        for row in self.record_rows()? {
            let current = self.current_record(&row)?;
            let unchanged =
                row.jmap_id.is_some() && row.fields.as_deref() == Some(current.text().as_str());
            let revision = match unchanged {
                true => row.revision,
                false => row.revision.saturating_add(1),
            };
            let file = self.file_of(
                &row,
                revision,
                current.fields,
                &database,
                row.updated_at.unwrap_or_else(Utc::now),
            );
            files.push((file, row.jmap_id));
        }
        Ok(files)
    }
}

/// What applying a record did.
enum Applied {
    /// It's the record here now (a tombstone merged into the `uid` given).
    Kept(Option<String>),
    /// It lost to a record here under a lower `uid`: it's a tombstone merged into that one, to
    /// write.
    Lost,
}

fn tombstone_fields(row: &RecordRow) -> Value {
    json!({
        "merged_into": row.merged_into,
        "gone_at": row.gone_at.map(timestamp),
    })
}

#[cfg(test)]
impl Store {
    /// For a test of the sync without a server: every record as if it were written.
    pub fn records_on_the_server_already(&self) {
        self.connection
            .execute(
                "UPDATE records SET revision = 1, jmap_id = 'm-' || uid, changed = 0",
                [],
            )
            .unwrap();
    }

    /// The other way round: none of them written.
    pub fn no_records_on_the_server(&self) {
        self.connection
            .execute("UPDATE records SET revision = 0, jmap_id = NULL", [])
            .unwrap();
    }
}

#[cfg(test)]
mod tests;

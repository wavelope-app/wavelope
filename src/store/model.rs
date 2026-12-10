//! What the database holds, as the rest of the app sees it: messages (whole, or as a list shows
//! them), their attachments, senders, drafts, and mail coming in.

use std::fmt;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use rusqlite::ToSql;
use rusqlite::types::{FromSql, FromSqlResult, ToSqlOutput, ValueRef};

use super::Mailbox;
use crate::address::Address;
use crate::rich::TextFormat;
use crate::spelling::Language;

/// A message's id here (`emails.id`), never given to another once it's gone (AUTOINCREMENT):
/// changes for the server, undo, threads and replies name a message by it. Not the server's id
/// (`jmap_id`, Phase 5). It's written as its number (`email 12` in the log), `Debug` too.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EmailId(pub i64);

impl fmt::Display for EmailId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Debug for EmailId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl ToSql for EmailId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for EmailId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(EmailId)
    }
}

/// A list row: the message with only the start of its body.
#[derive(Clone, Debug, PartialEq)]
pub struct EmailSummary {
    pub id: EmailId,
    pub mailbox: Mailbox,
    /// In Get back to, the mailbox it's in too (`EmailState::also_in`).
    pub also_in: Option<Mailbox>,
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

pub(super) fn is_outgoing(mailbox: Mailbox, trashed_from: Option<Mailbox>) -> bool {
    mailbox.is_outgoing()
        || (mailbox == Mailbox::Trash && trashed_from.is_some_and(Mailbox::is_outgoing))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Email {
    pub id: EmailId,
    pub mailbox: Mailbox,
    /// In Get back to, the mailbox it's in too (`EmailState::also_in`).
    pub also_in: Option<Mailbox>,
    pub seen: bool,
    pub from: Address,
    pub reply_to: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    /// The plain text of what its sheet shows.
    pub body: String,
    /// It has an HTML part, as it came: the original's window shows it (`Store::html`, read only
    /// then: it can be large).
    pub has_html: bool,
    /// What its sheet shows, as `rich::to_html` writes it; `None`: its body, as text.
    pub rich: Option<String>,
    pub remote_images: usize,
    pub language: Option<Language>,
    pub received_at: DateTime<Utc>,
    pub in_reply_to: Option<EmailId>,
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
    pub email_id: EmailId,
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
    /// In Get back to, the mailbox it's in too: News, for news put there (it stays in News).
    /// `None` anywhere else (`Store::set_email_state` refuses it).
    pub also_in: Option<Mailbox>,
    pub seen: bool,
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
    pub in_reply_to: Option<EmailId>,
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

//! What the database holds, as the rest of the app sees it: messages (whole, or as a list shows
//! them) and the threads they're in, their attachments, senders, drafts, and mail coming in.

use std::fmt;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use rusqlite::ToSql;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, ValueRef};

use super::Mailbox;
use crate::address::Address;
use crate::rich::TextFormat;
use crate::spelling::Language;

/// An id of ours, an integer column: written as its number (`email 12` in the log), `Debug`
/// too.
macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub i64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                self.0.to_sql()
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                i64::column_result(value).map($name)
            }
        }
    };
}

id_type!(
    /// A message's id here (`emails.id`), never given to another once it's gone (AUTOINCREMENT):
    /// changes for the server, undo, threads and replies name a message by it. Not the server's
    /// id (`jmap_id`, Phase 6).
    EmailId
);

id_type!(
    /// A thread's id here (`threads.id`), never given to another (AUTOINCREMENT). Every message
    /// is in one; a message on its own is a thread of one. Not the server's (`threads.jmap_id`,
    /// Phase 6).
    ThreadId
);

/// The server's opaque Email id, distinct from both a local row and a Message-ID header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JmapEmailId(String);

impl std::str::FromStr for JmapEmailId {
    type Err = anyhow::Error;

    fn from_str(id: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(
            // RFC 8620 §1.2. IDs are case sensitive and never padded.
            (1..=255).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "invalid server email id"
        );
        Ok(Self(id.to_owned()))
    }
}

impl fmt::Display for JmapEmailId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl ToSql for JmapEmailId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for JmapEmailId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        value
            .as_str()?
            .parse()
            .map_err(|e: anyhow::Error| FromSqlError::Other(e.into()))
    }
}

/// What a message is to me: mail that came in, mine sent, or mine being written. Where it is
/// comes from its thread (`Role::mailbox_in`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Received,
    Sent,
    Draft,
}

impl Role {
    pub fn code(self) -> &'static str {
        match self {
            Role::Received => "received",
            Role::Sent => "sent",
            Role::Draft => "draft",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        [Role::Received, Role::Sent, Role::Draft]
            .into_iter()
            .find(|role| role.code() == code)
    }

    /// The mailbox a message is in, in a thread in `thread` (`None`: a thread with no mail that
    /// came in): mail that came in is where its thread is; mine is in Sent or Drafts, or in the
    /// Trash with its thread. As the server has it (Phase 6), and as a list of messages lists it.
    /// `rows::MAILBOX_OF` says the same in SQL.
    pub fn mailbox_in(self, thread: Option<Mailbox>) -> Mailbox {
        match (self, thread) {
            (Role::Received, thread) => thread.unwrap_or(Mailbox::Inbox),
            (_, Some(Mailbox::Trash)) => Mailbox::Trash,
            (Role::Sent, _) => Mailbox::Sent,
            (Role::Draft, _) => Mailbox::Drafts,
        }
    }
}

impl ToSql for Role {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.code().into())
    }
}

impl FromSql for Role {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let code = value.as_str()?;
        Role::from_code(code)
            .ok_or_else(|| FromSqlError::Other(format!("unknown role {code}").into()))
    }
}

/// A list row: the message with only the start of its body.
#[derive(Clone, Debug, PartialEq)]
pub struct EmailSummary {
    pub id: EmailId,
    pub thread_id: ThreadId,
    pub role: Role,
    /// The mailbox it's in, from its thread's (`Role::mailbox_in`).
    pub mailbox: Mailbox,
    /// Where its thread is (`ThreadState::mailbox`).
    pub thread_mailbox: Option<Mailbox>,
    pub seen: bool,
    pub from: Address,
    pub to: String,
    pub subject: String,
    pub preview: String,
    pub received_at: DateTime<Utc>,
    pub attachments: usize,
    /// Whether its sender is approved (always for mail without a sender, like drafts).
    pub sender_approved: bool,
    /// Its thread in the trash: where the thread was (`None`: in no drawer).
    pub trashed_from: Option<Mailbox>,
    /// How many messages its thread has (`Store::thread`): 1 for a message on its own.
    pub thread_size: usize,
    /// Whose picture its row has: the contact its sender's address is, or, mine, its first
    /// recipient's (`Store::with_recipients`), as Writings' lists show it (anywhere else mine is
    /// by me); none without one.
    pub contact: Option<ContactId>,
    /// Mine, not sent yet: its sending still queued for the server (`Unsent`).
    pub unsent: Option<Unsent>,
}

impl EmailSummary {
    /// Sent mail and drafts, in the trash too: listed by whom they're to.
    pub fn is_outgoing(&self) -> bool {
        self.role != Role::Received
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Email {
    pub id: EmailId,
    pub thread_id: ThreadId,
    pub role: Role,
    /// The mailbox it's in, from its thread's (`Role::mailbox_in`).
    pub mailbox: Mailbox,
    /// Where its thread is (`ThreadState::mailbox`).
    pub thread_mailbox: Option<Mailbox>,
    pub seen: bool,
    pub from: Address,
    pub reply_to: String,
    pub to: String,
    pub cc: String,
    /// Mine (a draft's, one sent): who else had it, unseen by the others.
    pub bcc: String,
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
    /// Its thread in the trash: where the thread was (`None`: in no drawer).
    pub trashed_from: Option<Mailbox>,
    /// The thread it was written in, while it's held out of it on a thread of its own (Spam
    /// and Blocked are about who sent a message: `Store::hold_out`).
    pub held_out_of: Option<ThreadId>,
    /// Mine, not sent yet: its sending still queued for the server (`Unsent`).
    pub unsent: Option<Unsent>,
}

/// A message of mine the server hasn't sent yet: sent here (`Store::send_draft`), its `send`
/// still in `pending_changes`. Only in a database that syncs (`Store::sync_account`): one that
/// doesn't never sends what's queued, and none of its mail is marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsent {
    /// Not tried yet, or tried without an answer (offline, say): it's sent as the sync can.
    Waiting,
    /// Not sent: the server refused it, or the token can't send. Why (`last_error`), and when
    /// it's tried again (`retry_at`; none: once the sync may, with another token).
    Refused {
        reason: String,
        retry_at: Option<DateTime<Utc>>,
    },
    /// Not sent, and not tried while its thread is in the Trash, where it can be deleted for
    /// good; out of it, it's tried again. Why the server refused it, if it did.
    Trashed { reason: Option<String> },
}

impl Unsent {
    /// What a list's row says of it, before the start of its text.
    pub fn short(&self) -> &'static str {
        match self {
            Unsent::Waiting => "Waiting to be sent",
            Unsent::Refused { .. } | Unsent::Trashed { .. } => "Not sent",
        }
    }

    /// Whether it warns: refused, which wants something done about it. One that only waits (a
    /// moment, as a rule: every message sent is, till the sync has sent it) says so quietly, as
    /// one in the Trash does, which isn't to be sent.
    pub fn warns(&self) -> bool {
        matches!(self, Unsent::Refused { .. })
    }

    /// What its sheet says of it where the time it was written is, at `now`: waiting, or not
    /// sent, why, and when it's tried again (the time here), or that it isn't, in the Trash.
    pub fn describe(&self, now: DateTime<Utc>) -> String {
        let (reason, retry_at) = match self {
            Unsent::Waiting => return self.short().to_string(),
            Unsent::Trashed { reason: None } => return "Not sent: it's in the Trash.".into(),
            Unsent::Trashed {
                reason: Some(reason),
            } => {
                let reason = reason.trim().trim_end_matches('.');
                return format!("Not sent: {reason}. Not tried again in the Trash.");
            }
            Unsent::Refused { reason, retry_at } => (reason, retry_at),
        };
        let reason = reason.trim().trim_end_matches('.');
        match retry_at {
            Some(at) if *at > now => format!(
                "Not sent: {reason}. Trying again at {}.",
                at.with_timezone(&chrono::Local).format("%H:%M")
            ),
            Some(_) => format!("Not sent: {reason}. Trying again."),
            None => format!("Not sent: {reason}."),
        }
    }
}

impl Email {
    /// Sent mail and drafts, in the trash too: from me, not someone to approve.
    pub fn is_outgoing(&self) -> bool {
        self.role != Role::Received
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

/// An address that has written, as its contact has it: the contact's name and flags (a contact's
/// are all its addresses'). A message's (`Store::sender_of`, through `emails.from_address_id`),
/// or an address's (`Store::sender`).
#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    /// The address's row (`contact_addresses.id`), which the mail that came from it names.
    pub address_id: AddressId,
    pub address: String,
    pub name: String,
    pub approved: bool,
    pub news: bool,
    /// Blocked: their mail goes to Blocked. (Never approved nor in the news meanwhile.)
    pub blocked: bool,
    /// A spammer: a new sender whose mail was marked spam (`Contact::spam`).
    pub spam: bool,
    pub first_seen_at: Option<DateTime<Utc>>,
    /// The contact the address is one of.
    pub contact_id: ContactId,
    /// It's mine: the address is one of Me's (`Contact::me`).
    pub me: bool,
}

id_type!(
    /// A contact's id here (`contacts.id`), never given to another (AUTOINCREMENT).
    ContactId
);

id_type!(
    /// An address's id here (`contact_addresses.id`): one contact's, the one its mail names
    /// (`emails.from_address_id`). Never given to another (AUTOINCREMENT).
    AddressId
);

/// Someone: everyone who has written (a contact each, as their mail first comes), and anyone
/// added by hand. What was a sender's is a contact's, for all of its addresses.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub id: ContactId,
    /// As they're called: the name their mail first came with, or as it was edited. Can be
    /// empty: then they go by their first address (`Contact::shown_name`).
    pub name: String,
    /// The company they're with, as it was written on them: empty, none.
    pub company: String,
    /// Its addresses, in the order they're put in (the editor's): never none.
    pub addresses: Vec<String>,
    pub approved: bool,
    /// Their mail goes to News, not Sort through.
    pub news: bool,
    pub blocked: bool,
    /// A spammer: a new sender whose mail was marked spam (`x` here, come in as spam, or moved to
    /// Junk by another app), in Spammers rather than New senders (`status`). Approving them,
    /// blocking them, making them a new sender again or their mail not spam (`q` in Spam) clears
    /// it.
    pub spam: bool,
    /// When their first message came (none: added by hand, and nothing from them yet).
    pub first_seen_at: Option<DateTime<Utc>>,
    /// It has a picture (`Store::contact_picture`).
    pub has_picture: bool,
    /// Me: who mail is sent as (`Store::identity`, its name and first address), first in
    /// Approved. Never a new sender, blocked, a spammer or in the news; their page is their card,
    /// with my signatures, and no mail.
    pub me: bool,
}

/// What a contact is to me: known (approved), a new sender (not approved yet: nothing remote of
/// theirs loads), blocked, or a spammer (a new sender whose mail was marked spam).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContactStatus {
    Known,
    New,
    Blocked,
    Spammer,
}

impl Contact {
    /// The first of their addresses: their name without one, their language's, and mine, the one
    /// mail is sent from.
    pub fn first_address(&self) -> &str {
        self.addresses.first().map_or("", String::as_str)
    }

    /// Their name, or with none their first address.
    pub fn shown_name(&self) -> &str {
        match self.name.trim() {
            "" => self.first_address(),
            name => name,
        }
    }

    pub fn status(&self) -> ContactStatus {
        if self.blocked {
            ContactStatus::Blocked
        } else if self.approved {
            ContactStatus::Known
        } else if self.spam {
            ContactStatus::Spammer
        } else {
            ContactStatus::New
        }
    }
}

/// A contact as it's edited (`Store::save_contact`): a new one (`id` is `None`), or one there is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactEdit {
    pub id: Option<ContactId>,
    pub name: String,
    pub company: String,
    /// Its addresses as typed, in their order (`contacts::clean_addresses` tidies them).
    pub addresses: Vec<String>,
    pub picture: PictureEdit,
    /// The language mail to them starts in, picked: a rule for each of their addresses
    /// (`Store::set_contact_language`). None: the rules stay as they are.
    pub language: Option<crate::spelling::Language>,
    /// Mine (`Contact::me`): my signature for each language, as written. Empty: as they are.
    pub signatures: Vec<(crate::spelling::Language, String)>,
}

/// What's done to a contact's picture as it's saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PictureEdit {
    /// It stays as it is.
    #[default]
    Keep,
    /// A new one, as it's kept (`contact_picture::cropped`: a PNG).
    Set(Vec<u8>),
    /// Taken off: none.
    Remove,
}

/// Whether a message's remote content (images, fonts and styles from the web, in its original:
/// `original.rs`) may load: `Store::remote_content`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteContent {
    Allowed,
    Blocked,
}

/// Where a thread is, every message of it with it: what an action changes and its undo puts
/// back. (Whether a message has been read is its own: `Store::set_seen`.) By default, in no
/// drawer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadState {
    /// A drawer: the Inbox's (Sort through, Get back to, the archive, Spam, Blocked, the Trash)
    /// or News's (the latest news, the news archive, Read later). Never Sent or Drafts, which
    /// list mine. `None`: no mail came in it (one I started, a draft's), so it's in no drawer
    /// (`Store::set_thread_state` refuses the others).
    pub mailbox: Option<Mailbox>,
    /// A snapshot for undo. A fresh move into Trash leaves this unset.
    pub trash: Option<TrashEntry>,
    /// In Blocked, where it goes back to as its sender is let in: Get back to, the archive or
    /// Spam, where it was as they were blocked (`Store::set_sender_blocked`); `None`, Sort
    /// through. Held out of someone else's thread (`held_out_of`), where that one was as they
    /// were blocked: put back, it stays where it is then (`Store::put_back`); `None`, mail that
    /// came in since, it goes where new mail takes it. `None` anywhere else.
    pub blocked_from: Option<Mailbox>,
    /// In Spam, where it goes back to as it's marked not spam (`q`): the drawer it was moved
    /// there from (`x`, `Mailbox::SPAM_FROM`); `None`, mail that came in as spam, which goes where
    /// new mail from its sender goes. `None` anywhere else.
    pub spam_from: Option<Mailbox>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrashEntry {
    pub from: Option<Mailbox>,
    pub at: DateTime<Utc>,
}

impl ThreadState {
    /// In `mailbox`, there alone.
    pub fn at(mailbox: Mailbox) -> Self {
        ThreadState {
            mailbox: Some(mailbox),
            trash: None,
            blocked_from: None,
            spam_from: None,
        }
    }
}

/// A message whose mailbox changed as its thread moved (`Store::set_thread_state`): what the
/// server is told, and the log says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    pub id: EmailId,
    pub from: Mailbox,
    pub to: Mailbox,
}

/// A sender's messages held out of a thread (`of`), where someone else's mail is, on a thread of
/// their own (`held`): `Store::hold_out`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldOut {
    pub held: ThreadId,
    pub of: ThreadId,
    pub emails: Vec<EmailId>,
}

/// Messages held out (`held`, which was at `state`) put back in the thread they were written in
/// (`into`, which was at `before`, and is at `to` now): `Store::put_back`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutBack {
    pub held: ThreadId,
    pub state: ThreadState,
    pub into: ThreadId,
    pub before: ThreadState,
    pub to: Option<Mailbox>,
    pub emails: Vec<EmailId>,
}

/// What blocking a sender, or letting them in again, did to a thread, with what it was before
/// (for an undo): `Store::set_sender_blocked`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refiled {
    /// A thread of theirs (`Store::threads_of`) moved, from where it was.
    Moved(ThreadId, ThreadState),
    /// Their messages held out of someone else's thread.
    HeldOut(HeldOut),
    /// Their messages held out put back in their thread.
    PutBack(PutBack),
}

/// Which threads in the Trash `Store::destroy_trash` deletes for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purge {
    /// All of them: the Trash emptied ("Permanently delete all").
    All,
    /// Those that went there before then (`TRASH_DAYS` ago, as the Trash keeps them).
    Before(DateTime<Utc>),
    /// This one, if it's there ("Permanently delete this thread").
    Thread(ThreadId),
}

/// What emptying Spam would do (`Store::spam_to_destroy`): how many messages that came in go for
/// good, and how many stay, in threads that came there, or had a message come in, since then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpamCount {
    pub doomed: usize,
    pub kept: usize,
}

/// A message being written. The signature isn't part of the body: it's added when it's sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    /// What's written, as text (`Rich::to_text`): searched, and what a list shows.
    pub body: String,
    /// What's written, as rich text (`Rich::to_json`). None: `body` is all of it.
    pub rich: Option<String>,
    pub language: Language,
    pub in_reply_to: Option<EmailId>,
}

/// A draft deleted for good (`Store::delete_draft`), as it was: what an undo puts back
/// (`Store::restore_draft`), under its own id, in its own thread.
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedDraft {
    pub(super) email: Email,
    pub(super) html: Option<String>,
    pub(super) preview: Option<String>,
    pub(super) message_id: Option<String>,
    pub(super) references: String,
    pub(super) jmap_id: Option<JmapEmailId>,
    pub(super) server_mailboxes: Option<String>,
    pub(super) keywords: Option<String>,
    pub(super) pending: Vec<super::Change>,
}

impl DeletedDraft {
    /// The message it was, and is again once it's put back.
    pub fn id(&self) -> EmailId {
        self.email.id
    }
}

/// A message coming in (sample mail now, the server's in Phase 6).
pub struct Incoming<'a> {
    pub jmap_id: Option<JmapEmailId>,
    pub bcc: &'a str,
    /// Where it goes on its own: Sent and Drafts are mine; a blocked sender's or a news sender's
    /// mail goes to Blocked or News instead of the inbox.
    pub mailbox: Mailbox,
    /// The thread it was written in, if it's here (`None`: a thread of its own).
    pub thread: Option<ThreadId>,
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

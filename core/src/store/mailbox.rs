//! The mailboxes a message can be in, as the database names them.

use rusqlite::ToSql;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, ValueRef};

use crate::spelling::Language;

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
    /// News's archive: newsletters done with (`a` in News).
    NewsArchive,
    /// Read later: newsletters to come back to, out of the latest news (`d` in News).
    ReadLater,
}

impl Mailbox {
    /// Where a blocked sender's mail is taken from, to Blocked: every drawer, the Inbox's and
    /// News's, but the Trash (`Store::set_sender_blocked`; their mail coming in,
    /// `Store::insert_incoming`).
    pub const BLOCKED_FROM: [Mailbox; 7] = [
        Mailbox::Inbox,
        Mailbox::News,
        Mailbox::Later,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::NewsArchive,
        Mailbox::ReadLater,
    ];

    /// Where a thread taken to Blocked goes back to as its sender is let in, if it was there
    /// (`ThreadState::blocked_from`): anywhere else, Sort through.
    pub const GOES_BACK_TO: [Mailbox; 5] = [
        Mailbox::Later,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::NewsArchive,
        Mailbox::ReadLater,
    ];

    /// Where a thread moved to Spam goes back to as it's marked not spam, if it was there
    /// (`ThreadState::spam_from`): every drawer but Spam, Blocked and the Trash. From anywhere
    /// else (mail that came in as spam, or the Trash), where new mail from its sender goes.
    pub const SPAM_FROM: [Mailbox; 6] = [
        Mailbox::Inbox,
        Mailbox::News,
        Mailbox::Later,
        Mailbox::Archive,
        Mailbox::NewsArchive,
        Mailbox::ReadLater,
    ];

    /// Every mailbox.
    pub const ALL: [Mailbox; 11] = [
        Mailbox::Inbox,
        Mailbox::Sent,
        Mailbox::News,
        Mailbox::Archive,
        Mailbox::Junk,
        Mailbox::Drafts,
        Mailbox::Trash,
        Mailbox::Blocked,
        Mailbox::Later,
        Mailbox::NewsArchive,
        Mailbox::ReadLater,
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
            Mailbox::NewsArchive => "news_archive",
            Mailbox::ReadLater => "read_later",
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
            Mailbox::NewsArchive => "News archive",
            Mailbox::ReadLater => "Read later",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mailbox| mailbox.code() == code)
    }

    /// One of News's drawers: the news archive, the latest news (News itself) or Read later.
    pub fn is_news(self) -> bool {
        matches!(
            self,
            Mailbox::NewsArchive | Mailbox::News | Mailbox::ReadLater
        )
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

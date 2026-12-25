//! The sync's side of the store (Phase 6, `sync.rs`): the account it syncs with and how far it has
//! got (`sync_state`), which server mailbox each of ours is (`mailboxes.jmap_id`), messages
//! brought in from the server or brought up to date with it, messages the server deleted, and the
//! changes for the server (`pending_changes`), taken in turn, acknowledged or tried again later.
//!
//! The server is where mail comes from; this database is where it's sorted. A message comes in
//! as any other (`insert_incoming`: its sender a contact, filed as their mail is, its thread taken
//! along), the server's thread found by its id. A move made elsewhere moves its thread here only
//! when it's the thread's newest message that came in (that one says where a thread is); an older
//! one is put back with its thread, and a thread in Blocked stays there, as a blocked sender's mail
//! does. A message changed here and not yet told to the server keeps what was done here: the
//! server's read state or mailbox for it waits until the change has been sent.

use std::collections::{HashMap, HashSet};

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};

use super::{
    Change, EmailId, Incoming, JmapEmailId, Mailbox, Role, Store, ThreadId, ThreadState,
    TrashEntry, parse_timestamp, timestamp,
};
use crate::address::{self, Address};
use crate::headers;
use crate::rich::TextFormat;

/// Whether the change `p` (a row of `pending_changes`) is a message's sending held while its
/// thread is in the Trash: not tried from there, nor waited for, and it can be deleted for good
/// (`Store::destroy_trash`). Out of the Trash (⌘Z, `s`, a reply), it's tried again.
const HELD: &str = "(p.change = 'send' AND EXISTS (SELECT 1 FROM emails e
     JOIN threads t ON t.id = e.thread_id WHERE e.id = p.email_id AND t.mailbox IS 'trash'))";

/// `Store::without_headers`: on every sync, so by the index of the few there are.
pub(super) const WITHOUT_HEADERS: &str = "SELECT e.id, e.jmap_id
     FROM emails e INDEXED BY emails_without_headers
     LEFT JOIN contact_addresses a ON a.id = e.from_address_id
     LEFT JOIN contacts c ON c.id = a.contact_id
     WHERE e.jmap_id IS NOT NULL AND e.headers IS NULL
     ORDER BY coalesce(c.me, 0) DESC, e.received_at DESC, e.id DESC LIMIT ?1";

/// The account a database syncs with: one, for good (another needs another database).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncAccount {
    /// The server's address, as given: `https://api.fastmail.com`.
    pub server: String,
    /// Who signs in: the token's in the Keychain under it.
    pub username: String,
}

impl SyncAccount {
    /// As it's kept: the server without spaces or a slash at the end, the username trimmed.
    pub fn new(server: &str, username: &str) -> Self {
        Self {
            server: server.trim().trim_end_matches('/').to_owned(),
            username: username.trim().to_owned(),
        }
    }
}

/// What's in a database that connecting another account replaces (`Store::replace_account`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MailHere {
    pub messages: usize,
    /// Everyone but me.
    pub contacts: usize,
    /// Changes not sent to the server yet.
    pub pending: usize,
}

impl MailHere {
    pub fn is_empty(&self) -> bool {
        self.messages == 0 && self.pending == 0
    }
}

/// A message as the server has it, to bring in (`Store::import_server_email`).
#[derive(Clone, Debug)]
pub struct ServerEmail {
    pub jmap_id: JmapEmailId,
    /// Its thread on the server.
    pub thread: String,
    /// The raw message's blob.
    pub blob_id: Option<String>,
    /// The ids of the server's mailboxes it's in.
    pub mailboxes: Vec<String>,
    pub keywords: Vec<String>,
    pub from: Address,
    pub reply_to: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub format: TextFormat,
    pub remote_images: usize,
    pub received_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    /// Its Message-ID, `<…@…>`.
    pub message_id: Option<String>,
    /// What it answers (In-Reply-To), `<…@…>`.
    pub in_reply_to: Option<String>,
    /// Its References, `<…> <…>`.
    pub references: String,
    pub attachments: Vec<ServerAttachment>,
    /// Its header section, as the server gave it (`headers.rs`).
    pub headers: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerAttachment {
    pub blob_id: String,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    /// An inline image's content id, which its HTML refers to as `cid:`.
    pub content_id: Option<String>,
}

/// What became of a message the server has (`Store::import_server_email`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Imported {
    /// New here.
    Added(EmailId),
    /// It was here: its read state and place brought up to date.
    Updated(EmailId),
    /// Mine, written here: the server's copy is it (found by its Message-ID).
    Adopted(EmailId),
    /// Deleted here, and the server's not told yet: left out.
    Skipped,
}

/// A change for the server, as the sync takes it (`Store::due_changes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// Its row: what's acknowledged.
    pub id: i64,
    pub email: EmailId,
    pub change: Change,
    pub attempts: u32,
}

/// What the server has of a message of ours (`Store::server_copy`): what a change to it is made
/// from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerCopy {
    pub role: Role,
    /// Where it is here (`Role::mailbox_in`).
    pub mailbox: Mailbox,
    pub seen: bool,
    /// None: the server doesn't have it (written here, not sent yet).
    pub jmap_id: Option<JmapEmailId>,
    pub mailboxes: Vec<String>,
    pub keywords: Vec<String>,
}

/// A draft or a message sent, whole, to write to the server (`Store::outgoing`).
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub role: Role,
    pub mailbox: Mailbox,
    pub from: Address,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub html: Option<String>,
    pub at: DateTime<Utc>,
    pub message_id: String,
    /// The Message-ID of what it answers, if it's here.
    pub in_reply_to: Option<String>,
    pub references: String,
    /// The server's copy so far (a draft's last revision), to replace.
    pub jmap_id: Option<JmapEmailId>,
    /// The server's copy of what it answers: answered (`$answered`) once it's sent.
    pub answers: Option<JmapEmailId>,
    /// Its attachments: its files, and the inline images its text shows.
    pub attachments: Vec<super::Attachment>,
    /// The content ids its HTML refers to (`cid:`): those of its attachments are inline parts.
    pub inline: HashSet<String>,
}

/// Our mailboxes in the order a message in several of them is placed: where it is from the
/// server's mailboxes (`place_on_server`). Sent and Drafts come before this, the archive after it.
const PLACES: [Mailbox; 8] = [
    Mailbox::Trash,
    Mailbox::Junk,
    Mailbox::Blocked,
    Mailbox::Inbox,
    Mailbox::Later,
    Mailbox::News,
    Mailbox::ReadLater,
    Mailbox::NewsArchive,
];

/// Space-separated, as `server_mailboxes` and `keywords` keep them.
fn joined(list: &[String]) -> String {
    list.join(" ")
}

fn split(text: Option<String>) -> Vec<String> {
    text.map(|text| {
        text.split(' ')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    })
    .unwrap_or_default()
}

/// What a message is and where, from what the server says: a draft (`$draft`, or in Drafts),
/// mine sent (in Sent), or mail that came in; in the Trash if it's there, else in Drafts or Sent,
/// or for mail that came in the first of our mailboxes it's in (`PLACES`), the archive if it's
/// only in the server's others (a folder of its own: left alone until it's sorted here).
pub fn place_on_server(
    map: &HashMap<String, Mailbox>,
    mailboxes: &[String],
    keywords: &[String],
) -> (Role, Mailbox) {
    let ours: Vec<Mailbox> = mailboxes
        .iter()
        .filter_map(|id| map.get(id).copied())
        .collect();
    let role =
        if keywords.iter().any(|keyword| keyword == "$draft") || ours.contains(&Mailbox::Drafts) {
            Role::Draft
        } else if ours.contains(&Mailbox::Sent) {
            Role::Sent
        } else {
            Role::Received
        };
    let place = match role {
        _ if ours.contains(&Mailbox::Trash) => Mailbox::Trash,
        Role::Draft => Mailbox::Drafts,
        Role::Sent => Mailbox::Sent,
        Role::Received => PLACES
            .into_iter()
            .find(|place| ours.contains(place))
            .unwrap_or(Mailbox::Archive),
    };
    (role, place)
}

/// Where a thread in the Trash, Blocked or Spam was before (`ThreadState`): kept on the server
/// in keywords on its messages (doc/remote-sync.md), one for each drawer it can have come from
/// (`wavelope_trashed_from_archive`), so a database that's new to them, another Mac's or this
/// one's started over, knows where it goes back to. They go wherever the messages go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Trashed,
    Blocked,
    Spam,
}

impl Origin {
    const ALL: [Origin; 3] = [Origin::Trashed, Origin::Blocked, Origin::Spam];
    /// What every such keyword starts with.
    pub const PREFIX: &str = "wavelope_";
    /// What they started with while the app was Waterway: still read, and taken off as any other.
    const EARLIER_PREFIX: &str = "waterway_";

    fn code(self) -> &'static str {
        match self {
            Origin::Trashed => "trashed",
            Origin::Blocked => "blocked",
            Origin::Spam => "spam",
        }
    }

    /// The keyword saying a thread came here from `mailbox`.
    pub fn keyword(self, mailbox: Mailbox) -> String {
        format!("{}{}_from_{}", Self::PREFIX, self.code(), mailbox.code())
    }

    /// Where `keywords` say a thread came here from, if they do.
    pub fn in_keywords(self, keywords: &[String]) -> Option<Mailbox> {
        [Self::PREFIX, Self::EARLIER_PREFIX]
            .into_iter()
            .find_map(|prefix| {
                let prefix = format!("{prefix}{}_from_", self.code());
                keywords.iter().find_map(|keyword| {
                    let code = keyword.to_ascii_lowercase();
                    Mailbox::from_code(code.strip_prefix(&prefix)?)
                })
            })
    }

    /// The keywords a message of a thread that's as `state` is has: where it came from, as far as
    /// it's somewhere it goes back from.
    pub fn keywords(state: &ThreadState) -> Vec<String> {
        let mut keywords = Vec::new();
        if let Some(from) = state.trash.and_then(|trash| trash.from) {
            keywords.push(Origin::Trashed.keyword(from));
        }
        if let Some(from) = state.blocked_from {
            keywords.push(Origin::Blocked.keyword(from));
        }
        if let Some(from) = state.spam_from {
            keywords.push(Origin::Spam.keyword(from));
        }
        keywords
    }

    /// Whether `keyword` is one of these.
    pub fn is_one(keyword: &str) -> bool {
        let keyword = keyword.to_ascii_lowercase();
        Self::ALL.into_iter().any(|origin| {
            [Self::PREFIX, Self::EARLIER_PREFIX]
                .iter()
                .any(|prefix| keyword.starts_with(&format!("{prefix}{}_from_", origin.code())))
        })
    }
}

/// How many remote images an HTML part asks for: `<img>`s whose source is on the web.
pub fn remote_images(html: &str) -> usize {
    let lower = html.to_ascii_lowercase();
    lower
        .split("<img")
        .skip(1)
        .filter(|tag| {
            let tag = tag.split('>').next().unwrap_or_default();
            ["src=\"http", "src='http", "src=http"]
                .iter()
                .any(|source| tag.contains(source))
        })
        .count()
}

impl Store {
    // MARK: The account

    pub fn sync_value(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .prepare_cached("SELECT value FROM sync_state WHERE key = ?1")?
            .query_row([key], |row| row.get(0))
            .optional()?)
    }

    pub fn delete_sync_value(&self, key: &str) -> Result<()> {
        self.connection
            .prepare_cached("DELETE FROM sync_state WHERE key = ?1")?
            .execute([key])?;
        Ok(())
    }

    pub fn set_sync_value(&self, key: &str, value: &str) -> Result<()> {
        self.connection
            .prepare_cached(
                "INSERT INTO sync_state (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )?
            .execute(params![key, value])?;
        Ok(())
    }

    /// The account this database syncs with, if it does.
    pub fn sync_account(&self) -> Result<Option<SyncAccount>> {
        Ok(self
            .sync_value("server")?
            .zip(self.sync_value("username")?)
            .map(|(server, username)| SyncAccount { server, username }))
    }

    /// Makes this database sync with `account`. One that syncs with another already is
    /// refused: its messages are that account's (their ids are its server's).
    pub fn set_sync_account(&self, account: &SyncAccount) -> Result<()> {
        let account = SyncAccount::new(&account.server, &account.username);
        crate::jmap::validate_server(&account.server)?;
        anyhow::ensure!(!account.username.is_empty(), "missing JMAP username");
        self.in_transaction(|store| {
            if let Some(current) = store.sync_account()? {
                anyhow::ensure!(
                    current == account,
                    "this database syncs with {} at {}: use another one (--db)",
                    current.username,
                    current.server
                );
                return Ok(());
            }
            anyhow::ensure!(
                store.is_empty()? && store.pending_count()? == 0,
                "this database has mail of its own or pending changes: syncing needs a new one (--db)"
            );
            store.set_sync_value("server", &account.server)?;
            store.set_sync_value("username", &account.username)
        })
    }

    /// What connecting another account would replace (`replace_account`).
    pub fn mail_here(&self) -> Result<MailHere> {
        let count = |sql: &str| -> Result<usize> {
            Ok(self
                .connection
                .query_row(sql, [], |row| row.get::<_, i64>(0))? as usize)
        };
        Ok(MailHere {
            messages: count("SELECT count(*) FROM emails")?,
            contacts: count("SELECT count(*) FROM contacts WHERE NOT me")?,
            pending: self.pending_count()?,
        })
    }

    /// Makes this database sync with `account` in place of its mail, whatever it had: the sample
    /// mail, a file's, or another account's. The messages, their threads and attachments, the
    /// contacts but me (my addresses stay mine), the changes not sent yet, how far the last
    /// account's sync had got and which of its server's mailboxes were ours all go. My card, my
    /// signatures, the language rules, the spellchecker's words and the settings stay, their
    /// records never written (`records.rs`): the account's own, if it has them, are taken. No id
    /// is given again (AUTOINCREMENT). The sync writes too: stop it first (`sync::stop`).
    pub fn replace_account(&self, account: &SyncAccount) -> Result<()> {
        self.in_transaction(|store| {
            store.connection.execute_batch(
                "DELETE FROM pending_changes;
                 DELETE FROM attachments;
                 DELETE FROM emails;
                 DELETE FROM threads;
                 DELETE FROM mock_blobs;
                 DELETE FROM contact_addresses
                 WHERE contact_id NOT IN (SELECT id FROM contacts WHERE me);
                 DELETE FROM contacts WHERE NOT me;
                 DELETE FROM sync_state;
                 DELETE FROM cards;
                 UPDATE mailboxes SET jmap_id = NULL;
                 DELETE FROM records WHERE kind = 'tombstone' OR (kind = 'contact' AND
                     contact_id NOT IN (SELECT id FROM contacts));
                 UPDATE records SET revision = 0, jmap_id = NULL, updated_at = NULL,
                     fields = NULL, picture = NULL, changed = 1, merged_into = NULL,
                     gone_at = NULL;
                 DELETE FROM stale_records;
                 DELETE FROM trash_dates;",
            )?;
            store.set_sync_account(account)
        })
    }

    // MARK: Mailboxes

    /// Which of the server's mailboxes is which of ours: by their ids there.
    #[cfg(test)]
    pub fn server_mailboxes(&self) -> Result<HashMap<String, Mailbox>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT jmap_id, role FROM mailboxes WHERE jmap_id IS NOT NULL")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sets which of the server's mailboxes each of ours is (`None`: it has none for it).
    pub fn set_server_mailboxes(&self, map: &HashMap<Mailbox, String>) -> Result<()> {
        self.in_transaction(|store| {
            store
                .connection
                .execute("UPDATE mailboxes SET jmap_id = NULL", [])?;
            for (mailbox, id) in map {
                store.connection.execute(
                    "UPDATE mailboxes SET jmap_id = ?2 WHERE role = ?1",
                    params![mailbox, id],
                )?;
            }
            Ok(())
        })
    }

    // MARK: Mail from the server

    /// The message the server has as `jmap_id`, if it's here.
    pub fn email_by_jmap_id(&self, jmap_id: &JmapEmailId) -> Result<Option<EmailId>> {
        Ok(self
            .connection
            .prepare_cached("SELECT id FROM emails WHERE jmap_id = ?1")?
            .query_row([jmap_id], |row| row.get(0))
            .optional()?)
    }

    /// The thread here for the server's `thread`: the one that's its, or the one its messages
    /// here are in (not a draft's, or one held out of another: those are threads of their own).
    /// One in the Trash only if there's no other: a message deleted alone is a thread of its own.
    fn local_thread_for(&self, thread: &str) -> Result<Option<ThreadId>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT t.id FROM threads t
                 WHERE t.id IN (
                     SELECT id FROM threads WHERE jmap_id = ?1
                     UNION ALL
                     SELECT e.thread_id FROM emails e JOIN threads h ON h.id = e.thread_id
                     WHERE e.jmap_thread_id = ?1 AND e.role <> 'draft' AND h.held_out_of IS NULL
                       AND NOT EXISTS (SELECT 1 FROM emails d
                                       WHERE d.thread_id = h.id AND d.role = 'draft'))
                 ORDER BY t.mailbox IS 'trash', t.jmap_id IS NOT ?1, t.id LIMIT 1",
            )?
            .query_row([thread], |row| row.get(0))
            .optional()?)
    }

    /// Whether `thread` is in the Trash and stays there as a message the server has elsewhere
    /// comes in to it: mine, or mail older than what came in it. Joining it would take that
    /// message to the Trash with it, on the server too, so it doesn't.
    fn stays_in_trash(&self, thread: ThreadId, role: Role, at: DateTime<Utc>) -> Result<bool> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM threads WHERE id = ?1 AND mailbox = 'trash')
                    AND (?2 = 'sent'
                         OR EXISTS (SELECT 1 FROM emails WHERE thread_id = ?1
                                      AND role = 'received' AND received_at > ?3))",
            )?
            .query_row(params![thread, role, timestamp(at)], |row| row.get(0))?)
    }

    /// `thread` is the server's `jmap_id` from now on, unless it's another's already, held out of
    /// one, or another here is that one. One in the Trash gives it up to one that isn't.
    fn name_thread(&self, thread: ThreadId, jmap_id: &str) -> Result<()> {
        self.connection
            .prepare_cached(
                "UPDATE threads SET jmap_id = NULL
                 WHERE jmap_id = ?2 AND id <> ?1 AND mailbox = 'trash'
                   AND EXISTS (SELECT 1 FROM threads t WHERE t.id = ?1 AND t.jmap_id IS NULL
                                 AND t.held_out_of IS NULL AND t.mailbox IS NOT 'trash')",
            )?
            .execute(params![thread, jmap_id])?;
        self.connection
            .prepare_cached(
                "UPDATE threads SET jmap_id = ?2
                 WHERE id = ?1 AND jmap_id IS NULL AND held_out_of IS NULL
                   AND NOT EXISTS (SELECT 1 FROM threads WHERE jmap_id = ?2)",
            )?
            .execute(params![thread, jmap_id])?;
        Ok(())
    }

    /// Brings in a message the server has: new here, it comes in as mail does
    /// (`insert_incoming`), in its server thread's thread here; here already, its read state and
    /// place are brought up to date (`update_from_server`). Mine written here and sent, or a draft
    /// of mine, is found by its Message-ID (after a send that timed out) and becomes the server's
    /// copy. One deleted here, with the server not told yet, is left out. `map` is
    /// `server_mailboxes`. In one transaction.
    pub fn import_server_email(
        &self,
        map: &HashMap<String, Mailbox>,
        email: &ServerEmail,
    ) -> Result<Imported> {
        self.in_transaction(|store| store.import_server_email_now(map, email))
    }

    fn import_server_email_now(
        &self,
        map: &HashMap<String, Mailbox>,
        email: &ServerEmail,
    ) -> Result<Imported> {
        if let Some(id) = self.email_by_jmap_id(&email.jmap_id)? {
            self.update_from_server(map, id, &email.mailboxes, &email.keywords)?;
            self.set_headers(id, &email.headers)?;
            return Ok(Imported::Updated(id));
        }
        if self.pending_destroy(&email.jmap_id)? {
            return Ok(Imported::Skipped);
        }
        let (role, place) = place_on_server(map, &email.mailboxes, &email.keywords);
        // A draft in the Trash: deleted elsewhere (drafts here are deleted for good).
        if role == Role::Draft && place == Mailbox::Trash {
            return Ok(Imported::Skipped);
        }
        let mailbox = match role {
            Role::Sent => Mailbox::Sent,
            _ => place,
        };
        if let Some((id, here)) = self.written_here(email, role)? {
            self.adopt_server_copy(id, &email.jmap_id, &email.mailboxes, &email.keywords)?;
            self.connection.execute(
                "UPDATE emails SET jmap_thread_id = ?2, blob_id = ?3, headers = ?4 WHERE id = ?1",
                params![id, email.thread, email.blob_id, email.headers],
            )?;
            if here == Role::Sent {
                self.adopt_thread(id, &email.thread)?;
            }
            return Ok(Imported::Adopted(id));
        }
        let thread = match role {
            Role::Draft => None,
            _ => match self.local_thread_for(&email.thread)? {
                Some(thread)
                    if place != Mailbox::Trash
                        && self.stays_in_trash(thread, role, email.received_at)? =>
                {
                    None
                }
                thread => thread,
            },
        };
        let sender_was_known = self.contact_of(&email.from.email)?.is_some();
        let id = self.insert_incoming_now(&Incoming {
            jmap_id: Some(email.jmap_id.clone()),
            bcc: &email.bcc,
            mailbox,
            thread,
            seen: email.keywords.iter().any(|keyword| keyword == "$seen"),
            from: email.from.clone(),
            reply_to: &email.reply_to,
            to: &email.to,
            cc: &email.cc,
            subject: &email.subject,
            text: &email.text,
            html: &email.html,
            format: email.format,
            remote_images: email.remote_images,
            received_at: email.received_at,
            message_id: email.message_id.as_deref(),
            references: &email.references,
        })?;
        self.connection.execute(
            "UPDATE emails SET jmap_thread_id = ?2, server_mailboxes = ?3, keywords = ?4,
                 blob_id = ?5, sent_at = ?6, headers = ?7
             WHERE id = ?1",
            params![
                id,
                email.thread,
                joined(&email.mailboxes),
                joined(&email.keywords),
                email.blob_id,
                email.sent_at.map(timestamp),
                email.headers,
            ],
        )?;
        if role == Role::Draft {
            // A reply written elsewhere answers the message here it answers there.
            if let Some(original) = &email.in_reply_to {
                self.connection.execute(
                    "UPDATE emails SET in_reply_to =
                         (SELECT o.id FROM emails o WHERE o.message_id = ?2 AND o.role <> 'draft'
                          ORDER BY o.id LIMIT 1)
                     WHERE id = ?1",
                    params![id, original],
                )?;
            }
        } else {
            // The thread here is the server's, unless it's someone's held out of it.
            let thread = self.thread_of(id)?.context("the message is gone")?;
            self.name_thread(thread, &email.thread)?;
        }
        for attachment in &email.attachments {
            let attachment_id = self.add_attachment(
                id,
                &attachment.name,
                &attachment.mime_type,
                attachment.size,
                Some(&attachment.blob_id),
            )?;
            if let Some(content_id) = &attachment.content_id {
                self.set_content_id(attachment_id, content_id)?;
            }
        }
        match role {
            Role::Sent => {
                let lists = [email.to.as_str(), email.cc.as_str(), email.bcc.as_str()];
                self.approve_correspondents(&lists)?;
                // Mine deleted elsewhere: a thread of only mine goes to the Trash with it.
                let thread = self.thread_of(id)?.context("the message is gone")?;
                let state = self.thread_state(thread)?.context("the thread is gone")?;
                if place == Mailbox::Trash && state.mailbox.is_none() {
                    let trash = ThreadState {
                        trash: Some(TrashEntry {
                            from: None,
                            at: Utc::now(),
                        }),
                        ..ThreadState::at(Mailbox::Trash)
                    };
                    self.set_thread_state_except(thread, trash, Some(id))?;
                } else if place == Mailbox::Trash && state.mailbox != Some(Mailbox::Trash) {
                    // In a thread with others' mail, it's put back in Sent (`reconcile`).
                    self.record_change(id, Change::Mailbox(Mailbox::Sent))?;
                }
            }
            Role::Received if !sender_was_known && self.wrote_to(&email.from.email)? => {
                self.approve_correspondents(&[email.from.email.as_str()])?;
            }
            _ => {}
        }
        self.restore_origin(id, place, email)?;
        Ok(Imported::Added(id))
    }

    /// The message of mine here, and what it is, that the server's `email` (a `role` there) is a
    /// copy of, by its Message-ID: one the server isn't known to have, or one whose saving or
    /// sending was tried and the answer lost. That one may have its last draft's copy still, and
    /// what was sent may be anywhere by now, or made and not sent yet. Mine that came to me too
    /// is mail, not the copy sent.
    fn written_here(&self, email: &ServerEmail, role: Role) -> Result<Option<(EmailId, Role)>> {
        let Some(message_id) = &email.message_id else {
            return Ok(None);
        };
        let names = headers::fields(&email.headers).map(|(name, _)| name);
        if role == Role::Received && headers::delivered(names) {
            return Ok(None);
        }
        Ok(self
            .connection
            .prepare_cached(
                "SELECT e.id, e.role FROM emails e
                 WHERE e.message_id = ?1 AND e.role <> 'received'
                   AND ((e.role = ?2 AND e.jmap_id IS NULL)
                        OR EXISTS (SELECT 1 FROM pending_changes p
                                   WHERE p.email_id = e.id AND p.attempts > 0
                                     AND ((p.change = 'send' AND e.role = 'sent')
                                          OR (p.change = 'draft' AND e.role = 'draft'
                                              AND ?2 = 'draft'))))
                 ORDER BY e.id LIMIT 1",
            )?
            .query_row(params![message_id, role], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?)
    }

    /// Message `id`, new here, in its thread in the Trash, Blocked or Spam as it is on the server
    /// (`place`): where the thread goes back to is where its keywords say (`Origin`), and in
    /// the Trash, when it went there where the Trash's record says (`records.rs`), not now.
    fn restore_origin(&self, id: EmailId, place: Mailbox, email: &ServerEmail) -> Result<()> {
        let thread = self.thread_of(id)?.context("the message is gone")?;
        let state = self.thread_state(thread)?.context("the thread is gone")?;
        if state.mailbox != Some(place) {
            return Ok(());
        }
        let column = match place {
            Mailbox::Trash => "trashed_from",
            Mailbox::Blocked => "blocked_from",
            Mailbox::Junk => "spam_from",
            _ => return Ok(()),
        };
        let origin = match place {
            Mailbox::Trash => Origin::Trashed,
            Mailbox::Blocked => Origin::Blocked,
            _ => Origin::Spam,
        };
        if let Some(from) = origin.in_keywords(&email.keywords) {
            self.connection.execute(
                &format!("UPDATE threads SET {column} = ?2 WHERE id = ?1"),
                params![thread, from],
            )?;
        }
        if place == Mailbox::Trash
            && let Some(at) = self.trash_date_of(&email.thread)?
        {
            self.connection.execute(
                "UPDATE threads SET trashed_at = ?2 WHERE id = ?1",
                params![thread, at],
            )?;
        }
        Ok(())
    }

    /// Message `id`, mine sent from here, is in the server's `thread`: its thread here is that
    /// one, or, if another thread here is the server's already, it joins that one (a thread of
    /// only mine merged into it; one with mail from others stays as it is). Not one in the Trash,
    /// which would take mine there with it.
    fn adopt_thread(&self, id: EmailId, thread: &str) -> Result<()> {
        let here = self.thread_of(id)?.context("the message is gone")?;
        match self.local_thread_for(thread)? {
            Some(theirs)
                if theirs != here && (self.in_trash(here)? || !self.in_trash(theirs)?) =>
            {
                let others: bool = self.connection.query_row(
                    "SELECT EXISTS (SELECT 1 FROM emails WHERE thread_id = ?1 AND role <> 'sent')",
                    [here],
                    |row| row.get(0),
                )?;
                if !others {
                    let mine = self.thread_email_ids(here)?;
                    self.move_emails(&mine, theirs)?;
                }
            }
            _ => self.name_thread(here, thread)?,
        }
        Ok(())
    }

    fn in_trash(&self, thread: ThreadId) -> Result<bool> {
        Ok((self.thread_state(thread)?).is_some_and(|state| state.mailbox == Some(Mailbox::Trash)))
    }

    /// Message `id`, mine sent from here, is in the server's `thread` there, as the server said
    /// as it was sent, or when asked after (`sent_without_server_thread`): kept, and its thread
    /// here is that one (`adopt_thread`), so a reply to it comes in to it. A thread of only mine
    /// whose reply came in first, to a thread of its own, joins the reply's.
    pub fn set_server_thread(&self, id: EmailId, thread: &str) -> Result<()> {
        self.in_transaction(|store| {
            // Deleted for good as it was sent: what the server sent comes in as its own.
            if store.thread_of(id)?.is_none() {
                return Ok(());
            }
            store.adopt_thread(id, thread)?;
            store
                .connection
                .prepare_cached("UPDATE emails SET jmap_thread_id = ?2 WHERE id = ?1")?
                .execute(params![id, thread])?;
            Ok(())
        })
    }

    /// The messages of mine sent from here that the server has, whose thread there isn't kept
    /// (sent by an older Wavelope, or the server didn't say), by their ids here and there.
    pub fn sent_without_server_thread(&self) -> Result<Vec<(EmailId, JmapEmailId)>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, jmap_id FROM emails
             WHERE role = 'sent' AND jmap_id IS NOT NULL AND jmap_thread_id IS NULL
             ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn thread_email_ids(&self, thread: ThreadId) -> Result<Vec<EmailId>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT id FROM emails WHERE thread_id = ?1 ORDER BY id")?;
        let rows = statement.query_map([thread], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Approves those I wrote to (in `lists` of addresses), new senders who are contacts: whoever
    /// I've written to is known (Phase 6's decision for mail brought in from the server). Not a
    /// blocked one.
    fn approve_correspondents(&self, lists: &[&str]) -> Result<()> {
        for list in lists {
            for address in address::parse_list(list) {
                if let Some(sender) = self.sender(&address.email)?
                    && !sender.approved
                    && !sender.blocked
                    && !sender.me
                {
                    self.set_sender_approved(sender.contact_id, true)?;
                }
            }
        }
        Ok(())
    }

    /// Whether I've sent mail to `address` (in a message's To, Cc or Bcc).
    fn wrote_to(&self, address: &str) -> Result<bool> {
        let address = address.trim().to_lowercase();
        if address.is_empty() {
            return Ok(false);
        }
        let mut statement = self.connection.prepare_cached(
            "SELECT to_addresses, cc_addresses, bcc_addresses FROM emails
             WHERE role = 'sent' AND instr(lower(to_addresses || ' ' || cc_addresses || ' '
                                               || bcc_addresses), ?1) > 0",
        )?;
        let rows = statement.query_map([&address], |row| {
            Ok([row.get::<_, String>(0)?, row.get(1)?, row.get(2)?])
        })?;
        for lists in rows {
            if lists?.iter().any(|list| {
                address::parse_list(list)
                    .iter()
                    .any(|to| to.email.trim().eq_ignore_ascii_case(&address))
            }) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Brings message `id` up to date with where the server has it: its mailboxes and keywords
    /// kept, its read state (unless a change to it here isn't sent yet), and its place
    /// (`reconcile`, unless a move of it here, its draft or its sending isn't sent yet).
    pub fn update_from_server(
        &self,
        map: &HashMap<String, Mailbox>,
        id: EmailId,
        mailboxes: &[String],
        keywords: &[String],
    ) -> Result<()> {
        self.in_transaction(|store| {
            store.connection.execute(
                "UPDATE emails SET server_mailboxes = ?2, keywords = ?3 WHERE id = ?1",
                params![id, joined(mailboxes), joined(keywords)],
            )?;
            let queued = store.queued_changes(id)?;
            if !queued
                .iter()
                .any(|change| matches!(change, Change::Seen(_)))
            {
                let seen = keywords.iter().any(|keyword| keyword == "$seen");
                store.connection.execute(
                    "UPDATE emails SET seen = ?2 WHERE id = ?1 AND seen <> ?2",
                    params![id, seen],
                )?;
            }
            // Moved here (its thread: each of its messages is told), written or sent here.
            let thread = store.thread_of(id)?.context("the message is gone")?;
            let moving = queued
                .iter()
                .any(|change| matches!(change, Change::Mailbox(_) | Change::Draft | Change::Send));
            if !moving {
                store.reconcile(map, id, thread, mailboxes, keywords)?;
            }
            Ok(())
        })
    }

    /// Keeps message `id`'s header section, as the server gave it (`headers.rs`): empty, the
    /// server had none to give.
    pub fn set_headers(&self, id: EmailId, headers: &str) -> Result<()> {
        self.connection
            .prepare_cached("UPDATE emails SET headers = ?2 WHERE id = ?1")?
            .execute(params![id, headers])?;
        Ok(())
    }

    /// Up to `limit` messages from the server whose header section isn't here (brought in
    /// before it was kept), by their ids here and there: mail that came in from an address of
    /// mine first (what loads in it waits for it), then the rest, the newest first.
    pub fn without_headers(&self, limit: usize) -> Result<Vec<(EmailId, JmapEmailId)>> {
        let mut statement = self.connection.prepare_cached(WITHOUT_HEADERS)?;
        let rows = statement.query_map([limit as i64], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Where the server has message `id` moved to (by another client), done here: its thread
    /// moves with it if it's the newest message that came in it (the one that says where a
    /// thread is), and otherwise it's put back with its thread (the server's told). A thread in
    /// Blocked stays there: a blocked sender's mail is (the server's told again). Mine is put back
    /// in Sent or Drafts, but a thread of only mine moves to the Trash with it. Moved to Junk, a
    /// new sender's makes them a spammer (`spammer_by_spam`).
    fn reconcile(
        &self,
        map: &HashMap<String, Mailbox>,
        id: EmailId,
        thread: ThreadId,
        mailboxes: &[String],
        keywords: &[String],
    ) -> Result<()> {
        let (role, target) = place_on_server(map, mailboxes, keywords);
        let here: Role = self
            .connection
            .prepare_cached("SELECT role FROM emails WHERE id = ?1")?
            .query_row([id], |row| row.get(0))?;
        let place = self.place_of(id)?.context("the message is gone")?;
        // A message the server's never had any of our mailboxes for stays where it is.
        if place == target || !mailboxes.iter().any(|mailbox| map.contains_key(mailbox)) {
            return Ok(());
        }
        let state = self.thread_state(thread)?.context("the thread is gone")?;
        let put_back = |store: &Self| store.record_change(id, Change::Mailbox(place));
        if here == Role::Draft {
            // A draft in the Trash elsewhere is deleted (here they're deleted for good, and the
            // server's copy goes); anywhere else, it's put back in Drafts.
            if target == Mailbox::Trash {
                self.delete_draft(id)?;
                return Ok(());
            }
            return put_back(self);
        }
        if here == Role::Sent {
            let only_mine: bool = self.connection.query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM emails WHERE thread_id = ?1
                                    AND role = 'received')",
                [thread],
                |row| row.get(0),
            )?;
            // A thread of only mine goes to the Trash with it, and out with it.
            if only_mine && target == Mailbox::Trash && state.mailbox.is_none() {
                let trash = ThreadState {
                    trash: Some(TrashEntry {
                        from: None,
                        at: Utc::now(),
                    }),
                    ..ThreadState::at(Mailbox::Trash)
                };
                self.set_thread_state_except(thread, trash, Some(id))?;
                return Ok(());
            }
            if only_mine && place == Mailbox::Trash && target == Mailbox::Sent {
                let back = ThreadState {
                    mailbox: state.trash.and_then(|trash| trash.from),
                    ..ThreadState::default()
                };
                self.set_thread_state_except(thread, back, Some(id))?;
                return Ok(());
            }
            return put_back(self);
        }
        if role != Role::Received {
            return put_back(self);
        }
        if state.mailbox == Some(Mailbox::Blocked) && target != Mailbox::Trash {
            return put_back(self);
        }
        let newest: Option<EmailId> = self
            .connection
            .prepare_cached(
                "SELECT id FROM emails WHERE thread_id = ?1 AND role = 'received'
                 ORDER BY received_at DESC, id DESC LIMIT 1",
            )?
            .query_row([thread], |row| row.get(0))
            .optional()?;
        if newest != Some(id) {
            return put_back(self);
        }
        // Where it was, as the Mac that moved it says (`Origin`), or else where it is here.
        let to = match target {
            Mailbox::Trash => ThreadState {
                trash: Some(TrashEntry {
                    from: Origin::Trashed.in_keywords(keywords).or(state.mailbox),
                    at: self.trash_date_of_email(id)?.unwrap_or_else(Utc::now),
                }),
                ..ThreadState::at(Mailbox::Trash)
            },
            Mailbox::Junk => ThreadState {
                spam_from: Origin::Spam.in_keywords(keywords).or(state
                    .mailbox
                    .filter(|mailbox| Mailbox::SPAM_FROM.contains(mailbox))),
                ..ThreadState::at(Mailbox::Junk)
            },
            Mailbox::Blocked => ThreadState {
                blocked_from: Origin::Blocked.in_keywords(keywords).or(state
                    .mailbox
                    .filter(|mailbox| Mailbox::GOES_BACK_TO.contains(mailbox))),
                ..ThreadState::at(Mailbox::Blocked)
            },
            other => ThreadState::at(other),
        };
        self.set_thread_state_except(thread, to, Some(id))?;
        // Moved to Junk elsewhere (another app, or the server's filter), a new sender's mail
        // makes them a spammer, as `x` here does, the rest of theirs in Sort through going to
        // Spam with it.
        if target == Mailbox::Junk
            && let Some(sender) = self.sender_of(id)?
            && !sender.approved
            && !sender.blocked
            && !sender.me
        {
            self.spammer_by_spam(&sender)?;
        }
        Ok(())
    }

    /// The server deleted `jmap_id`: gone here too, with what was noted for the server about it
    /// (and its downloads). A deletion of it noted here is done. A draft with changes the server
    /// hasn't had yet stays: it's no longer the server's, and they go as a new one. A thread left
    /// with only mine is in no drawer. Returns whether it was deleted here.
    pub fn server_destroyed(&self, jmap_id: &JmapEmailId) -> Result<bool> {
        let gone = self.in_transaction(|store| {
            store.connection.execute(
                "DELETE FROM pending_changes WHERE change = ?1",
                [Change::Destroy(jmap_id.clone()).code()],
            )?;
            let Some(id) = store.email_by_jmap_id(jmap_id)? else {
                return Ok(None);
            };
            let queued = store.queued_changes(id)?;
            if queued
                .iter()
                .any(|change| matches!(change, Change::Draft | Change::Send))
            {
                store.forget_server_copy(id)?;
                return Ok(Some(None));
            }
            let thread = store.thread_of(id)?.context("the message is gone")?;
            let attachments = store.attachments(id)?;
            store.discard_edits(id)?;
            store.forget_trash_date(id)?;
            store
                .connection
                .execute("DELETE FROM emails WHERE id = ?1", [id])?;
            store.leave_drawer(thread)?;
            Ok(Some(Some(attachments)))
        })?;
        let Some(Some(attachments)) = gone else {
            return Ok(false);
        };
        for attachment in &attachments {
            self.remove_download(attachment);
        }
        Ok(true)
    }

    /// Message `id` isn't the server's (any more): what's written here is all there is of it.
    pub fn forget_server_copy(&self, id: EmailId) -> Result<()> {
        self.connection.execute(
            "UPDATE emails SET jmap_id = NULL, server_mailboxes = NULL, keywords = NULL
             WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// The server destroyed `jmap_id`, as change `pending` asked: done. If the change was
    /// withdrawn meanwhile (a draft deleted, then put back as the request went), the draft that's
    /// back is no longer the server's: it goes to the server again, a new one.
    pub fn destroyed_on_server(&self, pending: i64, jmap_id: &JmapEmailId) -> Result<()> {
        self.in_transaction(|store| {
            let acknowledged = store
                .connection
                .execute("DELETE FROM pending_changes WHERE id = ?1", [pending])?;
            if acknowledged == 0
                && let Some(id) = store.email_by_jmap_id(jmap_id)?
            {
                store.forget_server_copy(id)?;
                store.record_change(id, Change::Draft)?;
            }
            Ok(())
        })
    }

    /// The server's messages here, all of them (for a sync starting over: those it no longer
    /// has are deleted).
    pub fn jmap_ids(&self) -> Result<Vec<JmapEmailId>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT jmap_id FROM emails WHERE jmap_id IS NOT NULL")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many of the server's messages are here (as the rest of them come in: Settings says
    /// how far that has got).
    pub fn server_messages(&self) -> Result<usize> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM emails WHERE jmap_id IS NOT NULL",
            [],
            |row| row.get::<_, i64>(0),
        )? as usize)
    }

    // MARK: Changes for the server

    /// The changes to send now, oldest first, up to `limit`: not those waiting to be tried again,
    /// nor a message's sending while it's in the Trash (`HELD`).
    pub fn due_changes(&self, now: DateTime<Utc>, limit: usize) -> Result<Vec<Pending>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT p.id, p.email_id, p.change, p.attempts FROM pending_changes p
             WHERE (p.retry_at IS NULL OR p.retry_at <= ?1) AND NOT {HELD}
             ORDER BY p.id LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![timestamp(now), limit as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, EmailId>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, u32>(3)?,
            ))
        })?;
        let mut due = Vec::new();
        for row in rows {
            let (id, email, change, attempts) = row?;
            due.push(Pending {
                id,
                email,
                change: change.parse()?,
                attempts,
            });
        }
        Ok(due)
    }

    /// When the next change waiting to be tried again is due, if one is (not one held: `HELD`).
    pub fn next_retry(&self) -> Result<Option<DateTime<Utc>>> {
        let next: Option<String> = self.connection.query_row(
            &format!(
                "SELECT min(p.retry_at) FROM pending_changes p
                 WHERE p.retry_at IS NOT NULL AND NOT {HELD}"
            ),
            [],
            |row| row.get(0),
        )?;
        Ok(next.as_deref().and_then(parse_timestamp))
    }

    /// How many changes the server hasn't been told of yet.
    pub fn pending_count(&self) -> Result<usize> {
        Ok(self
            .connection
            .query_row("SELECT count(*) FROM pending_changes", [], |row| {
                row.get::<_, i64>(0)
            })? as usize)
    }

    /// How many of them are to be sent (Settings says so): not one held (`HELD`).
    pub fn changes_to_send(&self) -> Result<usize> {
        Ok(self.connection.query_row(
            &format!("SELECT count(*) FROM pending_changes p WHERE NOT {HELD}"),
            [],
            |row| row.get::<_, i64>(0),
        )? as usize)
    }

    /// The server has change `id`: it goes. (One replaced meanwhile by a newer change of its kind
    /// is gone already, and the newer stays.)
    pub fn acknowledge(&self, id: i64) -> Result<()> {
        self.connection
            .prepare_cached("DELETE FROM pending_changes WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    /// Change `id` is being tried: tried again, its answer may have been lost (a draft or a
    /// message sent may be on the server already).
    pub fn tried(&self, id: i64) -> Result<()> {
        self.connection
            .prepare_cached("UPDATE pending_changes SET attempts = attempts + 1 WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    /// Count this attempt once, even when `tried` recorded it before a non-idempotent request.
    pub fn postpone(&self, pending: &Pending, error: &str, retry_at: DateTime<Utc>) -> Result<()> {
        self.connection
            .prepare_cached(
                "UPDATE pending_changes SET attempts = ?4, last_error = ?2,
                     retry_at = ?3
                 WHERE id = ?1",
            )?
            .execute(params![
                pending.id,
                error,
                timestamp(retry_at),
                pending.attempts.saturating_add(1)
            ])?;
        Ok(())
    }

    /// How many messages of mine weren't sent: their `send` refused (`postpone`), or held
    /// (`hold_sends`), and waiting to be tried again (Settings says so); not one in the Trash,
    /// which isn't (`HELD`).
    pub fn refused_sends(&self) -> Result<usize> {
        Ok(self.connection.query_row(
            &format!(
                "SELECT count(*) FROM pending_changes p
                 WHERE p.change = 'send' AND p.last_error IS NOT NULL AND NOT {HELD}"
            ),
            [],
            |row| row.get::<_, i64>(0),
        )? as usize)
    }

    /// The messages waiting to be sent can't be, untried (a read-only token): each says
    /// `reason`, till a token that may tries them (none is due later than now). How many weren't
    /// saying so yet.
    pub fn hold_sends(&self, reason: &str) -> Result<usize> {
        Ok(self
            .connection
            .prepare_cached(
                "UPDATE pending_changes SET last_error = ?1, retry_at = NULL
                 WHERE change = 'send' AND last_error IS NOT ?1",
            )?
            .execute([reason])?)
    }

    /// Every change waiting to be tried again is due now: a new token may do what the last
    /// couldn't. How many were waiting.
    pub fn retry_now(&self) -> Result<usize> {
        Ok(self.connection.execute(
            "UPDATE pending_changes SET retry_at = NULL WHERE retry_at IS NOT NULL",
            [],
        )?)
    }

    /// What the server has of message `id`, and where it is here; `None` if it's gone.
    pub fn server_copy(&self, id: EmailId) -> Result<Option<ServerCopy>> {
        Ok(self
            .connection
            .prepare_cached(&format!(
                "SELECT e.role, {} AS mailbox, e.seen, e.jmap_id, e.server_mailboxes,
                        e.keywords
                 FROM emails e JOIN threads t ON t.id = e.thread_id WHERE e.id = ?1",
                super::rows::MAILBOX_OF
            ))?
            .query_row([id], |row| {
                Ok(ServerCopy {
                    role: row.get("role")?,
                    mailbox: row.get("mailbox")?,
                    seen: row.get("seen")?,
                    jmap_id: row.get("jmap_id")?,
                    mailboxes: split(row.get("server_mailboxes")?),
                    keywords: split(row.get("keywords")?),
                })
            })
            .optional()?)
    }

    /// The server has message `id` as `jmap_id`, in `mailboxes`, with `keywords`.
    pub fn set_server_copy(
        &self,
        id: EmailId,
        jmap_id: &JmapEmailId,
        mailboxes: &[String],
        keywords: &[String],
    ) -> Result<()> {
        self.connection
            .prepare_cached(
                "UPDATE emails SET jmap_id = ?2, server_mailboxes = ?3, keywords = ?4
                 WHERE id = ?1",
            )?
            .execute(params![id, jmap_id, joined(mailboxes), joined(keywords)])?;
        Ok(())
    }

    /// The server has message `id`, mine, as `jmap_id`: a copy found or made by sending it or
    /// saving it. Another row here with that copy, brought in as mail of its own before it was
    /// known for this one, goes, and the draft's last revision, which it replaces, is to be
    /// destroyed.
    pub fn adopt_server_copy(
        &self,
        id: EmailId,
        jmap_id: &JmapEmailId,
        mailboxes: &[String],
        keywords: &[String],
    ) -> Result<()> {
        self.in_transaction(|store| {
            let replaced = (store.server_copy(id)?)
                .filter(|copy| copy.keywords.iter().any(|keyword| keyword == "$draft"))
                .and_then(|copy| copy.jmap_id);
            if (store.email_by_jmap_id(jmap_id)?).is_some_and(|other| other != id) {
                store.server_destroyed(jmap_id)?;
            }
            store.set_server_copy(id, jmap_id, mailboxes, keywords)?;
            match replaced {
                Some(old) if old != *jmap_id => store.retire_draft(id, &old),
                _ => Ok(()),
            }
        })
    }

    /// Whether message `id` is still to be sent: its `send` is queued.
    pub fn waits_to_be_sent(&self, id: EmailId) -> Result<bool> {
        Ok(self.queued_changes(id)?.contains(&Change::Send))
    }

    /// Queue cleanup only after a replacement exists. The server may reject a create
    /// independently of a destroy in the same request.
    pub fn retire_draft(&self, id: EmailId, old: &JmapEmailId) -> Result<()> {
        if !self.pending_destroy(old)? && self.email_by_jmap_id(old)?.is_none() {
            self.record_change(id, Change::Destroy(old.clone()))?;
        }
        Ok(())
    }

    /// A draft or a message sent, as the server's to get it (`None` if it's gone). A draft
    /// without a Message-ID gets one now, kept for its next revisions: the server's copy is
    /// found by it.
    pub fn outgoing(&self, id: EmailId) -> Result<Option<Outgoing>> {
        self.in_transaction(|store| {
            let Some(email) = store.email(id)? else {
                return Ok(None);
            };
            let (message_id, references, jmap_id): (Option<String>, String, Option<JmapEmailId>) =
                store.connection.query_row(
                    "SELECT message_id, references_header, jmap_id FROM emails WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
            let message_id = match message_id {
                Some(message_id) => message_id,
                None => {
                    let made = super::drafts::new_message_id(&email.from.email, id, Utc::now());
                    store.connection.execute(
                        "UPDATE emails SET message_id = ?2 WHERE id = ?1",
                        params![id, made],
                    )?;
                    made
                }
            };
            let (in_reply_to, answers) = match email.in_reply_to {
                Some(original) => store
                    .connection
                    .query_row(
                        "SELECT message_id, jmap_id FROM emails WHERE id = ?1",
                        [original],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?
                    .unwrap_or_default(),
                None => (None, None),
            };
            let rich = (email.rich.as_deref()).and_then(crate::rich::Rich::from_json);
            let html = match email.role {
                Role::Draft => (rich.as_ref())
                    .map(|rich| super::drafts::attached_only(rich, &email.attachments))
                    .map(|rich| rich.to_html_document()),
                _ => store.html(id)?,
            };
            let inline = match &rich {
                Some(rich) if html.is_some() => rich.inline_images().into_keys().collect(),
                _ => HashSet::new(),
            };
            Ok(Some(Outgoing {
                role: email.role,
                mailbox: email.mailbox,
                from: email.from,
                to: email.to,
                cc: email.cc,
                bcc: email.bcc,
                subject: email.subject,
                body: email.body,
                html,
                at: email.received_at,
                message_id,
                in_reply_to,
                references,
                jmap_id,
                answers,
                attachments: email.attachments,
                inline,
            }))
        })
    }
}

#[cfg(test)]
mod tests;

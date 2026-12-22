//! Contacts: everyone who has written (each a contact as their first message comes), and anyone
//! added by hand. A contact has a name and one address or more, in their order, and what was a
//! sender's: approved, in the news, blocked. An address is a row of `contact_addresses`, one
//! contact's; a message that came in names the one it came from (`emails.from_address_id`), so its
//! sender is that address's contact (`schema.rs`, 16). A new sender whose mail was marked spam
//! (`x`, the server's filter or another app) is a spammer (`Contact::spam`, `schema.rs`, 20).

use std::sync::LazyLock;

use anyhow::{Context as _, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};

use super::rows::{THREAD_SUBJECT, parse_timestamp, summary_columns, summary_row, timestamp};
use super::{
    AddressId, Contact, ContactEdit, ContactId, ContactStatus, EmailId, EmailSummary, PictureEdit,
    Sender, Store, ThreadId,
};
use crate::address::{self, Address};
use crate::contacts;
use crate::faces::Face;

/// How many faces a contact is offered (`Face::candidate`) before going without one: all but
/// unreachable while there are fewer contacts than faces.
const FACE_ATTEMPTS: u64 = 4096;

/// A contact (`contact_row`), as `c`, with its addresses (in their order), but not its picture
/// (`Store::contact_picture`), which can be large.
static CONTACT_SELECT: LazyLock<String> = LazyLock::new(|| {
    "SELECT c.id, c.name, c.company, c.approved, c.news, c.blocked, c.spam, c.first_seen_at,
            c.picture IS NOT NULL AS has_picture, c.me,
            (SELECT group_concat(a.address, char(10) ORDER BY a.position, a.address)
             FROM contact_addresses a WHERE a.contact_id = c.id) AS addresses
     FROM contacts c"
        .to_string()
});

/// A sender (`sender_row`): an address `a` with its contact `c`'s name and flags.
const SENDER_COLUMNS: &str = "a.id AS address_id, a.address, c.name, c.approved, c.news, c.blocked,
     c.spam, c.first_seen_at, c.id AS contact_id, c.me";

/// SQL: whether the message `email` (an alias of `emails`) came from the contact `contact` (an
/// expression: a parameter), from any of its addresses. A thread is someone's when all the mail
/// that came in it is theirs.
pub(super) fn theirs(email: &str, contact: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM contact_addresses ca
                 WHERE ca.id = {email}.from_address_id AND ca.contact_id = {contact})"
    )
}

/// SQL: the threads where mail from `contact` (an expression: a parameter) came in, from any of
/// its addresses: found by them (`CROSS JOIN` keeps SQLite to that order), not by going through
/// all the mail that came in.
pub(super) fn written_in_by(contact: &str) -> String {
    format!(
        "SELECT o.thread_id
         FROM contact_addresses oa CROSS JOIN emails o ON o.from_address_id = oa.id
         WHERE oa.contact_id = {contact} AND o.role = 'received'"
    )
}

/// `Store::contact_emails_after`: contact `?1`, after the message at `?2` with id `?3`, up to `?4`.
pub(super) static CONTACT_EMAILS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {} FROM contact_addresses oa CROSS JOIN emails e ON e.from_address_id = oa.id
         JOIN threads t ON t.id = e.thread_id
         WHERE oa.contact_id = ?1
           AND NOT EXISTS (SELECT 1 FROM emails n
                           WHERE n.thread_id = e.thread_id AND {}
                             AND (n.received_at, n.id) > (e.received_at, e.id))
           AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
         ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
        summary_columns(THREAD_SUBJECT, "e.received_at"),
        theirs("n", "?1"),
    )
});

fn sender_row(row: &Row) -> rusqlite::Result<Sender> {
    let first_seen: Option<String> = row.get("first_seen_at")?;
    Ok(Sender {
        address_id: row.get("address_id")?,
        address: row.get("address")?,
        name: row.get("name")?,
        approved: row.get("approved")?,
        news: row.get("news")?,
        blocked: row.get("blocked")?,
        spam: row.get("spam")?,
        first_seen_at: first_seen.as_deref().and_then(parse_timestamp),
        contact_id: row.get("contact_id")?,
        me: row.get("me")?,
    })
}

fn contact_row(row: &Row) -> rusqlite::Result<Contact> {
    let first_seen: Option<String> = row.get("first_seen_at")?;
    let addresses: Option<String> = row.get("addresses")?;
    Ok(Contact {
        id: row.get("id")?,
        name: row.get("name")?,
        company: row.get("company")?,
        addresses: addresses
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect(),
        approved: row.get("approved")?,
        news: row.get("news")?,
        blocked: row.get("blocked")?,
        spam: row.get("spam")?,
        first_seen_at: first_seen.as_deref().and_then(parse_timestamp),
        has_picture: row.get("has_picture")?,
        me: row.get("me")?,
    })
}

impl Store {
    /// Every contact, in alphabetical order (`contacts::sort`): by name, or by address without
    /// one, ignoring case and diacritics.
    pub fn contacts(&self) -> Result<Vec<Contact>> {
        let mut statement = self.connection.prepare_cached(&CONTACT_SELECT)?;
        let rows = statement.query_map([], contact_row)?;
        let mut contacts: Vec<Contact> = rows.collect::<rusqlite::Result<_>>()?;
        contacts.retain(|contact| !contact.addresses.is_empty());
        contacts::sort(&mut contacts);
        Ok(contacts)
    }

    /// The spammers (`ContactStatus::Spammer`), whose picture is the spammer's (`avatars.rs`).
    pub fn spammers(&self) -> Result<std::collections::HashSet<ContactId>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id FROM contacts WHERE spam AND NOT approved AND NOT blocked",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many contacts a group holds (`Contact::status`), as its drawer counts them: those
    /// `contacts` lists, with an address, but me (in Approved, not someone approved).
    pub fn contacts_in(&self, group: ContactStatus) -> Result<usize> {
        let theirs = match group {
            ContactStatus::Known => "c.approved AND NOT c.blocked AND NOT c.me",
            ContactStatus::New => "NOT c.approved AND NOT c.blocked AND NOT c.spam",
            ContactStatus::Spammer => "NOT c.approved AND NOT c.blocked AND c.spam",
            ContactStatus::Blocked => "c.blocked",
        };
        let count: i64 = self
            .connection
            .prepare_cached(&format!(
                "SELECT count(*) FROM contacts c
                 WHERE {theirs}
                   AND EXISTS (SELECT 1 FROM contact_addresses a WHERE a.contact_id = c.id)"
            ))?
            .query_row([], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// Me (`Contact::me`): who mail is sent as.
    pub fn me(&self) -> Result<Option<Contact>> {
        static SQL: LazyLock<String> = LazyLock::new(|| format!("{} WHERE c.me", *CONTACT_SELECT));
        Ok(self
            .connection
            .prepare_cached(&SQL)?
            .query_row([], contact_row)
            .optional()?)
    }

    /// My addresses, in their order (`Contact::me`): mail to any of them is to me.
    pub fn my_addresses(&self) -> Result<Vec<String>> {
        Ok(self.me()?.map(|me| me.addresses).unwrap_or_default())
    }

    pub fn contact(&self, id: ContactId) -> Result<Option<Contact>> {
        static SQL: LazyLock<String> =
            LazyLock::new(|| format!("{} WHERE c.id = ?1", *CONTACT_SELECT));
        Ok(self
            .connection
            .prepare_cached(&SQL)?
            .query_row([id], contact_row)
            .optional()?)
    }

    /// A contact's mail, a page of it, after `after` (the last one loaded): each thread they
    /// wrote in, by their latest message in it, wherever it is (the Trash, Spam and Blocked too),
    /// newest first. From any of their addresses.
    pub fn contact_emails_after(
        &self,
        id: ContactId,
        after: Option<&EmailSummary>,
        limit: usize,
    ) -> Result<Vec<EmailSummary>> {
        let mut statement = self.connection.prepare_cached(&CONTACT_EMAILS)?;
        let rows = statement.query_map(
            params![
                id,
                after.map(|email| timestamp(email.received_at)),
                after.map(|email| email.id.0),
                limit as i64
            ],
            summary_row,
        )?;
        self.with_recipients(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The contact `address` is one of, if any (ignoring case).
    pub fn contact_of(&self, address: &str) -> Result<Option<ContactId>> {
        Ok(self
            .connection
            .prepare_cached("SELECT contact_id FROM contact_addresses WHERE address = ?1")?
            .query_row([address.trim().to_lowercase()], |row| row.get(0))
            .optional()?)
    }

    /// An address, as a sender: with its contact's name and flags (ignoring case).
    pub fn sender(&self, address: &str) -> Result<Option<Sender>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT {SENDER_COLUMNS} FROM contact_addresses a
                 JOIN contacts c ON c.id = a.contact_id
                 WHERE a.address = ?1"
            )
        });
        Ok(self
            .connection
            .prepare_cached(&SQL)?
            .query_row([address.trim().to_lowercase()], sender_row)
            .optional()?)
    }

    /// The blocked contacts among the recipients in `lists` (To, Cc and Bcc as written), each
    /// once, in the order they're named: nothing is sent to them (`send_draft`).
    pub fn blocked_recipients(&self, lists: &[&str]) -> Result<Vec<Sender>> {
        let mut blocked: Vec<Sender> = Vec::new();
        for recipient in lists.iter().flat_map(|list| address::parse_list(list)) {
            if let Some(sender) = self.sender(&recipient.email)?
                && sender.blocked
                && !blocked.iter().any(|b| b.contact_id == sender.contact_id)
            {
                blocked.push(sender);
            }
        }
        Ok(blocked)
    }

    /// Who message `id` came from: the address it names (`emails.from_address_id`), with its
    /// contact's name and flags. None for mine, nor for mail without an address.
    pub fn sender_of(&self, id: EmailId) -> Result<Option<Sender>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT {SENDER_COLUMNS} FROM emails e
                 JOIN contact_addresses a ON a.id = e.from_address_id
                 JOIN contacts c ON c.id = a.contact_id
                 WHERE e.id = ?1"
            )
        });
        Ok(self
            .connection
            .prepare_cached(&SQL)?
            .query_row([id], sender_row)
            .optional()?)
    }

    /// The blocked sender of mail that came in `thread`, if any (the latest one's): theirs, as
    /// mail held out of someone else's thread is in one of its own.
    pub fn blocked_sender_in(&self, thread: ThreadId) -> Result<Option<Sender>> {
        static SQL: LazyLock<String> = LazyLock::new(|| {
            format!(
                "SELECT {SENDER_COLUMNS} FROM emails e
                 JOIN contact_addresses a ON a.id = e.from_address_id
                 JOIN contacts c ON c.id = a.contact_id
                 WHERE e.thread_id = ?1 AND c.blocked
                 ORDER BY e.received_at DESC, e.id DESC LIMIT 1"
            )
        });
        Ok(self
            .connection
            .prepare_cached(&SQL)?
            .query_row([thread], sender_row)
            .optional()?)
    }

    /// Mail came from `from` at `at`: its contact, a new one (a new sender) if the address isn't
    /// one's yet, its name the one the mail came with. A contact known already keeps its name (one
    /// edited stays), unless it has none, and its first message is the earliest.
    pub(super) fn upsert_sender(&self, from: &Address, at: DateTime<Utc>) -> Result<Sender> {
        let at = timestamp(at);
        match self.contact_of(&from.email)? {
            Some(id) => {
                self.connection.execute(
                    "UPDATE contacts SET
                         first_seen_at = min(coalesce(first_seen_at, ?2), ?2),
                         name = CASE WHEN NOT me AND name = '' THEN ?3 ELSE name END
                     WHERE id = ?1",
                    params![id, at, from.name.trim()],
                )?;
            }
            None => {
                self.connection.execute(
                    "INSERT INTO contacts (name, first_seen_at) VALUES (?1, ?2)",
                    params![from.name.trim(), at],
                )?;
                let id = ContactId(self.connection.last_insert_rowid());
                self.give_face(id)?;
                self.connection.execute(
                    "INSERT INTO contact_addresses (address, contact_id, position)
                     VALUES (?1, ?2, 0)",
                    params![from.email.trim().to_lowercase(), id],
                )?;
            }
        }
        self.sender(&from.email)?.context("the sender is gone")
    }

    /// A sender of mail imported from another service's export (`import.rs`), new here, made a
    /// contact before their mail comes in from the server: named `name` (as the server reads
    /// their From), first seen `at`, approved, and in the news if `news`. Someone the address is
    /// already one of stays as they are: `None`.
    pub fn add_imported_sender(
        &self,
        address: &str,
        name: &str,
        at: Option<DateTime<Utc>>,
        news: bool,
    ) -> Result<Option<ContactId>> {
        if self.contact_of(address)?.is_some() {
            return Ok(None);
        }
        self.in_transaction(|store| {
            store.connection.execute(
                "INSERT INTO contacts (name, first_seen_at, approved, news) VALUES (?1, ?2, 1, ?3)",
                params![name.trim(), at.map(timestamp), news],
            )?;
            let id = ContactId(store.connection.last_insert_rowid());
            store.give_face(id)?;
            store.connection.execute(
                "INSERT INTO contact_addresses (address, contact_id, position) VALUES (?1, ?2, 0)",
                params![address.trim().to_lowercase(), id],
            )?;
            Ok(Some(id))
        })
    }

    /// Sets contact `id`'s flags, without moving their mail (for the sample mail, and an undo).
    /// Approved or blocked, they're no spammer (`set_sender_spam`).
    pub fn set_sender_flags(
        &self,
        id: ContactId,
        approved: bool,
        news: bool,
        blocked: bool,
    ) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET approved = ?2, news = ?3, blocked = ?4,
                 spam = CASE WHEN ?2 OR ?4 THEN 0 ELSE spam END
             WHERE id = ?1",
            params![id, approved, news, blocked],
        )?;
        Ok(())
    }

    /// Approves contact `id`, or takes the approval back. Approved, they're no spammer.
    pub fn set_sender_approved(&self, id: ContactId, approved: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET approved = ?2, spam = CASE WHEN ?2 THEN 0 ELSE spam END
             WHERE id = ?1",
            params![id, approved],
        )?;
        Ok(())
    }

    /// Whether contact `id` is a spammer (`Contact::spam`): in Spammers rather than New senders,
    /// while they're neither approved nor blocked.
    pub fn set_sender_spam(&self, id: ContactId, spam: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET spam = ?2 WHERE id = ?1",
            params![id, spam],
        )?;
        Ok(())
    }

    /// Whether contact `id` gets their mail in News (`set_sender_news`).
    pub(super) fn set_contact_news_flag(&self, id: ContactId, news: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET news = ?2 WHERE id = ?1",
            params![id, news],
        )?;
        Ok(())
    }

    /// Saves a contact as edited, or a new one (known: approved). Its addresses are tidied
    /// (`contacts::clean_addresses`: an error says what's wrong with them), kept in their order.
    /// An address is one contact's: another's is refused, and nothing saved (merging makes two
    /// contacts one: `merge_contacts`). One taken off, that has written, is a contact of its own
    /// again, as this one was. A language picked, mail to each of their addresses starts in it
    /// (`set_contact_language`); my signatures, with mine. Returns its id.
    pub fn save_contact(&self, edit: &ContactEdit) -> Result<ContactId> {
        let addresses =
            contacts::clean_addresses(&edit.addresses).map_err(|error| anyhow!(error))?;
        let (name, company) = (edit.name.trim(), edit.company.trim());
        self.in_transaction(|store| {
            let id = match edit.id {
                Some(id) => {
                    let changed = store.connection.execute(
                        "UPDATE contacts SET name = ?2, company = ?3 WHERE id = ?1",
                        params![id, name, company],
                    )?;
                    if changed == 0 {
                        bail!("the contact is gone");
                    }
                    id
                }
                None => {
                    store.connection.execute(
                        "INSERT INTO contacts (name, company, approved) VALUES (?1, ?2, 1)",
                        [name, company],
                    )?;
                    let id = ContactId(store.connection.last_insert_rowid());
                    store.give_face(id)?;
                    id
                }
            };
            match &edit.picture {
                PictureEdit::Keep => {}
                PictureEdit::Set(png) => {
                    store.connection.execute(
                        "UPDATE contacts SET picture = ?2 WHERE id = ?1",
                        params![id, png],
                    )?;
                }
                PictureEdit::Remove => {
                    store
                        .connection
                        .execute("UPDATE contacts SET picture = NULL WHERE id = ?1", [id])?;
                }
            }
            let before = store
                .contact(id)?
                .map(|contact| contact.addresses)
                .unwrap_or_default();
            for address in before.iter().filter(|address| !addresses.contains(address)) {
                store.split_off(id, address)?;
            }
            for (position, address) in addresses.iter().enumerate() {
                match store.contact_of(address)? {
                    Some(theirs) if theirs == id => {
                        store.connection.execute(
                            "UPDATE contact_addresses SET position = ?2 WHERE address = ?1",
                            params![address, position],
                        )?;
                    }
                    Some(theirs) => {
                        let name = store
                            .contact(theirs)?
                            .map(|contact| contact.shown_name().to_string())
                            .unwrap_or_default();
                        bail!("{}", contacts::someone_elses(address, &name));
                    }
                    None => {
                        store.connection.execute(
                            "INSERT INTO contact_addresses (address, contact_id, position)
                             VALUES (?1, ?2, ?3)",
                            params![address, id, position],
                        )?;
                    }
                }
            }
            if let Some(language) = edit.language {
                store.set_contact_language(&addresses, language)?;
            }
            for (language, signature) in &edit.signatures {
                store.set_signature(*language, signature)?;
            }
            // Edited, they're kept on the server (`records.rs`), a new sender too.
            store.keep_contact(id)?;
            Ok(id)
        })
    }

    /// Merges contacts `ids` into the first of them, which keeps its name, company, picture and
    /// flags (where it has no name, company or picture, the first of the others' that has one)
    /// and its addresses, first. Me among them, it's me they're merged into, wherever I am: their
    /// addresses are mine then. The others' addresses are its own after it, in their order, their
    /// mail with them, filed as its is (`refile_contact`: into News, Sort through or Blocked);
    /// its first message is the earliest of theirs. The others go. Returns its id.
    pub fn merge_contacts(&self, ids: &[ContactId]) -> Result<ContactId> {
        let mut unique: Vec<ContactId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if let Some(me) = self.me()?.map(|me| me.id)
            && let Some(at) = unique.iter().position(|&id| id == me)
        {
            unique.remove(at);
            unique.insert(0, me);
        }
        let [into, others @ ..] = &unique[..] else {
            bail!("no contacts to merge");
        };
        if others.is_empty() {
            bail!("merging takes two contacts or more");
        }
        self.in_transaction(|store| {
            store.contact(*into)?.context("the contact is gone")?;
            // Merged, they're kept on the server (`records.rs`), and each of the others' records
            // is a tombstone merged into theirs.
            let into_uid = store.keep_contact(*into)?;
            for &other in others {
                store.contact(other)?.context("a contact is gone")?;
                let other_uid = store.record_of(other)?.map(|row| row.uid);
                // Its addresses go after the ones it has, in their order, the mail that came
                // from them with them (it names them).
                let after: i64 = store.connection.query_row(
                    "SELECT coalesce(max(position), -1) + 1 FROM contact_addresses
                     WHERE contact_id = ?1",
                    [into],
                    |row| row.get(0),
                )?;
                store.connection.execute(
                    "UPDATE contact_addresses SET contact_id = ?1, position = position + ?3
                     WHERE contact_id = ?2",
                    params![into, other, after],
                )?;
                store.connection.execute(
                    "UPDATE contacts SET
                         name = CASE WHEN trim(name) = ''
                                THEN (SELECT trim(name) FROM contacts WHERE id = ?2)
                                ELSE name END,
                         company = CASE WHEN company = ''
                                   THEN (SELECT company FROM contacts WHERE id = ?2)
                                   ELSE company END,
                         picture = coalesce(picture, (SELECT picture FROM contacts WHERE id = ?2)),
                         first_seen_at =
                             (SELECT min(first_seen_at) FROM contacts WHERE id IN (?1, ?2))
                     WHERE id = ?1",
                    params![into, other],
                )?;
                store
                    .connection
                    .execute("DELETE FROM contacts WHERE id = ?1", [other])?;
                if let Some(other_uid) = other_uid {
                    store.connection.execute(
                        "UPDATE records SET merged_into = ?2 WHERE uid = ?1",
                        params![other_uid, into_uid],
                    )?;
                }
            }
            store.refile_contact(*into)?;
            Ok(*into)
        })
    }

    /// The known contacts (approved, neither in the news nor blocked), those whose mail has come
    /// most often first: the people written with most (`sample::pictures`, for the preview).
    pub fn known_contacts_by_mail(&self) -> Result<Vec<ContactId>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT c.id FROM contacts c
             LEFT JOIN contact_addresses a ON a.contact_id = c.id
             LEFT JOIN emails e ON e.from_address_id = a.id
             WHERE c.approved AND NOT c.news AND NOT c.blocked AND NOT c.me
             GROUP BY c.id
             ORDER BY count(e.id) DESC, c.id",
        )?;
        let ids = statement.query_map([], |row| row.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// Contact `id`'s picture, as it's kept (a PNG: `contact_picture::cropped`), if they have one.
    pub fn contact_picture(&self, id: ContactId) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .prepare_cached("SELECT picture FROM contacts WHERE id = ?1")?
            .query_row([id], |row| row.get::<_, Option<Vec<u8>>>(0))
            .optional()?
            .flatten())
    }

    /// Takes `address` off contact `id`. If mail has come from it, it's a contact of its own
    /// again (everyone who has written is one), named as its latest message has it, with the
    /// flags it had: the address goes to it, the mail that came from it with it, staying where
    /// it is. One no mail came from goes.
    pub(super) fn split_off(&self, id: ContactId, address: &str) -> Result<()> {
        let written: Option<(AddressId, String, String)> = self
            .connection
            .prepare_cached(
                "SELECT a.id,
                        (SELECT from_name FROM emails WHERE from_address_id = a.id
                         ORDER BY received_at DESC, id DESC LIMIT 1),
                        (SELECT min(received_at) FROM emails WHERE from_address_id = a.id)
                 FROM contact_addresses a
                 WHERE a.address = ?1 AND a.contact_id = ?2
                   AND EXISTS (SELECT 1 FROM emails WHERE from_address_id = a.id)",
            )?
            .query_row(params![address, id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?;
        let Some((address_id, name, first_seen)) = written else {
            self.connection.execute(
                "DELETE FROM contact_addresses WHERE address = ?1 AND contact_id = ?2",
                params![address, id],
            )?;
            return Ok(());
        };
        self.connection.execute(
            "INSERT INTO contacts (name, approved, news, blocked, spam, first_seen_at)
             SELECT ?2, approved, news, blocked, spam, ?3 FROM contacts WHERE id = ?1",
            params![id, name.trim(), first_seen],
        )?;
        let new = ContactId(self.connection.last_insert_rowid());
        self.give_face(new)?;
        self.connection.execute(
            "UPDATE contact_addresses SET contact_id = ?2, position = 0 WHERE id = ?1",
            params![address_id, new],
        )?;
        Ok(())
    }

    /// Contact `id`'s face (`faces.rs`), if they have one: theirs alone.
    pub fn contact_face(&self, id: ContactId) -> Result<Option<Face>> {
        let face: Option<(Option<u16>, Option<u16>)> = self
            .connection
            .prepare_cached("SELECT face_background, face_shirt FROM contacts WHERE id = ?1")?
            .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        Ok(match face {
            Some((Some(background), Some(shirt))) => Some(Face { background, shirt }),
            _ => None,
        })
    }

    /// Gives contact `id` a face no one else has: theirs in the sequence (`Face::candidate`), or,
    /// while that's taken, the next one tried. With every one tried taken, none.
    pub(super) fn give_face(&self, id: ContactId) -> Result<()> {
        let mut taken = self.connection.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM contacts WHERE face_background = ?1 AND face_shirt = ?2)",
        )?;
        for attempt in 0..FACE_ATTEMPTS {
            let face = Face::candidate(id.0, attempt);
            if !taken.query_row(params![face.background, face.shirt], |row| row.get(0))? {
                self.connection.execute(
                    "UPDATE contacts SET face_background = ?2, face_shirt = ?3 WHERE id = ?1",
                    params![id, face.background, face.shirt],
                )?;
                return Ok(());
            }
        }
        Ok(())
    }

    /// Gives every contact without a face one (those from before faces, `schema.rs`'s 15), in
    /// the order they were added.
    pub(super) fn give_faces(&self) -> Result<()> {
        let ids: Vec<ContactId> = self
            .connection
            .prepare("SELECT id FROM contacts WHERE face_background IS NULL ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if ids.is_empty() {
            return Ok(());
        }
        self.in_transaction(|store| {
            for id in ids {
                store.give_face(id)?;
            }
            Ok(())
        })
    }
}

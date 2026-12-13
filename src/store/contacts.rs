//! Contacts: everyone who has written (each a contact as their first message comes), and anyone
//! added by hand. A contact has a name and one address or more, its primary first, and what was a
//! sender's: approved, in the news, blocked. `senders` is a view of them (`schema.rs`, 11), an
//! address with its contact's flags.

use std::sync::LazyLock;

use anyhow::{Context as _, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};

use super::rows::{THREAD_SUBJECT, parse_timestamp, summary_columns, summary_row, timestamp};
use super::{Contact, ContactEdit, ContactId, EmailSummary, PictureEdit, Sender, Store};
use crate::address::Address;
use crate::contacts;
use crate::faces::Face;

/// How many faces a contact is offered (`Face::candidate`) before going without one: all but
/// unreachable while there are fewer contacts than faces.
const FACE_ATTEMPTS: u64 = 4096;

/// A contact (`contact_row`), as `c`, with its addresses (the primary first), but not its picture
/// (`Store::contact_picture`), which can be large.
static CONTACT_SELECT: LazyLock<String> = LazyLock::new(|| {
    "SELECT c.id, c.name, c.company, c.approved, c.news, c.blocked, c.first_seen_at,
            c.picture IS NOT NULL AS has_picture,
            (SELECT group_concat(a.address, char(10) ORDER BY a.position, a.address)
             FROM contact_addresses a WHERE a.contact_id = c.id) AS addresses
     FROM contacts c"
        .to_string()
});

/// SQL: whether `column` (an address) is the person's whose address is the parameter `param`:
/// that address, or another of their contact's. A thread is someone's when all the mail that came
/// in it is theirs, from any of their addresses.
pub(super) fn theirs(column: &str, param: &str) -> String {
    format!(
        "({column} = {param} COLLATE NOCASE OR {column} COLLATE NOCASE IN
          (SELECT b.address FROM contact_addresses a
           JOIN contact_addresses b ON b.contact_id = a.contact_id
           WHERE a.address = {param}))"
    )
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
        first_seen_at: first_seen.as_deref().and_then(parse_timestamp),
        has_picture: row.get("has_picture")?,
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
        static SQL: LazyLock<String> = LazyLock::new(|| {
            let theirs = |e: &str| {
                format!(
                    "{e}.role = 'received' AND {e}.from_address COLLATE NOCASE IN
                         (SELECT address FROM contact_addresses WHERE contact_id = ?1)"
                )
            };
            format!(
                "SELECT {} FROM emails e JOIN threads t ON t.id = e.thread_id
                 WHERE {}
                   AND NOT EXISTS (SELECT 1 FROM emails n
                                   WHERE n.thread_id = e.thread_id AND {}
                                     AND (n.received_at, n.id) > (e.received_at, e.id))
                   AND (?2 IS NULL OR (e.received_at, e.id) < (?2, ?3))
                 ORDER BY e.received_at DESC, e.id DESC LIMIT ?4",
                summary_columns(THREAD_SUBJECT, "e.received_at"),
                theirs("e"),
                theirs("n"),
            )
        });
        let mut statement = self.connection.prepare_cached(&SQL)?;
        let rows = statement.query_map(
            params![
                id,
                after.map(|email| timestamp(email.received_at)),
                after.map(|email| email.id.0),
                limit as i64
            ],
            summary_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The contact `address` is one of, if any (ignoring case).
    pub fn contact_of(&self, address: &str) -> Result<Option<ContactId>> {
        Ok(self
            .connection
            .prepare_cached("SELECT contact_id FROM contact_addresses WHERE address = ?1")?
            .query_row([address.trim()], |row| row.get(0))
            .optional()?)
    }

    /// An address that has written, with its contact's name and flags.
    pub fn sender(&self, address: &str) -> Result<Option<Sender>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT address, name, approved, news, blocked, first_seen_at, contact_id
                 FROM senders WHERE address = ?1",
            )?
            .query_row([address], |row| {
                let first_seen: Option<String> = row.get("first_seen_at")?;
                Ok(Sender {
                    address: row.get("address")?,
                    name: row.get("name")?,
                    approved: row.get("approved")?,
                    news: row.get("news")?,
                    blocked: row.get("blocked")?,
                    first_seen_at: first_seen.as_deref().and_then(parse_timestamp),
                    contact_id: row.get("contact_id")?,
                })
            })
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
                         name = CASE WHEN name = '' THEN ?3 ELSE name END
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

    /// Sets the flags of the contact `address` is one of, without moving their mail (for the
    /// sample mail, and an undo).
    pub fn set_sender_flags(
        &self,
        address: &str,
        approved: bool,
        news: bool,
        blocked: bool,
    ) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET approved = ?2, news = ?3, blocked = ?4
             WHERE id = (SELECT contact_id FROM contact_addresses WHERE address = ?1)",
            params![address, approved, news, blocked],
        )?;
        Ok(())
    }

    pub fn set_sender_approved(&self, address: &str, approved: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET approved = ?2
             WHERE id = (SELECT contact_id FROM contact_addresses WHERE address = ?1)",
            params![address, approved],
        )?;
        Ok(())
    }

    /// Whether the contact `address` is one of gets their mail in News (`set_sender_news`).
    pub(super) fn set_contact_news_flag(&self, address: &str, news: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE contacts SET news = ?2
             WHERE id = (SELECT contact_id FROM contact_addresses WHERE address = ?1)",
            params![address, news],
        )?;
        Ok(())
    }

    /// Saves a contact as edited, or a new one (known: approved). Its addresses are tidied
    /// (`contacts::clean_addresses`: an error says what's wrong with them), the first its primary.
    /// One that was another contact's moves here, its mail with it, filed as this contact's is
    /// (`refile_contact`); the other contact, left with no address, goes. One taken off, that
    /// has written, is a contact of its own again, as this one was. Returns its id.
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
            let mut joined = false;
            for (position, address) in addresses.iter().enumerate() {
                match store.contact_of(address)? {
                    Some(theirs) if theirs == id => {
                        store.connection.execute(
                            "UPDATE contact_addresses SET position = ?2 WHERE address = ?1",
                            params![address, position],
                        )?;
                    }
                    Some(theirs) => {
                        store.connection.execute(
                            "UPDATE contact_addresses SET contact_id = ?2, position = ?3
                             WHERE address = ?1",
                            params![address, id, position],
                        )?;
                        store.connection.execute(
                            "UPDATE contacts SET first_seen_at =
                                 (SELECT min(first_seen_at) FROM contacts WHERE id IN (?1, ?2))
                             WHERE id = ?1",
                            params![id, theirs],
                        )?;
                        store.connection.execute(
                            "DELETE FROM contacts WHERE id = ?1 AND NOT EXISTS
                                 (SELECT 1 FROM contact_addresses WHERE contact_id = ?1)",
                            [theirs],
                        )?;
                        joined = true;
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
            if joined {
                store.refile_contact(id)?;
            }
            Ok(id)
        })
    }

    /// Merges contacts `ids` into the first of them, which keeps its name, company, picture and
    /// flags (where it has no name, company or picture, the first of the others' that has one)
    /// and its primary address. The others' addresses are its own after it, in their order, their
    /// mail with them, filed as its is (`refile_contact`: into News, Sort through or Blocked);
    /// its first message is the earliest of theirs. The others go. Returns its id.
    pub fn merge_contacts(&self, ids: &[ContactId]) -> Result<ContactId> {
        let mut unique: Vec<ContactId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        let [into, others @ ..] = &unique[..] else {
            bail!("no contacts to merge");
        };
        if others.is_empty() {
            bail!("merging takes two contacts or more");
        }
        self.in_transaction(|store| {
            let kept = store.contact(*into)?.context("the contact is gone")?;
            let mut position = kept.addresses.len();
            for &other in others {
                let merged = store.contact(other)?.context("a contact is gone")?;
                for address in &merged.addresses {
                    store.connection.execute(
                        "UPDATE contact_addresses SET contact_id = ?2, position = ?3
                         WHERE address = ?1",
                        params![address, into, position],
                    )?;
                    position += 1;
                }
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
             LEFT JOIN emails e
               ON e.from_address = a.address COLLATE NOCASE AND e.role = 'received'
             WHERE c.approved AND NOT c.news AND NOT c.blocked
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
    /// flags it had: its mail stays where it is.
    fn split_off(&self, id: ContactId, address: &str) -> Result<()> {
        self.connection.execute(
            "DELETE FROM contact_addresses WHERE address = ?1 AND contact_id = ?2",
            params![address, id],
        )?;
        let written: Option<(String, String)> = self
            .connection
            .prepare_cached(
                "SELECT
                     (SELECT from_name FROM emails WHERE role = 'received'
                        AND from_address = ?1 COLLATE NOCASE
                      ORDER BY received_at DESC, id DESC LIMIT 1),
                     min(received_at)
                 FROM emails WHERE role = 'received' AND from_address = ?1 COLLATE NOCASE
                 HAVING count(*) > 0",
            )?
            .query_row([address], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((name, first_seen)) = written else {
            return Ok(());
        };
        self.connection.execute(
            "INSERT INTO contacts (name, approved, news, blocked, first_seen_at)
             SELECT ?2, approved, news, blocked, ?3 FROM contacts WHERE id = ?1",
            params![id, name.trim(), first_seen],
        )?;
        let new = ContactId(self.connection.last_insert_rowid());
        self.give_face(new)?;
        self.connection.execute(
            "INSERT INTO contact_addresses (address, contact_id, position) VALUES (?1, ?2, 0)",
            params![address, new],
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
    fn give_face(&self, id: ContactId) -> Result<()> {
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

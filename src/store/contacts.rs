//! Contacts: everyone who has written (each a contact as their first message comes), and anyone
//! added by hand. A contact has a name and one address or more, its primary first, and what was a
//! sender's: approved, in the news, blocked. `senders` is a view of them (`schema.rs`, 11), an
//! address with its contact's flags.

use std::sync::LazyLock;

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};

use super::rows::{parse_timestamp, timestamp};
use super::{Contact, ContactId, Sender, Store};
use crate::address::Address;
use crate::contacts;

/// A contact (`contact_row`), as `c`, with its addresses (the primary first), but not its picture
/// (`Store::contact_picture`), which can be large.
static CONTACT_SELECT: LazyLock<String> = LazyLock::new(|| {
    "SELECT c.id, c.name, c.approved, c.news, c.blocked, c.first_seen_at,
            c.picture IS NOT NULL AS has_picture,
            (SELECT group_concat(a.address, char(10) ORDER BY a.position, a.address)
             FROM contact_addresses a WHERE a.contact_id = c.id) AS addresses
     FROM contacts c"
        .to_string()
});

fn contact_row(row: &Row) -> rusqlite::Result<Contact> {
    let first_seen: Option<String> = row.get("first_seen_at")?;
    let addresses: Option<String> = row.get("addresses")?;
    Ok(Contact {
        id: row.get("id")?,
        name: row.get("name")?,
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
}

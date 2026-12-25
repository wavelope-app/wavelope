//! The account's address book, as far as Wavelope takes part in it (doc/remote-sync.md, "A
//! layer written from the records and read back"): approved contacts and me as cards, those in
//! the news as members of a group card, "News", that a rule the operator pastes in Fastmail files
//! by. Anyone on a card in any address book is a contact to Fastmail (past its spam filter,
//! suggested on the phone), so only those Wavelope knows are written.
//!
//! What the sync last saw of each card is kept (`cards`, migration 27): its uid, whether Wavelope
//! made it (a record's contact's uid, or the group's), whose it is, its addresses, and what
//! Wavelope last wrote of what it owns on it. From that, a card read from the server approves
//! whoever an address added to it is (made on the phone, in Fastmail's web, by its Autosaved
//! group); one deleted there makes them a new sender again, unless an address of theirs is on
//! another card; and what's to write is what differs from what was written. A card made
//! elsewhere whose addresses are all one approved contact's (or mine) is theirs, kept in step
//! as Wavelope's own are, but never deleted: leaving Approved here deletes only the cards
//! Wavelope made. It's done whenever the token reaches the address book.

use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use rusqlite::{OptionalExtension as _, Row, params};
use serde::{Deserialize, Serialize};

use super::records::digest;
use super::{ContactEdit, ContactId, PictureEdit, Store};
use crate::address;

/// The uid of Wavelope's group of those in the news: the same for every Mac and account, so the
/// rule that names it is the same everywhere, and a Mac new to the account finds the group
/// another made.
pub const NEWS_GROUP: &str = "urn:uuid:7d0c4a52-1f6b-4c3e-9b8a-5e2f61d4a9c7";
/// Its name, as the address book shows it.
pub const NEWS_GROUP_NAME: &str = "News";

/// The rule the operator pastes in Fastmail (Settings → Filters & Rules → Edit custom Sieve
/// code): mail from a member of the News group goes to News while the Mac is off. Fastmail's
/// Sieve names a folder after `INBOX.`; one it doesn't find files the mail in the Inbox.
pub fn news_rule() -> String {
    format!(
        "require [\"fileinto\", \"vnd.cyrus.jmapquery\"];\n\
         if jmapquery text:\n\
         {{\"fromContactGroupId\": \"{NEWS_GROUP}\"}}\n\
         .\n\
         {{\n  fileinto \"INBOX.News\";\n}}\n"
    )
}

/// A card as the sync last saw it on the server.
#[derive(Clone, Debug, PartialEq)]
pub struct CardRow {
    /// Its id on the server.
    pub id: String,
    pub uid: String,
    pub group: bool,
    /// Wavelope made it: a record's contact's, or the News group.
    pub ours: bool,
    /// Whose it is: Wavelope's for a contact, or one made elsewhere kept in step with them.
    pub contact_id: Option<ContactId>,
    /// Its addresses then, lowercased.
    pub emails: Vec<String>,
    /// What Wavelope last wrote of what it owns on it (`CardFields`, or a group's members).
    pub written: Option<Written>,
}

/// What Wavelope owns on a contact's card, as it writes it: their name, company, addresses (in
/// their order), language and picture (by its digest).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardFields {
    pub name: String,
    pub company: String,
    pub emails: Vec<String>,
    /// The language their mail is written in (`sk`), as a card says it.
    pub language: Option<String>,
    /// Their picture's digest (`records::digest`).
    pub photo: Option<String>,
}

/// What was written on a card of Wavelope's: a contact's fields, or the group's members (their
/// cards' uids), and the photo's blob, to give again while it's the same picture.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    #[serde(default)]
    pub fields: CardFields,
    #[serde(default)]
    pub members: BTreeSet<String>,
    /// The blob the photo was uploaded as.
    #[serde(default)]
    pub blob: Option<String>,
    /// The blob the server gives the card's photo, as it was last read: another means it was
    /// changed there.
    #[serde(default)]
    pub seen_blob: Option<String>,
}

/// A card as the server has it, as far as Wavelope reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerCard {
    pub id: String,
    pub uid: String,
    pub group: bool,
    /// `name.full`, or its parts put together.
    pub name: String,
    pub company: String,
    /// Its addresses, as the card orders them (`pref`).
    pub emails: Vec<String>,
    /// Its photo's blob, if it has one.
    pub photo: Option<String>,
}

/// A card for Wavelope to write: a contact's, made or brought up to date.
#[derive(Clone, Debug)]
pub struct CardWrite {
    /// The card on the server (none: to make).
    pub card: Option<String>,
    /// Wavelope made it: what it owns is written whole. One made elsewhere is written around
    /// what's there (`sync/cards.rs`).
    pub ours: bool,
    /// What was last written on it, if anything was: on one made elsewhere, only what Wavelope
    /// had there is ever taken off.
    pub before: Option<CardFields>,
    pub uid: String,
    pub contact: ContactId,
    pub fields: CardFields,
    /// The picture to upload (none: none, or the same one as before, `blob`).
    pub picture: Option<Vec<u8>>,
    /// The blob of the picture written before, while it's the same.
    pub blob: Option<String>,
}

/// The News group, to make or bring up to date: its members' uids.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupWrite {
    pub card: Option<String>,
    pub members: BTreeSet<String>,
}

/// What's to write to the address book.
#[derive(Clone, Debug, Default)]
pub struct CardPlan {
    pub write: Vec<CardWrite>,
    /// Cards of Wavelope's whose contact isn't approved any more, or is gone.
    pub destroy: Vec<String>,
    pub group: Option<GroupWrite>,
}

impl CardPlan {
    pub fn is_empty(&self) -> bool {
        self.write.is_empty() && self.destroy.is_empty() && self.group.is_none()
    }
}

const CARD_COLUMNS: &str = "id, uid, kind, ours, contact_id, emails, written";

fn read_card(row: &Row) -> rusqlite::Result<CardRow> {
    let emails: String = row.get("emails")?;
    let written: Option<String> = row.get("written")?;
    Ok(CardRow {
        id: row.get("id")?,
        uid: row.get("uid")?,
        group: row.get::<_, String>("kind")? == "group",
        ours: row.get("ours")?,
        contact_id: row.get("contact_id")?,
        emails: serde_json::from_str(&emails).unwrap_or_default(),
        written: written.and_then(|written| serde_json::from_str(&written).ok()),
    })
}

impl Store {
    /// The cards as the sync last saw them.
    pub fn card_rows(&self) -> Result<Vec<CardRow>> {
        let mut statement = (self.connection)
            .prepare_cached(&format!("SELECT {CARD_COLUMNS} FROM cards ORDER BY id"))?;
        let rows = statement.query_map([], read_card)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn card_row(&self, id: &str) -> Result<Option<CardRow>> {
        Ok((self.connection)
            .prepare_cached(&format!("SELECT {CARD_COLUMNS} FROM cards WHERE id = ?1"))?
            .query_row([id], read_card)
            .optional()?)
    }

    fn save_card_row(&self, row: &CardRow) -> Result<()> {
        self.connection.execute(
            "INSERT INTO cards (id, uid, kind, ours, contact_id, emails, written)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET uid = excluded.uid, kind = excluded.kind,
                 ours = excluded.ours, contact_id = excluded.contact_id,
                 emails = excluded.emails, written = excluded.written",
            params![
                row.id,
                row.uid,
                if row.group { "group" } else { "individual" },
                row.ours,
                row.contact_id,
                serde_json::to_string(&row.emails)?,
                (row.written.as_ref())
                    .map(serde_json::to_string)
                    .transpose()?,
            ],
        )?;
        Ok(())
    }

    /// Whose card `card` is: the contact whose record's uid is its (Wavelope's), or the one a
    /// card made elsewhere is kept in step with.
    pub fn card_contact(&self, card: &ServerCard) -> Result<Option<ContactId>> {
        if card.group {
            return Ok(None);
        }
        if let Some(contact) = self.contact_of_card(&card.uid)? {
            return Ok(Some(contact));
        }
        Ok(self.card_row(&card.id)?.and_then(|row| row.contact_id))
    }

    /// The contact whose record's uid `uid` is: the card is Wavelope's, theirs.
    pub fn contact_of_card(&self, uid: &str) -> Result<Option<ContactId>> {
        Ok(self
            .connection
            .query_row(
                "SELECT contact_id FROM records WHERE uid = ?1 AND contact_id IS NOT NULL",
                [uid],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Card `card` as the server has it now, read (each card the first time the sync reads the
    /// address book, then each made or changed). Whoever an address new on it is, is approved
    /// (made a contact with its name if no one is), unless they're blocked or a spammer. On a
    /// card of a contact's (Wavelope's, or one made elsewhere kept in step), a name or company
    /// changed there is the contact's here, and an address added that no one has is theirs; a
    /// photo changed there (`photo`, as a picture) is theirs too. A card made elsewhere whose
    /// addresses are all one approved contact's (or mine), and who has no other, is theirs from
    /// then on, what they lack here taken from it (`link`). Whether anything here changed.
    pub fn card_seen(&self, card: &ServerCard, photo: Option<&[u8]>) -> Result<bool> {
        self.in_transaction(|store| {
            let before = store.card_row(&card.id)?;
            // One that's no address (`jana@`) is passed over, not what else the card says.
            let emails: Vec<String> = (card.emails.iter())
                .map(|email| email.trim().to_lowercase())
                .filter(|email| address::is_valid(email))
                .collect();
            let made_here = match card.group {
                true => None,
                false => store.contact_of_card(&card.uid)?,
            };
            // Once Wavelope's, always: the card of a contact gone here (merged, or made after
            // a restore's point) is Wavelope's to delete, not one made elsewhere.
            let ours = made_here.is_some()
                || card.uid == NEWS_GROUP
                || before.as_ref().is_some_and(|row| row.ours);
            let mut contact = made_here.or_else(|| {
                (before.as_ref())
                    .filter(|_| !card.group)
                    .and_then(|row| row.contact_id)
            });
            let mut written = before.as_ref().and_then(|row| row.written.clone());
            let mut changed = false;
            if !card.group {
                let seen: BTreeSet<&String> =
                    (before.iter()).flat_map(|row| row.emails.iter()).collect();
                let added: Vec<&String> = emails
                    .iter()
                    .filter(|email| !seen.contains(email))
                    .collect();
                if let Some(contact) = contact {
                    changed |= store.read_back(contact, card, &added, written.as_ref())?;
                    if let Some(photo) = photo {
                        changed |= store.photo_read_back(contact, photo)?;
                    }
                    if let Some(written) = &mut written {
                        written.seen_blob = card.photo.clone();
                    }
                    // An address added to one made elsewhere approves them, as on any.
                    if !ours {
                        changed |= store.approve_from_card(&card.name, &added)?;
                    }
                } else {
                    changed |= store.approve_from_card(&card.name, &added)?;
                    if !ours && let Some(linked) = store.link(card, &emails)? {
                        contact = Some(linked);
                        changed = true;
                    }
                }
            }
            store.save_card_row(&CardRow {
                id: card.id.clone(),
                uid: card.uid.clone(),
                group: card.group,
                ours,
                contact_id: contact,
                emails,
                written,
            })?;
            Ok(changed)
        })
    }

    /// Card `card`, made elsewhere, with `emails`, kept in step with whoever has them all from
    /// now on, if that's one contact, approved or me, who has no other card of theirs: what
    /// they lack here (a name, a company) is the card's first. Who, if anyone.
    fn link(&self, card: &ServerCard, emails: &[String]) -> Result<Option<ContactId>> {
        let mut whose = BTreeSet::new();
        for email in emails {
            match self.contact_of(email)? {
                Some(id) => whose.insert(id),
                None => return Ok(None),
            };
        }
        let [id] = whose.into_iter().collect::<Vec<_>>()[..] else {
            return Ok(None);
        };
        let Some(here) = self.contact(id)? else {
            return Ok(None);
        };
        if !(here.approved || here.me) || here.blocked || here.spam {
            return Ok(None);
        }
        let taken: bool = (self.connection)
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM cards
                                WHERE contact_id = ?1 AND id <> ?2 AND kind <> 'group')",
            )?
            .query_row(params![id, card.id], |row| row.get(0))?;
        if taken {
            return Ok(None);
        }
        let name = (here.name.trim().is_empty() && !card.name.trim().is_empty())
            .then(|| card.name.trim().to_string());
        let company = (here.company.trim().is_empty() && !card.company.trim().is_empty())
            .then(|| card.company.trim().to_string());
        if name.is_some() || company.is_some() {
            self.save_contact(&ContactEdit {
                id: Some(id),
                name: name.unwrap_or(here.name),
                company: company.unwrap_or(here.company),
                addresses: here.addresses,
                ..ContactEdit::default()
            })?;
        }
        log::info!(
            "cards: card {} made elsewhere kept in step with contact {id}",
            card.id
        );
        Ok(Some(id))
    }

    /// A photo on card `card`, made elsewhere and just linked to contact `contact` (`link`), as
    /// a picture: theirs here if they have none.
    pub fn card_photo_taken(&self, contact: ContactId, picture: &[u8]) -> Result<bool> {
        if self.contact_picture(contact)?.is_some() {
            return Ok(false);
        }
        self.photo_read_back(contact, picture)
    }

    /// On contact `contact`'s card (Wavelope's, or kept in step): what was changed there since it
    /// was written is theirs here (a name, a company; an address added that no one has).
    fn read_back(
        &self,
        contact: ContactId,
        card: &ServerCard,
        added: &[&String],
        written: Option<&Written>,
    ) -> Result<bool> {
        let Some(here) = self.contact(contact)? else {
            return Ok(false);
        };
        let wrote = written.map(|written| &written.fields);
        let name = card.name.trim();
        let company = card.company.trim();
        let renamed = wrote.is_some_and(|wrote| wrote.name != name) && name != here.name;
        let moved = wrote.is_some_and(|wrote| wrote.company != company) && company != here.company;
        let mut addresses = here.addresses.clone();
        for address in added {
            if self.contact_of(address)?.is_none() {
                addresses.push((*address).clone());
            }
        }
        if !renamed && !moved && addresses == here.addresses {
            return Ok(false);
        }
        log::info!("cards: contact {contact} changed on their card");
        self.save_contact(&ContactEdit {
            id: Some(contact),
            name: if renamed { name.to_string() } else { here.name },
            company: if moved {
                company.to_string()
            } else {
                here.company
            },
            addresses,
            ..ContactEdit::default()
        })?;
        Ok(true)
    }

    /// A photo put on contact `contact`'s card elsewhere, as a picture: theirs here, unless it's
    /// the one they have.
    fn photo_read_back(&self, contact: ContactId, picture: &[u8]) -> Result<bool> {
        let had = self.contact_picture(contact)?;
        if had.as_deref().map(digest) == Some(digest(picture)) {
            return Ok(false);
        }
        let Some(here) = self.contact(contact)? else {
            return Ok(false);
        };
        log::info!("cards: contact {contact} has the picture on their card");
        self.save_contact(&ContactEdit {
            id: Some(contact),
            name: here.name,
            company: here.company,
            addresses: here.addresses,
            picture: PictureEdit::Set(picture.to_vec()),
            ..ContactEdit::default()
        })?;
        Ok(true)
    }

    /// The addresses `added` to a card made elsewhere, named `name`: whoever they are is
    /// approved, unless blocked, a spammer, or me. Those no one has are a contact with that name,
    /// or join the one the card's others are, if one is.
    fn approve_from_card(&self, name: &str, added: &[&String]) -> Result<bool> {
        let mut changed = false;
        let mut theirs = Vec::new();
        let mut unknown = Vec::new();
        for address in added {
            match self.contact_of(address)? {
                Some(id) => theirs.push(id),
                None => unknown.push((*address).clone()),
            }
        }
        theirs.dedup();
        for &id in &theirs {
            let Some(contact) = self.contact(id)? else {
                continue;
            };
            if contact.approved || contact.blocked || contact.spam || contact.me {
                continue;
            }
            log::info!("cards: contact {id} approved, on a card made elsewhere");
            self.set_sender_approved(id, true)?;
            changed = true;
        }
        if unknown.is_empty() {
            return Ok(changed);
        }
        let join = match theirs.as_slice() {
            [one] => self.contact(*one)?.filter(|contact| contact.approved),
            _ => None,
        };
        let id = match join {
            Some(contact) => {
                let mut addresses = contact.addresses.clone();
                addresses.extend(unknown);
                self.save_contact(&ContactEdit {
                    id: Some(contact.id),
                    name: contact.name,
                    company: contact.company,
                    addresses,
                    ..ContactEdit::default()
                })?
            }
            // A new contact, known: approved.
            None => self.save_contact(&ContactEdit {
                id: None,
                name: name.trim().to_string(),
                addresses: unknown,
                ..ContactEdit::default()
            })?,
        };
        log::info!("cards: contact {id} has the addresses on a card made elsewhere");
        Ok(true)
    }

    /// Card `id` deleted on the server (by hand, or by Fastmail's own Block): whoever was on it
    /// is a new sender again, unless an address of theirs is on another card. Me never. Whether
    /// anything here changed.
    pub fn card_gone(&self, id: &str) -> Result<bool> {
        self.in_transaction(|store| {
            let Some(row) = store.card_row(id)? else {
                return Ok(false);
            };
            store
                .connection
                .execute("DELETE FROM cards WHERE id = ?1", [id])?;
            if row.group {
                return Ok(false);
            }
            let on_cards: BTreeSet<String> = (store.card_rows()?.into_iter())
                .filter(|other| !other.group)
                .flat_map(|other| other.emails)
                .collect();
            let mut whose: Vec<ContactId> = Vec::new();
            for address in &row.emails {
                if let Some(contact) = store.contact_of(address)?
                    && !whose.contains(&contact)
                {
                    whose.push(contact);
                }
            }
            let mut changed = false;
            for id in whose {
                let Some(contact) = store.contact(id)? else {
                    continue;
                };
                let elsewhere = (contact.addresses.iter())
                    .any(|address| on_cards.contains(&address.to_lowercase()));
                if contact.me || !contact.approved || elsewhere {
                    continue;
                }
                log::info!("cards: contact {id} is a new sender again, their card deleted");
                store.set_sender_approved(id, false)?;
                store.set_sender_spam(id, false)?;
                changed = true;
            }
            Ok(changed)
        })
    }

    /// Every card that the server no longer has, of those here (the address book read whole
    /// again): gone, as `card_gone`.
    pub fn cards_not_in(&self, ids: &BTreeSet<String>) -> Result<bool> {
        let mut changed = false;
        for row in self.card_rows()? {
            if !ids.contains(&row.id) {
                changed |= self.card_gone(&row.id)?;
            }
        }
        Ok(changed)
    }

    /// Contact `id`'s card as Wavelope writes it.
    fn card_fields(&self, id: ContactId) -> Result<Option<(CardFields, Option<Vec<u8>>)>> {
        let Some(contact) = self.contact(id)? else {
            return Ok(None);
        };
        let language = match contact.addresses.first() {
            Some(first) => self.language_rule_for(first)?,
            None => None,
        };
        let picture = self.contact_picture(id)?;
        let fields = CardFields {
            name: contact.name.trim().to_string(),
            company: contact.company.trim().to_string(),
            emails: (contact.addresses.iter())
                .map(|address| address.to_lowercase())
                .collect(),
            language: language.map(|language| {
                let code = language.code();
                code.split('_').next().unwrap_or(code).to_string()
            }),
            photo: picture.as_deref().map(digest),
        };
        Ok(Some((fields, picture)))
    }

    /// What's to write to the address book: a card for each approved contact and me that has
    /// none (made by Wavelope, or elsewhere with one of their addresses), Wavelope's brought up
    /// to date where they changed here, those of contacts no longer approved deleted, and the
    /// News group with its members, those in the news.
    pub fn cards_to_write(&self) -> Result<CardPlan> {
        let rows = self.card_rows()?;
        let mut plan = CardPlan::default();
        // Who has a card, made by Wavelope or elsewhere: by their addresses.
        let mut by_address: HashMap<&str, &CardRow> = HashMap::new();
        for row in rows.iter().filter(|row| !row.group) {
            for email in &row.emails {
                by_address.entry(email.as_str()).or_insert(row);
            }
        }
        let wanted: Vec<_> = (self.contacts()?.into_iter())
            .filter(|contact| (contact.approved || contact.me) && !contact.blocked)
            .filter(|contact| !contact.addresses.is_empty())
            .collect();
        let mut members = BTreeSet::new();
        for contact in &wanted {
            // Their card: Wavelope's, or one made elsewhere kept in step with them.
            let theirs = |row: &&CardRow| !row.group && row.contact_id == Some(contact.id);
            let ours = (rows.iter().filter(theirs))
                .find(|row| row.ours)
                .or_else(|| rows.iter().find(theirs));
            let card = ours.or_else(|| {
                (contact.addresses.iter())
                    .find_map(|address| by_address.get(address.to_lowercase().as_str()).copied())
            });
            if contact.news && contact.approved {
                match card {
                    Some(card) => {
                        members.insert(card.uid.clone());
                    }
                    // Made with this write: its record's uid.
                    None => {
                        if let Some(record) = self.record_of(contact.id)? {
                            members.insert(record.uid);
                        }
                    }
                }
            }
            // One made elsewhere that isn't theirs alone is left as it is: there's no second.
            if card.is_some_and(|card| card.contact_id != Some(contact.id)) {
                continue;
            }
            let Some((fields, picture)) = self.card_fields(contact.id)? else {
                continue;
            };
            let written = ours.and_then(|row| row.written.as_ref());
            if written.is_some_and(|written| written.fields == fields) {
                continue;
            }
            let uid = match ours {
                Some(row) => row.uid.clone(),
                None => self.keep_contact(contact.id)?,
            };
            let same_photo = written.filter(|written| written.fields.photo == fields.photo);
            plan.write.push(CardWrite {
                card: ours.map(|row| row.id.clone()),
                ours: ours.is_none_or(|row| row.ours),
                before: written.map(|written| written.fields.clone()),
                uid,
                contact: contact.id,
                blob: same_photo.and_then(|written| written.blob.clone()),
                picture: match same_photo {
                    Some(_) => None,
                    None => picture,
                },
                fields,
            });
        }
        // Wavelope's cards of those who left Approved (or are gone): deleted.
        let wanted_ids: BTreeSet<ContactId> = wanted.iter().map(|contact| contact.id).collect();
        for row in rows.iter().filter(|row| row.ours && !row.group) {
            if !row.contact_id.is_some_and(|id| wanted_ids.contains(&id)) {
                plan.destroy.push(row.id.clone());
            }
        }
        let group = rows.iter().find(|row| row.group && row.uid == NEWS_GROUP);
        let written = group.and_then(|row| row.written.as_ref());
        if written.is_none_or(|written| written.members != members) {
            plan.group = Some(GroupWrite {
                card: group.map(|row| row.id.clone()),
                members,
            });
        }
        Ok(plan)
    }

    /// Contact card `write` is on the server as `id`, its photo uploaded as `blob`: as it was
    /// written, or found to be so already.
    pub fn card_written(&self, write: &CardWrite, id: &str, blob: Option<&str>) -> Result<()> {
        let seen_blob = (self.card_row(id)?)
            .and_then(|row| row.written)
            .and_then(|written| written.seen_blob);
        self.save_card_row(&CardRow {
            id: id.to_string(),
            uid: write.uid.clone(),
            group: false,
            ours: write.ours,
            contact_id: Some(write.contact),
            emails: write.fields.emails.clone(),
            written: Some(Written {
                fields: write.fields.clone(),
                members: BTreeSet::new(),
                blob: blob.map(str::to_string),
                seen_blob,
            }),
        })
    }

    /// The News group is on the server as `id`, with `members`.
    pub fn group_written(&self, id: &str, members: &BTreeSet<String>) -> Result<()> {
        self.save_card_row(&CardRow {
            id: id.to_string(),
            uid: NEWS_GROUP.to_string(),
            group: true,
            ours: true,
            contact_id: None,
            emails: Vec::new(),
            written: Some(Written {
                members: members.clone(),
                ..Written::default()
            }),
        })
    }

    /// Card `id`, Wavelope's, deleted on the server.
    pub fn card_destroyed(&self, id: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM cards WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The blob the server gives card `id`'s photo, as last read: whether to read it again.
    pub fn card_photo_seen(&self, id: &str) -> Result<Option<String>> {
        Ok((self.card_row(id)?)
            .and_then(|row| row.written)
            .and_then(|written| written.seen_blob))
    }
}

#[cfg(test)]
mod tests;

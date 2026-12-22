//! Merging contacts: two or more made one, for good. What they differ in that one contact can have
//! only one of (a name, a picture, a company, where their mail goes, their language) is a choice
//! (`Store::merging`), and the merge keeps what's picked (`Store::merge_contacts_keeping`).

use anyhow::{Context as _, Result, bail};
use rusqlite::params;

use super::{Contact, ContactId, ContactStatus, Store};
use crate::spelling::{self, Language};

/// What contacts being merged can differ in, one of them kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MergeField {
    Name,
    Picture,
    Company,
    /// Where their mail goes: approved or not, in the news, blocked, a spammer.
    Mail,
    /// The language mail to them starts in.
    Language,
}

impl MergeField {
    /// In the order they're asked about.
    pub const ALL: [MergeField; 5] = [
        MergeField::Name,
        MergeField::Picture,
        MergeField::Company,
        MergeField::Mail,
        MergeField::Language,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MergeField::Name => "Name",
            MergeField::Picture => "Picture",
            MergeField::Company => "Company",
            MergeField::Mail => "Mail goes to",
            MergeField::Language => "Language",
        }
    }

    /// As the log has it.
    pub fn code(self) -> &'static str {
        match self {
            MergeField::Name => "name",
            MergeField::Picture => "picture",
            MergeField::Company => "company",
            MergeField::Mail => "mail",
            MergeField::Language => "language",
        }
    }
}

/// One of the values to pick from: contact `of`'s (the first who has it), as it `says`. A
/// picture's says whose it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeOption {
    pub of: ContactId,
    pub says: String,
}

/// A field the contacts differ in: two values or more. The first is kept unless another's picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeChoice {
    pub field: MergeField,
    pub options: Vec<MergeOption>,
}

/// A field, and the contact whose value is kept: one for each field at most.
pub type MergePick = (MergeField, ContactId);

/// Contacts about to be merged (`Store::merging`).
#[derive(Clone, Debug, PartialEq)]
pub struct Merging {
    /// The one they're merged into.
    pub into: Contact,
    /// The others, in their order: they go.
    pub others: Vec<Contact>,
    /// What they differ in, in `MergeField::ALL`'s order.
    pub choices: Vec<MergeChoice>,
}

/// Where `contact`'s mail goes, as it's picked from.
fn mail_goes_to(contact: &Contact) -> &'static str {
    match (contact.status(), contact.news) {
        (ContactStatus::Blocked, _) => "Blocked",
        (ContactStatus::Spammer, _) => "Spam",
        (ContactStatus::Known, true) => "News",
        (ContactStatus::Known, false) => "Inbox",
        (ContactStatus::New, true) => "News, as a new sender",
        (ContactStatus::New, false) => "Inbox, as a new sender",
    }
}

impl Store {
    /// Contacts `ids` as they'd be merged (`merge_contacts`): into which, and what they differ in.
    /// One with no name, company or picture has nothing to pick there. Mine stays mine: where
    /// mail goes and a language aren't asked about me.
    pub fn merging(&self, ids: &[ContactId]) -> Result<Merging> {
        let mut contacts = (self.merge_order(ids)?.into_iter())
            .map(|id| self.contact(id)?.context("a contact is gone"))
            .collect::<Result<Vec<_>>>()?;
        let mut choices = Vec::new();
        for field in MergeField::ALL {
            // Each value once, with whose it is: what tells them apart, and what's said.
            let mut values: Vec<(Vec<u8>, MergeOption)> = Vec::new();
            for contact in &contacts {
                let Some((value, says)) = self.merge_value(field, contact)? else {
                    continue;
                };
                if !values.iter().any(|(other, _)| *other == value) {
                    let of = contact.id;
                    values.push((value, MergeOption { of, says }));
                }
            }
            let asked = match field {
                MergeField::Mail | MergeField::Language => !contacts[0].me,
                MergeField::Name | MergeField::Picture | MergeField::Company => true,
            };
            if asked && values.len() > 1 {
                let options = values.into_iter().map(|(_, option)| option).collect();
                choices.push(MergeChoice { field, options });
            }
        }
        let into = contacts.remove(0);
        Ok(Merging {
            into,
            others: contacts,
            choices,
        })
    }

    /// `contact`'s value of `field`, as it's told from another's, and what it says; none, they
    /// have none.
    fn merge_value(
        &self,
        field: MergeField,
        contact: &Contact,
    ) -> Result<Option<(Vec<u8>, String)>> {
        let text = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| (text.as_bytes().to_vec(), text.to_string()))
        };
        Ok(match field {
            MergeField::Name => text(&contact.name),
            MergeField::Company => text(&contact.company),
            MergeField::Picture => (self.contact_picture(contact.id)?)
                .map(|picture| (picture, contact.shown_name().to_string())),
            MergeField::Mail => text(mail_goes_to(contact)),
            MergeField::Language => text(self.starts_in(contact)?.label()),
        })
    }

    /// The language mail to `contact` starts in: their rule's, or the default.
    fn starts_in(&self, contact: &Contact) -> Result<Language> {
        let rule = self.contact_language(contact)?;
        Ok(rule.map_or_else(|| spelling::default_language(self), |rule| rule.language))
    }

    /// Contacts `ids` in the order they're merged, each once: into the first, or into me, if I'm
    /// among them.
    fn merge_order(&self, ids: &[ContactId]) -> Result<Vec<ContactId>> {
        let mut unique: Vec<ContactId> = Vec::new();
        for &id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        if let Some(me) = self.me()?.map(|me| me.id)
            && let Some(at) = unique.iter().position(|&id| id == me)
        {
            unique[..=at].rotate_right(1);
        }
        match unique.len() {
            0 => bail!("no contacts to merge"),
            1 => bail!("merging takes two contacts or more"),
            _ => Ok(unique),
        }
    }

    /// `merge_contacts_keeping` with nothing picked: the first's values are kept.
    pub fn merge_contacts(&self, ids: &[ContactId]) -> Result<ContactId> {
        self.merge_contacts_keeping(ids, &[])
    }

    /// Merges contacts `ids` into the first of them, which keeps its name, company, picture and
    /// flags (where it has no name, company or picture, the first of the others' that has one),
    /// but for what's in `picks`, kept from the contact picked; and its addresses, first. Me among
    /// them, it's me they're merged into, wherever I am: their addresses are mine then, and my
    /// flags stay. The others' addresses are its own after it, in their order, their mail with
    /// them, filed as its is (`refile_contact`: into News, Sort through or Blocked); its first
    /// message is the earliest of theirs. A language picked, mail to each of its addresses starts
    /// in it; none picked, each keeps its own. The others go. Returns its id.
    pub fn merge_contacts_keeping(
        &self,
        ids: &[ContactId],
        picks: &[MergePick],
    ) -> Result<ContactId> {
        let order = self.merge_order(ids)?;
        let (into, others) = (order[0], &order[1..]);
        self.in_transaction(|store| {
            let kept = store.contact(into)?.context("the contact is gone")?;
            let mut language = None;
            // What's picked goes on the one kept first, while the others are still here.
            for &(field, from) in picks {
                if !order.contains(&from) {
                    bail!("contact {from}, picked from, isn't among those merged");
                }
                let from = store.contact(from)?.context("a contact is gone")?;
                match field {
                    MergeField::Language if !kept.me => language = Some(store.starts_in(&from)?),
                    MergeField::Mail if !kept.me => {
                        store.connection.execute(
                            "UPDATE contacts SET approved = ?2, news = ?3, blocked = ?4, spam = ?5
                             WHERE id = ?1",
                            params![into, from.approved, from.news, from.blocked, from.spam],
                        )?;
                    }
                    MergeField::Language | MergeField::Mail => {}
                    MergeField::Name => {
                        store.connection.execute(
                            "UPDATE contacts SET name = ?2 WHERE id = ?1",
                            params![into, from.name.trim()],
                        )?;
                    }
                    MergeField::Company => {
                        store.connection.execute(
                            "UPDATE contacts SET company = ?2 WHERE id = ?1",
                            params![into, from.company.trim()],
                        )?;
                    }
                    MergeField::Picture => {
                        store.connection.execute(
                            "UPDATE contacts SET picture =
                                 (SELECT picture FROM contacts WHERE id = ?2)
                             WHERE id = ?1",
                            params![into, from.id],
                        )?;
                    }
                }
            }
            // Merged, they're kept on the server (`records.rs`), and each of the others' records
            // is a tombstone merged into theirs.
            let into_uid = store.keep_contact(into)?;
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
            if let Some(language) = language {
                let merged = store.contact(into)?.context("the contact is gone")?;
                store.set_contact_language(&merged.addresses, language)?;
            }
            store.refile_contact(into)?;
            Ok(into)
        })
    }
}

#[cfg(test)]
mod tests;

//! The sync's side of the address book (`store/cards.rs`, doc/remote-sync.md): once the operator
//! has said Waterway may write to it (`Store::cards_wanted`) and the token reaches it, the cards
//! are read (all of them the first time, then `ContactCard/changes`), each as it comes, before
//! the mail of the pass; and what's to write is written with the queue: approved contacts' and
//! mine, in the default address book, each with its record's uid; Waterway's cards of those who
//! left Approved deleted; and the News group, its members those in the news.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicU64;

use anyhow::Result;
use serde_json::{Map, Value, json};

use super::{Engine, Event, call};
use crate::jmap::{self, Client};
use crate::store::cards::{
    CardFields, CardPlan, CardWrite, NEWS_GROUP, NEWS_GROUP_NAME, ServerCard,
};
use crate::store::records::digest;

/// `sync_state`'s: the address book's state as last read, and the default address book's id.
const CARD_STATE: &str = "card_state";
const ADDRESS_BOOK: &str = "address_book";
/// How many cards one `ContactCard/query` lists, and one `ContactCard/set` writes.
const PAGE: usize = 500;
const WRITES: usize = 50;
/// What's read of a card.
const PROPERTIES: [&str; 7] = [
    "id",
    "uid",
    "kind",
    "name",
    "organizations",
    "emails",
    "media",
];
const PHOTO_TYPE: &str = "image/png";

/// Card `value`, as the server gives it (JSContact, RFC 9553), as far as Waterway reads it.
pub(super) fn server_card(value: &Value) -> Option<ServerCard> {
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
    let name = &value["name"];
    let mut full = text(&name["full"]);
    if full.is_empty() {
        let parts: Vec<String> = (name["components"].as_array().into_iter().flatten())
            .filter(|part| part["kind"] != "separator")
            .map(|part| text(&part["value"]))
            .filter(|part| !part.is_empty())
            .collect();
        full = parts.join(" ");
    }
    let sorted = |map: &Value| -> Vec<Value> {
        let mut entries: Vec<(&String, &Value)> = map.as_object().into_iter().flatten().collect();
        entries.sort_by_key(|(key, entry)| (entry["pref"].as_u64().unwrap_or(u64::MAX), *key));
        entries
            .into_iter()
            .map(|(_, entry)| entry.clone())
            .collect()
    };
    let photo = sorted(&value["media"])
        .into_iter()
        .filter(|media| media["kind"] == "photo")
        .find_map(|media| media["blobId"].as_str().map(str::to_string));
    Some(ServerCard {
        id: value["id"].as_str()?.to_string(),
        uid: value["uid"].as_str()?.to_string(),
        group: value["kind"] == "group",
        name: full,
        company: (sorted(&value["organizations"]).first())
            .map(|organization| text(&organization["name"]))
            .unwrap_or_default(),
        emails: (sorted(&value["emails"]).iter())
            .map(|email| text(&email["address"]))
            .filter(|address| !address.is_empty())
            .collect(),
        photo,
    })
}

/// What Waterway owns on a contact's card, as a patch (or the card's own properties): the
/// whole of each.
fn owned(fields: &CardFields, blob: Option<&str>) -> Map<String, Value> {
    let mut card = Map::new();
    card.insert("name".into(), json!({"@type": "Name", "full": fields.name}));
    card.insert(
        "organizations".into(),
        match fields.company.is_empty() {
            true => Value::Null,
            false => json!({"o1": {"@type": "Organization", "name": fields.company}}),
        },
    );
    let emails: Map<String, Value> = (fields.emails.iter().enumerate())
        .map(|(index, address)| {
            (
                format!("e{}", index + 1),
                json!({"@type": "EmailAddress", "address": address, "pref": index + 1}),
            )
        })
        .collect();
    card.insert("emails".into(), Value::Object(emails));
    card.insert(
        "preferredLanguages".into(),
        match &fields.language {
            Some(language) => json!({"l1": {"@type": "LanguagePref", "language": language}}),
            None => Value::Null,
        },
    );
    card.insert(
        "media".into(),
        match blob {
            Some(blob) => json!({"photo": {"@type": "Media", "kind": "photo", "blobId": blob,
                                           "mediaType": PHOTO_TYPE}}),
            None => Value::Null,
        },
    );
    card
}

/// The group's members, as a card has them.
fn members(uids: &BTreeSet<String>) -> Value {
    Value::Object(uids.iter().map(|uid| (uid.clone(), json!(true))).collect())
}

/// A card made with its properties, nothing in it null.
fn made(mut card: Map<String, Value>) -> Value {
    card.retain(|_, value| !value.is_null());
    Value::Object(card)
}

impl Engine {
    /// The address book's account, if Waterway reads and writes it: the token reaches it and
    /// the operator said so.
    fn cards_account(&self, client: &Client) -> Result<Option<String>> {
        let Some(account) = client.session.contacts_account() else {
            return Ok(None);
        };
        Ok((self.store().cards_wanted()? == Some(true)).then_some(account))
    }

    /// The cards the server has that changed since they were last read (all of them the first
    /// time, or when it can't say what changed): what each does here.
    pub(super) fn read_cards(&mut self, client: &Client) -> Result<()> {
        let Some(account) = self.cards_account(client)? else {
            return Ok(());
        };
        let mut changed = false;
        match self.store().sync_value(CARD_STATE)? {
            None => changed |= self.read_all_cards(client, &account)?,
            Some(mut since) => loop {
                self.go_on()?;
                let responses = client.request(vec![call(
                    "ContactCard/changes",
                    json!({"accountId": account, "sinceState": since}),
                    "c",
                )])?;
                let changes: jmap::Changes = match responses.get("c") {
                    Ok(changes) => changes,
                    Err(error)
                        if error
                            .downcast_ref::<jmap::MethodError>()
                            .is_some_and(|error| error.kind == "cannotCalculateChanges") =>
                    {
                        log::warn!("cards: the server can't say what changed: all again");
                        changed |= self.read_all_cards(client, &account)?;
                        break;
                    }
                    Err(error) => return Err(error),
                };
                anyhow::ensure!(
                    !changes.has_more_changes || changes.new_state != since,
                    "ContactCard/changes returned more pages without advancing"
                );
                let ids: Vec<String> = (changes.created.iter())
                    .chain(&changes.updated)
                    .cloned()
                    .collect();
                for card in self.get_cards(client, &account, &ids)? {
                    changed |= self.take_card(client, &account, &card)?;
                }
                for id in &changes.destroyed {
                    changed |= self.store().card_gone(id)?;
                }
                self.store()
                    .set_sync_value(CARD_STATE, &changes.new_state)?;
                since = changes.new_state;
                if !changes.has_more_changes {
                    break;
                }
            },
        }
        if changed {
            self.tell(Event::Changed);
        }
        Ok(())
    }

    /// Every card the server has: the state first, so what changes as they're read is read
    /// again after; those here the server doesn't have, gone.
    fn read_all_cards(&mut self, client: &Client, account: &str) -> Result<bool> {
        let responses = client.request(vec![call(
            "ContactCard/get",
            json!({"accountId": account, "ids": []}),
            "s",
        )])?;
        let state: jmap::Got<Value> = responses.get("s")?;
        let mut ids = Vec::new();
        loop {
            self.go_on()?;
            let responses = client.request(vec![call(
                "ContactCard/query",
                json!({"accountId": account, "position": ids.len(), "limit": PAGE}),
                "q",
            )])?;
            let queried: jmap::Queried = responses.get("q")?;
            let count = queried.ids.len();
            ids.extend(queried.ids);
            if count < PAGE {
                break;
            }
        }
        log::info!("cards: the address book has {} cards", ids.len());
        let mut changed = false;
        for card in self.get_cards(client, account, &ids)? {
            changed |= self.take_card(client, account, &card)?;
        }
        let ids: BTreeSet<String> = ids.into_iter().collect();
        changed |= self.store().cards_not_in(&ids)?;
        self.store().set_sync_value(CARD_STATE, &state.state)?;
        Ok(changed)
    }

    fn get_cards(&mut self, client: &Client, account: &str, ids: &[String]) -> Result<Vec<Value>> {
        let mut cards = Vec::new();
        for ids in ids.chunks(client.max_get().min(PAGE)) {
            self.go_on()?;
            let responses = client.request(vec![call(
                "ContactCard/get",
                json!({"accountId": account, "ids": ids, "properties": PROPERTIES}),
                "g",
            )])?;
            let got: jmap::Got<Value> = responses.get("g")?;
            cards.extend(got.list);
        }
        Ok(cards)
    }

    /// Card `value`, read: what it does here (`Store::card_seen`). On a card of Waterway's, a
    /// photo put there elsewhere is the contact's picture.
    fn take_card(&mut self, client: &Client, account: &str, value: &Value) -> Result<bool> {
        let Some(card) = server_card(value) else {
            log::warn!("cards: a card without an id or uid: {}", value["id"]);
            return Ok(false);
        };
        let store = self.store();
        let contact = match card.group {
            true => None,
            false => store.contact_of_card(&card.uid)?,
        };
        let photo = match (contact, &card.photo) {
            (Some(contact), Some(blob))
                if store.card_photo_seen(&card.id)?.as_ref() != Some(blob) =>
            {
                let bytes =
                    client.download_from(account, blob, "photo", PHOTO_TYPE, &AtomicU64::new(0))?;
                let had = store.contact_picture(contact)?.as_deref().map(digest);
                // Waterway's own, as it was uploaded: the same picture.
                if had == Some(digest(&bytes)) {
                    None
                } else {
                    match crate::contact_picture::load(&bytes) {
                        Ok(image) => {
                            let crop = crate::contact_picture::Crop::middle(image.dimensions());
                            crate::contact_picture::cropped(&image, crop)
                                .ok()
                                .map(|(png, _)| png)
                        }
                        Err(error) => {
                            log::warn!("cards: card {}'s photo isn't a picture: {error}", card.id);
                            None
                        }
                    }
                }
            }
            _ => None,
        };
        self.store().card_seen(&card, photo.as_deref())
    }

    /// The default address book, where Waterway's cards go.
    fn address_book(&mut self, client: &Client, account: &str) -> Result<String> {
        if let Some(book) = self.store().sync_value(ADDRESS_BOOK)? {
            return Ok(book);
        }
        let responses = client.request(vec![call(
            "AddressBook/get",
            json!({"accountId": account, "properties": ["id", "name", "isDefault"]}),
            "b",
        )])?;
        let got: jmap::Got<Value> = responses.get("b")?;
        let book = (got.list.iter())
            .find(|book| book["isDefault"] == true)
            .or(got.list.first())
            .and_then(|book| book["id"].as_str())
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("the account has no address book"))?;
        self.store().set_sync_value(ADDRESS_BOOK, &book)?;
        Ok(book)
    }

    /// Writes what's to write to the address book (`Store::cards_to_write`), a batch at a time.
    /// What the server refuses is said in the log, and tried again with the next.
    pub(super) fn write_cards(&mut self, client: &Client) -> Result<()> {
        if client.read_only() {
            return Ok(());
        }
        let Some(account) = self.cards_account(client)? else {
            return Ok(());
        };
        // Not before the address book was read once: what's there decides what's made.
        if self.store().sync_value(CARD_STATE)?.is_none() {
            return Ok(());
        }
        let plan = self.store().cards_to_write()?;
        if plan.is_empty() {
            return Ok(());
        }
        let book = self.address_book(client, &account)?;
        let CardPlan {
            write,
            destroy,
            group,
        } = plan;
        let mut batches: Vec<&[CardWrite]> = write.chunks(WRITES).collect();
        if batches.is_empty() {
            batches.push(&[]);
        }
        let mut destroy = Some(destroy);
        let mut group = group;
        for batch in batches {
            self.go_on()?;
            let mut create = Map::new();
            let mut update = Map::new();
            let mut blobs: Vec<Option<String>> = Vec::new();
            for (index, write) in batch.iter().enumerate() {
                let blob = match &write.picture {
                    Some(bytes) => Some(client.upload_to(&account, bytes, PHOTO_TYPE)?),
                    None => write.blob.clone().filter(|_| write.fields.photo.is_some()),
                };
                let owned = owned(&write.fields, blob.as_deref());
                match &write.card {
                    Some(id) => {
                        update.insert(id.clone(), Value::Object(owned));
                    }
                    None => {
                        let mut card = owned;
                        card.insert("@type".into(), json!("Card"));
                        card.insert("version".into(), json!("1.0"));
                        card.insert("kind".into(), json!("individual"));
                        card.insert("uid".into(), json!(write.uid));
                        card.insert("addressBookIds".into(), json!({&book: true}));
                        create.insert(format!("c{index}"), made(card));
                    }
                }
                blobs.push(blob);
            }
            let group_write = group.take();
            if let Some(group) = &group_write {
                match &group.card {
                    Some(id) => {
                        update.insert(id.clone(), json!({"members": members(&group.members)}));
                    }
                    None => {
                        create.insert(
                            "g".into(),
                            json!({"@type": "Card", "version": "1.0", "kind": "group",
                                   "uid": NEWS_GROUP, "addressBookIds": {&book: true},
                                   "name": {"@type": "Name", "full": NEWS_GROUP_NAME},
                                   "members": members(&group.members)}),
                        );
                    }
                }
            }
            let destroy = destroy.take().unwrap_or_default();
            let responses = client.request(vec![call(
                "ContactCard/set",
                json!({"accountId": account, "create": create, "update": update,
                       "destroy": destroy}),
                "0",
            )])?;
            let set: jmap::Set = responses.get("0")?;
            let store = self.store();
            store.in_transaction(|store| {
                for (index, write) in batch.iter().enumerate() {
                    let blob = blobs[index].as_deref();
                    let done = match &write.card {
                        Some(id) => set.updated.contains_key(id).then(|| id.clone()),
                        None => (set.created.get(&format!("c{index}")))
                            .and_then(|created| created["id"].as_str())
                            .map(str::to_string),
                    };
                    match done {
                        Some(id) => {
                            store.card_written(write, &id, blob)?;
                            log::info!("cards: wrote contact {}'s card {id}", write.contact);
                        }
                        None => {
                            let error = (write.card.as_ref())
                                .and_then(|id| set.not_updated.get(id))
                                .or_else(|| set.not_created.get(&format!("c{index}")))
                                .map_or("not written".to_string(), ToString::to_string);
                            log::warn!(
                                "cards: the server refused contact {}'s card: {error}",
                                write.contact
                            );
                        }
                    }
                }
                if let Some(group) = &group_write {
                    let id = match &group.card {
                        Some(id) => set.updated.contains_key(id).then(|| id.clone()),
                        None => (set.created.get("g"))
                            .and_then(|created| created["id"].as_str())
                            .map(str::to_string),
                    };
                    match id {
                        Some(id) => {
                            store.group_written(&id, &group.members)?;
                            log::info!("cards: the News group has {} members", group.members.len());
                        }
                        None => log::warn!("cards: the server refused the News group"),
                    }
                }
                for id in &destroy {
                    let gone = set.destroyed.contains(id)
                        || (set.not_destroyed.get(id))
                            .is_some_and(|error| error.kind == "notFound");
                    if gone {
                        store.card_destroyed(id)?;
                        log::info!("cards: deleted card {id}, its contact no longer approved");
                    } else {
                        log::warn!("cards: the server didn't delete card {id}");
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

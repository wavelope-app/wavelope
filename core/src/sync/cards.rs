//! The sync's side of the address book (`store/cards.rs`, doc/remote-sync.md): whenever the
//! token reaches it, the cards are read (all of them the first time, then
//! `ContactCard/changes`), each as it comes, before the mail of the pass; and what's to write is
//! written with the queue: approved contacts' and mine, in the default address book, each made
//! with its record's uid, or one made elsewhere kept in step around what's on it (`in_step`);
//! Waterway's cards of those who left Approved deleted; and the News group, its members those in
//! the news.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::AtomicU64;

use anyhow::Result;
use serde_json::{Map, Value, json};

use super::{Engine, Event, call, or_passed_over};
use crate::address;
use crate::jmap::{self, Client};
use crate::store::cards::{
    CardFields, CardPlan, CardWrite, NEWS_GROUP, NEWS_GROUP_NAME, ServerCard,
};
use crate::store::records::digest;

/// `sync_state`'s: the address book's state as last read, and the default address book's id.
const CARD_STATE: &str = "card_state";
const ADDRESS_BOOK: &str = "address_book";
/// How many cards one `ContactCard/get` asks for, and one `ContactCard/set` writes, at most.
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
        let mut parts: Vec<&Value> = (name["components"].as_array().into_iter().flatten())
            .filter(|part| part["kind"] != "separator")
            .collect();
        // In the order they're shown, unless the card says they're in it already (RFC 9553
        // `isOrdered`): Fastmail keeps the surname first.
        if name["isOrdered"] != true {
            const SHOWN: [&str; 7] = [
                "title",
                "given",
                "given2",
                "surname",
                "surname2",
                "generation",
                "credential",
            ];
            parts.sort_by_key(|part| {
                (SHOWN.iter())
                    .position(|kind| part["kind"] == *kind)
                    .unwrap_or(SHOWN.len())
            });
        }
        let parts: Vec<String> = (parts.into_iter())
            .map(|part| text(&part["value"]))
            .filter(|part| !part.is_empty())
            .collect();
        full = parts.join(" ");
    }
    let sorted = sorted_values;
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

/// What's to write on card `current`, made elsewhere and kept in step with `write`'s contact:
/// what differs from it, around what's there. An address keeps its entry (its labels), the name
/// its parts unless it changed, and a photo replaces the card's photos, no other media. Only what
/// Waterway had there (`CardWrite::before`) is ever taken off.
fn in_step(write: &CardWrite, current: &Value, blob: Option<&str>) -> Map<String, Value> {
    let fields = &write.fields;
    let before = write.before.as_ref();
    let shown = server_card(current).unwrap_or_default();
    let mut patch = Map::new();
    if !fields.name.is_empty() && shown.name != fields.name {
        patch.insert("name".into(), json!({"@type": "Name", "full": fields.name}));
    }
    if shown.company != fields.company {
        if !fields.company.is_empty() {
            patch.insert(
                "organizations".into(),
                json!({"o1": {"@type": "Organization", "name": fields.company}}),
            );
        } else if before.is_some_and(|before| !before.company.is_empty()) {
            patch.insert("organizations".into(), Value::Null);
        }
    }
    // What's no address there (`jana@`) isn't read, nor taken off.
    let on_card: Vec<String> = (shown.emails.iter())
        .map(|email| email.to_lowercase())
        .filter(|email| address::is_valid(email))
        .collect();
    if on_card != fields.emails {
        let entries = current["emails"].as_object();
        let mut emails = Map::new();
        for (index, address) in fields.emails.iter().enumerate() {
            let kept = (entries.into_iter().flatten()).find(|(_, entry)| {
                entry.is_object()
                    && (entry["address"].as_str())
                        .is_some_and(|it| it.trim().eq_ignore_ascii_case(address))
            });
            let (key, mut entry) = match kept {
                Some((key, entry)) => (key.clone(), entry.clone()),
                None => {
                    let mut number = index + 1;
                    let taken = |key: &str| {
                        emails.contains_key(key)
                            || entries.is_some_and(|entries| entries.contains_key(key))
                    };
                    while taken(&format!("w{number}")) {
                        number += 1;
                    }
                    (
                        format!("w{number}"),
                        json!({"@type": "EmailAddress", "address": address}),
                    )
                }
            };
            entry["pref"] = json!(index + 1);
            emails.insert(key, entry);
        }
        for (key, entry) in entries.into_iter().flatten() {
            let no_address = (entry["address"].as_str())
                .is_some_and(|it| !it.trim().is_empty() && !address::is_valid(it.trim()));
            if no_address {
                emails.insert(key.clone(), entry.clone());
            }
        }
        patch.insert("emails".into(), Value::Object(emails));
    }
    let language = (sorted_values(&current["preferredLanguages"]).first())
        .and_then(|language| language["language"].as_str())
        .map(str::to_string);
    match &fields.language {
        Some(wanted) if language.as_ref() != Some(wanted) => {
            patch.insert(
                "preferredLanguages".into(),
                json!({"l1": {"@type": "LanguagePref", "language": wanted}}),
            );
        }
        None if language.is_some() && before.is_some_and(|before| before.language.is_some()) => {
            patch.insert("preferredLanguages".into(), Value::Null);
        }
        _ => {}
    }
    let photo_changed = before.map_or(fields.photo.is_some(), |before| {
        before.photo != fields.photo
    });
    if photo_changed {
        let media = current["media"].as_object();
        let photos: Vec<&String> = (media.into_iter().flatten())
            .filter(|(_, media)| media["kind"] == "photo")
            .map(|(key, _)| key)
            .collect();
        match blob {
            Some(blob) => {
                let photo = json!({"@type": "Media", "kind": "photo", "blobId": blob,
                                   "mediaType": PHOTO_TYPE});
                if media.is_some() {
                    for key in photos.iter().filter(|key| **key != "photo") {
                        patch.insert(format!("media/{key}"), Value::Null);
                    }
                    patch.insert("media/photo".into(), photo);
                } else {
                    patch.insert("media".into(), json!({"photo": photo}));
                }
            }
            None if before.is_some_and(|before| before.photo.is_some()) => {
                for key in photos {
                    patch.insert(format!("media/{key}"), Value::Null);
                }
            }
            None => {}
        }
    }
    patch
}

/// A map of a card's (`emails`, `media`, …) in its `pref` order.
fn sorted_values(map: &Value) -> Vec<Value> {
    let mut entries: Vec<(&String, &Value)> = map.as_object().into_iter().flatten().collect();
    entries.sort_by_key(|(key, entry)| (entry["pref"].as_u64().unwrap_or(u64::MAX), *key));
    entries
        .into_iter()
        .map(|(_, entry)| entry.clone())
        .collect()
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
    /// The cards the server has that changed since they were last read (all of them the first
    /// time, or when it can't say what changed): what each does here.
    pub(super) fn read_cards(&mut self, client: &Client) -> Result<()> {
        let Some(account) = client.session.contacts_account() else {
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
                    Err(error) if jmap::is_method_error(&error, "cannotCalculateChanges") => {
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
                    changed |= self.take_or_leave_card(client, &account, &card)?;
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
        let ids = self.list_all(client, "ContactCard/query", &json!({"accountId": account}))?;
        log::info!("cards: the address book has {} cards", ids.len());
        let mut changed = false;
        for card in self.get_cards(client, account, &ids)? {
            changed |= self.take_or_leave_card(client, account, &card)?;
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

    /// `take_card`, or, the card itself at fault, that's said and it's left: the others are read.
    fn take_or_leave_card(
        &mut self,
        client: &Client,
        account: &str,
        value: &Value,
    ) -> Result<bool> {
        let taken = self.take_card(client, account, value);
        let what = format_args!("card {} not read", value["id"]);
        Ok(or_passed_over(taken, what)?.unwrap_or(false))
    }

    /// Card `value`, read: what it does here (`Store::card_seen`). On a contact's card, a photo
    /// put there elsewhere is their picture; on one made elsewhere and just linked to them, it is
    /// if they have none.
    fn take_card(&mut self, client: &Client, account: &str, value: &Value) -> Result<bool> {
        let Some(card) = server_card(value) else {
            log::warn!("cards: a card without an id or uid: {}", value["id"]);
            return Ok(false);
        };
        let contact = self.store().card_contact(&card)?;
        let photo = match (contact, &card.photo) {
            (Some(contact), Some(blob))
                if self.store().card_photo_seen(&card.id)?.as_ref() != Some(blob) =>
            {
                let had = self.store().contact_picture(contact)?;
                self.card_picture(client, account, &card.id, blob, had.as_deref())?
            }
            _ => None,
        };
        let mut changed = self.store().card_seen(&card, photo.as_deref())?;
        let mut pictured = changed && photo.is_some();
        if contact.is_none()
            && let Some(blob) = &card.photo
            && let Some(linked) = self.store().card_contact(&card)?
            && self.store().contact_picture(linked)?.is_none()
            && let Some(picture) = self.card_picture(client, account, &card.id, blob, None)?
        {
            pictured = self.store().card_photo_taken(linked, &picture)?;
            changed |= pictured;
        }
        if pictured {
            self.tell(Event::Pictures);
        }
        Ok(changed)
    }

    /// Card `id`'s photo, `blob`, as a contact's picture: none if it's `had` (Waterway's own, as
    /// it was uploaded), isn't a picture, or the server doesn't give it.
    fn card_picture(
        &self,
        client: &Client,
        account: &str,
        id: &str,
        blob: &str,
        had: Option<&[u8]>,
    ) -> Result<Option<Vec<u8>>> {
        let photo = client.download_from(account, blob, "photo", PHOTO_TYPE, &AtomicU64::new(0));
        let what = format_args!("card {id}'s photo not downloaded");
        let Some(bytes) = or_passed_over(photo, what)? else {
            return Ok(None);
        };
        if had.map(digest) == Some(digest(&bytes)) {
            return Ok(None);
        }
        Ok(match crate::contact_picture::load(&bytes) {
            Ok(image) => {
                let crop = crate::contact_picture::Crop::middle(image.dimensions());
                crate::contact_picture::cropped(&image, crop)
                    .ok()
                    .map(|(png, _)| png)
            }
            Err(error) => {
                log::warn!("cards: card {id}'s photo isn't a picture: {error}");
                None
            }
        })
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
        let Some(account) = client.session.contacts_account() else {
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
            destroy: mut to_destroy,
            mut group,
        } = plan;
        let most = client.max_set();
        let mut batches = write.chunks(WRITES.min(most).min(client.max_get()));
        loop {
            self.go_on()?;
            // The group and the cards to destroy go where there's room for them.
            let batch: &[CardWrite] = batches.next().unwrap_or_default();
            let room = most - batch.len();
            let group_write = if room > 0 { group.take() } else { None };
            let room = room - usize::from(group_write.is_some());
            let destroy = to_destroy.split_off(to_destroy.len().saturating_sub(room));
            if batch.is_empty() && group_write.is_none() && destroy.is_empty() {
                return Ok(());
            }
            // Those made elsewhere, as they are now: written around what's on them.
            let elsewhere: Vec<&String> = (batch.iter())
                .filter(|write| !write.ours)
                .filter_map(|write| write.card.as_ref())
                .collect();
            let mut current: HashMap<String, Value> = HashMap::new();
            if !elsewhere.is_empty() {
                let responses = client.request(vec![call(
                    "ContactCard/get",
                    json!({"accountId": account, "ids": elsewhere,
                           "properties": ["id", "uid", "kind", "name", "organizations", "emails",
                                          "preferredLanguages", "media"]}),
                    "g",
                )])?;
                let got: jmap::Got<Value> = responses.get("g")?;
                for card in got.list {
                    if let Some(id) = card["id"].as_str() {
                        current.insert(id.to_string(), card.clone());
                    }
                }
            }
            let mut create = Map::new();
            let mut update = Map::new();
            let mut blobs: Vec<Option<String>> = Vec::new();
            // Written already (nothing differs on the card), or gone from the server.
            let mut settled = BTreeSet::new();
            let mut gone = BTreeSet::new();
            // Its picture couldn't be uploaded: the next pass tries it again.
            let mut left = BTreeSet::new();
            for (index, write) in batch.iter().enumerate() {
                let blob = match &write.picture {
                    Some(bytes) => {
                        let uploaded = client.upload_to(&account, bytes, PHOTO_TYPE);
                        let what = format_args!("contact {}'s card not written", write.contact);
                        let blob = or_passed_over(uploaded, what)?;
                        if blob.is_none() {
                            left.insert(index);
                            blobs.push(None);
                            continue;
                        }
                        blob
                    }
                    None => write.blob.clone().filter(|_| write.fields.photo.is_some()),
                };
                match &write.card {
                    Some(id) if !write.ours => match current.get(id) {
                        Some(card) => {
                            let patch = in_step(write, card, blob.as_deref());
                            if patch.is_empty() {
                                settled.insert(index);
                            } else {
                                update.insert(id.clone(), Value::Object(patch));
                            }
                        }
                        None => {
                            gone.insert(index);
                        }
                    },
                    Some(id) => {
                        let owned = owned(&write.fields, blob.as_deref());
                        update.insert(id.clone(), Value::Object(owned));
                    }
                    None => {
                        let mut card = owned(&write.fields, blob.as_deref());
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
                    if left.contains(&index) {
                        continue;
                    }
                    if gone.contains(&index) {
                        log::info!(
                            "cards: contact {}'s card is gone from the server; read next",
                            write.contact
                        );
                        continue;
                    }
                    let done = match &write.card {
                        Some(id) if settled.contains(&index) => Some(id.clone()),
                        Some(id) => set.updated.contains_key(id).then(|| id.clone()),
                        None => set.created_id(&format!("c{index}")).map(str::to_string),
                    };
                    match done {
                        Some(id) => {
                            store.card_written(write, &id, blob)?;
                            log::info!("cards: wrote contact {}'s card {id}", write.contact);
                        }
                        None => {
                            let error = (write.card.as_ref())
                                .and_then(|id| set.not_updated.get(id))
                                .or_else(|| set.not_created.get(&format!("c{index}")));
                            let error = jmap::why_not(error);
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
                        None => set.created_id("g").map(str::to_string),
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
                    if set.gone(id) {
                        store.card_destroyed(id)?;
                        log::info!("cards: deleted card {id}, its contact no longer approved");
                    } else {
                        log::warn!("cards: the server didn't delete card {id}");
                    }
                }
                Ok(())
            })?;
        }
    }
}

#[cfg(test)]
mod tests;

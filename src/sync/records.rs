//! The sync's side of Waterway's records (`store/records.rs`, doc/remote-sync.md): the
//! server's mailbox "Waterway" (made by its name the first time a record is written, unsubscribed),
//! all of its records read once before any mail, then each as `Email/changes` brings it, and the
//! ones changed here written as the queue is sent: each the next revision, its JSON gzipped and
//! a contact's picture uploaded, the message before it destroyed in the same `Email/set`. A
//! record moved out of their mailbox (archived by another app) is moved back. The header alone
//! makes no record: anyone can write it on mail they send, so a message is one only if it's
//! known here already, or it's in the records' mailbox and was never delivered (`record_in`).

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use anyhow::{Context as _, Result};
use chrono::Utc;
use serde_json::{Map, Value, json};

use super::{Engine, call};
use crate::jmap::{self, Client};
use crate::store::records::{
    FILE_NAME, FILE_TYPE, HEADER, PICTURE_NAME, PICTURE_TYPE, RecordFile, RecordHeader, RecordKind,
    SUBJECT, TEXT, Verdict, digest,
};

pub(super) use crate::store::records::MAILBOX;

/// Set in `sync_state` once all of the account's records have been read (`read_records`).
pub(super) const RECORDS_READ: &str = "records_read";
/// How many records one `Email/query` lists, and one `Email/set` writes.
const PAGE: usize = 200;
const WRITES: usize = 20;

/// What `Email/get` asks of a record.
const PROPERTIES: [&str; 5] = ["id", "threadId", "mailboxIds", "headers", "attachments"];
const BODY_PROPERTIES: [&str; 4] = ["partId", "blobId", "name", "type"];

/// The fields a server writes on mail as it delivers it, which whoever sent it can't take off. A
/// record, made in its mailbox with `Email/set`, has none.
const DELIVERED: [&str; 4] = [
    "Return-Path",
    "Delivered-To",
    "X-Delivered-To",
    "Authentication-Results",
];

/// Whether message `email` was delivered: someone sent it.
fn delivered(email: &jmap::Email) -> bool {
    (email.headers.iter())
        .any(|header| (DELIVERED.iter()).any(|name| header.name.trim().eq_ignore_ascii_case(name)))
}

/// What message `email`'s header says it is, if it's a record: one that's `known` here by its id
/// already, or one in `mailbox`, the records', that was never delivered. Mail with the header is
/// mail: taken for a record, a stranger's could approve them or change who I am.
fn record_in(email: &jmap::Email, mailbox: Option<&str>, known: bool) -> Option<RecordHeader> {
    let in_place = mailbox.is_some_and(|id| email.mailbox_ids.get(id) == Some(&true));
    if !known && (!in_place || delivered(email)) {
        return None;
    }
    (email.headers.iter())
        .find(|header| header.name.eq_ignore_ascii_case(HEADER))
        .and_then(|header| RecordHeader::parse(&header.value))
}

/// A record message's attachment called `name`: its blob.
fn attachment<'a>(email: &'a jmap::Email, name: &str) -> Option<&'a str> {
    (email.attachments.iter())
        .find(|part| part.name.as_deref() == Some(name))
        .and_then(|part| part.blob_id.as_deref())
}

impl Engine {
    /// What record message `email` is, if it's one (`record_in`).
    pub(super) fn record_of(&self, email: &jmap::Email) -> Result<Option<RecordHeader>> {
        let known = self.store().is_record_message(&email.id)?;
        Ok(record_in(email, self.records_mailbox.as_deref(), known))
    }

    /// All of the server's mail, as `Email/query` filters it: what's in a mailbox other than
    /// the records'. (A record another app moved out is listed, and moved back as it's read.)
    pub(super) fn mail_filter(&self) -> Option<Value> {
        (self.records_mailbox.as_ref()).map(|id| json!({"inMailboxOtherThan": [id]}))
    }

    /// The server's mailbox for the records, made there if it has none: unsubscribed, so IMAP
    /// clients that go by subscriptions leave it out.
    fn records_mailbox_id(&mut self, client: &Client) -> Result<String> {
        if let Some(id) = &self.records_mailbox {
            return Ok(id.clone());
        }
        let responses = client.request(vec![call(
            "Mailbox/set",
            json!({"accountId": client.account, "create": {"m": {
                "name": MAILBOX, "parentId": null, "isSubscribed": false}}}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        if let Some(error) = set.not_created.get("m") {
            anyhow::bail!("couldn't make the mailbox {MAILBOX}: {error}");
        }
        log::info!("sync: made mailbox {MAILBOX} on the server");
        self.refresh_mailboxes(client)?;
        self.records_mailbox
            .clone()
            .with_context(|| format!("the server has no {MAILBOX} after making it"))
    }

    /// Every record the account has, in their mailbox (tombstones first, so a merge's goes
    /// before the contact it went into), before any of its mail is brought in: a blocked
    /// sender's mail is then filed as theirs as it comes, not refiled after. Mail delivered to
    /// their mailbox comes in as mail does, after them.
    pub(super) fn read_records(&mut self, client: &Client) -> Result<()> {
        if let Some(mailbox) = self.records_mailbox.clone() {
            let mut found = Vec::new();
            let mut position = 0;
            loop {
                self.go_on()?;
                let responses = client.request(vec![call(
                    "Email/query",
                    json!({"accountId": client.account, "filter": {"inMailbox": mailbox},
                           "sort": [{"property": "receivedAt", "isAscending": true}],
                           "position": position, "limit": PAGE}),
                    "q",
                )])?;
                let queried: jmap::Queried = responses.get("q")?;
                for ids in queried.ids.chunks(client.max_get().min(PAGE)) {
                    let responses = client.request(vec![call(
                        "Email/get",
                        json!({"accountId": client.account, "ids": ids,
                               "properties": PROPERTIES, "bodyProperties": BODY_PROPERTIES}),
                        "g",
                    )])?;
                    let got: jmap::Got<jmap::Email> = responses.get("g")?;
                    found.extend(got.list);
                }
                position += queried.ids.len();
                if queried.ids.len() < PAGE {
                    break;
                }
            }
            let mut records: Vec<(jmap::Email, RecordHeader)> = Vec::new();
            let mut mail: Vec<String> = Vec::new();
            for email in found {
                match self.record_of(&email)? {
                    Some(header) => records.push((email, header)),
                    None if delivered(&email) => mail.push(email.id),
                    None => {}
                }
            }
            // Tombstones first: a merge's goes before the contact it went into.
            records.sort_by_key(|(_, header)| header.kind != RecordKind::Tombstone);
            log::info!("sync: the account has {} records", records.len());
            let mut changed = false;
            for (email, header) in &records {
                changed |= self.take_record(client, email, header)?;
            }
            if changed {
                self.tell(super::Event::Changed);
            }
            for ids in mail.chunks(self.batch.min(client.max_get())) {
                self.bring_in(client, ids, &[])?;
            }
        }
        self.store().set_sync_value(RECORDS_READ, "1")
    }

    /// A record the server has, message `email`: applied if it's one this database doesn't
    /// have yet, destroyed if it lost, left as it is if it's the one it has. Moved out of the
    /// records' mailbox, it's moved back. Whether anything here changed.
    pub(super) fn take_record(
        &mut self,
        client: &Client,
        email: &jmap::Email,
        header: &RecordHeader,
    ) -> Result<bool> {
        self.keep_record_in_place(client, &email.id, &email.mailbox_ids, &header.uid)?;
        let store = self.store();
        let verdict = store.judge_record(header, &email.id)?;
        match verdict {
            Verdict::Current => return Ok(false),
            Verdict::Stale => {
                log::debug!(
                    "sync: record {} rev {} is stale",
                    header.uid,
                    header.revision
                );
                store.record_is_stale(&email.id)?;
                return Ok(false);
            }
            Verdict::Superseded | Verdict::Apply | Verdict::Tie => {}
        }
        let progress = AtomicU64::new(0);
        let blob = attachment(email, FILE_NAME).context("a record without its JSON")?;
        let file = RecordFile::unpack(&client.download(blob, FILE_NAME, FILE_TYPE, &progress)?)?;
        anyhow::ensure!(
            file.header().as_ref() == Some(header),
            "record {} says it's {} rev {} inside",
            header.uid,
            file.uid,
            file.revision
        );
        match verdict {
            Verdict::Superseded if !store.record_agrees(&file)? => {
                log::info!(
                    "sync: record {} rev {} goes after a change here",
                    header.uid,
                    header.revision
                );
                store.supersede_record(header, &email.id)?;
                return Ok(false);
            }
            Verdict::Tie if !store.record_wins_tie(&file)? => {
                store.record_is_stale(&email.id)?;
                return Ok(false);
            }
            _ => {}
        }
        // A contact's picture, if it isn't the one here already.
        let wanted = file.fields.get("picture").and_then(Value::as_str);
        let here = (store.record_row(&header.uid)?)
            .and_then(|row| row.picture)
            .map(|(digest, _)| digest);
        let picture_blob = attachment(email, PICTURE_NAME).filter(|_| wanted.is_some());
        let picture = match (wanted, picture_blob) {
            (Some(wanted), Some(blob)) if here.as_deref() != Some(wanted) => {
                let bytes = client.download(blob, PICTURE_NAME, PICTURE_TYPE, &progress)?;
                (digest(&bytes) == wanted).then_some(bytes)
            }
            _ => None,
        };
        store.apply_record(&file, &email.id, picture.as_deref(), picture_blob)?;
        log::info!(
            "sync: applied record {} rev {} ({})",
            header.uid,
            header.revision,
            header.kind.code()
        );
        Ok(true)
    }

    /// A record's message `id`, in `mailboxes` on the server: moved back to the records'
    /// mailbox if another app moved it out (archived it, or put it in the Trash).
    pub(super) fn keep_record_in_place(
        &mut self,
        client: &Client,
        id: &str,
        mailboxes: &HashMap<String, bool>,
        uid: &str,
    ) -> Result<()> {
        let mailbox = self.records_mailbox_id(client)?;
        let elsewhere = mailboxes.len() != 1 || !mailboxes.get(&mailbox).copied().unwrap_or(false);
        if !elsewhere || client.read_only() {
            return Ok(());
        }
        let responses = client.request(vec![call(
            "Email/set",
            json!({"accountId": client.account,
                   "update": {id: {"mailboxIds": {&mailbox: true}}}}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        match set.not_updated.get(id) {
            Some(error) => log::warn!("sync: couldn't move record {uid} back: {error}"),
            None => log::info!("sync: moved record {uid} back to {MAILBOX}"),
        }
        Ok(())
    }

    /// Writes the records changed here (`Store::records_to_write`), a batch at a time: each the
    /// next revision, the one before destroyed with it, and the stale ones destroyed. One the
    /// server refuses is tried again with the next.
    pub(super) fn write_records(&mut self, client: &Client) -> Result<()> {
        if client.read_only() {
            return Ok(());
        }
        let database = self.store().database_id()?;
        let writes = self.store().records_to_write(&database, Utc::now())?;
        let mut stale = self.store().stale_records()?;
        if writes.is_empty() && stale.is_empty() {
            return Ok(());
        }
        let mailbox = self.records_mailbox_id(client)?;
        let me = self.store().identity()?;
        let me = json!([{"name": me.name.trim(), "email": me.email.trim()}]);
        let mut batches: Vec<&[_]> = writes.chunks(WRITES).collect();
        if batches.is_empty() {
            batches.push(&[]);
        }
        for batch in batches {
            self.go_on()?;
            let mut create = Map::new();
            let mut destroy: Vec<String> = std::mem::take(&mut stale);
            let mut pictures: HashMap<String, String> = HashMap::new();
            for (index, write) in batch.iter().enumerate() {
                if let Some(old) = &write.row.jmap_id {
                    destroy.push(old.clone());
                }
                if write.expired {
                    continue;
                }
                let header = (write.file.header()).context("a record of no type to write")?;
                let key = format!("r{index}");
                let file_blob = client.upload(&write.file.pack()?, FILE_TYPE)?;
                let mut attachments = vec![json!({"blobId": file_blob, "type": FILE_TYPE,
                                                  "name": FILE_NAME, "disposition": "attachment"})];
                if let Some(bytes) = &write.picture {
                    let wanted = digest(bytes);
                    let blob = match &write.row.picture {
                        Some((had, blob)) if *had == wanted => blob.clone(),
                        _ => client.upload(bytes, PICTURE_TYPE)?,
                    };
                    attachments.push(json!({"blobId": blob, "type": PICTURE_TYPE,
                                            "name": PICTURE_NAME, "disposition": "attachment"}));
                    pictures.insert(key.clone(), blob);
                }
                create.insert(
                    key,
                    json!({
                        "mailboxIds": {&mailbox: true},
                        "keywords": {"$seen": true},
                        "from": me,
                        "to": me,
                        "subject": SUBJECT,
                        "messageId": [header.message_id()],
                        "sentAt": write.file.updated
                            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                        format!("header:{HEADER}:asText"): header.format(),
                        "bodyValues": {"t": {"value": TEXT}},
                        "textBody": [{"partId": "t", "type": "text/plain"}],
                        "attachments": attachments,
                    }),
                );
            }
            if create.is_empty() && destroy.is_empty() {
                continue;
            }
            let responses = client.request(vec![call(
                "Email/set",
                json!({"accountId": client.account, "create": create, "destroy": destroy}),
                "0",
            )])?;
            let set: jmap::Set = responses.get("0")?;
            let gone = |id: &String| {
                set.destroyed.contains(id)
                    || (set.not_destroyed.get(id)).is_some_and(|error| error.kind == "notFound")
            };
            let store = self.store();
            store.in_transaction(|store| {
                for id in &destroy {
                    if gone(id) {
                        store.stale_destroyed(id)?;
                    } else {
                        // Tried again with the next records written.
                        store.record_is_stale(id)?;
                    }
                }
                for (index, write) in batch.iter().enumerate() {
                    if write.expired {
                        let done = write.row.jmap_id.as_ref().is_none_or(gone);
                        if done {
                            store.record_expired(&write.row.uid)?;
                            log::info!("sync: tombstone {} kept long enough", write.row.uid);
                        }
                        continue;
                    }
                    let key = format!("r{index}");
                    match set
                        .created
                        .get(&key)
                        .and_then(|created| created["id"].as_str())
                    {
                        Some(id) => {
                            store.record_written(
                                write,
                                id,
                                pictures.get(&key).map(String::as_str),
                            )?;
                            log::info!(
                                "sync: wrote record {} rev {} ({})",
                                write.row.uid,
                                write.file.revision,
                                write.file.kind
                            );
                        }
                        None => {
                            let error = (set.not_created.get(&key))
                                .map_or("not created".to_string(), ToString::to_string);
                            log::warn!(
                                "sync: the server refused record {}: {error}",
                                write.row.uid
                            );
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email(mailbox: &str, headers: &[(&str, &str)]) -> jmap::Email {
        let headers: Vec<Value> = (headers.iter())
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect();
        serde_json::from_value(json!({
            "id": "M1", "threadId": "T1", "mailboxIds": {mailbox: true}, "headers": headers}))
        .unwrap()
    }

    #[test]
    fn mail_with_the_records_header_isnt_one() {
        const RECORD: (&str, &str) = (HEADER, " contact urn:uuid:1; rev=1");
        let ours = Some("waterway");
        let header = record_in(&email("waterway", &[RECORD]), ours, false).expect("a record");
        assert_eq!(header.uid, "urn:uuid:1");

        // Anywhere else, it's mail, unless it's known: then it's one another app moved.
        assert_eq!(record_in(&email("inbox", &[RECORD]), ours, false), None);
        assert_eq!(record_in(&email("waterway", &[RECORD]), None, false), None);
        assert_eq!(
            record_in(&email("inbox", &[RECORD]), ours, true),
            Some(header)
        );
        // Sent to an address the server files in that mailbox (`me+waterway@`): it was delivered.
        for name in DELIVERED {
            for name in [name.to_string(), name.to_lowercase()] {
                let sent = email("waterway", &[(&name, " <eve@example.com>"), RECORD]);
                assert_eq!(record_in(&sent, ours, false), None, "{name}");
            }
        }
        assert_eq!(record_in(&email("waterway", &[]), ours, false), None);
    }
}

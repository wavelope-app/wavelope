//! The sync's side of Wavelope's records (`store/records.rs`, doc/remote-sync.md): the
//! server's mailbox "Wavelope" (made by its name the first time a record is written, unsubscribed),
//! all of its records read once before any mail, then each as `Email/changes` brings it, and the
//! ones changed here written as the queue is sent: each the next revision, its JSON gzipped and
//! a contact's picture uploaded, the message before it destroyed in the same `Email/set`. A
//! record moved out of their mailbox (archived by another app) is moved back. The header alone
//! makes no record: anyone can write it on mail they send, so a message is one only if it's
//! known here already, or it's in the records' mailbox and was never delivered (`record_in`).

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::AtomicU64;

use anyhow::{Context as _, Result};
use chrono::Utc;
use serde_json::{Map, Value, json};

use super::{Engine, Event, call, or_passed_over};
use crate::headers;
use crate::jmap::{self, Client};
use crate::store::records::{
    EARLIER_HEADER, EARLIER_MAILBOX, FILE_NAME, FILE_TYPE, FORMAT, HEADER, PICTURE_NAME,
    PICTURE_TYPE, RecordFile, RecordHeader, RecordKind, SUBJECT, TEXT, ToWrite, Verdict, digest,
};

pub(super) use crate::store::records::MAILBOX;

/// Set in `sync_state` once all of the account's records have been read (`read_records`): the
/// format they were read in (`FORMAT`), as those in a later one are passed over.
pub(super) const RECORDS_READ: &str = "records_read";
/// How many records one `Email/get` asks for, and one `Email/set` writes, at most.
const PAGE: usize = 200;
const WRITES: usize = 20;

/// What `Email/get` asks of a record.
const PROPERTIES: [&str; 5] = ["id", "threadId", "mailboxIds", "headers", "attachments"];
const BODY_PROPERTIES: [&str; 4] = ["partId", "blobId", "name", "type"];

/// Whether message `email` was delivered (`headers::delivered`).
fn delivered(email: &jmap::Email) -> bool {
    headers::delivered(email.headers.iter().map(|header| header.name.as_str()))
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
        .find(|header| {
            [HEADER, EARLIER_HEADER]
                .iter()
                .any(|name| header.name.eq_ignore_ascii_case(name))
        })
        .and_then(|header| RecordHeader::parse(&header.value))
}

/// A record message's attachment called `name`: its blob.
fn attachment<'a>(email: &'a jmap::Email, name: &str) -> Option<&'a str> {
    (email.attachments.iter())
        .find(|part| part.name.as_deref() == Some(name))
        .and_then(|part| part.blob_id.as_deref())
}

/// Uploads what record `write` is made of: the blobs of its JSON and of its picture, if it has
/// one, the one the server has already if it's the same.
fn upload_record(client: &Client, write: &ToWrite) -> Result<(String, Option<String>)> {
    let file = client.upload(&write.file.pack()?, FILE_TYPE)?;
    let picture = match (&write.picture, &write.row.picture) {
        (None, _) => None,
        (Some(bytes), Some((had, blob))) if *had == digest(bytes) => Some(blob.clone()),
        (Some(bytes), _) => Some(client.upload(bytes, PICTURE_TYPE)?),
    };
    Ok((file, picture))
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

    /// The records' mailbox among `mailboxes`, the server's, if it's there. One with the name it
    /// had while the app was Waterway is renamed, if this database has records on the server:
    /// otherwise it's someone's own folder. Should the server refuse, it's used as it is.
    pub(super) fn find_records_mailbox(
        &self,
        client: &Client,
        mailboxes: &[jmap::Mailbox],
    ) -> Result<Option<String>> {
        let named = |name: &str| {
            (mailboxes.iter())
                .find(|mailbox| mailbox.parent_id.is_none() && mailbox.name == name)
                .map(|mailbox| mailbox.id.clone())
        };
        if let Some(id) = named(MAILBOX) {
            return Ok(Some(id));
        }
        let Some(id) = named(EARLIER_MAILBOX) else {
            return Ok(None);
        };
        if !self.store().has_records_on_server()? {
            return Ok(None);
        }
        if !client.read_only() {
            let responses = client.request(vec![call(
                "Mailbox/set",
                json!({"accountId": client.account, "update": {&id: {"name": MAILBOX}}}),
                "0",
            )])?;
            let set: jmap::Set = responses.get("0")?;
            match set.not_updated.get(&id) {
                Some(error) => log::warn!("sync: couldn't rename {EARLIER_MAILBOX}: {error}"),
                None => log::info!("sync: renamed {EARLIER_MAILBOX} to {MAILBOX} on the server"),
            }
        }
        Ok(Some(id))
    }

    /// The server's mailbox for the records, made there if it has none: unsubscribed, so IMAP
    /// clients that go by subscriptions leave it out.
    fn records_mailbox_id(&mut self, client: &Client) -> Result<String> {
        if let Some(id) = &self.records_mailbox {
            return Ok(id.clone());
        }
        let made = json!({"name": MAILBOX, "parentId": null, "isSubscribed": false});
        self.make_mailbox(client, made)?;
        self.records_mailbox
            .clone()
            .with_context(|| format!("the server has no {MAILBOX} after making it"))
    }

    /// Whether the account's records are still to be read, all of them, by this Wavelope.
    pub(super) fn records_to_read(&self) -> Result<bool> {
        let read = self.store().sync_value(RECORDS_READ)?;
        Ok(read != Some(FORMAT.to_string()))
    }

    /// Every record the account has, in their mailbox (tombstones first, so a merge's goes
    /// before the contact it went into), before any of its mail is brought in: a blocked
    /// sender's mail is then filed as theirs as it comes, not refiled after. Mail delivered to
    /// their mailbox comes in as mail does, after them.
    pub(super) fn read_records(&mut self, client: &Client) -> Result<()> {
        if let Some(mailbox) = self.records_mailbox.clone() {
            let query = json!({"accountId": client.account, "filter": {"inMailbox": mailbox},
                               "sort": [{"property": "receivedAt", "isAscending": true}]});
            let mut found = Vec::new();
            for ids in
                (self.list_all(client, "Email/query", &query)?).chunks(client.max_get().min(PAGE))
            {
                self.go_on()?;
                let responses = client.request(vec![call(
                    "Email/get",
                    json!({"accountId": client.account, "ids": ids,
                           "properties": PROPERTIES, "bodyProperties": BODY_PROPERTIES}),
                    "g",
                )])?;
                let got: jmap::Got<jmap::Email> = responses.get("g")?;
                found.extend(got.list);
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
                changed |= self.take_or_leave_record(client, email, header)?;
            }
            if changed {
                self.tell(Event::Changed);
            }
            for ids in mail.chunks(self.batch.min(client.max_get())) {
                self.bring_in(client, ids, &[])?;
            }
        }
        self.store()
            .set_sync_value(RECORDS_READ, &FORMAT.to_string())
    }

    /// `take_record`, or, the record itself at fault (without its JSON, in a later format, not
    /// what its header says), that's said and it's left: the mail mustn't wait for it.
    pub(super) fn take_or_leave_record(
        &mut self,
        client: &Client,
        email: &jmap::Email,
        header: &RecordHeader,
    ) -> Result<bool> {
        let taken = self.take_record(client, email, header);
        let what = format_args!("record {} not read", header.uid);
        Ok(or_passed_over(taken, what)?.unwrap_or(false))
    }

    /// A record the server has, message `email`: applied if it's one this database doesn't
    /// have yet, destroyed if it lost, left as it is if it's the one it has. Moved out of the
    /// records' mailbox, it's moved back. Whether anything here changed.
    fn take_record(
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
        if !header.kind.single() {
            self.tell(Event::Pictures);
        }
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
        if client.read_only() {
            return Ok(());
        }
        let mailbox = self.records_mailbox_id(client)?;
        let elsewhere = mailboxes.len() != 1 || !mailboxes.get(&mailbox).copied().unwrap_or(false);
        if !elsewhere {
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
        // Each is made, and the one before it destroyed: two of what an `Email/set` may take.
        let most = client.max_set();
        let mut batches = writes.chunks(WRITES.min(most / 2).max(1));
        loop {
            self.go_on()?;
            let batch = batches.next().unwrap_or_default();
            let room = most.saturating_sub(2 * batch.len());
            let mut destroy = stale.split_off(stale.len().saturating_sub(room));
            if batch.is_empty() && destroy.is_empty() {
                return Ok(());
            }
            let mut create = Map::new();
            let mut pictures: HashMap<String, String> = HashMap::new();
            // Those that couldn't be uploaded: the next pass tries them again.
            let mut left = BTreeSet::new();
            for (index, write) in batch.iter().enumerate() {
                if write.expired {
                    destroy.extend(write.row.jmap_id.clone());
                    continue;
                }
                let header = (write.file.header()).context("a record of no type to write")?;
                let key = format!("r{index}");
                let uploaded = upload_record(client, write);
                let what = format_args!("record {} not uploaded", write.row.uid);
                let Some((file_blob, picture_blob)) = or_passed_over(uploaded, what)? else {
                    left.insert(index);
                    continue;
                };
                destroy.extend(write.row.jmap_id.clone());
                let mut attachments = vec![json!({"blobId": file_blob, "type": FILE_TYPE,
                                                  "name": FILE_NAME, "disposition": "attachment"})];
                if let Some(blob) = picture_blob {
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
            let store = self.store();
            store.in_transaction(|store| {
                for id in &destroy {
                    if set.gone(id) {
                        store.stale_destroyed(id)?;
                    } else {
                        // Tried again with the next records written.
                        store.record_is_stale(id)?;
                    }
                }
                for (index, write) in batch.iter().enumerate() {
                    if left.contains(&index) {
                        continue;
                    }
                    if write.expired {
                        let done = write.row.jmap_id.as_ref().is_none_or(|id| set.gone(id));
                        if done {
                            store.record_expired(&write.row.uid)?;
                            log::info!("sync: tombstone {} kept long enough", write.row.uid);
                        }
                        continue;
                    }
                    let key = format!("r{index}");
                    match set.created_id(&key) {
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
                            let error = jmap::why_not(set.not_created.get(&key));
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
        let ours = Some("wavelope");
        let header = record_in(&email("wavelope", &[RECORD]), ours, false).expect("a record");
        assert_eq!(header.uid, "urn:uuid:1");

        // Written while the app was Waterway.
        let earlier = email("wavelope", &[(EARLIER_HEADER, RECORD.1)]);
        assert_eq!(record_in(&earlier, ours, false), Some(header.clone()));

        // Anywhere else, it's mail, unless it's known: then it's one another app moved.
        assert_eq!(record_in(&email("inbox", &[RECORD]), ours, false), None);
        assert_eq!(record_in(&email("wavelope", &[RECORD]), None, false), None);
        assert_eq!(
            record_in(&email("inbox", &[RECORD]), ours, true),
            Some(header)
        );
        // Sent to an address the server files in that mailbox (`me+wavelope@`): it was delivered.
        for name in headers::DELIVERED {
            for name in [name.to_string(), name.to_lowercase()] {
                let sent = email("wavelope", &[(&name, " <eve@example.com>"), RECORD]);
                assert_eq!(record_in(&sent, ours, false), None, "{name}");
            }
        }
        assert_eq!(record_in(&email("wavelope", &[]), ours, false), None);
    }
}

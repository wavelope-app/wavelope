//! The changes made here, for the server (`pending_changes`): moves, read state and deletions
//! together in one `Email/set`, each draft and each message sent on its own, its files uploaded
//! first. Each is acknowledged once the server has it. One that fails by itself is put off, and
//! the rest go on; only what's the connection's ends the pass (`ends_the_pass`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};

use super::{
    BATCH, Engine, Event, IDENTITY, IDENTITY_FROM, call, check_results, enabled_keys,
    ends_the_pass, or_passed_over, unbracketed,
};
use crate::LogErr as _;
use crate::address;
use crate::headers;
use crate::jmap::{self, Client};
use crate::store::{Change, EmailId, JmapEmailId, Mailbox, Origin, Outgoing, Pending, Role};
use crate::uploads;

/// How many of the server's messages are listed at once, looking for one by its Message-ID.
const FINDING: usize = 200;
/// Why messages written here aren't sent with a read-only token (`Store::hold_sends`).
const READ_ONLY: &str = "the token is read-only";

/// How long a change that failed `attempts` times waits before it's tried again.
fn retry_after(attempts: u32) -> chrono::Duration {
    let seconds = 30i64.saturating_mul(1 << attempts.min(7));
    chrono::Duration::seconds(seconds.min(60 * 60))
}

/// A list of addresses as JMAP has them.
fn addresses(list: &str) -> Value {
    Value::Array(
        address::parse_list(list)
            .into_iter()
            .filter(|address| address::is_valid(address.email.trim()))
            .map(|address| json!({"name": address.name.trim(), "email": address.email.trim()}))
            .collect(),
    )
}

/// A method's answer, or, if the server refused the method (`MethodError`), why, to say of what
/// it was for (a message not sent); any other failure stays one (the request's, the answer's).
fn refusal<T>(answer: Result<T>) -> Result<std::result::Result<T, String>> {
    match answer {
        Ok(answer) => Ok(Ok(answer)),
        Err(error) => match error.downcast_ref::<jmap::MethodError>() {
            Some(refused) => Ok(Err(refused.to_string())),
            None => Err(error),
        },
    }
}

/// Which of the account's `identities` mail from `from` is sent as: the one with that address,
/// one for any address at its domain (`*@example.com`, RFC 8621 §6), or else the first.
pub(super) fn identity_for<'a>(
    identities: &'a [jmap::Identity],
    from: &str,
) -> Option<&'a jmap::Identity> {
    let from = from.trim();
    let any_at_its_domain = format!("*@{}", address::domain(from));
    let with = |email: &str| {
        (identities.iter()).find(|identity| identity.email.trim().eq_ignore_ascii_case(email))
    };
    with(from)
        .or_else(|| with(&any_at_its_domain))
        .or(identities.first())
}

/// A message on the server found by its Message-ID (`Engine::find_by_message_id`).
struct Found {
    id: JmapEmailId,
    mailboxes: Vec<String>,
    keywords: Vec<String>,
    /// It came in as mail (`headers::delivered`): mine to an address of mine, not the one sent.
    delivered: bool,
}

impl Found {
    fn draft(&self) -> bool {
        self.keywords.iter().any(|keyword| keyword == "$draft")
    }
}

/// A message made on the server to be sent: its id there, and its thread's, if it's said.
struct Made {
    id: JmapEmailId,
    thread: Option<String>,
}

impl Engine {
    /// Sends the changes made here, oldest first, those due: moves and read state together in
    /// one `Email/set`, a deletion for good there too, each draft and send on its own. Each is
    /// acknowledged once the server has it; one it refuses is tried again later, its error kept.
    pub(super) fn send_changes(&mut self) -> Result<()> {
        let client = self.connect()?;
        // When they went, for the push stream to tell of them after (`echo`).
        let started = Utc::now().timestamp();
        // A read-only account takes none of them: they wait here, untried, for another token,
        // and the messages among them say they aren't sent, and why.
        if client.read_only() {
            let held = self.store().hold_sends(READ_ONLY)?;
            if held > 0 {
                log::warn!("sync: didn't send {held} messages: {READ_ONLY}");
                self.tell(Event::Changed);
            }
            return Ok(());
        }
        let mut sent_any = false;
        self.accepted = false;
        let sent = self.send_due(&client, &mut sent_any);
        // What was sent, refused or put off before anything failed is shown as it is now.
        if sent_any {
            self.tell(Event::Changed);
        }
        // What the server took, the push stream tells of; what it only refused, it doesn't.
        let pushing = (self.push.as_ref()).is_some_and(|push| push.running.load(Ordering::Relaxed));
        if self.accepted && pushing && self.echo.is_none() {
            self.echo = Some(started);
        }
        sent?;
        or_passed_over(
            self.write_records(&client),
            format_args!("records not written"),
        )?;
        or_passed_over(self.write_cards(&client), format_args!("cards not written"))?;
        Ok(())
    }

    /// Change `pending` didn't go: it's tried again later, `error` kept with it.
    fn put_off(&self, pending: &Pending, error: &str) -> Result<()> {
        let again = Utc::now() + retry_after(pending.attempts);
        self.store().postpone(pending, error, again)
    }

    /// What came of sending `pending`, or none if it failed by itself: it's put off then, and
    /// the rest of the queue goes on. Only what ends the pass (`ends_the_pass`) is an error.
    fn or_put_off<T>(&self, pending: &Pending, result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(done) => Ok(Some(done)),
            Err(error) if ends_the_pass(&error) => Err(error),
            Err(error) => {
                log::warn!(
                    "sync: change {} for email {} failed: {error:#}",
                    pending.id,
                    pending.email
                );
                self.put_off(pending, &format!("{error:#}"))?;
                Ok(None)
            }
        }
    }

    /// The changes due, in batches, till none is left: `sent_any` once a batch is done.
    fn send_due(&mut self, client: &Client, sent_any: &mut bool) -> Result<()> {
        let mut tried: HashSet<i64> = HashSet::new();
        loop {
            self.go_on()?;
            let due: Vec<Pending> = self
                .store()
                .due_changes(Utc::now(), client.max_set().min(BATCH))?
                .into_iter()
                .filter(|pending| !tried.contains(&pending.id))
                .collect();
            if due.is_empty() {
                return Ok(());
            }
            tried.extend(due.iter().map(|pending| pending.id));
            let mut updates: Vec<&Pending> = Vec::new();
            let mut destroys: Vec<&Pending> = Vec::new();
            for pending in &due {
                match &pending.change {
                    Change::Seen(_) | Change::Mailbox(_) => updates.push(pending),
                    Change::Destroy(_) => destroys.push(pending),
                    Change::Draft => {
                        let saved = self.send_draft(client, pending);
                        self.or_put_off(pending, saved)?;
                    }
                    Change::Send => {
                        let sent = self.send_mail(client, pending);
                        self.or_put_off(pending, sent)?;
                        *sent_any = true;
                    }
                }
            }
            self.send_updates(client, &updates, &destroys)?;
            *sent_any = true;
        }
    }

    /// Moves, read state and deletions for good, in one `Email/set`: a message's changes patched
    /// together, its mailboxes of ours it's leaving taken off (its others kept), `$junk` and
    /// `$notjunk` as it goes into or out of Spam. Where the server refuses them all at once, they
    /// go by halves, till the one it's for is put off alone.
    fn send_updates(
        &mut self,
        client: &Client,
        updates: &[&Pending],
        destroys: &[&Pending],
    ) -> Result<()> {
        let error = match self.send_updates_at_once(client, updates, destroys) {
            Err(error) if !ends_the_pass(&error) => error,
            done => return done,
        };
        let (first, second) = match (updates, destroys) {
            ([], [one]) | ([one], []) => {
                self.or_put_off(one, Err::<(), _>(error))?;
                return Ok(());
            }
            ([], destroys) => {
                let (first, second) = destroys.split_at(destroys.len() / 2);
                ((updates, first), (updates, second))
            }
            (updates, []) => {
                let (first, second) = updates.split_at(updates.len() / 2);
                ((first, destroys), (second, destroys))
            }
            (updates, destroys) => ((updates, &[][..]), (&[][..], destroys)),
        };
        log::warn!("sync: the server refused the changes together: {error:#}");
        self.send_updates(client, first.0, first.1)?;
        self.send_updates(client, second.0, second.1)
    }

    fn send_updates_at_once(
        &mut self,
        client: &Client,
        updates: &[&Pending],
        destroys: &[&Pending],
    ) -> Result<()> {
        // What each message on the server is patched with, and becomes.
        struct Patch<'a> {
            email: EmailId,
            pending: Vec<&'a Pending>,
            patch: Map<String, Value>,
            mailboxes: Vec<String>,
            keywords: Vec<String>,
        }
        let mut patches: HashMap<String, Patch<'_>> = HashMap::new();
        for pending in updates {
            let copy = self.store().server_copy(pending.email)?;
            let Some((copy, jmap_id)) = copy.and_then(|copy| {
                let id = copy.jmap_id.clone()?;
                Some((copy, id))
            }) else {
                // Not on the server (gone, or written here and not sent yet, which goes as it is
                // then): nothing to tell it.
                self.store().acknowledge(pending.id)?;
                continue;
            };
            let target = match &pending.change {
                Change::Mailbox(mailbox) => {
                    let id = self.mailbox_id(client, *mailbox);
                    match self.or_put_off(pending, id)? {
                        Some(id) => id,
                        None => continue,
                    }
                }
                _ => String::new(),
            };
            let entry = patches.entry(jmap_id.to_string()).or_insert_with(|| Patch {
                email: pending.email,
                pending: Vec::new(),
                patch: Map::new(),
                mailboxes: copy.mailboxes,
                keywords: copy.keywords,
            });
            entry.pending.push(pending);
            let keyword = |entry: &mut Patch<'_>, name: &str, on: bool| {
                entry.patch.insert(
                    format!("keywords/{name}"),
                    if on { json!(true) } else { Value::Null },
                );
                entry.keywords.retain(|keyword| keyword != name);
                if on {
                    entry.keywords.push(name.to_string());
                }
            };
            match &pending.change {
                Change::Seen(seen) => keyword(entry, "$seen", *seen),
                Change::Mailbox(mailbox) => {
                    let map = &self.map;
                    let junk = self.ours.get(&Mailbox::Junk);
                    let was_junk = junk.is_some_and(|junk| entry.mailboxes.contains(junk));
                    if entry.mailboxes.is_empty() {
                        entry
                            .patch
                            .insert("mailboxIds".into(), json!({ &target: true }));
                    } else {
                        for id in &entry.mailboxes {
                            if map.contains_key(id) && *id != target {
                                entry.patch.insert(format!("mailboxIds/{id}"), Value::Null);
                            }
                        }
                        entry
                            .patch
                            .insert(format!("mailboxIds/{target}"), json!(true));
                    }
                    entry.mailboxes.retain(|id| !map.contains_key(id));
                    entry.mailboxes.push(target);
                    if *mailbox == Mailbox::Junk {
                        keyword(entry, "$junk", true);
                        keyword(entry, "$notjunk", false);
                    } else if was_junk {
                        keyword(entry, "$junk", false);
                        keyword(entry, "$notjunk", true);
                    }
                    // In Sent, it's sent: no app is to show it as a draft. (Not one still to be
                    // sent: a draft there, the next try finds and submits it.)
                    if *mailbox == Mailbox::Sent
                        && entry.keywords.iter().any(|keyword| keyword == "$draft")
                        && !self.store().waits_to_be_sent(pending.email)?
                    {
                        keyword(entry, "$draft", false);
                    }
                    // Where its thread was, for a database new to it (`Origin`).
                    let state = match self.store().thread_of(pending.email)? {
                        Some(thread) => self.store().thread_state(thread)?,
                        None => None,
                    };
                    let wanted = state
                        .filter(|state| state.mailbox == Some(*mailbox))
                        .map(|state| Origin::keywords(&state))
                        .unwrap_or_default();
                    let had: Vec<String> = (entry.keywords.iter())
                        .filter(|keyword| Origin::is_one(keyword))
                        .cloned()
                        .collect();
                    for old in had.iter().filter(|old| !wanted.contains(old)) {
                        keyword(entry, old, false);
                    }
                    for new in wanted.iter().filter(|new| !had.contains(new)) {
                        keyword(entry, new, true);
                    }
                }
                _ => {}
            }
        }
        let mut destroy_pending: HashMap<String, Vec<&Pending>> = HashMap::new();
        for pending in destroys {
            if let Change::Destroy(jmap_id) = &pending.change {
                destroy_pending
                    .entry(jmap_id.to_string())
                    .or_default()
                    .push(pending);
            }
        }
        let destroy_ids: Vec<_> = destroy_pending.keys().collect();
        if patches.is_empty() && destroy_ids.is_empty() {
            return Ok(());
        }
        let update: Map<String, Value> = (patches.iter())
            .map(|(id, patch)| (id.clone(), Value::Object(patch.patch.clone())))
            .collect();
        let responses = client.request(vec![call(
            "Email/set",
            json!({"accountId": client.account, "update": update, "destroy": destroy_ids}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        self.accepted |= !set.updated.is_empty() || !set.destroyed.is_empty();
        let store = self.store.as_ref().expect("opened");
        let now = Utc::now();
        store.in_transaction(|store| {
            for (jmap_id, patch) in &patches {
                match set.not_updated.get(jmap_id) {
                    None if set.updated.contains_key(jmap_id) => {
                        let parsed: JmapEmailId = jmap_id.parse()?;
                        let mut keywords = patch.keywords.clone();
                        keywords.sort();
                        keywords.dedup();
                        store.set_server_copy(patch.email, &parsed, &patch.mailboxes, &keywords)?;
                        for pending in &patch.pending {
                            let id = pending.id;
                            store.acknowledge(id)?;
                            log::info!("sync: sent change {id} for email {}", patch.email);
                        }
                    }
                    // Gone from the server: its deletion comes with the next changes.
                    Some(error) if error.kind == "notFound" => {
                        for pending in &patch.pending {
                            let id = pending.id;
                            store.acknowledge(id)?;
                        }
                    }
                    error => {
                        let error = jmap::why_not(error);
                        for pending in &patch.pending {
                            let id = pending.id;
                            store.postpone(pending, &error, now + retry_after(pending.attempts))?;
                            log::warn!(
                                "sync: the server refused change {id} for email {}: {error}",
                                patch.email
                            );
                        }
                    }
                }
            }
            for (jmap_id, pending) in &destroy_pending {
                for change in pending {
                    if set.gone(jmap_id) {
                        store.destroyed_on_server(change.id, &jmap_id.parse()?)?;
                        log::debug!("sync: destroyed {jmap_id} on the server");
                    } else {
                        let error = jmap::why_not(set.not_destroyed.get(jmap_id));
                        store.postpone(change, &error, now + retry_after(change.attempts))?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Uploads `outgoing`'s files that aren't on the server yet (attached here: a `path`, no
    /// `blob_id`), each as it is, keeping its blob on its row: never again, however many
    /// revisions refer to it. Returns why any it has couldn't go (missing here, too large for
    /// the server); a failure to reach it is an `Err`, tried again later.
    fn upload_attachments(&self, client: &Client, outgoing: &mut Outgoing) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        let largest = client.session.max_size_upload();
        for attachment in &mut outgoing.attachments {
            if attachment.blob_id.is_some() {
                continue;
            }
            let Some(path) = attachment.path.clone() else {
                problems.push(format!("{} isn't on the server, nor here", attachment.name));
                continue;
            };
            self.go_on()?;
            let data = match std::fs::read(&path) {
                Ok(data) => data,
                Err(error) => {
                    log::warn!("sync: attachment {} is missing: {error}", attachment.id);
                    let missing = format!("{} is missing: attach it again", attachment.name);
                    uploads::finish(attachment.id, Some(missing.clone()));
                    problems.push(missing);
                    continue;
                }
            };
            if largest.is_some_and(|largest| data.len() as u64 > largest) {
                let too_large = format!("{} is too large for your server", attachment.name);
                uploads::finish(attachment.id, Some(too_large.clone()));
                problems.push(too_large);
                continue;
            }
            let sent = uploads::start(attachment.id, data.len() as u64);
            let uploaded = client.upload_counting(&data, &attachment.mime_type, &sent);
            uploads::finish(
                attachment.id,
                uploaded.as_ref().err().map(|error| format!("{error:#}")),
            );
            let blob_id = uploaded.with_context(|| format!("uploading {}", attachment.name))?;
            self.store().set_uploaded(attachment.id, &path, &blob_id)?;
            log::info!(
                "sync: uploaded attachment {} of email {} ({} bytes)",
                attachment.id,
                attachment.email_id,
                data.len()
            );
            attachment.blob_id = Some(blob_id);
        }
        Ok(problems)
    }

    /// What became of `outgoing`'s blobs the server says it doesn't have (`blobNotFound` in
    /// `refused`, its `notFound`): a file that's here (attached, or a forward's downloaded) is
    /// uploaded on the next try; one that isn't can't go. Returns why, for those.
    fn lost_blobs(&self, outgoing: &Outgoing, refused: &jmap::SetError) -> Result<Vec<String>> {
        let mut gone = Vec::new();
        if refused.kind != "blobNotFound" {
            return Ok(gone);
        }
        let not_found: HashSet<&str> = refused.not_found.iter().map(String::as_str).collect();
        for attachment in &outgoing.attachments {
            let lost = (attachment.blob_id.as_deref()).is_some_and(|blob| not_found.contains(blob));
            if !lost {
                continue;
            }
            match self.store().downloaded(attachment) {
                Some(_) => self.store().forget_blob(attachment.id)?,
                None => gone.push(format!(
                    "{} is gone from the server, and isn't here: take it off",
                    attachment.name
                )),
            }
        }
        Ok(gone)
    }

    /// A message to create on the server, as JMAP's `Email/set` takes one.
    fn email_object(&self, outgoing: &Outgoing, mailbox: &str, keywords: &[&str]) -> Value {
        let mut body_values = Map::new();
        body_values.insert("t".into(), json!({"value": outgoing.body}));
        let mut email = json!({
            "mailboxIds": { mailbox: true },
            "keywords": keywords.iter().map(|keyword| (keyword.to_string(), json!(true)))
                .collect::<Map<String, Value>>(),
            "from": [{"name": outgoing.from.name.trim(), "email": outgoing.from.email.trim()}],
            "to": addresses(&outgoing.to),
            "cc": addresses(&outgoing.cc),
            "bcc": addresses(&outgoing.bcc),
            "subject": outgoing.subject,
            "messageId": [unbracketed(&outgoing.message_id)],
            "sentAt": outgoing.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "textBody": [{"partId": "t", "type": "text/plain"}],
        });
        if let Some(html) = &outgoing.html {
            body_values.insert("h".into(), json!({"value": html}));
            email["htmlBody"] = json!([{"partId": "h", "type": "text/html"}]);
        }
        // With files, the whole tree: never with textBody and htmlBody (RFC 8621 §4.6).
        let html = outgoing.html.is_some();
        if let Some(structure) = body_structure(html, &outgoing.attachments, &outgoing.inline) {
            let email = email.as_object_mut().expect("an object");
            email.remove("textBody");
            email.remove("htmlBody");
            email.insert("bodyStructure".into(), structure);
        }
        email["bodyValues"] = Value::Object(body_values);
        if let Some(original) = &outgoing.in_reply_to {
            email["inReplyTo"] = json!([unbracketed(original)]);
        }
        let references: Vec<String> = (outgoing.references.split_whitespace())
            .map(unbracketed)
            .filter(|id| !id.is_empty())
            .collect();
        if !references.is_empty() {
            email["references"] = json!(references);
        }
        email
    }

    /// The server's messages with this Message-ID, the newest first: in the mailbox `within`, or
    /// anywhere (what was sent may have been archived since). Those that came `since` a day before
    /// then, or all of them. The list is gone through, not searched: a server may answer a search
    /// from an index that's behind.
    fn find_by_message_id(
        &self,
        client: &Client,
        message_id: &str,
        within: Option<&str>,
        since: Option<DateTime<Utc>>,
    ) -> Result<Vec<Found>> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Listed {
            id: String,
            #[serde(default)]
            mailbox_ids: HashMap<String, bool>,
            #[serde(default)]
            keywords: HashMap<String, bool>,
            message_id: Option<Vec<String>>,
            received_at: Option<DateTime<Utc>>,
        }
        let wanted = unbracketed(message_id);
        let since = since.map(|since| since - chrono::Duration::days(1));
        let mut found = Vec::new();
        let mut position = 0;
        loop {
            self.go_on()?;
            let mut query = json!({"accountId": client.account,
                                   "sort": [{"property": "receivedAt", "isAscending": false}],
                                   "position": position, "limit": FINDING});
            if let Some(mailbox) = within {
                query["filter"] = json!({"inMailbox": mailbox});
            }
            let responses = client.request(vec![call("Email/query", query, "q")])?;
            let queried: jmap::Queried = responses.get("q")?;
            position += queried.ids.len();
            let mut past = queried.ids.is_empty();
            for ids in queried.ids.chunks(client.max_get()) {
                let responses = client.request(vec![call(
                    "Email/get",
                    json!({"accountId": client.account, "ids": ids,
                           "properties": ["id", "mailboxIds", "keywords", "messageId",
                                          "receivedAt"]}),
                    "g",
                )])?;
                let got: jmap::Got<Listed> = responses.get("g")?;
                let listed = got.list.iter().map(|email| &email.id);
                check_results(ids, listed, &got.not_found)?;
                for email in got.list {
                    past |= (email.received_at.zip(since)).is_some_and(|(at, since)| at < since);
                    if email.message_id.iter().flatten().any(|id| *id == wanted) {
                        found.push(Found {
                            id: email.id.parse()?,
                            mailboxes: enabled_keys(&email.mailbox_ids),
                            keywords: enabled_keys(&email.keywords),
                            delivered: false,
                        });
                    }
                }
            }
            if past {
                break;
            }
        }
        if found.is_empty() {
            return Ok(found);
        }
        #[derive(serde::Deserialize)]
        struct Fields {
            id: String,
            #[serde(default)]
            headers: Vec<jmap::Header>,
        }
        let ids: Vec<String> = found.iter().map(|found| found.id.to_string()).collect();
        let responses = client.request(vec![call(
            "Email/get",
            json!({"accountId": client.account, "ids": ids, "properties": ["id", "headers"]}),
            "h",
        )])?;
        let got: jmap::Got<Fields> = responses.get("h")?;
        for found in &mut found {
            let id = found.id.to_string();
            found.delivered = (got.list.iter().filter(|email| email.id == id))
                .any(|email| headers::delivered(email.headers.iter().map(|it| it.name.as_str())));
        }
        Ok(found)
    }

    /// A draft's revision to the server: made there (in Drafts, `$draft`), and its last revision
    /// destroyed, which the server's copy can't be changed but replaced. Tried again after it
    /// failed, revisions the server made without telling us (its answer lost) go too.
    fn send_draft(&mut self, client: &Client, pending: &Pending) -> Result<()> {
        let Some(mut outgoing) = self.store().outgoing(pending.email)? else {
            return self.store().acknowledge(pending.id);
        };
        if outgoing.role != Role::Draft {
            // Sent meanwhile, or in the Trash: what's sent replaces it.
            return self.store().acknowledge(pending.id);
        }
        // Its files first; one that can't go (missing here) is left out of the revision.
        for problem in self.upload_attachments(client, &mut outgoing)? {
            log::warn!(
                "sync: draft {} goes without a file: {problem}",
                pending.email
            );
        }
        let drafts = self.mailbox_id(client, Mailbox::Drafts)?;
        let email = self.email_object(&outgoing, &drafts, &["$draft", "$seen"]);
        let mut obsolete: Vec<_> = outgoing.jmap_id.clone().into_iter().collect();
        if pending.attempts > 0 {
            let found =
                self.find_by_message_id(client, &outgoing.message_id, Some(&drafts), None)?;
            obsolete.extend(found.into_iter().filter(Found::draft).map(|found| found.id));
        }
        self.store().tried(pending.id)?;
        let responses = client.request(vec![call(
            "Email/set",
            json!({"accountId": client.account, "create": {"d": email}}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        let Some(created) = set.created_id("d") else {
            let refused = set.not_created.get("d");
            if let Some(refused) = refused {
                for gone in self.lost_blobs(&outgoing, refused)? {
                    log::warn!("sync: draft {}: {gone}", pending.email);
                }
            }
            let error = jmap::why_not(refused);
            log::warn!("sync: the server refused draft {}: {error}", pending.email);
            return self.put_off(pending, &error);
        };
        let jmap_id: JmapEmailId = created.parse()?;
        self.accepted = true;
        let keywords = ["$draft".to_string(), "$seen".to_string()];
        let still_here = self.store().in_transaction(|store| {
            let here = store
                .server_copy(pending.email)?
                .is_some_and(|copy| copy.role == Role::Draft);
            if here {
                store.set_server_copy(
                    pending.email,
                    &jmap_id,
                    std::slice::from_ref(&drafts),
                    &keywords,
                )?;
                for old in &obsolete {
                    store.retire_draft(pending.email, old)?;
                }
            } else {
                // Deleted or sent while the save was in flight.
                store.retire_draft(pending.email, &jmap_id)?;
            }
            store.acknowledge(pending.id)?;
            Ok(here)
        })?;
        if still_here {
            log::debug!("sync: saved draft {} as {jmap_id}", pending.email);
        }
        Ok(())
    }

    /// Sends a message: made on the server in Drafts, then submitted, the submission moving it to
    /// Sent and clearing `$draft`; the draft's last revision destroyed. Tried again after a try
    /// whose answer was lost, it looks for it first by its Message-ID: sent already, it's adopted;
    /// made and not sent, it's submitted. One moved to the Trash before it's submitted isn't:
    /// its sending is held there (`Store::due_changes`).
    pub(super) fn send_mail(&mut self, client: &Client, pending: &Pending) -> Result<()> {
        let Some(mut outgoing) = self.store().outgoing(pending.email)? else {
            return self.store().acknowledge(pending.id);
        };
        if outgoing.role != Role::Sent {
            return self.store().acknowledge(pending.id);
        }
        if self.held_in_trash(pending)? {
            return Ok(());
        }
        if !client.can_submit() {
            let error = "the token can't send mail";
            log::warn!("sync: didn't send email {}: {error}", pending.email);
            return self
                .store()
                .postpone(pending, error, Utc::now() + retry_after(7));
        }
        let identity = match self.sending_identity(client, &outgoing.from.email)? {
            Ok(identity) => identity,
            Err(error) => {
                log::warn!("sync: didn't send email {}: {error}", pending.email);
                return self.put_off(pending, &error);
            }
        };
        let drafts = self.mailbox_id(client, Mailbox::Drafts)?;
        let place = self.mailbox_id(client, outgoing.mailbox)?;
        // Tried before, and its answer lost? The server may have it.
        let mut made = None;
        if pending.attempts > 0 {
            let since = Some(outgoing.at);
            let found = self.find_by_message_id(client, &outgoing.message_id, None, since)?;
            if self.sent_already(pending, &found)? {
                self.mark_answered(client, &outgoing);
                return Ok(());
            }
            made = found.into_iter().find(Found::draft).map(|found| found.id);
        }
        self.store().tried(pending.id)?;
        // Its files first: it never goes without one.
        if made.is_none() {
            let problems = self.upload_attachments(client, &mut outgoing)?;
            if !problems.is_empty() {
                let error = problems.join("; ");
                log::warn!("sync: didn't send email {}: {error}", pending.email);
                return self.put_off(pending, &error);
            }
        }
        // Moved to the Trash while its files went up (or deleted for good): not sent.
        if self.held_in_trash(pending)? {
            return Ok(());
        }
        let mut calls = Vec::new();
        let email_ref = match &made {
            Some(id) => id.to_string(),
            None => {
                let email = self.email_object(&outgoing, &drafts, &["$draft", "$seen"]);
                calls.push(call(
                    "Email/set",
                    json!({"accountId": client.account, "create": {"m": email}}),
                    "e",
                ));
                "#m".to_string()
            }
        };
        let mut on_success = Map::new();
        on_success.insert(format!("mailboxIds/{drafts}"), Value::Null);
        on_success.insert(format!("mailboxIds/{place}"), json!(true));
        on_success.insert("keywords/$draft".into(), Value::Null);
        let submission_args = json!({
            "accountId": client.account,
            "create": {"s": {"identityId": identity, "emailId": email_ref}},
            "onSuccessUpdateEmail": {"#s": on_success},
        });
        calls.push(call("EmailSubmission/set", submission_args, "s"));
        let responses = client.request(calls)?;
        // The message's id there, and the thread it's in (the server says as it makes one; an
        // existing one's is asked for before the next changes: `fetch_threads`).
        let Made { id, thread } = match made {
            Some(id) => Made { id, thread: None },
            None => match self.made_to_send(&outgoing, &responses)? {
                Ok(made) => made,
                Err(error) => {
                    log::warn!("sync: the server refused email {}: {error}", pending.email);
                    return self.put_off(pending, &error);
                }
            },
        };
        self.accepted = true;
        // Not sent: the submission refused (`notCreated`), or the method (its error).
        let submitted = refusal(responses.get::<jmap::Set>("s"))?.and_then(|submitted| {
            match submitted.created.contains_key("s") {
                true => Ok(()),
                false => Err(jmap::why_not(submitted.not_created.get("s"))),
            }
        });
        if let Err(error) = submitted {
            return self.made_not_sent(pending, &id, &drafts, &error);
        }
        self.store().in_transaction(|store| {
            store.adopt_server_copy(pending.email, &id, &[place], &["$seen".into()])?;
            if let Some(thread) = &thread {
                store.set_server_thread(pending.email, thread)?;
            }
            store.acknowledge(pending.id)
        })?;
        log::info!("sync: sent email {} as {id}", pending.email);
        self.mark_answered(client, &outgoing);
        Ok(())
    }

    /// Whether message `pending` is in the Trash, where its sending is held, or gone.
    fn held_in_trash(&self, pending: &Pending) -> Result<bool> {
        let copy = self.store().server_copy(pending.email)?;
        let held = copy.is_none_or(|copy| copy.mailbox == Mailbox::Trash);
        if held {
            log::info!("sync: held email {}: it's in the trash", pending.email);
        }
        Ok(held)
    }

    /// The identity mail from `from` is sent as (`identity_for`): the one kept, if it's for that
    /// address, or the server is asked, and what it says kept. `Err`: why there's none, which
    /// isn't the message's fault, but it can't go till the account has one.
    fn sending_identity(
        &self,
        client: &Client,
        from: &str,
    ) -> Result<std::result::Result<String, String>> {
        let store = self.store();
        let kept_for = store.sync_value(IDENTITY_FROM)?;
        if let Some(identity) = store.sync_value(IDENTITY)?
            && kept_for.is_some_and(|kept| kept.eq_ignore_ascii_case(from.trim()))
        {
            return Ok(Ok(identity));
        }
        let responses = client.request(vec![call(
            "Identity/get",
            json!({"accountId": client.account}),
            "0",
        )])?;
        let identities = match refusal(responses.get::<jmap::Got<jmap::Identity>>("0"))? {
            Ok(identities) => identities.list,
            Err(error) => {
                return Ok(Err(format!(
                    "the account's identities can't be read ({error})"
                )));
            }
        };
        let Some(identity) = identity_for(&identities, from) else {
            return Ok(Err("the account has no identity to send as".into()));
        };
        store.set_sync_value(IDENTITY, &identity.id)?;
        store.set_sync_value(IDENTITY_FROM, from.trim())?;
        Ok(Ok(identity.id.clone()))
    }

    /// Whether message `pending`, tried before, was sent then, going by its copies `found` on the
    /// server: the one sent is adopted, wherever it is now. Only a copy that came to me too may
    /// be left of it: it was sent all the same.
    fn sent_already(&self, pending: &Pending, found: &[Found]) -> Result<bool> {
        let sent = (found.iter()).find(|found| !found.draft() && !found.delivered);
        if sent.is_none() && !found.iter().any(|found| found.delivered) {
            return Ok(false);
        }
        self.store().in_transaction(|store| {
            if let Some(sent) = sent {
                let (mailboxes, keywords) = (&sent.mailboxes, &sent.keywords);
                store.adopt_server_copy(pending.email, &sent.id, mailboxes, keywords)?;
            }
            store.acknowledge(pending.id)
        })?;
        match sent {
            Some(sent) => log::info!(
                "sync: email {} was sent already, as {}",
                pending.email,
                sent.id
            ),
            None => log::info!("sync: email {} was sent already", pending.email),
        }
        Ok(true)
    }

    /// The message the server made of `outgoing` to send it: its id there, and its thread's, if
    /// it says. `Err`: why it refused the message (`notCreated`), or the method (its error).
    fn made_to_send(
        &self,
        outgoing: &Outgoing,
        responses: &jmap::Responses,
    ) -> Result<std::result::Result<Made, String>> {
        let set = match refusal(responses.get::<jmap::Set>("e"))? {
            Ok(set) => set,
            Err(error) => return Ok(Err(error)),
        };
        if let Some(id) = set.created_id("m") {
            let thread = set.created["m"]["threadId"].as_str().map(String::from);
            let id = id.parse()?;
            return Ok(Ok(Made { id, thread }));
        }
        let refused = set.not_created.get("m");
        // A blob it doesn't have: uploaded again next time if it's here.
        let gone = match refused {
            Some(refused) => self.lost_blobs(outgoing, refused)?,
            None => Vec::new(),
        };
        Ok(Err(match gone.is_empty() {
            true => jmap::why_not(refused),
            false => gone.join("; "),
        }))
    }

    /// Message `pending` was made on the server, as `jmap_id`, and not sent: it's there as a
    /// draft, which the next try submits.
    fn made_not_sent(
        &self,
        pending: &Pending,
        jmap_id: &JmapEmailId,
        drafts: &str,
        error: &str,
    ) -> Result<()> {
        self.store().in_transaction(|store| {
            if store.server_copy(pending.email)?.is_none() {
                // Deleted for good meanwhile: what was made goes too.
                return store.retire_draft(pending.email, jmap_id);
            }
            let keywords = ["$draft".into(), "$seen".into()];
            store.adopt_server_copy(pending.email, jmap_id, &[drafts.into()], &keywords)?;
            self.put_off(pending, error)
        })?;
        log::warn!(
            "sync: the server didn't send email {}: {error}",
            pending.email
        );
        Ok(())
    }

    /// What `outgoing`, sent, answers is answered (`$answered`): best done, it's sent either way.
    fn mark_answered(&self, client: &Client, outgoing: &Outgoing) {
        let Some(original) = &outgoing.answers else {
            return;
        };
        let answered = client.request(vec![call(
            "Email/set",
            json!({"accountId": client.account,
                   "update": {original.to_string(): {"keywords/$answered": true}}}),
            "0",
        )]);
        answered.log_err("mark the original answered");
    }
}

/// The parts of a message with attachments (`bodyStructure`), as Thunderbird structures one:
/// the text and its HTML as alternatives, the HTML in `multipart/related` with the inline images
/// it refers to (`inline`: their content ids), all that in `multipart/mixed` with the files.
/// `None` with no attachment to send: `textBody` and `htmlBody` then. Only those on the server
/// go (a `blob_id`); an inline image the HTML doesn't refer to (taken out of a forward's text)
/// doesn't.
pub(super) fn body_structure(
    html: bool,
    attachments: &[crate::store::Attachment],
    inline: &HashSet<String>,
) -> Option<Value> {
    let part = |attachment: &crate::store::Attachment, disposition: &str| {
        let mut part = json!({
            "blobId": attachment.blob_id,
            "type": attachment.mime_type,
            "name": attachment.name,
            "disposition": disposition,
        });
        if let Some(content_id) = &attachment.content_id {
            part["cid"] = json!(content_id);
        }
        part
    };
    let on_server = attachments.iter().filter(|a| a.blob_id.is_some());
    let (images, files): (Vec<_>, Vec<_>) = on_server.partition(|a| a.content_id.is_some());
    let images: Vec<Value> = (images.into_iter())
        .filter(|image| html && (image.content_id.as_ref()).is_some_and(|id| inline.contains(id)))
        .map(|image| part(image, "inline"))
        .collect();
    let files: Vec<Value> = files
        .into_iter()
        .map(|file| part(file, "attachment"))
        .collect();
    if images.is_empty() && files.is_empty() {
        return None;
    }
    let text = json!({"partId": "t", "type": "text/plain"});
    let mut body = match html {
        true => {
            let html = json!({"partId": "h", "type": "text/html"});
            let html = match images.is_empty() {
                true => html,
                false => json!({"type": "multipart/related",
                                "subParts": std::iter::once(html).chain(images).collect::<Vec<_>>()}),
            };
            json!({"type": "multipart/alternative", "subParts": [text, html]})
        }
        false => text,
    };
    if !files.is_empty() {
        body = json!({"type": "multipart/mixed",
                      "subParts": std::iter::once(body).chain(files).collect::<Vec<_>>()});
    }
    Some(body)
}

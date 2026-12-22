//! An export's mail (`import.rs`) put on the account's server: each message uploaded as it came
//! and imported where the plan has it (`Email/import`, RFC 8621 §4.8), read or not, with when it
//! came; then the senders new here made contacts, approved or in the news, named as the server
//! reads their From. What the account has already, by its Message-ID, is left out, so an import
//! can be run again, stopped halfway or with a newer export. The mail comes in from the server
//! as any does, as the app next syncs, and the contacts' records and cards are written then.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use super::{Client, Engine, call, ends_the_pass};
use crate::import::{self, Kind, Known, Mbox, Plan};
use crate::jmap;
use crate::store::{Mailbox, Store, SyncAccount};

/// How many messages are imported in one `Email/import`, each uploaded first.
const IMPORTING: usize = 50;
/// How many ids one `Email/query` lists, going through the account's mail.
const LISTING: usize = 1000;
/// How many times an upload is tried before the import goes on without it, or, with the server
/// not reached, stops (run it again to go on).
const UPLOAD_TRIES: u32 = 4;

/// The mailboxes an import puts mail in, in the order `Report` says them.
const SAID: [Mailbox; 6] = [
    Mailbox::Sent,
    Mailbox::Archive,
    Mailbox::NewsArchive,
    Mailbox::Inbox,
    Mailbox::Blocked,
    Mailbox::Junk,
];

/// What an import did, or would do (`dry_run`): what `--import` says.
#[derive(Debug, Default)]
pub struct Report {
    pub dry_run: bool,
    /// Whose account, and where.
    pub account: Option<SyncAccount>,
    /// The export's messages.
    pub messages: usize,
    /// Imported (or to be), to each mailbox.
    pub imported: HashMap<Mailbox, usize>,
    /// Of them, unread (in Sort through: a sender still in HEY's Screener).
    pub unread: usize,
    /// The account had them already.
    pub on_server: usize,
    /// In the export twice (the same Message-ID).
    pub again: usize,
    /// The senders new here, by what they become; and how many are known here already.
    pub news: Vec<String>,
    pub approved: Vec<String>,
    pub new: Vec<String>,
    pub known: usize,
    /// Contacts made here.
    pub made: usize,
    /// Messages the server refused, and why.
    pub failed: Vec<String>,
}

impl Report {
    fn new(mbox: &Mbox, plan: &Plan, account: Option<SyncAccount>, dry_run: bool) -> Self {
        let mut imported = HashMap::new();
        let mut unread = 0;
        if dry_run {
            for placed in &plan.placed {
                *imported.entry(placed.mailbox).or_insert(0) += 1;
                unread += usize::from(!placed.seen);
            }
        }
        let names = |kind| {
            plan.new_senders(kind)
                .into_iter()
                .map(str::to_string)
                .collect()
        };
        Self {
            dry_run,
            account,
            messages: mbox.messages.len(),
            imported,
            unread,
            on_server: plan.on_server,
            again: plan.again,
            news: names(Kind::News),
            approved: names(Kind::Approved),
            new: names(Kind::New),
            known: plan.senders.values().filter(|sender| sender.known).count(),
            ..Self::default()
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let total: usize = self.imported.values().sum();
        let into = match &self.account {
            Some(account) => format!(" into {}'s account at {}", account.username, account.server),
            None => String::new(),
        };
        let verb = if self.dry_run {
            "Would import"
        } else {
            "Imported"
        };
        write!(
            f,
            "{verb} {total} of the export's {} messages{into}",
            self.messages
        )?;
        let places: Vec<String> = (SAID.iter())
            .filter_map(|mailbox| Some((mailbox, self.imported.get(mailbox)?)))
            .map(|(mailbox, &count)| {
                // Only Sort through's may be unread.
                let unread = match self.unread {
                    _ if *mailbox != Mailbox::Inbox => String::new(),
                    0 => String::new(),
                    unread if unread == count => ", unread".to_string(),
                    unread => format!(" ({unread} unread)"),
                };
                format!("{count} to {}{unread}", mailbox.name())
            })
            .collect();
        if !places.is_empty() {
            write!(f, ": {}", places.join(", "))?;
        }
        writeln!(f, ".")?;
        if self.account.is_none() {
            writeln!(
                f,
                "The database doesn't sync: what the account has already isn't known."
            )?;
        }
        writeln!(
            f,
            "{} the account has already; {} in the export twice (one imported).",
            self.on_server, self.again
        )?;
        let made = if self.dry_run { "to make" } else { "made" };
        writeln!(
            f,
            "Senders new here: {} in the news and {} approved, contacts {made} here ({} of them \
             made); {} left new senders, their mail in Sort through. {} known here already, as \
             they are.",
            self.news.len(),
            self.approved.len(),
            self.made,
            self.new.len(),
            self.known
        )?;
        writeln!(f, "In the news: {}", self.news.join(", "))?;
        writeln!(f, "Approved: {}", self.approved.join(", "))?;
        writeln!(f, "New senders: {}", self.new.join(", "))?;
        if !self.failed.is_empty() {
            writeln!(f, "Not imported ({}):", self.failed.len())?;
            for failed in &self.failed {
                writeln!(f, "  {failed}")?;
            }
        }
        if !self.dry_run {
            write!(
                f,
                "Waterway brings the mail in as it next syncs, and writes the contacts to the \
                 server then."
            )?;
        }
        Ok(())
    }
}

/// Imports the mbox `file` into `account` (with its token), the database at `database`'s, or
/// with `dry_run` says what it would. Without an account (`dry_run` only) it doesn't know what
/// the account has, nor connects. `progress` hears how it's going.
pub fn import_mbox(
    database: &Path,
    file: &Path,
    account: Option<(SyncAccount, String)>,
    dry_run: bool,
    progress: &mut dyn FnMut(&str),
) -> Result<Report> {
    progress(&format!("reading {}", file.display()));
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let mbox = Mbox::read(bytes).with_context(|| format!("reading {}", file.display()))?;
    progress(&format!("{} messages in it", mbox.messages.len()));
    let store = (database.exists())
        .then(|| match dry_run {
            true => Store::open_read_only(database),
            false => Store::open(database),
        })
        .transpose()?;
    let Some((account, token)) = account else {
        ensure!(
            dry_run,
            "the database doesn't sync with an account: mail is imported into one"
        );
        let plan = plan_for(&mbox, store.as_ref(), &HashSet::new())?;
        return Ok(Report::new(&mbox, &plan, None, true));
    };
    let store = store.with_context(|| format!("there's no database at {}", database.display()))?;
    let (mut engine, _heard) = Engine::new(database.to_path_buf(), account, token);
    engine.store = Some(store);
    engine.import(&mbox, dry_run, progress)
}

/// Where `mbox`'s mail goes (`import::plan`) for the database `store` (my addresses, and who it
/// knows), the server having the Message-IDs `on_server`.
fn plan_for(mbox: &Mbox, store: Option<&Store>, on_server: &HashSet<String>) -> Result<Plan> {
    let mut mine = HashSet::new();
    let mut known = HashMap::new();
    if let Some(store) = store {
        mine.extend(
            (store.my_addresses()?.into_iter()).map(|address| address.trim().to_lowercase()),
        );
        let senders: HashSet<&str> = (mbox.messages.iter())
            .filter_map(|message| message.from.as_ref())
            .map(|from| from.email.as_str())
            .collect();
        for address in senders {
            match store.sender(address)? {
                Some(sender) if sender.me => {
                    mine.insert(address.to_string());
                }
                Some(sender) => {
                    let flags = Known {
                        approved: sender.approved,
                        news: sender.news,
                        blocked: sender.blocked,
                        spam: sender.spam,
                    };
                    known.insert(address.to_string(), flags);
                }
                None => {}
            }
        }
    }
    Ok(import::plan(mbox, &mine, &known, on_server))
}

impl Engine {
    /// Connects for a dry run, which writes nothing here (`Engine::connect` keeps what the server
    /// says of itself).
    fn connect_reading(&self) -> Result<Arc<Client>> {
        let client = Client::connect(&self.account.server, &self.token)?;
        let known = self.store().sync_value("account")?;
        ensure!(
            known.is_none_or(|known| known == client.account),
            "the server's account for {} is another now ({})",
            self.account.username,
            client.account
        );
        Ok(Arc::new(client))
    }

    /// Imports `mbox`'s mail into the account, or says what it would (`dry_run`).
    pub(super) fn import(
        &mut self,
        mbox: &Mbox,
        dry_run: bool,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Report> {
        let client = match dry_run {
            true => self.connect_reading()?,
            false => self.connect()?,
        };
        ensure!(
            dry_run || !client.read_only(),
            "the token for {} only reads the account: importing needs one that changes it",
            self.account.username
        );
        progress("going through the mail the account has");
        let on_server = message_ids(&client)?;
        let keys: HashSet<String> = on_server.keys().cloned().collect();
        let plan = plan_for(mbox, Some(self.store()), &keys)?;
        let mut report = Report::new(mbox, &plan, Some(self.account.clone()), dry_run);
        if dry_run {
            return Ok(report);
        }
        self.refresh_mailboxes(&client)?;
        log::info!(
            "import: {} of {} messages to import into {}",
            plan.placed.len(),
            mbox.messages.len(),
            self.account.username
        );
        let mut mailboxes = HashMap::new();
        for placed in &plan.placed {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                mailboxes.entry(placed.mailbox)
            {
                entry.insert(self.mailbox_id(&client, placed.mailbox)?);
            }
        }
        // What's imported, by its place in the export: its id on the server.
        let mut ids: HashMap<usize, String> = HashMap::new();
        let largest = client.session.max_size_upload();
        let mut done = 0;
        for batch in plan.placed.chunks(IMPORTING.min(client.max_set()).max(1)) {
            let mut emails = serde_json::Map::new();
            for placed in batch {
                let message = &mbox.messages[placed.message];
                let raw = mbox.rfc5322(message);
                if let Some(largest) = largest
                    && raw.len() as u64 > largest
                {
                    let size = crate::format::size(raw.len() as u64);
                    report.failed.push(format!(
                        "{}: {size}, more than the server takes",
                        described(message)
                    ));
                    continue;
                }
                let blob = match upload(&client, &raw) {
                    Ok(blob) => blob,
                    Err(error) if ends_the_pass(&error) => return Err(error),
                    Err(error) => {
                        log::warn!("import: message {} not uploaded: {error:#}", placed.message);
                        report
                            .failed
                            .push(format!("{}: {error:#}", described(message)));
                        continue;
                    }
                };
                let mut keywords = serde_json::Map::new();
                if placed.seen {
                    keywords.insert("$seen".into(), json!(true));
                }
                for keyword in &placed.keywords {
                    keywords.insert(keyword.clone(), json!(true));
                }
                let mut email = json!({
                    "blobId": blob,
                    "mailboxIds": {mailboxes[&placed.mailbox].as_str(): true},
                    "keywords": keywords,
                });
                if let Some(at) = message.received {
                    email["receivedAt"] =
                        json!(at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
                }
                emails.insert(placed.message.to_string(), email);
            }
            done += batch.len();
            if emails.is_empty() {
                continue;
            }
            let responses = client.request(vec![call(
                "Email/import",
                json!({"accountId": client.account, "emails": emails}),
                "0",
            )])?;
            let set: jmap::Set = responses.get("0")?;
            for (creation, created) in set.created {
                let index: usize = creation.parse().context("the server's answer")?;
                if let Some(id) = created["id"].as_str() {
                    ids.insert(index, id.to_string());
                }
                let placed = (plan.placed.iter())
                    .find(|placed| placed.message == index)
                    .context("the server's answer")?;
                *report.imported.entry(placed.mailbox).or_insert(0) += 1;
                report.unread += usize::from(!placed.seen);
            }
            for (creation, error) in set.not_created {
                let index: usize = creation.parse().context("the server's answer")?;
                if error.kind == "alreadyExists" {
                    report.on_server += 1;
                } else {
                    let message = mbox.messages.get(index).context("the server's answer")?;
                    report
                        .failed
                        .push(format!("{}: {error}", described(message)));
                    log::warn!("import: the server refused message {index}: {error}");
                }
            }
            progress(&format!("imported {done} of {}", plan.placed.len()));
        }
        report.made = self.make_senders(&client, mbox, &plan, &ids, &on_server)?;
        log::info!(
            "import: imported {} messages into {}, {} the account had already, {} failed; made \
             {} contacts",
            report.imported.values().sum::<usize>(),
            self.account.username,
            report.on_server,
            report.failed.len(),
            report.made
        );
        Ok(report)
    }

    /// Makes the senders new here contacts, approved or in the news, each named as the server
    /// reads the From of a message of theirs there (`ids`, imported now, or `on_server`, there
    /// before). How many it made.
    fn make_senders(
        &self,
        client: &Client,
        mbox: &Mbox,
        plan: &Plan,
        ids: &HashMap<usize, String>,
        on_server: &HashMap<String, String>,
    ) -> Result<usize> {
        let to_make: Vec<(&String, &import::Sender)> = (plan.senders.iter())
            .filter(|(_, sender)| !sender.known && sender.kind != Kind::New)
            .collect();
        // A message of each's on the server.
        let mut theirs: HashMap<String, &str> = HashMap::new();
        for (address, sender) in &to_make {
            let id = sender.messages.iter().find_map(|&index| {
                (ids.get(&index)).or_else(|| on_server.get(mbox.messages[index].key()?))
            });
            if let Some(id) = id {
                theirs.insert(id.clone(), address.as_str());
            }
        }
        let mut names: HashMap<&str, String> = HashMap::new();
        let wanted: Vec<&String> = theirs.keys().collect();
        for chunk in wanted.chunks(client.max_get().max(1)) {
            let responses = client.request(vec![call(
                "Email/get",
                json!({"accountId": client.account, "ids": chunk, "properties": ["id", "from"]}),
                "0",
            )])?;
            let got: jmap::Got<Value> = responses.get("0")?;
            for email in got.list {
                let Some(address) = email["id"].as_str().and_then(|id| theirs.get(id)) else {
                    continue;
                };
                let name = (email["from"].as_array().into_iter().flatten())
                    .find(|from| {
                        (from["email"].as_str())
                            .is_some_and(|email| email.trim().eq_ignore_ascii_case(address))
                    })
                    .and_then(|from| from["name"].as_str())
                    .unwrap_or_default();
                names.insert(address, name.to_string());
            }
        }
        let store = self.store();
        store.in_transaction(|store| {
            let mut made = 0;
            for (address, sender) in &to_make {
                let name = names.get(address.as_str()).map_or("", String::as_str);
                let news = sender.kind == Kind::News;
                if store
                    .add_imported_sender(address, name, sender.first, news)?
                    .is_some()
                {
                    made += 1;
                }
            }
            Ok(made)
        })
    }
}

/// Every message the account has, by its Message-ID as written (`header:Message-ID`, raw:
/// `import::key` unfolds it): its id there.
fn message_ids(client: &Client) -> Result<HashMap<String, String>> {
    let mut ids: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    loop {
        let responses = client.request(vec![call(
            "Email/query",
            json!({"accountId": client.account, "position": ids.len(), "limit": LISTING,
                   "calculateTotal": true}),
            "0",
        )])?;
        let queried: jmap::Queried = responses.get("0")?;
        let before = ids.len();
        for id in queried.ids {
            if seen.insert(id.clone()) {
                ids.push(id);
            }
        }
        // Nothing new: the end, or a server that doesn't page.
        if ids.len() == before || queried.total.is_some_and(|total| ids.len() >= total) {
            break;
        }
    }
    let mut found = HashMap::new();
    for chunk in ids.chunks(client.max_get().max(1)) {
        let responses = client.request(vec![call(
            "Email/get",
            json!({"accountId": client.account, "ids": chunk,
                   "properties": ["id", "header:Message-ID"]}),
            "0",
        )])?;
        let got: jmap::Got<Value> = responses.get("0")?;
        for email in got.list {
            if let (Some(id), Some(message_id)) =
                (email["id"].as_str(), email["header:Message-ID"].as_str())
            {
                found.insert(import::key(message_id), id.to_string());
            }
        }
    }
    Ok(found)
}

/// Uploads a message, trying again after a moment (longer each time) unless the token or the
/// message is refused.
fn upload(client: &Client, raw: &[u8]) -> Result<String> {
    let mut wait = Duration::from_secs(1);
    let mut tries = 0;
    loop {
        tries += 1;
        match client.upload(raw, "message/rfc822") {
            Ok(blob) => return Ok(blob),
            Err(error) if tries < UPLOAD_TRIES && !refused(&error) => {
                log::warn!("import: uploading a message failed ({error:#}): trying again");
                std::thread::sleep(wait);
                wait *= 4;
            }
            Err(error) => return Err(error).context("uploading a message"),
        }
    }
}

/// Whether an upload failed for good: the token refused, or the message (400, 413, …).
fn refused(error: &anyhow::Error) -> bool {
    let status = error.downcast_ref::<jmap::HttpStatus>();
    error.is::<jmap::Unauthorized>()
        || status.is_some_and(|it| (400..500).contains(&it.status) && it.status != 429)
}

/// A message as a line of `--import`'s says it: when, from whom, its subject.
fn described(message: &import::Message) -> String {
    let when = (message.received)
        .map(|at| at.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let from = (message.from.as_ref())
        .map(|from| from.email.as_str())
        .unwrap_or_default();
    format!("{when} {from} {:?}", message.subject)
}

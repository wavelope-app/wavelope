//! Syncing with a JMAP server (Phase 6), in the background: the database is where everything
//! happens, and this keeps it and the server in step.
//!
//! It runs on a thread of its own with a connection of its own (`Store::open`), each pass a
//! cycle: the server's mailboxes (which of them is which of ours, those we need made there as
//! they're needed), the state its mail is in the first time (`initial`), then what changed on the
//! server since (`Email/changes`, each page committed with the state it brings us to, so a crash
//! can't skip mail), then what changed here (`pending_changes`: moves, read state, drafts,
//! sending, deletions), each acknowledged once the server has it, and one that fails tried again
//! later without holding up the rest. A second thread listens to the server's push stream
//! (EventSource) and wakes it; the app wakes it after anything it does (`poke`); without either,
//! it looks every few minutes. The mail itself, all the server has, comes in between cycles, a
//! batch at a time, newest first (`backfill.rs`), until it's all here.
//!
//! The app hears of it through a channel drained on the main thread (`start`): one
//! `MailEvent::Changed` for each batch, and the sync's status for Settings. The account is the
//! database's (`Store::sync_account`), its token in the Keychain, or the environment's
//! (`account.rs`). Connecting another account in Settings, or another token, stops it (`stop`:
//! its thread finishes what it's doing, and nothing after) and starts it again.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use gpui::{App, AppContext as _, Global, Subscription, Task};
use serde_json::{Map, Value, json};

use crate::LogErr as _;
use crate::address::{self, Address};
use crate::dmarc::{self, Dmarc};
use crate::format;
use crate::headers;
use crate::jmap::{self, Client, call};
use crate::rich::TextFormat;
use crate::store::{
    Change, EmailId, Imported, JmapEmailId, Mailbox, Origin, Outgoing, Pending, Role,
    ServerAttachment, ServerEmail, Store, SyncAccount,
};
use crate::uploads;

/// How many messages are brought in to a transaction, and a `MailEvent::Changed`.
const BATCH: usize = 50;
/// How many changes `Email/changes` gives at once.
const CHANGES: usize = 256;
/// How long it waits for a wake before looking anyway: with the push stream, and without.
const POLL_WITH_PUSH: Duration = Duration::from_secs(5 * 60);
const POLL: Duration = Duration::from_secs(30);
/// The push stream's ping, in seconds; a stream silent for three of them is taken for dead.
const PING: u32 = 30;
/// How long, in seconds, a change sent from here waits for the push stream to tell of it, as a
/// stream tells of every change, before the stream is taken for deaf: one that only pings, as
/// Fastmail's did for half an hour (2026-12-21), is started again.
const ECHO: i64 = 60;
/// How many of the server's messages are listed at once, looking for one by its Message-ID.
const FINDING: usize = 200;
/// How many times a list that changes as it's gone through is begun again (`list_all`).
const LISTING_TRIES: usize = 5;
/// How long it waits after failing to reach the server: doubling from the first to the last.
const BACKOFF: (Duration, Duration) = (Duration::from_secs(2), Duration::from_secs(5 * 60));

/// Where the sync is, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Reaching the server.
    Connecting,
    /// Bringing mail in or sending changes.
    Syncing,
    /// In step with what changes, the rest of the server's mail still coming in
    /// (`backfill.rs`): `here` of the `total` it has, or, all of it gone through once, being
    /// checked.
    BringingIn {
        here: usize,
        total: Option<usize>,
        checking: bool,
    },
    /// In step with the server, as of then.
    Synced(DateTime<Utc>),
    /// The server can't be reached: trying again.
    Offline(String),
    /// It won't work until the token's put right.
    SignIn(String),
}

impl Status {
    pub fn describe(&self) -> String {
        match self {
            Status::Connecting => "Connecting…".into(),
            Status::Syncing => "Syncing…".into(),
            Status::BringingIn { checking: true, .. } => {
                "Checking that all the mail is here…".into()
            }
            Status::BringingIn {
                here,
                total: Some(total),
                ..
            } => format!(
                "Bringing in mail: {} of {} messages",
                format::count(*here.min(total)),
                format::count(*total)
            ),
            Status::BringingIn { here, .. } => {
                format!("Bringing in mail: {} messages so far", format::count(*here))
            }
            Status::Synced(at) => format!(
                "Up to date, {}",
                at.with_timezone(&chrono::Local).format("%H:%M")
            ),
            Status::Offline(error) => format!("Offline: {error}"),
            Status::SignIn(error) => error.clone(),
        }
    }
}

/// What the sync tells the app.
enum Event {
    /// Messages changed: the lists read the database again.
    Changed,
    /// A contact's picture or face changed: those drawn are read again.
    Pictures,
    Status(Status),
}

/// What wakes the sync.
enum Wake {
    /// Something was done here: changes for the server.
    Local,
    /// The server pushed a change.
    Server,
    /// It's to stop (`stop`).
    Stop,
}

/// The sync was stopped (`stop`) while it worked: it does nothing more.
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the sync was stopped")
    }
}

impl std::error::Error for Stopped {}

/// The app's hold on the sync: a gpui global.
pub struct Sync {
    wake: Sender<Wake>,
    pub account: SyncAccount,
    pub status: Status,
    /// The session, once it's connected: for downloads (`client`).
    client: Arc<Mutex<Option<Arc<Client>>>>,
    /// Set to stop its thread (`stop`), which is joined then. None off screen, where nothing
    /// reaches the network.
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// What hears from it, and what pokes it after anything done here: gone with it.
    _heard: Task<()>,
    _poke: Subscription,
}

impl Global for Sync {}

/// Starts syncing the database at `path` with its account, if it has one
/// (`account::syncs_with`). Off screen, where nothing reaches the network, it only says so: it's
/// connecting, for good.
pub fn start(path: PathBuf, cx: &mut App) {
    let account = match crate::account::syncs_with(cx) {
        Ok(Some(account)) => account,
        Ok(None) => return,
        Err(error) => {
            log::error!("failed to read the account: {error:#}");
            return;
        }
    };
    let (engine, heard) = Engine::new(path, account.clone(), String::new());
    let wake = engine.wake.clone();
    let client = engine.shared.clone();
    let stop = engine.stop.clone();
    let mut thread = None;
    let status = match crate::account::token(&account, cx) {
        Ok(_) if crate::off_screen() => Status::Connecting,
        Ok(token) => {
            let engine = Engine { token, ..engine };
            let started = std::thread::Builder::new()
                .name("sync".into())
                .spawn(move || engine.run())
                .expect("failed to start the sync");
            thread = Some(started);
            Status::Connecting
        }
        Err(error) => {
            log::warn!("sync: {error:#}");
            Status::SignIn(format!("{error:#}"))
        }
    };
    log::info!(
        "sync: started for {} at {}",
        account.username,
        account.server
    );
    // Anything done here may have changes for the server.
    let mail = crate::mail::mail(cx);
    let poke = cx.subscribe(&mail, |_, _: &crate::mail::MailEvent, cx| poke(cx));
    let heard = cx.spawn(async move |cx| {
        while let Ok(event) = heard.recv().await {
            cx.update(|cx| match event {
                Event::Changed => crate::mail::changed_on_server(cx),
                Event::Pictures => crate::avatars::forget_all(cx),
                Event::Status(status) => set_status(status, cx),
            });
        }
    });
    cx.set_global(Sync {
        wake,
        account,
        status,
        client,
        stop,
        thread,
        _heard: heard,
        _poke: poke,
    });
}

/// Where the sync says it is now, for Settings to show (the off-screen tests say it for it:
/// there, nothing reaches a server).
pub(crate) fn set_status(status: Status, cx: &mut App) {
    if let Some(sync) = cx.try_global::<Sync>()
        && sync.status != status
    {
        // Logged as it changes kind (not each time it's up to date again, or further on).
        let kind = std::mem::discriminant(&status);
        if std::mem::discriminant(&sync.status) != kind {
            log::info!("sync: {}", status.describe());
        }
        cx.global_mut::<Sync>().status = status;
        cx.refresh_windows();
    }
}

/// Stops the sync, if it's running: it finishes the request or batch it's in, and does nothing
/// after. The task is done once its thread is, and nothing of it writes to the database then.
pub fn stop(cx: &mut App) -> Task<()> {
    if !cx.has_global::<Sync>() {
        return Task::ready(());
    }
    let sync = cx.remove_global::<Sync>();
    sync.stop.store(true, Ordering::Relaxed);
    sync.wake.send(Wake::Stop).ok();
    if let Ok(mut shared) = sync.client.lock() {
        *shared = None;
    }
    log::info!("sync: stopping for {}", sync.account.username);
    let thread = sync.thread;
    cx.background_spawn(async move {
        if let Some(thread) = thread {
            thread.join().ok();
        }
    })
}

/// Where the sync is, for Settings: none without one.
pub fn status(cx: &App) -> Option<(&SyncAccount, &Status)> {
    cx.try_global::<Sync>()
        .map(|sync| (&sync.account, &sync.status))
}

/// Wakes the sync: something was done here.
pub fn poke(cx: &App) {
    if let Some(sync) = cx.try_global::<Sync>() {
        sync.wake.send(Wake::Local).ok();
    }
}

/// The connected session, for a download (`None` before it has connected, or without an
/// account).
pub fn client(cx: &App) -> Option<Arc<Client>> {
    let sync = cx.try_global::<Sync>()?;
    sync.client.lock().ok()?.clone()
}

/// The push stream's thread, as the sync sees it.
struct Push {
    /// It's still reading the stream.
    running: Arc<AtomicBool>,
    /// When it last heard from the server (a ping or a change), in seconds since the epoch.
    heard: Arc<AtomicI64>,
    /// When it last told of a change (when it started, before it has), in seconds since the
    /// epoch.
    changed: Arc<AtomicI64>,
    /// Set when another stream takes its place: its thread lets it go at its next event.
    retired: Arc<AtomicBool>,
}

struct Engine {
    /// Opened on the sync's thread.
    store: Option<Store>,
    path: PathBuf,
    account: SyncAccount,
    token: String,
    client: Option<Arc<Client>>,
    shared: Arc<Mutex<Option<Arc<Client>>>>,
    events: async_channel::Sender<Event>,
    wake: Sender<Wake>,
    woken: Receiver<Wake>,
    /// Set when it's to stop (`stop`): checked between requests and batches.
    stop: Arc<AtomicBool>,
    push: Option<Push>,
    /// When a change was sent from here that the push stream hasn't told of yet (the first of
    /// them), in seconds since the epoch: a stream that doesn't within `ECHO` is deaf.
    echo: Option<i64>,
    /// The server took a change in the pass of `send_changes` under way: the stream is to tell.
    accepted: bool,
    /// The server's mailboxes that are ours, by their ids there, and ours by theirs.
    map: HashMap<String, Mailbox>,
    ours: HashMap<Mailbox, String>,
    /// All the server's mailboxes.
    mailboxes: Vec<jmap::Mailbox>,
    /// The server's mailbox for Waterway's records, if it has one (`records.rs`).
    records_mailbox: Option<String>,
    /// The page of the server's mail being brought in (`backfill.rs`): what of it is left.
    page: Option<backfill::Page>,
    /// How many ids such a page lists, and how many messages are brought in at once.
    listing: usize,
    batch: usize,
}

/// What the sync does next (`Engine::run`).
enum Work {
    /// A whole pass (`Engine::cycle`).
    Cycle,
    /// Only what was done here (`Engine::send_changes`).
    Send,
    /// More of the server's mail (`Engine::backfill`).
    Backfill,
}

/// Which of ours a server's mailbox is: by its role (Inbox, Archive, Sent, Drafts, Spam, the
/// Trash), or the rest by their names (top level, case aside), as `Mailbox::name` has them: Get
/// back to, News, News archive, Read later, Blocked (and an Archive without the role).
fn map_mailboxes(mailboxes: &[jmap::Mailbox]) -> HashMap<Mailbox, String> {
    let mut ours = HashMap::new();
    for mailbox in mailboxes {
        let role = match mailbox.role.as_deref() {
            Some("inbox") => Some(Mailbox::Inbox),
            Some("archive") => Some(Mailbox::Archive),
            Some("sent") => Some(Mailbox::Sent),
            Some("drafts") => Some(Mailbox::Drafts),
            Some("junk") => Some(Mailbox::Junk),
            Some("trash") => Some(Mailbox::Trash),
            _ => None,
        };
        if let Some(role) = role {
            ours.insert(role, mailbox.id.clone());
        }
    }
    // One with a role of ours is that, whatever it's called.
    let by_role: HashSet<String> = ours.values().cloned().collect();
    for mailbox in mailboxes
        .iter()
        .filter(|mailbox| mailbox.parent_id.is_none() && !by_role.contains(&mailbox.id))
    {
        for ours_by_name in [
            Mailbox::Later,
            Mailbox::News,
            Mailbox::NewsArchive,
            Mailbox::ReadLater,
            Mailbox::Blocked,
            Mailbox::Archive,
        ] {
            if mailbox
                .name
                .trim()
                .eq_ignore_ascii_case(ours_by_name.name())
            {
                ours.entry(ours_by_name)
                    .or_insert_with(|| mailbox.id.clone());
            }
        }
    }
    ours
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

/// A list of addresses as JMAP has them, written as a header is.
fn header_list(list: &Option<Vec<jmap::EmailAddress>>) -> String {
    let addresses: Vec<Address> = list
        .iter()
        .flatten()
        .filter_map(|address| {
            let email = address.email.as_deref()?.trim();
            if email.is_empty() {
                return None;
            }
            // One structured address must never expand into several recipients when parsed.
            if !address::is_valid(email) {
                return Some(Address::new(email, "invalid-address"));
            }
            Some(Address::new(
                address.name.clone().unwrap_or_default(),
                email,
            ))
        })
        .collect();
    address::header_list(&addresses)
}

/// A Message-ID as the server has it (`a@b`) and as a header has it (`<a@b>`).
fn bracketed(id: &str) -> String {
    format!(
        "<{}>",
        id.trim().trim_start_matches('<').trim_end_matches('>')
    )
}

fn unbracketed(id: &str) -> String {
    id.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_string()
}

/// Account for each requested id exactly once before applying a batch or advancing sync state.
fn check_results<'a>(
    ids: &[String],
    found: impl Iterator<Item = &'a String>,
    missing: &'a [String],
) -> Result<()> {
    let mut expected: HashSet<_> = ids.iter().collect();
    for id in found.chain(missing) {
        anyhow::ensure!(expected.remove(id), "unexpected or repeated Email/get id");
    }
    anyhow::ensure!(expected.is_empty(), "incomplete Email/get response");
    Ok(())
}

fn enabled_keys(map: &HashMap<String, bool>) -> Vec<String> {
    let mut keys: Vec<String> = (map.iter())
        .filter(|(_, on)| **on)
        .map(|(key, _)| key.clone())
        .collect();
    keys.sort();
    keys
}

/// A message from the server as the store brings it in.
fn server_email(email: jmap::Email) -> Result<ServerEmail> {
    let jmap_id: JmapEmailId = email.id.parse()?;
    let parts = |parts: &[jmap::BodyPart], kind: &str| -> String {
        (parts.iter())
            .filter(|part| part.kind.eq_ignore_ascii_case(kind))
            .filter_map(|part| email.body_values.get(part.part_id.as_deref()?))
            .map(|value| value.value.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let text = parts(&email.text_body, "text/plain");
    let html = parts(&email.html_body, "text/html");
    let plain = (email.text_body.iter()).find(|part| part.kind.eq_ignore_ascii_case("text/plain"));
    let format = TextFormat {
        flowed: plain
            .and_then(|part| part.content_type_parameter("format"))
            .as_deref()
            == Some("flowed"),
        delsp: plain
            .and_then(|part| part.content_type_parameter("delsp"))
            .as_deref()
            == Some("yes"),
    };
    let from = (email.from.iter().flatten().next())
        .map(|from| {
            Address::new(
                from.name.clone().unwrap_or_default(),
                from.email.clone().unwrap_or_default(),
            )
        })
        .unwrap_or_else(|| Address::new("", ""));
    let attachments = (email.attachments.iter())
        .filter_map(|part| {
            Some(ServerAttachment {
                blob_id: part.blob_id.clone()?,
                name: part.name.clone().unwrap_or_else(|| "attachment".into()),
                mime_type: if part.kind.is_empty() {
                    "application/octet-stream".into()
                } else {
                    part.kind.to_ascii_lowercase()
                },
                size: part.size,
                content_id: part.cid.as_deref().map(unbracketed),
            })
        })
        .collect();
    Ok(ServerEmail {
        jmap_id,
        thread: email.thread_id.clone(),
        blob_id: email.blob_id.clone(),
        mailboxes: enabled_keys(&email.mailbox_ids),
        keywords: enabled_keys(&email.keywords),
        from,
        reply_to: header_list(&email.reply_to),
        to: header_list(&email.to),
        cc: header_list(&email.cc),
        bcc: header_list(&email.bcc),
        subject: email.subject.clone().unwrap_or_default(),
        remote_images: crate::store::remote_images(&html),
        text,
        html,
        format,
        received_at: email.received_at.unwrap_or_else(Utc::now),
        sent_at: email.sent_at.map(|at| at.with_timezone(&Utc)),
        message_id: (email.message_id.iter().flatten().next()).map(|id| bracketed(id)),
        in_reply_to: (email.in_reply_to.iter().flatten().next()).map(|id| bracketed(id)),
        references: (email.references.iter().flatten())
            .map(|id| bracketed(id))
            .collect::<Vec<_>>()
            .join(" "),
        attachments,
        headers: header_section(&email.headers),
    })
}

/// A message's header section as it's kept, from the server's fields.
fn header_section(fields: &[jmap::Header]) -> String {
    headers::section((fields.iter()).map(|field| (field.name.as_str(), field.value.as_str())))
}

/// Logs whether message `id`, from an address of mine, passed DMARC: whether it loads anything
/// remote.
fn log_dmarc(id: EmailId, dmarc: &Dmarc) {
    match dmarc {
        Dmarc::Pass => log::info!("sync: email {id} from my address passed DMARC"),
        Dmarc::Not(why) => log::info!("sync: email {id} from my address: no DMARC pass ({why})"),
    }
}

/// Why messages written here aren't sent with a read-only token (`Store::hold_sends`).
const READ_ONLY: &str = "the token is read-only";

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

/// Whether `error` ends the pass it came in: the sync is to stop, or it's the connection's
/// (`jmap::unreachable`). Any other is of one change, record or card, and mustn't hold up the
/// rest of the mail.
fn ends_the_pass(error: &anyhow::Error) -> bool {
    error.is::<Stopped>() || jmap::unreachable(error)
}

/// What came of `result`, or none if it failed by itself: said in the log, as `what`, and passed
/// over. Only what ends the pass (`ends_the_pass`) is an error.
fn or_passed_over<T>(result: Result<T>, what: std::fmt::Arguments) -> Result<Option<T>> {
    match result {
        Ok(done) => Ok(Some(done)),
        Err(error) if ends_the_pass(&error) => Err(error),
        Err(error) => {
            log::error!("sync: {what}: {error:#}");
            Ok(None)
        }
    }
}

/// Which of the account's `identities` mail from `from` is sent as: the one with that address,
/// one for any address at its domain (`*@example.com`, RFC 8621 §6), or else the first.
fn identity_for<'a>(identities: &'a [jmap::Identity], from: &str) -> Option<&'a jmap::Identity> {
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

/// How long the sync waits for a wake once there's nothing more to bring in: till it's time to
/// ask the server what changed (`poll` after it last did, at `cycled`), a change waiting to be
/// tried again is due (`retry`), or a change sent from here at `echo` has had `ECHO` seconds to
/// be told of on the push stream, whichever comes first; a second at least.
fn idle_wait(
    now: DateTime<Utc>,
    cycled: DateTime<Utc>,
    poll: Duration,
    retry: Option<DateTime<Utc>>,
    echo: Option<i64>,
) -> Duration {
    let until = |at: DateTime<Utc>| (at - now).to_std().unwrap_or(Duration::ZERO);
    let looks = cycled + chrono::Duration::from_std(poll).unwrap_or_default();
    let echoed = echo.and_then(|sent| DateTime::from_timestamp(sent + ECHO, 0));
    ([Some(looks), retry, echoed].into_iter().flatten())
        .map(until)
        .min()
        .unwrap_or(poll)
        .max(Duration::from_secs(1))
}

/// How long a change that failed `attempts` times waits before it's tried again.
fn retry_after(attempts: u32) -> chrono::Duration {
    let seconds = 30i64.saturating_mul(1 << attempts.min(7));
    chrono::Duration::seconds(seconds.min(60 * 60))
}

impl Push {
    /// Whether it's deaf to a change sent from here at `sent`: it hasn't told of one since,
    /// `ECHO` seconds on, though it's running.
    fn deaf(&self, sent: Option<i64>, now: i64) -> bool {
        self.running.load(Ordering::Relaxed)
            && sent.is_some_and(|sent| {
                self.changed.load(Ordering::Relaxed) < sent && now - sent >= ECHO
            })
    }

    fn should_wait(&self, now: i64) -> bool {
        // A failed stream wakes the sync. Let polling take over before reconnecting.
        let quiet = now - self.heard.load(Ordering::Relaxed);
        if self.running.load(Ordering::Relaxed) {
            quiet < 3 * i64::from(PING)
        } else {
            quiet < POLL.as_secs() as i64
        }
    }
}

impl Engine {
    /// A sync of the database at `path` with `account`, and what it tells the app.
    fn new(
        path: PathBuf,
        account: SyncAccount,
        token: String,
    ) -> (Self, async_channel::Receiver<Event>) {
        let (wake, woken) = channel();
        let (events, heard) = async_channel::unbounded();
        let engine = Engine {
            store: None,
            path,
            account,
            token,
            client: None,
            shared: Arc::new(Mutex::new(None)),
            events,
            wake,
            woken,
            stop: Arc::new(AtomicBool::new(false)),
            push: None,
            echo: None,
            accepted: false,
            map: HashMap::new(),
            ours: HashMap::new(),
            mailboxes: Vec::new(),
            records_mailbox: None,
            page: None,
            listing: backfill::PAGE,
            batch: BATCH,
        };
        (engine, heard)
    }

    fn store(&self) -> &Store {
        self.store
            .as_ref()
            .expect("the sync's store is opened first")
    }

    fn tell(&self, event: Event) {
        self.events.send_blocking(event).ok();
    }

    /// Fails once it's to stop (`stop`): what it's doing goes no further.
    fn go_on(&self) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Stopped.into());
        }
        Ok(())
    }

    fn run(mut self) {
        match Store::open(&self.path) {
            Ok(store) => self.store = Some(store),
            Err(error) => {
                self.tell(Event::Status(Status::Offline(format!("{error:#}"))));
                return;
            }
        }
        let mut backoff = BACKOFF.0;
        let mut wake = Some(Wake::Server);
        // When the last whole pass was: while the rest of the server's mail comes in, nothing
        // waits, so its changes are asked for as often as an idle sync would.
        let mut cycled = Utc::now();
        // The retry it last sent the queue for, between two batches of that mail: once each.
        let mut retried = None;
        loop {
            if self.go_on().is_err() {
                return;
            }
            self.heard_echo();
            // Time to ask the server what changed: `poll` since it last did (however much is
            // done here meanwhile), or at once if the push stream is deaf.
            let due =
                (Utc::now() - cycled).to_std().unwrap_or_default() >= self.poll() || self.deaf();
            let work = match wake {
                // Only what was done here: the server's changes come with a push or a poll.
                Some(Wake::Local) if self.client.is_some() && !due => Work::Send,
                // Nothing woke it: more of the server's mail, while there is any, unless a
                // change is due to be tried again or it's time to ask the server what changed.
                None if self.client.is_some()
                    && !due
                    && self.backfilling().ok().flatten().is_some() =>
                {
                    match self.next_retry() {
                        Some(at) if at <= Utc::now() && retried != Some(at) => {
                            retried = Some(at);
                            Work::Send
                        }
                        _ => Work::Backfill,
                    }
                }
                _ => Work::Cycle,
            };
            let result = match work {
                Work::Send => self.send_changes(),
                Work::Backfill => self.backfill(),
                Work::Cycle => self.cycle().inspect(|_| cycled = Utc::now()),
            };
            let timeout = match result {
                Ok(()) => {
                    backoff = BACKOFF.0;
                    match self.bringing_in() {
                        // More of the server's mail to bring in: at once, if nothing wakes it.
                        Some(status) => {
                            self.tell(Event::Status(status));
                            Duration::ZERO
                        }
                        None => {
                            self.tell(Event::Status(Status::Synced(Utc::now())));
                            let (retry, echo) = (self.next_retry(), self.echo);
                            idle_wait(Utc::now(), cycled, self.poll(), retry, echo)
                        }
                    }
                }
                Err(error) if error.downcast_ref::<Stopped>().is_some() => return,
                Err(error) => {
                    let unauthorized = error.downcast_ref::<jmap::Unauthorized>().is_some();
                    log::error!("sync: failed: {error:#}");
                    self.client = None;
                    self.page = None;
                    if let Ok(mut shared) = self.shared.lock() {
                        *shared = None;
                    }
                    if unauthorized {
                        self.tell(Event::Status(Status::SignIn(format!(
                            "The server refused the token for {}",
                            self.account.username
                        ))));
                    } else {
                        self.tell(Event::Status(Status::Offline(format!("{error:#}"))));
                    }
                    let wait = backoff;
                    backoff = (backoff * 2).min(BACKOFF.1);
                    wait
                }
            };
            wake = match self.woken.recv_timeout(timeout) {
                Ok(wake) => Some(wake),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Several at once are one: the server's goes first.
            while let Ok(more) = self.woken.try_recv() {
                if matches!(more, Wake::Server) || wake.is_none() {
                    wake = Some(more);
                }
            }
            if self.events.is_closed() {
                return;
            }
        }
    }

    /// How long it waits for a wake before looking anyway: longer while the push stream is
    /// heard from.
    fn poll(&self) -> Duration {
        let pushing = !self.deaf()
            && self.push.as_ref().is_some_and(|push| {
                push.running.load(Ordering::Relaxed)
                    && Utc::now().timestamp() - push.heard.load(Ordering::Relaxed)
                        < 3 * i64::from(PING)
            });
        if pushing { POLL_WITH_PUSH } else { POLL }
    }

    /// Lets go of the change sent from here (`echo`) once the push stream has told of a change
    /// since, or when there's no stream to tell of it.
    fn heard_echo(&mut self) {
        let told = match &self.push {
            Some(push) if push.running.load(Ordering::Relaxed) => {
                (self.echo).is_some_and(|sent| push.changed.load(Ordering::Relaxed) >= sent)
            }
            _ => true,
        };
        if told {
            self.echo = None;
        }
    }

    /// Whether the push stream is deaf to what was sent from here (`Push::deaf`).
    fn deaf(&self) -> bool {
        let now = Utc::now().timestamp();
        (self.push.as_ref()).is_some_and(|push| push.deaf(self.echo, now))
    }

    /// When the first of the changes waiting to be tried again is due (none for a read-only
    /// account, which tries none).
    fn next_retry(&self) -> Option<DateTime<Utc>> {
        let read_only = self
            .client
            .as_ref()
            .is_some_and(|client| client.read_only());
        match read_only {
            true => None,
            false => self.store().next_retry().ok().flatten(),
        }
    }

    /// A whole pass: connected, the mailboxes, the first sync, the server's changes, ours.
    fn cycle(&mut self) -> Result<()> {
        let client = self.connect()?;
        if self.mailboxes.is_empty() {
            self.refresh_mailboxes(&client)?;
        }
        if self.store().sync_value("email_state")?.is_none() {
            self.tell(Event::Status(Status::Syncing));
            self.initial(&client)?;
        }
        // The account's records, all of them, before any mail (`records.rs`): once, then as
        // they change.
        if self.records_to_read()? {
            self.read_records(&client)?;
        }
        // The address book (`cards.rs`), after the records it's written from. Without it, the
        // mail comes in all the same.
        or_passed_over(self.read_cards(&client), format_args!("cards not read"))?;
        // Before the server's changes, so a reply comes in to the thread of what it answers.
        self.fetch_threads(&client)?;
        self.pull(&client)?;
        self.fetch_headers(&client)?;
        self.send_changes()?;
        self.listen(&client);
        Ok(())
    }

    fn connect(&mut self) -> Result<Arc<Client>> {
        if let Some(client) = &self.client {
            return Ok(client.clone());
        }
        self.go_on()?;
        self.tell(Event::Status(Status::Connecting));
        let client = Arc::new(Client::connect(&self.account.server, &self.token)?);
        log::info!(
            "sync: connected to {} as {} (account {})",
            self.account.server,
            client.session.username,
            client.account
        );
        if client.read_only() {
            log::warn!("sync: the account is read-only: what's done here stays here");
        } else if !client.can_submit() {
            log::warn!("sync: the token can't send mail");
        }
        let store = self.store();
        if let Some(account) = store.sync_value("account")?
            && account != client.account
        {
            bail!(
                "the server's account for {} is another now ({} for {account})",
                self.account.username,
                client.account
            );
        }
        store.set_sync_value("account", &client.account)?;
        // What the server takes, for what's attached while writing (`compose/files.rs`).
        let limits = [
            (MAX_UPLOAD, client.session.max_size_upload()),
            (
                MAX_ATTACHMENTS,
                client.session.max_size_attachments(&client.account),
            ),
        ];
        for (key, limit) in limits {
            match limit {
                Some(limit) => store.set_sync_value(key, &limit.to_string())?,
                None => store.delete_sync_value(key)?,
            }
        }
        self.client = Some(client.clone());
        if let Ok(mut shared) = self.shared.lock() {
            *shared = Some(client.clone());
        }
        Ok(client)
    }

    /// The server's mailboxes, and which are ours (kept in the store, as `mailboxes.jmap_id`).
    fn refresh_mailboxes(&mut self, client: &Client) -> Result<()> {
        let responses = client.request(vec![call(
            "Mailbox/get",
            json!({"accountId": client.account, "properties": ["id", "name", "parentId", "role"]}),
            "0",
        )])?;
        let got: jmap::Got<jmap::Mailbox> = responses.get("0")?;
        self.ours = map_mailboxes(&got.list);
        self.map = (self.ours.iter())
            .map(|(mailbox, id)| (id.clone(), *mailbox))
            .collect();
        self.records_mailbox = (got.list.iter())
            .find(|mailbox| mailbox.parent_id.is_none() && mailbox.name == records::MAILBOX)
            .map(|mailbox| mailbox.id.clone());
        self.mailboxes = got.list;
        let store = self.store();
        store.in_transaction(|store| {
            store.set_server_mailboxes(&self.ours)?;
            store.set_sync_value("mailbox_state", &got.state)
        })?;
        Ok(())
    }

    /// The server's mailbox for one of ours, made there if it has none (by its name, as the
    /// archive with its role).
    fn mailbox_id(&mut self, client: &Client, mailbox: Mailbox) -> Result<String> {
        if let Some(id) = self.ours.get(&mailbox) {
            return Ok(id.clone());
        }
        let role = match mailbox {
            Mailbox::Archive => json!("archive"),
            Mailbox::Junk => json!("junk"),
            Mailbox::Trash => json!("trash"),
            Mailbox::Sent => json!("sent"),
            Mailbox::Drafts => json!("drafts"),
            _ => Value::Null,
        };
        let responses = client.request(vec![call(
            "Mailbox/set",
            json!({"accountId": client.account, "create": {"m": {
                "name": mailbox.name(), "parentId": null, "role": role}}}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        if let Some(error) = set.not_created.get("m") {
            bail!("couldn't make the mailbox {}: {error}", mailbox.name());
        }
        log::info!("sync: made mailbox {} on the server", mailbox.name());
        self.refresh_mailboxes(client)?;
        self.ours
            .get(&mailbox)
            .cloned()
            .with_context(|| format!("the server has no {} after making it", mailbox.name()))
    }

    /// Every id `method` (a `Foo/query`) finds with `arguments`, a page at a time till one with
    /// nothing new: a server may give fewer than it's asked for before the last. Should what it
    /// finds change between two pages, it's gone through again.
    fn list_all(&self, client: &Client, method: &str, arguments: &Value) -> Result<Vec<String>> {
        'again: for _ in 0..LISTING_TRIES {
            let mut ids: Vec<String> = Vec::new();
            let mut listed: HashSet<String> = HashSet::new();
            let mut position = 0;
            let mut state = None;
            loop {
                self.go_on()?;
                let mut arguments = arguments.clone();
                arguments["position"] = json!(position);
                arguments["limit"] = json!(self.listing);
                let responses = client.request(vec![call(method, arguments, "q")])?;
                let queried: jmap::Queried = responses.get("q")?;
                position += queried.ids.len();
                if *state.get_or_insert_with(|| queried.query_state.clone()) != queried.query_state
                {
                    continue 'again;
                }
                let before = ids.len();
                ids.extend((queried.ids.into_iter()).filter(|id| listed.insert(id.clone())));
                if ids.len() == before {
                    return Ok(ids);
                }
            }
        }
        bail!("{method} found something else each time it was gone through")
    }

    /// The first sync: who I am there, the state the server's mail is in and how much of it
    /// there is. What's here already (a sync starting over) is brought up to date, `BATCH` to a
    /// transaction, and the state is kept last, with the mail itself to come from its newest on
    /// (`backfill.rs`): what changed since that state comes next (`pull`), so nothing that
    /// happens while the mail comes in is missed.
    fn initial(&mut self, client: &Client) -> Result<()> {
        let mut total = json!({"accountId": client.account, "limit": 1, "calculateTotal": true});
        if let Some(filter) = self.mail_filter() {
            total["filter"] = filter;
        }
        let mut calls = vec![
            call(
                "Email/get",
                json!({"accountId": client.account, "ids": []}),
                "s",
            ),
            call("Email/query", total, "q"),
        ];
        // Identities are sending's (RFC 8621 §6): a token that can't send has none to read.
        if client.can_submit() {
            calls.insert(
                0,
                call("Identity/get", json!({"accountId": client.account}), "i"),
            );
        }
        let responses = client.request(calls)?;
        self.who_i_am(client, &responses)?;
        let state: jmap::Got<Value> = responses.get("s")?;
        // How much there is, for Settings to say how far it has got (a server that can't count
        // it is asked again with each page).
        let total = (responses.get::<jmap::Queried>("q").ok()).and_then(|queried| queried.total);
        match total {
            Some(total) => log::info!("sync: the server has {total} messages to bring in"),
            None => log::info!("sync: the server's mail is to bring in"),
        }
        // Only delete a known id when Email/get explicitly reports it missing, and refresh
        // what's here as well: what changed before this state isn't told again.
        let known: Vec<String> = self
            .store()
            .jmap_ids()?
            .iter()
            .map(ToString::to_string)
            .collect();
        for ids in known.chunks(BATCH.min(client.max_get())) {
            self.bring_in(client, &[], ids)?;
        }
        self.page = None;
        self.store().in_transaction(|store| {
            backfill::Backfill::start(total).save(store)?;
            // What changed of the records before this state isn't told again either.
            store.delete_sync_value(RECORDS_READ)?;
            store.set_sync_value("email_state", &state.state)
        })
    }

    /// Who I am there, from the first sync's answers: the identity mail is sent as (its name and
    /// address mine, here), or, with none to read (a token that can't send, or a failed
    /// `Identity/get`), the session's username, if it's an address, so my own mail is mine. One
    /// of my addresses already changes nothing: which is first, and mail sent from, is my choice.
    fn who_i_am(&self, client: &Client, responses: &jmap::Responses) -> Result<()> {
        let identities = responses.get::<jmap::Got<jmap::Identity>>("i").ok();
        let username = client.session.username.trim();
        // One for a whole domain (`*@example.com`) isn't an address.
        let mut addressed = (identities.iter().flat_map(|got| &got.list))
            .filter(|identity| !identity.email.trim().starts_with('*'));
        let identity = (addressed.clone())
            .find(|identity| identity.email.eq_ignore_ascii_case(username))
            .or_else(|| addressed.next());
        let store = self.store();
        let mine = match identity {
            Some(identity) => {
                store.set_sync_value(IDENTITY, &identity.id)?;
                store.set_sync_value(IDENTITY_FROM, identity.email.trim())?;
                Address::new(identity.name.clone(), identity.email.clone())
            }
            None if address::is_valid(username) => {
                log::info!("sync: no identity to read: {username} is my address");
                Address::new("", username)
            }
            None => {
                log::warn!("sync: no identity to read, and {username} isn't an address");
                return Ok(());
            }
        };
        let me = store.identity()?;
        let known = (store.my_addresses()?.iter())
            .any(|address| address.eq_ignore_ascii_case(mine.email.trim()));
        if !known || me.name.is_empty() {
            let name = if mine.name.trim().is_empty() {
                me.name.clone()
            } else {
                mine.name.clone()
            };
            let email = if known { &me.email } else { &mine.email };
            let set = store.set_identity(&Address::new(name, email.clone()));
            if identity.is_some() {
                set?;
            } else {
                // A username that's another contact's address here: mine stays as it is.
                set.log_err(format_args!("make {} my address", mine.email));
            }
        }
        Ok(())
    }

    /// Brings in the messages `ids` from the server (whole), then those `updated` (their place
    /// and keywords). Missing copies are removed before the batch is applied. Returns how many
    /// were new here. Too much for one answer (`jmap::TooLarge`), they come in by halves; a
    /// message too large by itself is left out, and said, for the rest to come in.
    fn bring_in(&mut self, client: &Client, ids: &[String], updated: &[String]) -> Result<usize> {
        match self.bring_in_at_once(client, ids, updated) {
            Err(error) if error.is::<jmap::TooLarge>() && !ids.is_empty() => {
                if let [id] = ids {
                    log::error!("sync: left out {id}, too large to bring in: {error:#}");
                    return self.bring_in(client, &[], updated);
                }
                log::warn!("sync: {} messages by halves: {error:#}", ids.len());
                let (first, second) = ids.split_at(ids.len() / 2);
                Ok(self.bring_in(client, first, updated)? + self.bring_in(client, second, &[])?)
            }
            brought => brought,
        }
    }

    fn bring_in_at_once(
        &mut self,
        client: &Client,
        ids: &[String],
        updated: &[String],
    ) -> Result<usize> {
        self.go_on()?;
        let mut calls = Vec::new();
        if !ids.is_empty() {
            calls.push(call(
                "Email/get",
                json!({"accountId": client.account, "ids": ids,
                       "properties": jmap::EMAIL_PROPERTIES,
                       "bodyProperties": jmap::BODY_PROPERTIES,
                       "fetchTextBodyValues": true, "fetchHTMLBodyValues": true}),
                "whole",
            ));
        }
        if !updated.is_empty() {
            calls.push(call(
                "Email/get",
                json!({"accountId": client.account, "ids": updated,
                       "properties": jmap::STATE_PROPERTIES}),
                "state",
            ));
        }
        if calls.is_empty() {
            return Ok(0);
        }
        let responses = client.request(calls)?;
        let whole: Vec<jmap::Email> = match ids.is_empty() {
            true => Vec::new(),
            false => {
                let got: jmap::Got<jmap::Email> = responses.get("whole")?;
                check_results(ids, got.list.iter().map(|email| &email.id), &got.not_found)?;
                got.list
            }
        };
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct State {
            id: String,
            #[serde(default)]
            mailbox_ids: HashMap<String, bool>,
            #[serde(default)]
            keywords: HashMap<String, bool>,
        }
        let states = if updated.is_empty() {
            Vec::new()
        } else {
            let got: jmap::Got<State> = responses.get("state")?;
            check_results(
                updated,
                got.list.iter().map(|state| &state.id),
                &got.not_found,
            )?;
            for missing in got.not_found {
                if self.store().server_destroyed(&missing.parse()?)? {
                    self.tell(Event::Changed);
                }
            }
            got.list
        };
        // A record another app moved: back where it was.
        for state in &states {
            if let Some(uid) = self.store().record_by_jmap_id(&state.id)? {
                let kept = self.keep_record_in_place(client, &state.id, &state.mailbox_ids, &uid);
                or_passed_over(kept, format_args!("record {uid} left where it is"))?;
            }
        }
        // Waterway's records are never mail, nor is mail with their header a record.
        let mut mail = Vec::new();
        let mut records = Vec::new();
        for email in whole {
            match self.record_of(&email)? {
                Some(header) => records.push((email, header)),
                None => mail.push(email),
            }
        }
        // Tombstones first: a merge's goes before the contact it went into.
        records.sort_by_key(|(_, header)| header.kind != RecordKind::Tombstone);
        let mut records_changed = false;
        for (email, header) in &records {
            records_changed |= self.take_or_leave_record(client, email, header)?;
        }
        if records_changed {
            self.tell(Event::Changed);
        }
        let emails = (mail.into_iter())
            .map(server_email)
            .collect::<Result<Vec<_>>>()?;
        let store = self.store.as_ref().expect("opened");
        let map = &self.map;
        let mut log = Vec::new();
        // Mail from an address of mine: whether it passed DMARC, which decides if it loads
        // anything remote.
        let mut mine = Vec::new();
        let server = &self.account.server;
        store.in_transaction(|store| {
            let my_addresses = store.my_addresses()?;
            for email in &emails {
                let imported = store.import_server_email(map, email)?;
                if let Imported::Added(id) | Imported::Updated(id) = &imported
                    && (my_addresses.iter())
                        .any(|mine| mine.eq_ignore_ascii_case(&email.from.email))
                {
                    let dmarc = dmarc::verdict(&email.headers, server, &email.from.email);
                    mine.push((*id, dmarc));
                }
                log.push((imported, email.jmap_id.to_string()));
            }
            for state in &states {
                let Ok(jmap_id) = state.id.parse::<JmapEmailId>() else {
                    continue;
                };
                let Some(id) = store.email_by_jmap_id(&jmap_id)? else {
                    continue;
                };
                store.update_from_server(
                    map,
                    id,
                    &enabled_keys(&state.mailbox_ids),
                    &enabled_keys(&state.keywords),
                )?;
                log.push((Imported::Updated(id), state.id.clone()));
            }
            Ok(())
        })?;
        for (imported, jmap_id) in &log {
            match imported {
                Imported::Added(id) => {
                    log::debug!("sync: added email {id} ({jmap_id})")
                }
                Imported::Updated(id) => {
                    log::debug!("sync: updated email {id} ({jmap_id})")
                }
                Imported::Adopted(id) => {
                    log::debug!("sync: email {id} is {jmap_id} on the server")
                }
                Imported::Skipped => log::debug!("sync: left out {jmap_id}"),
            }
        }
        for (id, dmarc) in &mine {
            log_dmarc(*id, dmarc);
        }
        if !log.is_empty() {
            self.tell(Event::Changed);
        }
        let added = |(imported, _): &&(Imported, String)| matches!(imported, Imported::Added(_));
        Ok(log.iter().filter(added).count())
    }

    /// Asks the server for the header sections of the mail here that came before they were kept
    /// (`Store::without_headers`: brought in by an older Waterway), a batch at a time, mail from
    /// an address of mine first: what loads in it waits for them. One the server doesn't have
    /// any more gets an empty one.
    fn fetch_headers(&mut self, client: &Client) -> Result<()> {
        #[derive(serde::Deserialize)]
        struct Fetched {
            id: String,
            headers: Option<Vec<jmap::Header>>,
        }
        loop {
            self.go_on()?;
            let missing = (self.store()).without_headers(self.batch.min(client.max_get()))?;
            if missing.is_empty() {
                return Ok(());
            }
            let ids: Vec<String> = (missing.iter())
                .map(|(_, jmap_id)| jmap_id.to_string())
                .collect();
            let responses = client.request(vec![call(
                "Email/get",
                json!({"accountId": client.account, "ids": ids,
                       "properties": ["id", "headers"]}),
                "h",
            )])?;
            let got: jmap::Got<Fetched> = responses.get("h")?;
            let store = self.store.as_ref().expect("opened");
            let server = &self.account.server;
            let mut mine = Vec::new();
            store.in_transaction(|store| {
                let my_addresses = store.my_addresses()?;
                for (id, jmap_id) in &missing {
                    let jmap_id = jmap_id.to_string();
                    let section = (got.list.iter())
                        .find(|fetched| fetched.id == jmap_id)
                        .map(|fetched| {
                            header_section(fetched.headers.as_deref().unwrap_or_default())
                        })
                        .unwrap_or_default();
                    store.set_headers(*id, &section)?;
                    if let Some(email) = store.email(*id)?
                        && email.role == Role::Received
                        && (my_addresses.iter())
                            .any(|mine| mine.eq_ignore_ascii_case(&email.from.email))
                    {
                        mine.push((*id, dmarc::verdict(&section, server, &email.from.email)));
                    }
                }
                Ok(())
            })?;
            for (id, dmarc) in &mine {
                log_dmarc(*id, dmarc);
            }
            if mine.iter().any(|(_, dmarc)| *dmarc == Dmarc::Pass) {
                self.tell(Event::Changed);
            }
        }
    }

    /// Asks the server which of its threads the mail sent from here is in, where that isn't kept
    /// (`Store::sent_without_server_thread`: sent by an older Waterway, or the server didn't
    /// say), so a reply comes in to its thread here: before the server's changes bring one in.
    /// Mine whose reply came first, to a thread of its own, joins it (`Store::set_server_thread`).
    /// One the server doesn't have is asked for again next time, unless its changes delete it.
    fn fetch_threads(&mut self, client: &Client) -> Result<()> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fetched {
            id: String,
            thread_id: Option<String>,
        }
        let missing = self.store().sent_without_server_thread()?;
        for batch in missing.chunks(self.batch.min(client.max_get()).max(1)) {
            self.go_on()?;
            let ids: Vec<String> = (batch.iter())
                .map(|(_, jmap_id)| jmap_id.to_string())
                .collect();
            let responses = client.request(vec![call(
                "Email/get",
                json!({"accountId": client.account, "ids": ids,
                       "properties": ["id", "threadId"]}),
                "t",
            )])?;
            let got: jmap::Got<Fetched> = responses.get("t")?;
            let mut kept = Vec::new();
            self.store().in_transaction(|store| {
                for (id, jmap_id) in batch {
                    let jmap_id = jmap_id.to_string();
                    let thread = (got.list.iter())
                        .find(|fetched| fetched.id == jmap_id)
                        .and_then(|fetched| fetched.thread_id.as_deref());
                    if let Some(thread) = thread {
                        store.set_server_thread(*id, thread)?;
                        kept.push((*id, thread));
                    }
                }
                Ok(())
            })?;
            for (id, thread) in &kept {
                log::info!("sync: email {id} is in thread {thread} on the server");
            }
            if !kept.is_empty() {
                self.tell(Event::Changed);
            }
        }
        Ok(())
    }

    /// What changed on the server since the state kept: mailboxes (all read again), then mail,
    /// a page at a time. Advance the state only after all batches on the page succeed.
    fn pull(&mut self, client: &Client) -> Result<()> {
        loop {
            self.go_on()?;
            let store = self.store();
            let since = store
                .sync_value("email_state")?
                .context("no email state to sync from")?;
            let mailbox_since = store.sync_value("mailbox_state")?.unwrap_or_default();
            let responses = client.request(vec![
                call(
                    "Mailbox/changes",
                    json!({"accountId": client.account, "sinceState": mailbox_since}),
                    "m",
                ),
                call(
                    "Email/changes",
                    json!({"accountId": client.account, "sinceState": since,
                           "maxChanges": CHANGES}),
                    "e",
                ),
            ])?;
            match responses.get::<jmap::Changes>("m") {
                Ok(changes)
                    if changes.created.is_empty()
                        && changes.updated.is_empty()
                        && changes.destroyed.is_empty() =>
                {
                    self.store()
                        .set_sync_value("mailbox_state", &changes.new_state)?;
                }
                _ => self.refresh_mailboxes(client)?,
            }
            let changes: jmap::Changes = match responses.get("e") {
                Ok(changes) => changes,
                Err(error) if jmap::is_method_error(&error, "cannotCalculateChanges") => {
                    log::warn!("sync: the server can't say what changed: again");
                    self.initial(client)?;
                    return self.read_records(client);
                }
                Err(error) => return Err(error),
            };
            anyhow::ensure!(
                !changes.has_more_changes || changes.new_state != since,
                "Email/changes returned more pages without advancing"
            );
            // What's gone first: a draft replaced elsewhere is its new revision then.
            let store = self.store();
            let gone: Vec<String> = store.in_transaction(|store| {
                let mut gone = Vec::new();
                for id in &changes.destroyed {
                    if store.record_message_gone(id)? {
                        log::info!("sync: record message {id} gone from the server: written again");
                        continue;
                    }
                    if let Ok(jmap_id) = id.parse::<JmapEmailId>()
                        && store.server_destroyed(&jmap_id)?
                    {
                        gone.push(id.clone());
                    }
                }
                Ok(gone)
            })?;
            for id in &gone {
                log::debug!("sync: deleted {id}, gone from the server");
            }
            if !gone.is_empty() {
                self.tell(Event::Changed);
            }
            let store = self.store();
            let mut known = Vec::new();
            let mut new = Vec::new();
            for id in changes.created.iter().chain(&changes.updated) {
                let Ok(jmap_id) = id.parse::<JmapEmailId>() else {
                    continue;
                };
                if changes.destroyed.contains(id) || known.contains(id) || new.contains(id) {
                    continue;
                }
                if store.email_by_jmap_id(&jmap_id)?.is_some() {
                    known.push(id.clone());
                } else {
                    // Updated and not here: it hasn't come in yet (`backfill.rs`), or was left
                    // out. Brought in now, it's where it is now.
                    new.push(id.clone());
                }
            }
            let chunk = BATCH.min(client.max_get());
            for ids in new.chunks(chunk) {
                self.bring_in(client, ids, &[])?;
            }
            for ids in known.chunks(chunk) {
                self.bring_in(client, &[], ids)?;
            }
            self.store()
                .set_sync_value("email_state", &changes.new_state)?;
            if !changes.has_more_changes {
                return Ok(());
            }
        }
    }

    /// The push stream, listened to on a thread of its own, started again if it ended or went
    /// quiet.
    fn listen(&mut self, client: &Arc<Client>) {
        let now = Utc::now().timestamp();
        if client.session.event_source_url.is_empty() {
            return;
        }
        if let Some(push) = &self.push {
            if push.deaf(self.echo, now) {
                log::warn!(
                    "sync: the push stream told of no change in {ECHO} s, only pinged: \
                     starting it again"
                );
            } else if push.should_wait(now) {
                return;
            }
            // Silent, its thread may still be reading: it's let go too.
            push.retired.store(true, Ordering::Relaxed);
        }
        // What was sent before a new stream is no stream's to tell of: the pass that starts it
        // has asked the server.
        self.echo = None;
        let running = Arc::new(AtomicBool::new(true));
        let heard = Arc::new(AtomicI64::new(now));
        let changed = Arc::new(AtomicI64::new(now));
        let retired = Arc::new(AtomicBool::new(false));
        let wake = self.wake.clone();
        let stop = self.stop.clone();
        let client = client.clone();
        let (thread_running, thread_heard) = (running.clone(), heard.clone());
        let (thread_changed, thread_retired) = (changed.clone(), retired.clone());
        let started = std::thread::Builder::new()
            .name("sync push".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let types = match client.session.contacts_account() {
                        Some(_) => "Email,Mailbox,ContactCard",
                        None => "Email,Mailbox",
                    };
                    let Some(mut events) = client.events(types, PING)? else {
                        return Ok(());
                    };
                    log::info!("sync: listening for the server's changes");
                    while let Some(event) = events.next()? {
                        // Stopped, or another stream took its place: this one goes (within a
                        // ping).
                        if stop.load(Ordering::Relaxed) || thread_retired.load(Ordering::Relaxed) {
                            return Ok(());
                        }
                        let now = Utc::now().timestamp();
                        thread_heard.store(now, Ordering::Relaxed);
                        if let Some(change) = event
                            && change.changed.values().any(|types| {
                                types.contains_key("Email")
                                    || types.contains_key("Mailbox")
                                    || types.contains_key("ContactCard")
                            })
                        {
                            thread_changed.store(now, Ordering::Relaxed);
                            if wake.send(Wake::Server).is_err() {
                                return Ok(());
                            }
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    log::warn!("sync: the push stream ended: {error:#}");
                }
                thread_running.store(false, Ordering::Relaxed);
                // Tell the sync, so it starts it again (or looks without it), unless another
                // took its place.
                if !thread_retired.load(Ordering::Relaxed) {
                    wake.send(Wake::Server).ok();
                }
            });
        if started.is_ok() {
            self.push = Some(Push {
                running,
                heard,
                changed,
                retired,
            });
        }
    }

    // MARK: Changes for the server

    /// Sends the changes made here, oldest first, those due: moves and read state together in
    /// one `Email/set`, a deletion for good there too, each draft and send on its own. Each is
    /// acknowledged once the server has it; one it refuses is tried again later, its error kept.
    fn send_changes(&mut self) -> Result<()> {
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
    fn send_mail(&mut self, client: &Client, pending: &Pending) -> Result<()> {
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
        let (jmap_id, server_thread) = match made {
            Some(id) => (id, None),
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
            return self.made_not_sent(pending, &jmap_id, &drafts, &error);
        }
        self.store().in_transaction(|store| {
            store.adopt_server_copy(pending.email, &jmap_id, &[place], &["$seen".into()])?;
            if let Some(thread) = &server_thread {
                store.set_server_thread(pending.email, thread)?;
            }
            store.acknowledge(pending.id)
        })?;
        log::info!("sync: sent email {} as {jmap_id}", pending.email);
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
    #[allow(clippy::type_complexity)]
    fn made_to_send(
        &self,
        outgoing: &Outgoing,
        responses: &jmap::Responses,
    ) -> Result<std::result::Result<(JmapEmailId, Option<String>), String>> {
        let set = match refusal(responses.get::<jmap::Set>("e"))? {
            Ok(set) => set,
            Err(error) => return Ok(Err(error)),
        };
        if let Some(id) = set.created_id("m") {
            let thread = set.created["m"]["threadId"].as_str().map(String::from);
            return Ok(Ok((id.parse()?, thread)));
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

/// The `sync_state` keys of the identity mail is sent as: its id, and the address it's for.
const IDENTITY: &str = "identity";
const IDENTITY_FROM: &str = "identity_from";

/// The `sync_state` keys of what the server takes: one upload's most, and a message's
/// attachments' together, in bytes, as the sync last connected.
pub const MAX_UPLOAD: &str = "max_size_upload";
pub const MAX_ATTACHMENTS: &str = "max_size_attachments";

/// The parts of a message with attachments (`bodyStructure`), as Thunderbird structures one:
/// the text and its HTML as alternatives, the HTML in `multipart/related` with the inline images
/// it refers to (`inline`: their content ids), all that in `multipart/mixed` with the files.
/// `None` with no attachment to send: `textBody` and `htmlBody` then. Only those on the server
/// go (a `blob_id`); an inline image the HTML doesn't refer to (taken out of a forward's text)
/// doesn't.
fn body_structure(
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

/// Whether the sync is still bringing in the account's mail (`backfill.rs`): a database that
/// syncs, with mail still to come in or be checked.
pub fn bringing_in(store: &Store) -> Result<bool> {
    if store.sync_account()?.is_none() {
        return Ok(false);
    }
    backfill::bringing_in(store)
}

mod backfill;
mod cards;
#[cfg(test)]
mod fake;
mod import;
mod records;
use crate::store::records::RecordKind;
pub use import::import_mbox;
use records::RECORDS_READ;
#[cfg(test)]
mod tests;

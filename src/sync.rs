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
//! batch at a time, newest first (`backfill.rs`), until it's all here. What's sent is in
//! `outgoing.rs`, the push stream in `push.rs`.
//!
//! The app hears of it through a channel drained on the main thread (`start`): one
//! `MailEvent::Changed` for each batch, and the sync's status for Settings. The account is the
//! database's (`Store::sync_account`), its token in the Keychain, or the environment's
//! (`account.rs`). Connecting another account in Settings, or another token, stops it (`stop`:
//! its thread finishes what it's doing, and nothing after) and starts it again.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use gpui::{App, AppContext as _, Global, Subscription, Task};
use serde_json::{Value, json};

use crate::LogErr as _;
use crate::address::{self, Address};
use crate::dmarc::{self, Dmarc, Word};
use crate::format;
use crate::headers;
use crate::jmap::{self, Client, call};
use crate::rich::TextFormat;
use crate::store::{
    EmailId, Imported, JmapEmailId, Mailbox, Role, ServerAttachment, ServerEmail, Store,
    SyncAccount,
};

/// How many messages are brought in to a transaction, and a `MailEvent::Changed`.
const BATCH: usize = 50;
/// How many changes `Email/changes` gives at once.
const CHANGES: usize = 256;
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

/// What's kept in the place of an address that isn't one: no one's, and never one to write to.
const INVALID_ADDRESS: &str = "invalid-address";

/// Who a message is from. An address with something in it that can't be seen isn't the one it
/// looks like: it's no one's, so its sender can't be approved, nor taken for one who is.
fn sender_address(from: &jmap::EmailAddress) -> Address {
    let name = address::visible(from.name.as_deref().unwrap_or_default());
    let email = from.email.as_deref().unwrap_or_default();
    if address::hides_something(email.trim()) {
        return Address::new(name, INVALID_ADDRESS);
    }
    Address::new(name, email)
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
                return Some(Address::new(address::visible(email), INVALID_ADDRESS));
            }
            let name = address.name.as_deref().unwrap_or_default();
            Some(Address::new(address::visible(name), email))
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
        .map(sender_address)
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
        let made = json!({"name": mailbox.name(), "parentId": null, "role": role});
        self.make_mailbox(client, made)?;
        self.ours
            .get(&mailbox)
            .cloned()
            .with_context(|| format!("the server has no {} after making it", mailbox.name()))
    }

    /// Makes `mailbox` on the server, as `Mailbox/set` takes it, and reads them all again.
    fn make_mailbox(&mut self, client: &Client, mailbox: Value) -> Result<()> {
        let name = mailbox["name"].as_str().unwrap_or_default().to_string();
        let responses = client.request(vec![call(
            "Mailbox/set",
            json!({"accountId": client.account, "create": {"m": mailbox}}),
            "0",
        )])?;
        let set: jmap::Set = responses.get("0")?;
        if let Some(error) = set.not_created.get("m") {
            bail!("couldn't make the mailbox {name}: {error}");
        }
        log::info!("sync: made mailbox {name} on the server");
        self.refresh_mailboxes(client)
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
        // What may not be from who it says: an approved sender's loads nothing either.
        let mut doubtful = Vec::new();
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
                if let Imported::Added(id) = &imported
                    && let Word::Doubtful(why) =
                        dmarc::theirs(&email.headers, server, &email.from.email)
                {
                    doubtful.push((*id, why));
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
        for (id, why) in &doubtful {
            log::info!("sync: email {id} may not be from who it says ({why})");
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
            // What loads in them may be known now (`Store::remote_content`).
            self.tell(Event::Changed);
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
}

/// The `sync_state` keys of the identity mail is sent as: its id, and the address it's for.
const IDENTITY: &str = "identity";
const IDENTITY_FROM: &str = "identity_from";

/// The `sync_state` keys of what the server takes: one upload's most, and a message's
/// attachments' together, in bytes, as the sync last connected.
pub const MAX_UPLOAD: &str = "max_size_upload";
pub const MAX_ATTACHMENTS: &str = "max_size_attachments";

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
mod outgoing;
mod push;
mod records;
use crate::store::records::RecordKind;
pub use import::import_mbox;
use push::{ECHO, Push};
use records::RECORDS_READ;
#[cfg(test)]
mod tests;

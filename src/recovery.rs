//! Point-in-time recovery: the database can be put back as it was at any moment of the last
//! `RECOVERY_DAYS`. Every commit to it goes through its write-ahead log, and the archiver
//! (`archiver.rs`, a thread of its own while the app runs) copies each one from there into
//! `Recovery/` beside the database (`archive.rs`), with the time it was made, before it lets the
//! log be checkpointed. From a base and the commits after it the database is built again as of
//! any of them (`restore.rs`); once a day the archive is kept to the window (`maintain.rs`).
//!
//! It's restored from the command line, with Waterway quit (`--restore-points`, `--restore-to`):
//! in place, written into the database in one transaction, which the archive keeps as one more
//! commit, so restoring to before it undoes it; or into a copy to look at (`--into`), which never
//! syncs. A database that syncs goes on from the state restored: what's on the server comes back
//! as the server has it, and what's only here (contacts, signatures, settings, drafts never sent)
//! is as it was.
//!
//! VACUUM goes through the log like anything else: the archive keeps the whole database it
//! rewrote. So it's done only when it gives back a lot (`vacuum_due`), at launch (on a screen of
//! its own: `vacuuming.rs`), or when asked (`--vacuum`).

pub mod archive;
pub mod archiver;
pub mod maintain;
pub mod restore;
#[cfg(test)]
mod tests;
pub mod wal;

use std::ffi::c_int;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone as _, Utc};

use archive::Archive;
use archiver::{Archiver, LeftOver};

/// How far back the database can be restored to.
pub const RECOVERY_DAYS: i64 = 30;
/// How far behind the oldest moment kept a generation's base may get before it's rolled forward.
const ROLL_DAYS: i64 = 7;

/// What time it is, for the archive: the Mac's clock, or a test's.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(Utc::now)
}

/// When the archiver writes and checkpoints.
#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    /// The log is checkpointed once it's this many frames long (16 MiB of 4 KiB pages).
    pub checkpoint_frames: u32,
    /// Commits read are written out at most this often, in ms (all of them at a flush).
    pub segment_ms: i64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            checkpoint_frames: 4096,
            segment_ms: 1000,
        }
    }
}

// MARK: The log's hook

/// How many archivers run in this process: while any does, no connection checkpoints on its own.
static ARCHIVERS: AtomicUsize = AtomicUsize::new(0);

/// Word for the archivers: a commit, or what's asked of one.
struct Signal {
    state: Mutex<SignalState>,
    changed: Condvar,
}

#[derive(Default)]
struct SignalState {
    commits: u64,
    requests: Vec<(PathBuf, Request)>,
}

enum Request {
    /// The same, and the archiver stops.
    Stop(mpsc::Sender<()>),
}

static SIGNAL: LazyLock<Signal> = LazyLock::new(|| Signal {
    state: Mutex::new(SignalState::default()),
    changed: Condvar::new(),
});

/// The hook every connection of `Store::open` has, after each commit to its log: it wakes the
/// archiver. Registering it turns SQLite's own checkpoint after a commit off; with no archiver
/// running (a test's database, a second Waterway on the same one), it checkpoints as SQLite would.
pub fn committed(wal: &rusqlite::hooks::Wal, pages: c_int) -> rusqlite::Result<()> {
    if ARCHIVERS.load(Ordering::SeqCst) == 0 {
        if pages >= 1000 {
            wal.checkpoint().ok();
        }
        return Ok(());
    }
    if let Ok(mut state) = SIGNAL.state.lock() {
        state.commits += 1;
    }
    SIGNAL.changed.notify_all();
    Ok(())
}

/// While it's held, this process archives (`ARCHIVERS`).
struct Archiving;

impl Archiving {
    fn new() -> Self {
        ARCHIVERS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Archiving {
    fn drop(&mut self) {
        ARCHIVERS.fetch_sub(1, Ordering::SeqCst);
    }
}

// MARK: Archiving while the app runs

/// The archive's lock taken before the app opens the database, and the log as it was.
pub struct Prepared {
    database: PathBuf,
    lock: File,
    left_over: Option<LeftOver>,
    archiving: Archiving,
}

/// Ready to archive `database`, before the app opens (and writes to) it: none if another
/// Waterway archives it, or the archive can't be made (said in the log).
pub fn prepare(database: &Path) -> Option<Prepared> {
    let archive = Archive::of(database);
    let lock = match archive.lock() {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            log::warn!(
                "recovery: another Waterway archives {}: this one doesn't",
                database.display()
            );
            return None;
        }
        Err(error) => {
            log::error!("recovery: can't archive {}: {error:#}", database.display());
            return None;
        }
    };
    let left_over = left_over(database).ok().flatten();
    Some(Prepared {
        database: database.to_path_buf(),
        lock,
        left_over,
        archiving: Archiving::new(),
    })
}

/// What the log has from before the app started, and when it was last written.
fn left_over(database: &Path) -> Result<Option<LeftOver>> {
    let Some(wal) = wal::Wal::open(database)? else {
        return Ok(None);
    };
    let modified: DateTime<Utc> = fs::metadata(wal::path_of(database))?.modified()?.into();
    Ok(Some(LeftOver {
        salts: wal.header.salts,
        frames: wal.header.frames_in(wal.len()?),
        time: modified.timestamp_millis(),
    }))
}

struct Running {
    database: PathBuf,
    thread: JoinHandle<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// The archiver started on a thread of its own, the database open, and the archive's upkeep on
/// another.
pub fn start(prepared: Prepared) {
    let database = prepared.database.clone();
    let spawned = std::thread::Builder::new()
        .name("recovery".into())
        .spawn(move || run(prepared));
    match spawned {
        Ok(thread) => {
            if let Ok(mut running) = RUNNING.lock() {
                *running = Some(Running {
                    database: database.clone(),
                    thread,
                });
            }
        }
        Err(error) => log::error!("recovery: can't start: {error}"),
    }
    let archive = Archive::of(&database);
    let upkeep = std::thread::Builder::new()
        .name("recovery upkeep".into())
        .spawn(move || upkeep(archive));
    if let Err(error) = upkeep {
        log::error!("recovery: can't start its upkeep: {error}");
    }
}

/// The archiver's thread: a pass after each commit (or each second), until it's stopped.
fn run(prepared: Prepared) {
    let Prepared {
        database,
        lock,
        left_over,
        archiving,
    } = prepared;
    let opened = Archiver::open(
        &database,
        lock,
        system_clock(),
        Thresholds::default(),
        left_over,
    );
    let mut archiver = match opened {
        Ok(archiver) => archiver,
        Err(error) => {
            log::error!("recovery: can't archive {}: {error:#}", database.display());
            drop(archiving);
            return;
        }
    };
    log::info!("recovery: archiving {}", database.display());
    let mut seen = SIGNAL.state.lock().map(|state| state.commits).unwrap_or(0);
    let mut failing = false;
    loop {
        let requests = take_requests(&database, &mut seen);
        let stop = requests
            .iter()
            .any(|request| matches!(request, Request::Stop(_)));
        let result = match requests.is_empty() {
            true => archiver.pass(false),
            false => archiver.flush(),
        };
        match result {
            Err(error) if !failing => {
                log::error!("recovery: archiving failed: {error:#}");
                failing = true;
            }
            Err(_) => {}
            Ok(()) if failing => {
                log::info!("recovery: archiving again");
                failing = false;
            }
            Ok(()) => {}
        }
        for request in requests {
            match request {
                Request::Stop(done) => done.send(()).ok(),
            };
        }
        if stop {
            drop(archiving);
            return;
        }
        if failing {
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

/// What's asked of `database`'s archiver, once there's a commit or a request (or a second has
/// gone by).
fn take_requests(database: &Path, seen: &mut u64) -> Vec<Request> {
    let Ok(state) = SIGNAL.state.lock() else {
        return Vec::new();
    };
    let ours = |state: &SignalState| state.requests.iter().any(|(of, _)| of == database);
    let waited = SIGNAL
        .changed
        .wait_timeout_while(state, Duration::from_secs(1), |state| {
            state.commits == *seen && !ours(state)
        });
    let Ok((mut state, _)) = waited else {
        return Vec::new();
    };
    *seen = state.commits;
    let (mine, others) = std::mem::take(&mut state.requests)
        .into_iter()
        .partition(|(of, _)| of == database);
    state.requests = others;
    mine.into_iter().map(|(_, request)| request).collect()
}

/// Asks the archiver something and waits for it to be done (none running: done).
fn ask(request: impl FnOnce(mpsc::Sender<()>) -> Request) -> bool {
    let Some(database) = RUNNING
        .lock()
        .ok()
        .and_then(|running| running.as_ref().map(|running| running.database.clone()))
    else {
        return false;
    };
    let (done, wait) = mpsc::channel();
    if let Ok(mut state) = SIGNAL.state.lock() {
        state.requests.push((database, request(done)));
    }
    SIGNAL.changed.notify_all();
    wait.recv().is_ok()
}

/// The archiver stopped, everything archived first: as the app quits.
pub fn stop() {
    if ask(Request::Stop)
        && let Some(running) = RUNNING.lock().ok().and_then(|mut running| running.take())
    {
        running.thread.join().ok();
        log::info!("recovery: archived everything");
    }
}

/// The archive's upkeep: a minute after the app starts, and every day.
fn upkeep(archive: Archive) {
    std::thread::sleep(Duration::from_secs(60));
    loop {
        match maintain::maintain(&archive, Utc::now()) {
            Ok(report) => log::info!(
                "recovery: the archive takes {}, back to {}{}",
                size(report.size),
                report.oldest.map_or("nothing yet".into(), local),
                done(&report)
            ),
            Err(error) => log::error!("recovery: keeping the archive failed: {error:#}"),
        }
        std::thread::sleep(Duration::from_secs(24 * 60 * 60));
    }
}

fn done(report: &maintain::Report) -> String {
    let mut done = Vec::new();
    if report.merged > 0 {
        done.push(format!("{} days merged", report.merged));
    }
    if report.rolled > 0 {
        done.push(format!("{} bases rolled forward", report.rolled));
    }
    if report.removed > 0 {
        done.push(format!("{} generations removed", report.removed));
    }
    match done.is_empty() {
        true => String::new(),
        false => format!(" ({})", done.join(", ")),
    }
}

// MARK: From the command line

/// Holds the archive's lock and archives everything, for a command: refused while Waterway has
/// the database open.
fn take_over(database: &Path, clock: Clock) -> Result<(Archiver, Archiving)> {
    if !database.exists() {
        bail!("there's no database at {}", database.display());
    }
    let archive = Archive::of(database);
    let lock = archive
        .lock()?
        .context("Waterway has this database open: quit it first")?;
    let archiving = Archiving::new();
    let mut archiver = Archiver::open(database, lock, clock, Thresholds::default(), None)?;
    archiver.flush()?;
    Ok((archiver, archiving))
}

/// Does `work` to `database` with Waterway quit (refused while one has it open), every commit
/// it makes archived as the app's are: `--import`'s.
pub fn with_app_quit<T>(database: &Path, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let (mut archiver, _archiving) = take_over(database, system_clock())?;
    let done = work();
    archiver.flush()?;
    done
}

/// What `--restore-points` says: what the archive can restore the database to.
pub fn restore_points(database: &Path) -> Result<String> {
    let archive = Archive::of(database);
    let spans = restore::spans(&archive)?;
    let Some(first) = spans.first() else {
        return Ok(format!(
            "There's nothing in {}'s archive yet: Waterway keeps it while it runs.",
            database.display()
        ));
    };
    let mut lines = vec![format!(
        "{} can be restored to any moment from {} on:",
        database.display(),
        local(first.start)
    )];
    for span in &spans {
        let changes = match span.commits {
            1 => "1 change".to_string(),
            n => format!("{n} changes"),
        };
        lines.push(format!(
            "  {} to {}  ({changes})",
            local(span.start),
            local(span.end)
        ));
    }
    if spans.len() > 1 {
        lines.push(
            "Between those it's as it was at the end of the one before (Waterway wasn't \
             watching, or the database changed without it)."
                .into(),
        );
    }
    lines.push(format!(
        "The archive ({}) takes {}.",
        archive.dir.display(),
        size(archive.size()?)
    ));
    Ok(lines.join("\n"))
}

/// `--restore-to TIME`: the database put back as it was then, in place.
pub fn restore_to(database: &Path, at: DateTime<Utc>, clock: Clock) -> Result<String> {
    let (mut archiver, _archiving) = take_over(database, clock.clone())?;
    let before = archiver.last().map(|(_, _, time)| time);
    let archive = Archive::of(database);
    let building = archive.dir.join("restoring.sqlite");
    let result = (|| {
        let built = restore::build(&archive, at.timestamp_millis(), &building)?;
        restore::check(&building, false)?;
        restore::reconcile(&building, database)?;
        // The restore made after the last commit before it, to the millisecond: restoring to
        // that one undoes it.
        while before.is_some_and(|before| clock().timestamp_millis() <= before) {
            std::thread::sleep(Duration::from_millis(1));
        }
        restore::copy_into(&building, database)?;
        archiver.flush()?;
        Ok::<_, anyhow::Error>(built)
    })();
    fs::remove_file(&building).ok();
    maintain::remove_journal(&building);
    let built = result?;
    log::info!(
        "recovery: restored {} to how it was at {}",
        database.display(),
        local(built.time)
    );
    let mut said = format!(
        "Restored {} to how it was at {} (the last change at or before {}).",
        database.display(),
        local(built.time),
        local(at.timestamp_millis())
    );
    if let Some(before) = before {
        said.push_str(&format!(
            "\nTo undo it: --restore-to '{}'",
            local_precise(before)
        ));
    }
    Ok(said)
}

/// `--restore-to TIME --into PATH`: how the database was then, written to a new file to look at.
/// It has no account and nothing queued, so it never syncs.
pub fn restore_copy(database: &Path, at: DateTime<Utc>, into: &Path) -> Result<String> {
    if into.exists() {
        bail!("{} is there already", into.display());
    }
    let archive = Archive::of(database);
    let building = archive::tmp_of(into);
    let result = (|| {
        let built = restore::build(&archive, at.timestamp_millis(), &building)?;
        restore::check(&building, false)?;
        restore::detach(&building)?;
        fs::rename(&building, into)?;
        Ok::<_, anyhow::Error>(built)
    })();
    fs::remove_file(&building).ok();
    maintain::remove_journal(&building);
    let built = result?;
    log::info!(
        "recovery: wrote how {} was at {} to {}",
        database.display(),
        local(built.time),
        into.display()
    );
    Ok(format!(
        "Wrote how {} was at {} to {}. It has no account, so it never syncs: open it with --db.",
        database.display(),
        local(built.time),
        into.display()
    ))
}

/// `--vacuum`: the database vacuumed now, with Waterway quit.
pub fn vacuum_now(database: &Path) -> Result<String> {
    let (mut archiver, _archiving) = take_over(database, system_clock())?;
    let before = fs::metadata(database)?.len();
    vacuum(&crate::store::connect(database)?, database)?;
    archiver.flush()?;
    let after = fs::metadata(database)?.len();
    Ok(format!(
        "Vacuumed {}: {} to {}.",
        database.display(),
        size(before),
        size(after)
    ))
}

// MARK: Vacuum

/// A VACUUM gives back enough to be worth it (and worth the archive's copy of the whole
/// database) once this share of the file is free, and at least `VACUUM_MIN` bytes.
const VACUUM_SHARE: f64 = 0.25;
const VACUUM_MIN: u64 = 64 << 20;

/// How large the database is, and how much of it is free: what a vacuum would give back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    pub size: u64,
    pub free: u64,
}

/// What a vacuum would give back, when it's worth it: a quarter of the file free and at least
/// 64 MiB, and the sync not still bringing in the account's mail, which would fill it again.
pub fn vacuum_due(store: &crate::store::Store) -> Result<Option<Due>> {
    let (pages, free, page_size) = store.free_pages()?;
    let due = Due {
        size: pages * page_size,
        free: free * page_size,
    };
    let worth = due.free >= VACUUM_MIN && due.free as f64 >= due.size as f64 * VACUUM_SHARE;
    if !worth || crate::sync::bringing_in(store)? {
        return Ok(None);
    }
    Ok(Some(due))
}

/// The databases being vacuumed in this process: their archivers wait till it's done, the write
/// lock being the vacuum's all along (`Archiver::pass`).
static VACUUMING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Whether `database` is being vacuumed (`vacuum`).
fn vacuuming(database: &Path) -> bool {
    VACUUMING
        .lock()
        .unwrap()
        .iter()
        .any(|path| path == database)
}

/// VACUUM on `connection`, one of `store::connect`'s (so the archive has the database it
/// rewrites, as one commit), to `database`: its size after, in bytes. In WAL mode the file
/// itself shrinks once the log is checkpointed, after. Interrupted
/// (`Connection::get_interrupt_handle`), it's rolled back, and nothing changes.
pub fn vacuum(connection: &rusqlite::Connection, database: &Path) -> Result<u64> {
    VACUUMING.lock().unwrap().push(database.to_path_buf());
    let result = connection.execute_batch("VACUUM");
    let mut vacuuming = VACUUMING.lock().unwrap();
    if let Some(at) = vacuuming.iter().position(|path| path == database) {
        vacuuming.remove(at);
    }
    drop(vacuuming);
    result?;
    let get = |pragma: &str| -> Result<u64> {
        Ok(connection.pragma_query_value(None, pragma, |row| row.get(0))?)
    };
    Ok(get("page_count")? * get("page_size")?)
}

// MARK: Words

/// A time as `--restore-to` takes it: `2026-12-17 14:30`, with seconds and their fraction or
/// not, on this Mac's clock; or RFC 3339.
pub fn parse_time(text: &str) -> Result<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(at) = DateTime::parse_from_rfc3339(text) {
        return Ok(at.with_timezone(&Utc));
    }
    let text = text.replacen('T', " ", 1);
    let formats = [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ];
    let naive = formats
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(&text, format).ok())
        .context("give the time as 2026-12-17 14:30, with its seconds or not")?;
    let at = Local
        .from_local_datetime(&naive)
        .earliest()
        .context("there's no such time on this Mac's clock")?;
    Ok(at.with_timezone(&Utc))
}

/// A moment (ms since 1970) as this Mac's clock says it: `2026-12-17 14:29:58`.
pub fn local(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(at) => at.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => ms.to_string(),
    }
}

/// The same to the millisecond, for a time to give `--restore-to`.
fn local_precise(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(at) => at.format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        None => ms.to_string(),
    }
}

/// Bytes as a person reads them: `640 MB`, `1.2 GB`.
pub fn size(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes >= 1e9 {
        format!("{:.1} GB", bytes / 1e9)
    } else if bytes >= 1e6 {
        format!("{:.0} MB", bytes / 1e6)
    } else {
        format!("{:.0} KB", (bytes / 1e3).max(1.0))
    }
}

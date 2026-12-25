//! The app's log, a file to watch it by in real use (`script/watch-log`) and to look back in
//! when something went wrong: the sync (connecting, what it brought in and sent, what the server
//! refused), what's done to mail and contacts (and undone), messages sent and drafts discarded,
//! settings changed, failures (`LogErr::log_err`), gpui's warnings, and panics. Addresses and
//! attachments' names, but no message's text or subject, no search, no token and no link (a
//! remote image's server alone: its URL may say whom it was sent to).
//!
//! The database in Application Support logs to `~/Library/Logs/Wavelope/Wavelope.log` (where
//! Console finds it); a database elsewhere (`--db`: the preview's, a test's) to `Wavelope.log`
//! beside it, so a test never writes in the real one. A line each, as it happens:
//!
//! ```text
//! 2026-12-16 09:12:03.456 INFO  sync         connected to https://api.fastmail.com as me@…
//! ```
//!
//! the time (this Mac's), the level, where in the app (the module, `sync: ` left off its
//! message), and the message; a panic's backtrace on the lines under it, indented. Past
//! `MAX_BYTES` the file is rotated, as `newsyslog` does: `Wavelope.log` becomes `Wavelope.log.1`
//! (and that `.2`, up to `KEEP`; the oldest is dropped).
//!
//! It's the `log` crate's logger: `log::info!` (and `debug!`, `warn!`, `error!`) in the app, at
//! any level, the other crates' warnings and errors. The app's lines go on to `crate::debug_log`
//! too, word for word, which the tests read.

use std::fmt::Arguments;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// The size past which the log is rotated.
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// How many rotated logs are kept (`Wavelope.log.1` the newest).
pub const KEEP: usize = 3;

/// The log file's name.
const NAME: &str = "Wavelope.log";

static FILE: Mutex<Option<LogFile>> = Mutex::new(None);
static LOGGER: Logger = Logger;
static INSTALLED: Once = Once::new();

/// Where the database at `db` logs: `~/Library/Logs/Wavelope/` for the one in Application
/// Support, beside it for another.
pub fn path_for(db: &Path) -> PathBuf {
    if db == crate::store::Store::default_path() {
        let home = std::env::var_os("HOME").unwrap_or_default();
        PathBuf::from(home).join("Library/Logs/Wavelope").join(NAME)
    } else {
        db.parent().unwrap_or(Path::new(".")).join(NAME)
    }
}

/// Logs to `path` from now on: the logger installed (once, for the process), gpui's warnings
/// and panics with it. A file that can't be opened is said on stderr, and the app goes on
/// without one: its lines still reach `debug_log`.
pub fn start(path: &Path) {
    INSTALLED.call_once(|| {
        log::set_logger(&LOGGER).ok();
        log::set_max_level(LevelFilter::Debug);
        log_panics();
    });
    match LogFile::open(path, MAX_BYTES, KEEP) {
        Ok(file) => *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file),
        Err(error) => eprintln!("Wavelope can't write its log, {}: {error}", path.display()),
    }
}

/// A line in the file, of `area` (`sync`, `mail`…): for what doesn't go through `log`'s macros,
/// a failure (`LogErr`) or a panic.
pub fn write(level: Level, area: &str, message: &Arguments) {
    let line = line(now(), level, area, &message.to_string());
    if let Some(file) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        file.write_line(&line);
    }
}

/// The crates whose lines are the app's: the Mac app, and this one. A module in both is one area.
const OURS: [&str; 2] = ["wavelope", "wavelope_core"];

/// The area a line is of: the module of the app it's from (`wavelope::sync` and
/// `wavelope_core::sync` → `sync`, a crate's root `app`), or the crate, another's.
pub fn area(target: &str) -> &str {
    let mut parts = target.split("::");
    match (parts.next(), parts.next()) {
        (Some(krate), Some(module)) if OURS.contains(&krate) => short(module),
        (Some(krate), None) if OURS.contains(&krate) => "app",
        (Some(krate), _) => krate,
        _ => target,
    }
}

/// A module's name as an area: `settings_page` is `settings`, `contact_editor` `editor`.
fn short(module: &str) -> &str {
    match module {
        "contact_editor" => "editor",
        module => module.strip_suffix("_page").unwrap_or(module),
    }
}

/// The area of the file a caller is in (`src/compose.rs` → `compose`, `src/root/drawers.rs` →
/// `root`, `core/src/store.rs` → `store`): a failure's, through `LogErr`.
pub fn area_of_file(file: &str) -> &str {
    let file = file.strip_prefix("core/").unwrap_or(file);
    let file = file.strip_prefix("src/").unwrap_or(file);
    let module = file.split('/').next().unwrap_or(file);
    match module.strip_suffix(".rs").unwrap_or(module) {
        "main" | "lib" => "app",
        module => short(module),
    }
}

#[allow(clippy::disallowed_methods)] // The log's times are the Mac's, off screen too.
fn now() -> chrono::DateTime<chrono::Local> {
    chrono::Local::now()
}

/// A line of the log: `2026-12-16 09:12:03.456 INFO  sync         connected…`, the message's own
/// `sync: ` left off, its lines after the first indented, with the line break at its end.
fn line<Tz: chrono::TimeZone>(
    at: chrono::DateTime<Tz>,
    level: Level,
    area: &str,
    message: &str,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let message = message
        .strip_prefix(area)
        .and_then(|rest| rest.strip_prefix(": "))
        .unwrap_or(message)
        .trim_end();
    let message = printable(message);
    format!(
        "{} {:<5} {area:<12} {message}\n",
        at.format("%Y-%m-%d %H:%M:%S%.3f"),
        level.as_str()
    )
}

/// `message` with its lines after the first indented, and its other control characters written
/// out (`\u{1b}`): some of it came with the mail or from the server, and reading the log in a
/// terminal mustn't let it move the cursor or hide a line.
fn printable(message: &str) -> String {
    let mut printable = String::with_capacity(message.len());
    for c in message.chars() {
        match c {
            '\n' => printable.push_str("\n    "),
            '\t' => printable.push(c),
            c if c.is_control() => printable.extend(c.escape_default()),
            c => printable.push(c),
        }
    }
    printable
}

/// The app's lines at any level, the other crates' warnings and errors: not those of the crates
/// that read a message's HTML or SVG, which warn of every flaw in it (a newsletter's table, a
/// thousand times over a mailbox), not of anything wrong in the app.
struct Logger;

/// The crates that read what's in a message, whose warnings are about it.
const READ_MAIL: &[&str] = &[
    "html5ever",
    "markup5ever",
    "scraper",
    "selectors",
    "usvg",
    "resvg",
];

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let target = metadata.target();
        ours(target) || (metadata.level() <= Level::Warn && !READ_MAIL.contains(&area(target)))
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        if ours(record.target()) {
            crate::debug_log(*record.args());
            // A failure says so in the terminal, as it did before there was a log.
            if record.level() <= Level::Warn && !crate::debugging() {
                eprintln!("{}", record.args());
            }
        }
        write(record.level(), area(record.target()), record.args());
    }

    fn flush(&self) {}
}

fn ours(target: &str) -> bool {
    let krate = target.split_once("::").map_or(target, |(krate, _)| krate);
    OURS.contains(&krate)
}

/// A panic in the log, where it was and how it got there, then as Rust says it on stderr.
fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_string());
        let place = info
            .location()
            .map(|at| format!(" at {}:{}", at.file(), at.line()))
            .unwrap_or_default();
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("a thread");
        let backtrace = std::backtrace::Backtrace::force_capture();
        write(
            Level::Error,
            "panic",
            &format_args!("{thread} panicked{place}: {message}\n{backtrace}"),
        );
        previous(info);
    }));
}

/// The open log, and how big it's got.
struct LogFile {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    max: u64,
    keep: usize,
}

impl LogFile {
    /// The log at `path` (its folder made), appended to: rotated first if it's full already.
    fn open(path: &Path, max: u64, keep: usize) -> std::io::Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut log = Self {
            path: path.to_path_buf(),
            file: None,
            size: 0,
            max,
            keep,
        };
        log.reopen()?;
        if log.size >= max {
            log.rotate();
        }
        Ok(log)
    }

    fn reopen(&mut self) -> std::io::Result<()> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    /// Writes a line (rotating the log first if it wouldn't fit), at once: `tail -F` shows it.
    /// A write that fails is let go: there's nowhere to say so.
    fn write_line(&mut self, line: &str) {
        if self.size > 0 && self.size + line.len() as u64 > self.max {
            self.rotate();
        }
        if let Some(file) = self.file.as_mut()
            && file.write_all(line.as_bytes()).is_ok()
        {
            self.size += line.len() as u64;
        }
    }

    /// `Wavelope.log.2` → `.3` …, `Wavelope.log` → `.1`, and a new `Wavelope.log`.
    fn rotate(&mut self) {
        self.file = None;
        let rotated = |n: usize| {
            let mut name = self.path.clone().into_os_string();
            name.push(format!(".{n}"));
            PathBuf::from(name)
        };
        if self.keep == 0 {
            std::fs::remove_file(&self.path).ok();
        } else {
            std::fs::remove_file(rotated(self.keep)).ok();
            for n in (1..self.keep).rev() {
                std::fs::rename(rotated(n), rotated(n + 1)).ok();
            }
            std::fs::rename(&self.path, rotated(1)).ok();
        }
        if let Err(error) = self.reopen() {
            eprintln!(
                "Wavelope can't write its log, {}: {error}",
                self.path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_line_has_the_time_its_level_its_area_and_the_message_without_the_areas_name() {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 16, 9, 12, 3)
            .unwrap()
            .checked_add_signed(chrono::Duration::milliseconds(456))
            .unwrap();
        assert_eq!(
            line(
                at,
                Level::Info,
                "sync",
                "sync: connected to x as me@example.com"
            ),
            "2026-12-16 09:12:03.456 INFO  sync         connected to x as me@example.com\n"
        );
        assert_eq!(
            line(at, Level::Warn, "mail", "archived email 7"),
            "2026-12-16 09:12:03.456 WARN  mail         archived email 7\n"
        );
        assert_eq!(
            line(at, Level::Error, "panic", "main panicked: no\n  0: here\n"),
            "2026-12-16 09:12:03.456 ERROR panic        main panicked: no\n      0: here\n"
        );
        assert_eq!(
            line(
                at,
                Level::Warn,
                "sync",
                "the server: \u{1b}[2J\rJána\tis\u{9b}1A in"
            ),
            "2026-12-16 09:12:03.456 WARN  sync         \
             the server: \\u{1b}[2J\\rJána\tis\\u{9b}1A in\n"
        );
    }

    #[test]
    fn the_crates_reading_mail_say_nothing_of_its_flaws() {
        let at = |target, level| Metadata::builder().target(target).level(level).build();
        assert!(LOGGER.enabled(&at("wavelope::sync", Level::Debug)));
        assert!(LOGGER.enabled(&at("wavelope_core::sync", Level::Debug)));
        assert!(LOGGER.enabled(&at("gpui::window", Level::Warn)));
        assert!(!LOGGER.enabled(&at("gpui::window", Level::Info)));
        assert!(!LOGGER.enabled(&at("html5ever::tree_builder", Level::Warn)));
        assert!(!LOGGER.enabled(&at("usvg::parser", Level::Error)));
    }

    #[test]
    fn a_line_is_of_the_module_it_came_from() {
        assert_eq!(area("wavelope::sync"), "sync");
        assert_eq!(area("wavelope_core::sync::outgoing"), "sync");
        assert_eq!(area("wavelope::root::drawers"), "root");
        assert_eq!(area("wavelope"), "app");
        assert_eq!(area("wavelope_core"), "app");
        assert_eq!(area("gpui::window"), "gpui");
        assert_eq!(area("wavelope::settings_page"), "settings");
        assert_eq!(area_of_file("src/compose.rs"), "compose");
        assert_eq!(area_of_file("src/root/drawers.rs"), "root");
        assert_eq!(area_of_file("src/main.rs"), "app");
        assert_eq!(area_of_file("core/src/store/drafts.rs"), "store");
        assert_eq!(area_of_file("core/src/lib.rs"), "app");
    }

    #[test]
    fn the_real_database_logs_where_console_looks_and_another_beside_itself() {
        let home = std::env::var_os("HOME").unwrap_or_default();
        assert_eq!(
            path_for(&crate::store::Store::default_path()),
            PathBuf::from(home).join("Library/Logs/Wavelope/Wavelope.log")
        );
        assert_eq!(
            path_for(Path::new("/tmp/scratch/mail.sqlite")),
            PathBuf::from("/tmp/scratch/Wavelope.log")
        );
    }

    #[test]
    fn a_full_log_is_rotated_and_the_oldest_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs/Wavelope.log");
        let mut log = LogFile::open(&path, 30, 2).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.path().join("logs").join(name)).ok();
        log.write_line("first line, 20 bytes\n");
        log.write_line("second, 20 bytes too\n");
        assert_eq!(
            read("Wavelope.log").as_deref(),
            Some("second, 20 bytes too\n")
        );
        assert_eq!(
            read("Wavelope.log.1").as_deref(),
            Some("first line, 20 bytes\n")
        );
        log.write_line("third\n");
        log.write_line("fourth, a long line, 30 bytes\n");
        assert_eq!(
            read("Wavelope.log").as_deref(),
            Some("fourth, a long line, 30 bytes\n")
        );
        assert_eq!(
            read("Wavelope.log.1").as_deref(),
            Some("second, 20 bytes too\nthird\n")
        );
        assert_eq!(
            read("Wavelope.log.2").as_deref(),
            Some("first line, 20 bytes\n")
        );
        log.write_line("fifth\n");
        assert_eq!(
            read("Wavelope.log.2").as_deref(),
            Some("second, 20 bytes too\nthird\n")
        );
        assert_eq!(read("Wavelope.log.3"), None, "only 2 kept");

        // Opened full (as the app was last left), it starts a new one.
        drop(log);
        let mut log = LogFile::open(&path, 6, 2).unwrap();
        assert_eq!(read("Wavelope.log").as_deref(), Some(""));
        assert_eq!(read("Wavelope.log.1").as_deref(), Some("fifth\n"));
        log.write_line("sixth\n");
        assert_eq!(read("Wavelope.log").as_deref(), Some("sixth\n"));
    }
}

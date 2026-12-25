//! Wavelope without its screens: the store, the sync, mail read and written, rich text, spelling,
//! and what's done to mail and undone. The Mac app (`src/` at the root, in gpui) is built on it,
//! and an iPhone app could be.
//!
//! Nothing here draws, holds a window or knows which framework does. What a front end needs to be
//! told comes back as a value (`mail::Actions`), or through a channel it drains on its own main
//! thread (`sync::start`). What takes long says so, and is the front end's to call off its main
//! thread. Where the Mac app has a module of the same name, that one is the rest of it: the
//! globals, the events and what's drawn.

pub mod account;
pub mod address;
pub mod app_log;
pub mod color;
pub mod config;
pub mod contact_picture;
pub mod contacts;
mod dmarc;
pub mod faces;
pub mod find;
pub mod format;
mod headers;
pub mod images;
mod import;
pub mod jmap;
pub mod languages;
pub mod mail;
pub mod mail_file;
pub mod memo;
pub mod navigation;
pub mod quarantine;
mod query;
pub mod recovery;
pub mod rich;
pub mod sample;
pub mod spelling;
pub mod store;
pub mod sync;
pub mod uploads;

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

/// What hears each line of the log, once the front end is under its tests (`go_off_screen`).
static OFF_SCREEN: OnceLock<fn(std::fmt::Arguments)> = OnceLock::new();

/// The front end's tests start: from now on nothing here reaches past the app on the Mac they run
/// on (the network, the Keychain), and `hears` is given each line of the log (`debug_log`). For
/// the rest of the process.
pub fn go_off_screen(hears: fn(std::fmt::Arguments)) {
    OFF_SCREEN.set(hears).ok();
}

/// Whether the UI runs off screen, under its tests (`go_off_screen`): then nothing reaches past
/// the app on the Mac they run on.
pub fn off_screen() -> bool {
    OFF_SCREEN.get().is_some()
}

/// Whether `WAVELOPE_DEBUG` is set, as the app starts: the log goes to stderr.
pub fn debugging() -> bool {
    static SET: LazyLock<bool> = LazyLock::new(|| std::env::var_os("WAVELOPE_DEBUG").is_some());
    *SET
}

/// Set `WAVELOPE_DEBUG=1` to see what the app does in the terminal (the end-to-end test checks
/// these lines).
pub fn debug_log(message: std::fmt::Arguments) {
    if let Some(hears) = OFF_SCREEN.get() {
        hears(message);
    }
    if debugging() {
        eprintln!("[wavelope] {message}");
    }
}

/// A failure there's nothing to do about but go on: `result.log_err("save the draft")` prints
/// `failed to save the draft: …` (with what caused it) to stderr, and the log (`app_log`) has
/// it, of the caller's module; it gives `None`.
pub trait LogErr<T> {
    #[track_caller]
    fn log_err(self, what: impl std::fmt::Display) -> Option<T>;
}

impl<T, E: std::fmt::Display> LogErr<T> for Result<T, E> {
    #[track_caller]
    fn log_err(self, what: impl std::fmt::Display) -> Option<T> {
        let caller = std::panic::Location::caller();
        self.map_err(|error| {
            eprintln!("failed to {what}: {error:#}");
            app_log::write(
                log::Level::Error,
                app_log::area_of_file(caller.file()),
                &format_args!("failed to {what}: {error:#}"),
            );
        })
        .ok()
    }
}

/// `path` as the file system has it, whether or not it's there yet: absolute, and through what
/// there is of it (its symbolic links, each name's own capitals), `..` taken out.
pub fn resolved(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            // What's before it is real by now, or isn't there: either way its parent is this.
            std::path::Component::ParentDir => {
                real.pop();
            }
            part => {
                real.push(part);
                if let Ok(there) = real.canonicalize() {
                    real = there;
                }
            }
        }
    }
    real
}

//! The file my own database's account is in (`waterway_core::config`), as last read, for as long as
//! that database is open.

use gpui::{App, Global};

use crate::store::SyncAccount;
pub use waterway_core::config::*;

struct Read(ConfigFile);

impl Global for Read {}

/// The file my own database goes by, if that's the one open.
pub fn file(cx: &App) -> Option<&ConfigFile> {
    cx.try_global::<Read>().map(|read| &read.0)
}

/// `file` is what my own database goes by from now on.
pub fn set_file(file: ConfigFile, cx: &mut App) {
    cx.set_global(Read(file));
}

/// The account the file names, as last read, if my own database goes by one.
pub fn named(cx: &App) -> Option<SyncAccount> {
    file(cx)?.account.clone()
}

/// The file read again (Settings opening): what it names now.
pub fn reload(cx: &mut App) {
    if let Some(file) = file(cx) {
        let read = read(&file.path);
        if read != *file {
            if let Some(error) = &read.error {
                log::warn!("config: {error}");
            }
            set_file(read, cx);
        }
    }
}

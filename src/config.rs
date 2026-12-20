//! The account my own database syncs with, as a file I keep with my dotfiles:
//! `$XDG_CONFIG_HOME/waterway/config.toml`, or `~/.config/waterway/config.toml` when that isn't
//! set (an absolute path, as the XDG spec has it). It names the server and the username:
//!
//! ```toml
//! [account]
//! server = "https://api.fastmail.com"
//! username = "me@example.com"
//! ```
//!
//! The token stays in the Keychain, so the file has nothing secret in it. Only my own database
//! (Application Support, which only the installed app opens) goes by it: one named with `--db`
//! (the preview, the tests, a build being tried) keeps its account in itself, as before, so it
//! never reaches mine. The environment (`WATERWAY_JMAP_*`, `account::Overrides`) wins over it.
//!
//! It's read as the app starts and each time Settings opens, never watched: another account in
//! it means replacing the mail here, which Connect asks about first (`account::syncs_with`).
//! Connect writes it, the rest of the file as it was, through a link to it (a dotfiles
//! checkout's) rather than over the link. A database that syncs with an account the file
//! doesn't name yet writes it there as it starts, and an empty one takes the account the file
//! names (`on_start`), so a database started over syncs again by itself.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use gpui::{App, Global};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::store::{Store, SyncAccount};

/// What a new file starts with.
const HEADER: &str = "# Waterway's account: the server and username Settings connects to. The \
                      token is in the\n# Keychain, not here.\n";

/// The file my own database goes by, as last read (`App`'s while that's open).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigFile {
    pub path: PathBuf,
    /// The account it names, if it names one.
    pub account: Option<SyncAccount>,
    /// Why it can't be read, if it can't: nothing's written over it then.
    pub error: Option<String>,
}

impl Global for ConfigFile {}

/// Where the file is: under `XDG_CONFIG_HOME` if that's an absolute path, else `~/.config`.
pub fn path_in(xdg_config_home: Option<&str>, home: &Path) -> PathBuf {
    let base = (xdg_config_home.map(Path::new))
        .filter(|path| path.is_absolute())
        .map_or_else(|| home.join(".config"), Path::to_path_buf);
    base.join("waterway").join("config.toml")
}

/// Where this Mac's file is.
pub fn path() -> PathBuf {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    path_in(xdg.as_deref(), &home)
}

/// The file at `path`, read: none there names no account.
pub fn read(path: &Path) -> ConfigFile {
    let (account, error) = match read_account(path) {
        Ok(account) => (account, None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    ConfigFile {
        path: path.to_path_buf(),
        account,
        error,
    }
}

fn read_account(path: &Path) -> Result<Option<SyncAccount>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    let document: DocumentMut = text
        .parse()
        .with_context(|| format!("{} isn't TOML", path.display()))?;
    let Some(account) = document.get("account") else {
        return Ok(None);
    };
    let field = |name: &str| -> Result<Option<String>> {
        match account.get(name) {
            None => Ok(None),
            Some(item) => {
                let text = (item.as_str()).with_context(|| {
                    format!("{}: account.{name} isn't a string", path.display())
                })?;
                Ok(Some(text.trim().to_string()).filter(|text| !text.is_empty()))
            }
        }
    };
    let (Some(server), Some(username)) = (field("server")?, field("username")?) else {
        return Ok(None);
    };
    Ok(Some(SyncAccount::new(&server, &username)))
}

/// `account` written in the file at `path`: the rest of it as it was, made with a line saying
/// what it is if there's none. A link is written through, to the file it links to, and the file
/// is replaced whole (a new one renamed over it), never left half written.
pub fn write(path: &Path, account: &SyncAccount) -> Result<()> {
    let target = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => std::fs::canonicalize(path)
            .with_context(|| format!("follow the link {}", path.display()))?,
        _ => path.to_path_buf(),
    };
    let text = match std::fs::read_to_string(&target) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("read {}", target.display())),
    };
    let mut document: DocumentMut = text
        .parse()
        .with_context(|| format!("{} isn't TOML", target.display()))?;
    if !document.contains_table("account") {
        let mut table = Table::new();
        if text.trim().is_empty() {
            table.decor_mut().set_prefix(HEADER);
        }
        document.insert("account", Item::Table(table));
    }
    let table = (document["account"].as_table_mut())
        .with_context(|| format!("{}: account isn't a table", target.display()))?;
    set(table, "server", &account.server);
    set(table, "username", &account.username);
    let written = document.to_string();
    if written == text {
        return Ok(());
    }
    let folder = target
        .parent()
        .with_context(|| format!("{} has no folder", target.display()))?;
    std::fs::create_dir_all(folder).with_context(|| format!("make {}", folder.display()))?;
    let name = target
        .file_name()
        .map_or_else(|| "config.toml".into(), |name| name.to_string_lossy());
    let fresh = folder.join(format!(".{name}.{}.new", std::process::id()));
    std::fs::write(&fresh, written).with_context(|| format!("write {}", fresh.display()))?;
    std::fs::rename(&fresh, &target).with_context(|| format!("write {}", target.display()))?;
    log::info!(
        "wrote {}'s account to {}",
        account.username,
        target.display()
    );
    Ok(())
}

/// `key` in `table` made `text`, the comment beside it kept.
fn set(table: &mut Table, key: &str, text: &str) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(existing) => {
            let decor = existing.decor().clone();
            *existing = toml_edit::Value::from(text);
            *existing.decor_mut() = decor;
        }
        None => table[key] = value(text),
    }
}

/// The account the file names, as last read, if my own database goes by one.
pub fn named(cx: &App) -> Option<SyncAccount> {
    cx.try_global::<ConfigFile>()?.account.clone()
}

/// The file read again (Settings opening): what it names now.
pub fn reload(cx: &mut App) {
    if let Some(file) = cx.try_global::<ConfigFile>() {
        let read = read(&file.path);
        if read != *file {
            if let Some(error) = &read.error {
                log::warn!("config: {error}");
            }
            cx.set_global(read);
        }
    }
}

/// What the file does as the app starts on my own database (`store`), with nothing in the
/// environment naming an account: an empty database takes the account it names, to sync with it
/// from the start; one that syncs with an account the file doesn't name yet writes it there.
/// What was done, said.
pub fn on_start(file: &ConfigFile, store: &Store) -> Result<Option<String>> {
    if file.error.is_some() {
        return Ok(None);
    }
    let stored = store.sync_account()?;
    match (&file.account, stored) {
        (Some(named), None) => {
            if !store.mail_here()?.is_empty() {
                return Ok(None);
            }
            store.set_sync_account(named)?;
            Ok(Some(format!(
                "syncs with {} at {}, as {} names",
                named.username,
                named.server,
                file.path.display()
            )))
        }
        (None, Some(stored)) => {
            write(&file.path, &stored)?;
            Ok(Some(format!(
                "{} names {}'s account now",
                file.path.display(),
                stored.username
            )))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests;

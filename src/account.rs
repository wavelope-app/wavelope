//! The account the database syncs with (`wavelope_core::account`), in the app: what names it, what
//! its token may do, and connecting another in Settings (`settings_page/account.rs`).
//!
//! Connecting stops the sync (`sync::stop`) and starts it again with the account. A database with
//! mail of its own has it replaced once the question over the page is answered
//! (`Connecting::replaces`, `confirm::Words::replace_mail`): the main window starts over then, on
//! Settings, and the others close.

use anyhow::Result;
use gpui::{App, Global, Task};

use crate::jmap::Access;
use crate::store::{StoreContext as _, SyncAccount};
use wavelope_core::account as core;
pub use wavelope_core::account::{Connecting, Overrides, limits, token_for};

/// What the environment says of the account, for as long as the app runs (`set_overrides`).
struct Given(Overrides);

impl Global for Given {}

static NONE: Overrides = Overrides {
    server: None,
    user: None,
    token: None,
};

/// What the environment says of the account, from now on.
pub fn set_overrides(overrides: Overrides, cx: &mut App) {
    cx.set_global(Given(overrides));
}

/// The app's (none until some are set: off screen, till a test gives some).
pub fn overrides(cx: &App) -> &Overrides {
    cx.try_global::<Given>().map_or(&NONE, |given| &given.0)
}

/// The account named outside the database: the environment's, or my own database's file's
/// (`config.rs`). What names it, as Settings says it.
pub fn named(cx: &App) -> Option<(SyncAccount, &'static str)> {
    match overrides(cx).account() {
        Some(account) => Some((account, "the environment")),
        None => crate::config::named(cx).map(|account| (account, "config.toml")),
    }
}

/// The account the database syncs with now: its own; but if the environment or my file names
/// another, none (Settings says so, and Connect replaces its mail with that account's).
pub fn syncs_with(cx: &App) -> Result<Option<SyncAccount>> {
    let stored = cx.store().sync_account()?;
    Ok(match named(cx) {
        Some((named, _)) => stored.filter(|stored| *stored == named),
        None => stored,
    })
}

/// The token to sign in to `account` with: the environment's, or the Keychain's.
pub fn token(account: &SyncAccount, cx: &App) -> Result<String> {
    token_for(account, overrides(cx))
}

/// Signs in to `server` with `token` (`core::check`): what the token may do there, or why not. It
/// waits for the network: off the main thread. Off screen, the tests' server answers
/// (`ui_tests::check_account`).
pub fn check(server: &str, token: &str) -> Result<Access> {
    #[cfg(feature = "ui-tests")]
    if crate::off_screen() {
        return crate::ui_tests::check_account(server, token);
    }
    core::check(server, token)
}

/// What the token checked last may do with the account it was for (`check`): Settings says so
/// until the sync has a session of its own to say it (`access`).
struct Checked {
    account: SyncAccount,
    access: Access,
}

impl Global for Checked {}

/// What the token the database syncs with may do: as the sync's session has it once it's
/// connected, or as it was checked in Settings till then. None without an account, or before
/// either has said.
pub fn access(cx: &App) -> Option<Access> {
    let account = syncs_with(cx).ok().flatten()?;
    if let Some(client) = crate::sync::client(cx) {
        return Some(client.access());
    }
    let checked = cx.try_global::<Checked>()?;
    (checked.account == account).then(|| checked.access.clone())
}

/// Connects: keeps the token in the Keychain (failing there, nothing else happens), stops the
/// sync, and once it has stopped makes the database sync with the account, its mail replaced if
/// it must be (`Connecting::replaces`, asked already), and starts the sync again: the account's,
/// or the one there was if that failed. The task is done then.
pub fn connect(connecting: Connecting, cx: &mut App) -> Task<Result<()>> {
    if let Some(token) = &connecting.token
        && let Err(error) = core::save_token(&connecting.account, token)
    {
        return Task::ready(Err(error));
    }
    // My own database's account, in my file (`config.rs`): written first, so a file that can't
    // be leaves everything as it was.
    if let Some(file) = crate::config::file(cx).cloned() {
        if let Some(error) = &file.error {
            return Task::ready(Err(anyhow::anyhow!(
                "{} can't be read, so it isn't written over: {error}",
                file.path.display()
            )));
        }
        if let Err(error) = crate::config::write(&file.path, &connecting.account) {
            return Task::ready(Err(error));
        }
        let named = crate::config::ConfigFile {
            account: Some(connecting.account.clone()),
            ..file
        };
        crate::config::set_file(named, cx);
    }
    let stopped = crate::sync::stop(cx);
    cx.spawn(async move |cx| {
        stopped.await;
        cx.update(|cx| {
            let result = take_over(&connecting, cx);
            if let Some(path) = cx.store().path().map(|path| path.to_path_buf()) {
                crate::sync::start(path, cx);
            }
            cx.refresh_windows();
            result
        })
    })
}

/// The database syncs with `connecting`'s account from now on (`Connecting::take_over`), the sync
/// stopped. Its mail replaced, the windows start over.
fn take_over(connecting: &Connecting, cx: &mut App) -> Result<()> {
    cx.set_global(Checked {
        account: connecting.account.clone(),
        access: connecting.access.clone(),
    });
    if connecting.take_over(cx.store())? {
        crate::mail::mail(cx).update(cx, |mail, _| mail.forget_undo());
        crate::dock::refresh(cx);
        crate::root::start_over_in_main_window(cx);
    }
    Ok(())
}

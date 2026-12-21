//! The account the database syncs with, as Settings' Account sets it (`settings_page.rs`): the
//! JMAP server, the username, and an API token, kept in the Keychain (service "Waterway: SERVER",
//! account USERNAME), never in a file. `WATERWAY_JMAP_SERVER`, `WATERWAY_JMAP_USER` and
//! `WATERWAY_JMAP_TOKEN` override them, for the tests (`Overrides`): Settings shows what they
//! give and doesn't let it be changed.
//!
//! My own database's server and username are in a file of mine too (`config.rs`), which wins
//! over the database's as the environment does, and which Connect writes.
//!
//! Connecting checks the token with the server first (`check`), then saves it, stops the sync
//! (`sync::stop`) and starts it again with the account. A database with mail of its own (the
//! sample's, a file's, another account's) has it replaced (`Store::replace_account`), once the
//! question over the page is answered (`Connecting::replaces`, `confirm::Words::replace_mail`):
//! the main window starts over then, on Settings, and the others close.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context as _, Result};
use gpui::{App, Global, Task};

use crate::LogErr as _;
use crate::jmap::Access;
use crate::store::{MailHere, Store, SyncAccount};

/// What the environment says of the account, each read once as the app starts: they win over
/// what Settings has, which shows them and doesn't let them be changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    /// `WATERWAY_JMAP_SERVER`.
    pub server: Option<String>,
    /// `WATERWAY_JMAP_USER`.
    pub user: Option<String>,
    /// `WATERWAY_JMAP_TOKEN`: signs in instead of the Keychain's.
    pub token: Option<String>,
}

impl Global for Overrides {}

static NONE: Overrides = Overrides {
    server: None,
    user: None,
    token: None,
};

impl Overrides {
    pub fn from_env() -> Self {
        let var = |name: &str| {
            let value = std::env::var(name).ok()?;
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        Self {
            server: var("WATERWAY_JMAP_SERVER"),
            user: var("WATERWAY_JMAP_USER"),
            token: var("WATERWAY_JMAP_TOKEN"),
        }
    }

    /// The account they name: the server and the user, together.
    pub fn account(&self) -> Option<SyncAccount> {
        Some(SyncAccount::new(self.server.as_ref()?, self.user.as_ref()?))
    }
}

/// The app's (none without the global: off screen, until a test gives some).
pub fn overrides(cx: &App) -> &Overrides {
    cx.try_global::<Overrides>().unwrap_or(&NONE)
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
    let stored = cx.global::<Store>().sync_account()?;
    Ok(match named(cx) {
        Some((named, _)) => stored.filter(|stored| *stored == named),
        None => stored,
    })
}

// MARK: The Keychain

/// The Keychain's code for an item that isn't there.
const NOT_FOUND: i32 = -25300;

/// Off screen, the Keychain is this: the tests never touch the Mac's.
static OFF_SCREEN: LazyLock<Mutex<HashMap<(String, String), String>>> =
    LazyLock::new(Default::default);

/// Where `account`'s token is: the service, as `script/stalwart` and README.md have it too.
fn service(account: &SyncAccount) -> String {
    format!("Waterway: {}", account.server)
}

/// The token kept for `account`, if there is one.
fn saved_token(account: &SyncAccount) -> Result<Option<String>> {
    if crate::off_screen() {
        let saved = OFF_SCREEN.lock().unwrap();
        return Ok(saved
            .get(&(service(account), account.username.clone()))
            .cloned());
    }
    let service = service(account);
    match security_framework::passwords::get_generic_password(&service, &account.username) {
        Ok(bytes) => Ok(Some(
            String::from_utf8(bytes).context("the token in the Keychain isn't text")?,
        )),
        Err(error) if error.code() == NOT_FOUND => Ok(None),
        Err(error) => Err(error).with_context(|| format!("read the Keychain's \"{service}\"")),
    }
}

/// Keeps `token` for `account`, in place of one there.
fn save_token(account: &SyncAccount, token: &str) -> Result<()> {
    if crate::off_screen() {
        let key = (service(account), account.username.clone());
        OFF_SCREEN.lock().unwrap().insert(key, token.to_string());
    } else {
        let service = service(account);
        security_framework::passwords::set_generic_password(
            &service,
            &account.username,
            token.as_bytes(),
        )
        .with_context(|| format!("save the token in the Keychain (\"{service}\")"))?;
    }
    log::info!("saved the token for {} in the Keychain", account.username);
    Ok(())
}

/// The token to sign in to `account` with: the environment's, or the Keychain's.
pub fn token(account: &SyncAccount, cx: &App) -> Result<String> {
    token_for(account, overrides(cx))
}

/// The token to sign in to `account` with, `overrides`' or the Keychain's: the app's, and
/// `--import`'s, which has no window.
pub fn token_for(account: &SyncAccount, overrides: &Overrides) -> Result<String> {
    if let Some(token) = &overrides.token {
        return Ok(token.clone());
    }
    saved_token(account)?.with_context(|| {
        format!(
            "No token in the Keychain for {}: paste one here",
            account.username
        )
    })
}

// MARK: Connecting

/// Signs in to `server` with `token`, as the sync does: what the token may do there (its
/// session's username, whether it can send, whether it's read-only), or why not
/// (`jmap::Unauthorized`, the token refused; `jmap::NoMail`, it can't read mail). It waits for
/// the network: off the main thread. Off screen, the tests' server answers
/// (`ui_tests::check_account`).
pub fn check(server: &str, token: &str) -> Result<Access> {
    #[cfg(feature = "ui-tests")]
    if crate::off_screen() {
        return crate::ui_tests::check_account(server, token);
    }
    let client = crate::jmap::Client::connect(server, token)?;
    Ok(client.access())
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

/// What Settings says of a token that can't do all it should, and what to make instead: one that
/// can't change the account (read-only), or can't send. None for one that can.
pub fn limits(access: &Access) -> Option<&'static str> {
    if access.read_only {
        Some(
            "This token is read-only: nothing done here reaches the server, and nothing \
             written here is sent. Make one without read-only access, with Email and Email \
             submission.",
        )
    } else if !access.can_send && !access.can_contacts {
        Some(
            "This token can't send mail or reach your contacts: what's written here stays in \
             Sent, not sent, and who you approve isn't in your address book. Make one with \
             Email submission and Contacts too.",
        )
    } else if !access.can_send {
        Some(
            "This token can't send mail: what's written here stays in Sent, not sent. Make \
             one with Email submission too.",
        )
    } else if !access.can_contacts {
        Some(
            "This token can't reach your contacts: who you approve isn't in your address \
             book, so its spam filter and your phone don't know them. Make one with Contacts \
             too.",
        )
    } else {
        None
    }
}

/// Connecting `account`, its token checked with the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connecting {
    pub account: SyncAccount,
    /// The token typed, to keep in the Keychain (none: the one there, or the environment's).
    pub token: Option<String>,
    /// What the server said the token may do (`check`).
    pub access: Access,
    /// The account the database syncs with now, if another.
    pub previous: Option<SyncAccount>,
    /// What's here that `account`'s mail replaces, asked about first: none for the account it
    /// syncs with already, or a new database.
    pub replaces: Option<MailHere>,
}

impl Connecting {
    pub fn new(
        store: &Store,
        account: SyncAccount,
        token: Option<String>,
        access: Access,
    ) -> Result<Self> {
        let stored = store.sync_account()?;
        let here = store.mail_here()?;
        let replaces = match &stored {
            Some(stored) if *stored == account => None,
            None if here.is_empty() => None,
            _ => Some(here),
        };
        Ok(Self {
            previous: stored.filter(|stored| *stored != account),
            account,
            token,
            access,
            replaces,
        })
    }
}

/// Connects: keeps the token in the Keychain (failing there, nothing else happens), stops the
/// sync, and once it has stopped makes the database sync with the account, its mail replaced if
/// it must be (`Connecting::replaces`, asked already), and starts the sync again: the account's,
/// or the one there was if that failed. The task is done then.
pub fn connect(connecting: Connecting, cx: &mut App) -> Task<Result<()>> {
    if let Some(token) = &connecting.token
        && let Err(error) = save_token(&connecting.account, token)
    {
        return Task::ready(Err(error));
    }
    // My own database's account, in my file (`config.rs`): written first, so a file that can't
    // be leaves everything as it was.
    if let Some(file) = cx.try_global::<crate::config::ConfigFile>().cloned() {
        if let Some(error) = &file.error {
            return Task::ready(Err(anyhow::anyhow!(
                "{} can't be read, so it isn't written over: {error}",
                file.path.display()
            )));
        }
        if let Err(error) = crate::config::write(&file.path, &connecting.account) {
            return Task::ready(Err(error));
        }
        cx.set_global(crate::config::ConfigFile {
            account: Some(connecting.account.clone()),
            ..file
        });
    }
    let stopped = crate::sync::stop(cx);
    cx.spawn(async move |cx| {
        stopped.await;
        cx.update(|cx| {
            let result = take_over(&connecting, cx);
            if let Some(path) = cx.global::<Store>().path().map(|path| path.to_path_buf()) {
                crate::sync::start(path, cx);
            }
            cx.refresh_windows();
            result
        })
    })
}

/// The database syncs with `connecting`'s account from now on, the sync stopped.
fn take_over(connecting: &Connecting, cx: &mut App) -> Result<()> {
    let account = &connecting.account;
    cx.set_global(Checked {
        account: account.clone(),
        access: connecting.access.clone(),
    });
    let store = cx.global::<Store>();
    let Some(here) = connecting.replaces else {
        if store.sync_account()?.is_none() {
            store.set_sync_account(account)?;
        }
        log::info!("connected to {} as {}", account.server, account.username);
        // What the last token couldn't do (a message it couldn't send), this one may: now, not
        // when it was to be tried again.
        let due = store.retry_now()?;
        if due > 0 {
            let changes = if due == 1 {
                "change put off is"
            } else {
                "changes put off are"
            };
            log::info!("{due} {changes} due now, for the new token");
        }
        return Ok(());
    };
    store.replace_account(account)?;
    // What was downloaded of the mail that went.
    let attachments = store.attachments_dir();
    if attachments.exists() {
        let removed = std::fs::remove_dir_all(&attachments);
        removed.log_err(format_args!("remove {}", attachments.display()));
    }
    log::info!(
        "replaced {} messages and {} contacts with {}'s mail",
        here.messages,
        here.contacts,
        account.username
    );
    log::info!("connected to {} as {}", account.server, account.username);
    crate::mail::mail(cx).update(cx, |mail, _| mail.forget_undo());
    crate::dock::refresh(cx);
    crate::root::start_over_in_main_window(cx);
    Ok(())
}

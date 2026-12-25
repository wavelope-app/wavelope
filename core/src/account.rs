//! The account the database syncs with, as Settings' Account sets it: the JMAP server, the
//! username, and an API token, kept in the Keychain (service "Wavelope: SERVER", account
//! USERNAME), never in a file. `WAVELOPE_JMAP_SERVER`, `WAVELOPE_JMAP_USER` and
//! `WAVELOPE_JMAP_TOKEN` override them, for the tests (`Overrides`): Settings shows what they
//! give and doesn't let it be changed.
//!
//! My own database's server and username are in a file of mine too (`config.rs`), which wins
//! over the database's as the environment does, and which Connect writes.
//!
//! Connecting checks the token with the server first (`check`), then saves it (`save_token`),
//! stops the sync and starts it again with the account (`Connecting::take_over`). A database with
//! mail of its own (the sample's, a file's, another account's) has it replaced
//! (`Store::replace_account`), once the question about it is answered (`Connecting::replaces`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context as _, Result};

use crate::LogErr as _;
use crate::jmap::Access;
use crate::store::{MailHere, Store, SyncAccount};

/// What the environment says of the account, each read once as the app starts: they win over
/// what Settings has, which shows them and doesn't let them be changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    /// `WAVELOPE_JMAP_SERVER`.
    pub server: Option<String>,
    /// `WAVELOPE_JMAP_USER`.
    pub user: Option<String>,
    /// `WAVELOPE_JMAP_TOKEN`: signs in instead of the Keychain's.
    pub token: Option<String>,
}

impl Overrides {
    pub fn from_env() -> Self {
        let var = |name: &str| {
            let value = std::env::var(name).ok()?;
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        Self {
            server: var("WAVELOPE_JMAP_SERVER"),
            user: var("WAVELOPE_JMAP_USER"),
            token: var("WAVELOPE_JMAP_TOKEN"),
        }
    }

    /// The account they name: the server and the user, together.
    pub fn account(&self) -> Option<SyncAccount> {
        Some(SyncAccount::new(self.server.as_ref()?, self.user.as_ref()?))
    }
}

// MARK: The Keychain

/// The Keychain's code for an item that isn't there.
const NOT_FOUND: i32 = -25300;

/// Off screen, the Keychain is this: the tests never touch the Mac's.
static OFF_SCREEN: LazyLock<Mutex<HashMap<(String, String), String>>> =
    LazyLock::new(Default::default);

/// Where `account`'s token is: the service, as `script/stalwart` and doc/guide.md have it too.
fn service(account: &SyncAccount) -> String {
    format!("Wavelope: {}", account.server)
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
pub fn save_token(account: &SyncAccount, token: &str) -> Result<()> {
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
/// the network: off the main thread.
pub fn check(server: &str, token: &str) -> Result<Access> {
    let client = crate::jmap::Client::connect(server, token)?;
    Ok(client.access())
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

    /// The database syncs with the account from now on, the sync stopped: its mail here replaced
    /// if it must be (`replaces`, asked already). Whether it was: what the front end shows, and
    /// what ⌘Z would undo, is gone then.
    pub fn take_over(&self, store: &Store) -> Result<bool> {
        let account = &self.account;
        let Some(here) = self.replaces else {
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
            return Ok(false);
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
        Ok(true)
    }
}

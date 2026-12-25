//! The sync (`wavelope_core::sync`) in the app: started with the database's account, what it says
//! drained on the main thread (a `MailEvent::Changed` for each batch, its status for Settings), and
//! woken after anything done here.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Global, Subscription, Task};

use crate::jmap::Client;
use crate::store::SyncAccount;
use wavelope_core::sync as core;
pub use wavelope_core::sync::{Event, MAX_ATTACHMENTS, MAX_UPLOAD, Status, import_mbox};

/// The app's hold on the sync: a gpui global.
struct Sync {
    account: SyncAccount,
    status: Status,
    running: core::Running,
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
    let (token, status) = match crate::account::token(&account, cx) {
        Ok(token) => (Some(token), Status::Connecting),
        Err(error) => {
            log::warn!("sync: {error:#}");
            (None, Status::SignIn(format!("{error:#}")))
        }
    };
    let (running, heard) = core::start(path, account.clone(), token);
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
        account,
        status,
        running,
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

/// Stops the sync, if it's running (`core::Running::stop`). The task is done once its thread is,
/// and nothing of it writes to the database then.
pub fn stop(cx: &mut App) -> Task<()> {
    if !cx.has_global::<Sync>() {
        return Task::ready(());
    }
    let sync = cx.remove_global::<Sync>();
    let stopped = sync.running.stop();
    log::info!("sync: stopping for {}", sync.account.username);
    cx.background_spawn(async move { stopped() })
}

/// Where the sync is, for Settings: none without one.
pub fn status(cx: &App) -> Option<(&SyncAccount, &Status)> {
    cx.try_global::<Sync>()
        .map(|sync| (&sync.account, &sync.status))
}

/// Wakes the sync: something was done here.
pub fn poke(cx: &App) {
    if let Some(sync) = cx.try_global::<Sync>() {
        sync.running.poke();
    }
}

/// The connected session, for a download (`None` before it has connected, or without an
/// account).
pub fn client(cx: &App) -> Option<Arc<Client>> {
    cx.try_global::<Sync>()?.running.client()
}

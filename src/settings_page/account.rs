//! Settings' Account: the JMAP server, the username and an API token (`secret_field.rs`, kept in
//! the Keychain), and how the sync is doing. Connect checks the token with the server first
//! (`account::check`); a database with mail of its own has it replaced by the account's, asked
//! first, over the page (Root's, `SettingsEvent::Replace`). What the environment gives
//! (`account::Overrides`) is shown, and can't be changed here.

use anyhow::Context as _;
use gpui::{AnyElement, App, ClickEvent, Context, div, prelude::*, px};

use super::{SettingsEvent, SettingsPage, field_box, panel};
use crate::account::{self, Connecting};
use crate::debug_log;
use crate::layout;
use crate::store::{Store, SyncAccount};
use crate::text_field;
use crate::theme::{Theme, ui_px};
use crate::ui::{self, ButtonKind};

/// Fastmail's: a new account's server, to start from.
pub(super) const FASTMAIL: &str = "https://api.fastmail.com";

/// Where connecting has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Idle,
    /// The server is checking the token.
    Checking,
    /// The sync stopping, and starting with the account.
    Connecting,
}

/// There's no token to check, neither typed nor kept, nor the environment's.
#[derive(Debug)]
struct NoToken;

impl std::fmt::Display for NoToken {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "no token to sign in with")
    }
}

impl SettingsPage {
    /// The account as it's typed, or as the environment gives it.
    fn typed_account(&self, cx: &App) -> SyncAccount {
        let overrides = account::overrides(cx);
        let server =
            (overrides.server.clone()).unwrap_or_else(|| self.server.read(cx).text().to_string());
        let user =
            (overrides.user.clone()).unwrap_or_else(|| self.user.read(cx).text().to_string());
        SyncAccount::new(&server, &user)
    }

    /// Whether Connect has something to do: another account than the one it syncs with, or a
    /// token typed.
    fn can_connect(&self, cx: &App) -> bool {
        if self.progress != Progress::Idle {
            return false;
        }
        let syncing = account::syncs_with(cx).ok().flatten();
        syncing.as_ref() != Some(&self.typed_account(cx)) || !self.token.read(cx).text().is_empty()
    }

    /// Connect (or Return in one of its fields): checks the token with the server, then connects
    /// (`account::connect`), or has Root ask first if the account's mail replaces what's here.
    fn connect(&mut self, cx: &mut Context<Self>) {
        if !self.can_connect(cx) {
            return;
        }
        let account = self.typed_account(cx);
        if let Err(error) = self.check_typed(&account) {
            self.account_error = Some(error.into());
            cx.notify();
            return;
        }
        let overrides = account::overrides(cx).clone();
        let typed = self.token.read(cx).text().trim().to_string();
        // The token typed, to keep; or the environment's, or one kept for that account.
        let save = (overrides.token.is_none() && !typed.is_empty()).then_some(typed);
        log::info!(
            "checking the token for {} at {}",
            account.username,
            account.server
        );
        self.progress = Progress::Checking;
        self.account_error = None;
        let (trying, typed) = (account.clone(), save.clone());
        // The Keychain off the main thread too: it may stop to ask me first.
        let checked = cx.background_spawn(async move {
            let token = match typed {
                Some(token) => token,
                None => account::token_for(&trying, &overrides).context(NoToken)?,
            };
            account::check(&trying.server, &token)
        });
        self._connecting = Some(cx.spawn(async move |this, cx| {
            let result = checked.await;
            this.update(cx, |this, cx| this.checked(account, save, result, cx))
                .ok();
        }));
        cx.notify();
    }

    /// What's wrong with the account typed, before the server's asked.
    fn check_typed(&self, account: &SyncAccount) -> Result<(), String> {
        if account.server.is_empty() {
            return Err(format!(
                "Type the server's address: {FASTMAIL} for Fastmail."
            ));
        }
        if let Err(error) = crate::jmap::validate_server(&account.server) {
            return Err(format!("That server's address won't do: {error:#}."));
        }
        if account.username.is_empty() {
            return Err("Type the username: your address at Fastmail.".to_string());
        }
        Ok(())
    }

    /// The server answered: connects, or asks first, or says why not.
    fn checked(
        &mut self,
        account: SyncAccount,
        save: Option<String>,
        result: anyhow::Result<crate::jmap::Access>,
        cx: &mut Context<Self>,
    ) {
        self.progress = Progress::Idle;
        let access = match result {
            Ok(access) => access,
            Err(error) if error.is::<NoToken>() => {
                log::warn!("{error:#}");
                self.account_error = Some(
                    "Paste an API token: Fastmail makes them under Settings → Privacy & Security."
                        .into(),
                );
                cx.notify();
                return;
            }
            Err(error) => {
                log::warn!(
                    "the server didn't take the token for {}: {error:#}",
                    account.username
                );
                self.account_error = Some(if error.is::<crate::jmap::Unauthorized>() {
                    "The server refused the token.".into()
                } else if error.is::<crate::jmap::NoMail>() {
                    "This token can't read mail: make one with Email access.".into()
                } else {
                    format!("Couldn't reach the server: {error:#}.").into()
                });
                cx.notify();
                return;
            }
        };
        log::info!("the server took the token for {}", account.username);
        if access.read_only {
            log::warn!("the token for {} is read-only", account.username);
        } else if !access.can_send {
            log::warn!("the token for {} can't send mail", account.username);
        }
        let connecting = match Connecting::new(cx.global::<Store>(), account, save, access) {
            Ok(connecting) => connecting,
            Err(error) => {
                log::error!("failed to read what's here: {error:#}");
                self.failed(&error, cx);
                return;
            }
        };
        if connecting.replaces.is_some() {
            cx.emit(SettingsEvent::Replace(connecting));
            cx.notify();
            return;
        }
        self.progress = Progress::Connecting;
        let connected = account::connect(connecting, cx);
        self._connecting = Some(cx.spawn(async move |this, cx| {
            let result = connected.await;
            this.update(cx, |this, cx| {
                this.progress = Progress::Idle;
                match result {
                    Ok(()) => this.connected(cx),
                    Err(error) => this.failed(&error, cx),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Connected: the token typed is in the Keychain now.
    fn connected(&mut self, cx: &mut Context<Self>) {
        self.token.update(cx, |token, cx| {
            token.clear(cx);
            token.set_placeholder(token_placeholder(true), cx);
        });
    }

    /// Connecting failed (the Keychain, the database): why.
    pub fn failed(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        self.progress = Progress::Idle;
        self.account_error = Some(format!("Couldn't connect: {error:#}").into());
        cx.notify();
    }

    /// What the account's status line says: how connecting or the sync is doing, or why it
    /// doesn't sync.
    fn status_line(&self, cx: &App) -> String {
        match self.progress {
            Progress::Checking => return "Checking the token with the server…".to_string(),
            Progress::Connecting => return "Connecting…".to_string(),
            Progress::Idle => {}
        }
        if let Some((_, status)) = crate::sync::status(cx) {
            let mut line = status.describe();
            let store = cx.global::<Store>();
            let waiting = store.changes_to_send().unwrap_or_default();
            if waiting > 0 {
                let changes = if waiting == 1 { "change" } else { "changes" };
                line.push_str(&format!(" · {waiting} {changes} to send"));
            }
            // Mail written here the server refused (or a token that can't send): each says why
            // beside its sheet.
            let refused = store.refused_sends().unwrap_or_default();
            if refused > 0 {
                let messages = if refused == 1 { "message" } else { "messages" };
                line.push_str(&format!(" · {refused} {messages} not sent"));
            }
            // My file changed since the sync started: it waits for Connect.
            let stored = store.sync_account().ok().flatten();
            if let Some((named, by)) = account::named(cx)
                && stored.is_some_and(|stored| stored != named)
            {
                line.push_str(&format!(
                    " · {by} names {} at {}: Connect replaces this Mac's mail with that account's",
                    named.username, named.server
                ));
            }
            if let Some(error) = config_error(cx) {
                line.push_str(&format!(" · {error}"));
            }
            return line;
        }
        let stored = cx.global::<Store>().sync_account().ok().flatten();
        let mut line = match (stored, account::named(cx)) {
            (Some(stored), Some((named, by))) if stored != named => format!(
                "Not syncing: this Mac's mail is {}'s at {}, not the account {by} names. \
                 Connect replaces it.",
                stored.username, stored.server
            ),
            (Some(_), _) => "Not syncing.".to_string(),
            (None, _) => "Not connected: this mail is only on this Mac.".to_string(),
        };
        if let Some(error) = config_error(cx) {
            line.push_str(&format!(" · {error}"));
        }
        line
    }

    /// The account's fields, its status and Connect, in a box.
    pub(super) fn render_account(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let overrides = account::overrides(cx).clone();
        let can_connect = self.can_connect(cx);
        let error = self.account_error.clone();
        let server = match &overrides.server {
            Some(server) => given(server.clone(), "WATERWAY_JMAP_SERVER", theme),
            None => field_box(self.server.clone().into_any_element(), theme),
        };
        let user = match &overrides.user {
            Some(user) => given(user.clone(), "WATERWAY_JMAP_USER", theme),
            None => field_box(self.user.clone().into_any_element(), theme),
        };
        let token = match &overrides.token {
            // As many dots whatever it is.
            Some(_) => given("•".repeat(12), "WATERWAY_JMAP_TOKEN", theme),
            None => field_box(self.token.clone().into_any_element(), theme),
        };
        let line = self.status_line(cx);
        if line != self.status {
            debug_log(format_args!("settings: {line}"));
            self.status = line.clone();
        }
        let status = div()
            .flex_1()
            .min_w_0()
            .text_size(ui_px(13.))
            .line_height(ui_px(18.))
            .map(|this| match error.clone() {
                Some(error) => this.text_color(theme.danger).child(error),
                None => this.text_color(theme.secondary_text).child(line),
            });
        // What the token can't do, and what to make instead: under the status, on its own line.
        let access = account::access(cx);
        let limits = access.as_ref().and_then(account::limits);
        let said = access.as_ref().map(|access| match access {
            _ if access.read_only => "is read-only",
            _ if !access.can_send => "can't send mail",
            _ if !access.can_contacts => "can't reach contacts",
            _ => "may do it all",
        });
        if said != self.said {
            self.said = said;
            if let Some(said) = said {
                debug_log(format_args!("settings: the token {said}"));
            }
        }
        let limits = limits.map(|limits| {
            div()
                .mt(px(2.))
                .text_size(ui_px(13.))
                .line_height(ui_px(18.))
                .child(limits)
        });
        let connect = can_connect.then(|| {
            ui::key_button("connect", "Connect", "↩", ButtonKind::Primary, theme)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.connect(cx)))
                .child(layout::logged("connect button"))
                .child(crate::confirm::mark(crate::confirm::About::Button(
                    "connect",
                )))
        });
        panel(theme)
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(12.))
            .py(px(12.))
            // Return in any of its fields connects.
            .on_action(cx.listener(|this, _: &text_field::Newline, _, cx| this.connect(cx)))
            .child(row(
                "Server",
                server.child(layout::logged("server field")),
                theme,
            ))
            .child(row(
                "Username",
                user.child(layout::logged("user field")),
                theme,
            ))
            .child(row(
                "API token",
                token.child(layout::logged("token field")),
                theme,
            ))
            .child(
                div()
                    .mt(px(4.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(theme.separator)
                    .child(
                        // As tall as Connect, there or not.
                        div()
                            .flex()
                            .items_center()
                            .gap(px(16.))
                            .min_h(ui_px(34.))
                            .child(status)
                            .children(connect),
                    )
                    .children(limits),
            )
            .into_any_element()
    }
}

/// Why my file (`config.rs`) isn't gone by, if it can't be read.
fn config_error(cx: &App) -> Option<String> {
    let file = cx.try_global::<crate::config::ConfigFile>()?;
    let error = file.error.as_ref()?;
    Some(format!("{} isn't used: {error}", file.path.display()))
}

/// What the token field says while it's empty: a token's kept already, or one's wanted.
pub(super) fn token_placeholder(kept: bool) -> &'static str {
    if kept {
        "Saved in the Keychain: paste another to replace it"
    } else {
        "Paste the account's API token"
    }
}

/// One of the account's fields, its label before it.
fn row(label: &'static str, field: gpui::Div, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_none()
                .w(px(92.))
                .text_size(ui_px(14.))
                .text_color(theme.secondary_text)
                .child(label),
        )
        .child(field)
}

/// What the environment gives (`variable`), in a box like a field's that can't be typed in:
/// grayed, and saying where it's from.
fn given(value: String, variable: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.separator)
        .bg(theme.background)
        .text_size(ui_px(14.))
        .line_height(ui_px(20.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.secondary_text)
                .child(value),
        )
        .child(
            div()
                .flex_none()
                .text_size(ui_px(11.))
                .text_color(theme.placeholder)
                .child(variable),
        )
}

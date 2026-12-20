//! Settings (⌘,), under its name as a list is, its line turquoise: the account the mail syncs
//! with, the language rules that pick a message's language from its recipient, and whether
//! Slovak words get their diacritics as they're typed. Who mail is sent as, and my signatures, are
//! on my card, under Me in Contacts (`Contact::me`).
//!
//! Account: the JMAP server, the username and an API token (`secret_field.rs`, kept in the
//! Keychain), and how the sync is doing. Connect checks the token with the server first
//! (`account::check`); a database with mail of its own has it replaced by the account's, asked
//! first, over the page (Root's, `SettingsEvent::Replace`). What the environment gives
//! (`account::Overrides`) is shown, and can't be changed here.

use std::time::Instant;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, ScrollHandle, SharedString, Subscription,
    Task, Window, actions, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::account::{self, Connecting};
use crate::debug_log;
use crate::languages::{self, Rule};
use crate::layout::{self, Layout};
use crate::mail_list;
use crate::secret_field::{SecretField, SecretFieldEvent};
use crate::spelling::{self, Language};
use crate::store::cards::news_rule;
use crate::store::{Store, SyncAccount};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

actions!(settings, [NextField, PreviousField]);

pub fn bind_keys(cx: &mut App) {
    // In a field (its own Tab and ⇧Tab, a list's level, pass them on) and on the page.
    let context = Some("Settings");
    cx.bind_keys([
        KeyBinding::new("tab", NextField, context),
        KeyBinding::new("shift-tab", PreviousField, context),
    ]);
}

/// Fastmail's: a new account's server, to start from.
const FASTMAIL: &str = "https://api.fastmail.com";

/// Connecting an account in Settings (`account::Connecting`), its mail replacing what's here:
/// Root asks first.
pub enum SettingsEvent {
    Replace(Connecting),
}

/// Where connecting has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    Idle,
    /// The server is checking the token.
    Checking,
    /// The sync stopping, and starting with the account.
    Connecting,
}

pub struct SettingsPage {
    /// Account: the server and username typed (what the environment gives, if it does, shown
    /// instead), and the token.
    server: Entity<TextField>,
    user: Entity<TextField>,
    token: Entity<SecretField>,
    progress: Progress,
    account_error: Option<SharedString>,
    /// What it says of the token the account syncs with, as it was logged last (for the tests).
    said: Option<&'static str>,
    /// The account's status line, as it was logged last (for the tests).
    status: String,
    /// What it says of the address book, as it was logged last (for the tests).
    contacts_said: Option<&'static str>,
    /// The News rule was copied.
    rule_copied: bool,
    /// The check with the server, or connecting.
    _connecting: Option<Task<()>>,
    rules: Vec<Rule>,
    new_pattern: Entity<TextField>,
    new_language: Language,
    error: Option<SharedString>,
    /// When it opened: the line under its name is drawn in from then.
    title_shown: Option<Instant>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let store = cx.global::<Store>();
        let rules = store.language_rules().unwrap_or_default();
        let stored = store.sync_account().log_err("read the account").flatten();

        let new_pattern =
            cx.new(|cx| TextField::new("jana@example.sk, example.com or .sk", window, cx));
        let server = cx.new(|cx| {
            let mut field = TextField::new(FASTMAIL, window, cx);
            let text = stored.as_ref().map_or(FASTMAIL, |account| &account.server);
            field.set_text(text, text.len(), cx);
            field
        });
        let user = cx.new(|cx| {
            let mut field = TextField::new("you@fastmail.com", window, cx);
            if let Some(account) = &stored {
                field.set_text(&account.username, account.username.len(), cx);
            }
            field
        });
        let token = cx.new(|cx| SecretField::new(token_placeholder(stored.is_some()), window, cx));
        let typed = |this: &mut Self, cx: &mut Context<Self>| {
            this.account_error = None;
            cx.notify();
        };
        let subscriptions = vec![
            cx.subscribe(&new_pattern, |this, _, event, cx| {
                if let TextFieldEvent::Changed = event {
                    this.error = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&server, move |this, _, event, cx| {
                if let TextFieldEvent::Changed = event {
                    typed(this, cx);
                }
            }),
            cx.subscribe(&user, move |this, _, event, cx| {
                if let TextFieldEvent::Changed = event {
                    typed(this, cx);
                }
            }),
            cx.subscribe(&token, move |this, _, event, cx| match event {
                SecretFieldEvent::Changed => typed(this, cx),
            }),
        ];

        let overrides = account::overrides(cx);
        let given: Vec<&str> = [
            ("server", overrides.server.is_some()),
            ("user", overrides.user.is_some()),
            ("token", overrides.token.is_some()),
        ]
        .into_iter()
        .filter_map(|(what, given)| given.then_some(what))
        .collect();
        if !given.is_empty() {
            log::info!("the environment gives the account's {}", given.join(", "));
        }

        Self {
            server,
            user,
            token,
            progress: Progress::Idle,
            account_error: None,
            said: None,
            status: String::new(),
            contacts_said: None,
            rule_copied: false,
            _connecting: None,
            rules,
            new_pattern,
            new_language: Language::Slovak,
            error: None,
            title_shown: Some(crate::now(cx)),
            scroll,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    // MARK: Account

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
        let typed = self.token.read(cx).text().trim().to_string();
        let overridden = account::overrides(cx).token.is_some();
        // The token to try: the environment's, the one typed, or one kept for that account.
        let (token, save) = if overridden {
            (account::token(&account, cx).ok(), None)
        } else if !typed.is_empty() {
            (Some(typed.clone()), Some(typed))
        } else {
            (account::token(&account, cx).ok(), None)
        };
        let Some(token) = token else {
            self.account_error = Some(
                "Paste an API token: Fastmail makes them under Settings → Privacy & Security."
                    .into(),
            );
            cx.notify();
            return;
        };
        log::info!(
            "checking the token for {} at {}",
            account.username,
            account.server
        );
        self.progress = Progress::Checking;
        self.account_error = None;
        let server = account.server.clone();
        let checked = cx.background_spawn(async move { account::check(&server, &token) });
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
        let connecting = Connecting::new(cx.global::<Store>(), account, save, access);
        let Some(connecting) = connecting.log_err("read what's here") else {
            return;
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
            let waiting = store.pending_count().unwrap_or_default();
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
            return line;
        }
        let stored = cx.global::<Store>().sync_account().ok().flatten();
        match (stored, account::overrides(cx).account()) {
            (Some(stored), Some(_)) => format!(
                "Not syncing: this Mac's mail is {}'s at {}, not the account the \
                 environment names. Connect replaces it.",
                stored.username, stored.server
            ),
            (Some(_), None) => "Not syncing.".to_string(),
            (None, _) => "Not connected: this mail is only on this Mac.".to_string(),
        }
    }

    /// The account's fields, its status and Connect, in a box.
    fn render_account(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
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
                .child(logged("connect button"))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(12.))
            .py(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
            // Return in any of its fields connects.
            .on_action(cx.listener(|this, _: &text_field::Newline, _, cx| this.connect(cx)))
            .child(row("Server", server.child(logged("server field")), theme))
            .child(row("Username", user.child(logged("user field")), theme))
            .child(row("API token", token.child(logged("token field")), theme))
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

    // MARK: Contacts

    /// The operator's answer: whether Waterway keeps approved contacts in the address book
    /// (`store/cards.rs`). The sync looks at once.
    fn answer_cards(&mut self, wanted: bool, cx: &mut Context<Self>) {
        if cx
            .global::<Store>()
            .set_cards_wanted(wanted)
            .log_err("keep the answer about the address book")
            .is_none()
        {
            return;
        }
        log::info!(
            "the address book: {}",
            if wanted {
                "approved contacts kept there"
            } else {
                "not written"
            }
        );
        crate::sync::look(cx);
        cx.notify();
    }

    fn copy_rule(&mut self, cx: &mut Context<Self>) {
        if !crate::off_screen() {
            cx.write_to_clipboard(ClipboardItem::new_string(news_rule()));
        }
        debug_log(format_args!("copied the News rule"));
        self.rule_copied = true;
        cx.notify();
    }

    /// The address book, when the account's token reaches it: asked once whether Waterway may
    /// keep approved contacts there, and once it does, the rule that files the News group's mail
    /// to paste in Fastmail. None otherwise (the account's box says what the token can't do).
    fn render_contacts(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let access = account::access(cx)?;
        if !access.can_contacts || access.read_only {
            return None;
        }
        let wanted = cx.global::<Store>().cards_wanted().ok().flatten();
        let said = match wanted {
            None => "asks",
            Some(true) => "kept there",
            Some(false) => "not written",
        };
        if self.contacts_said != Some(said) {
            self.contacts_said = Some(said);
            debug_log(format_args!("settings: the address book {said}"));
        }
        let text = |text: &'static str| {
            div()
                .text_size(ui_px(14.))
                .line_height(ui_px(20.))
                .child(text)
        };
        let keep = ui::text_button("keep cards", "Keep them there", ButtonKind::Primary, theme)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.answer_cards(true, cx)))
            .child(logged("keep cards button"));
        let body = match wanted {
            None => div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(text(
                    "Waterway can keep the people you approve, and you, on cards in your \
                     address book, and those in the news in a group, News. It changes only the \
                     cards it makes, and deletes one when you stop approving its person.",
                ))
                .child(
                    div().flex().gap(px(8.)).child(keep).child(
                        ui::text_button("no cards", "Not now", ButtonKind::Plain, theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.answer_cards(false, cx)
                            }))
                            .child(logged("no cards button")),
                    ),
                ),
            Some(false) => div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    text("The people you approve aren't in your address book.")
                        .flex_1()
                        .text_color(theme.secondary_text),
                )
                .child(keep),
            Some(true) => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(text(
                    "The people you approve, and you, are in your address book, and those in \
                     the news in its group, News. For their mail to go to News while this Mac \
                     is off, add this rule in Fastmail, under Settings → Filters & Rules → Edit \
                     custom Sieve code:",
                ))
                .child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(theme.separator)
                        .bg(theme.sheet)
                        .font_family(theme::MONO)
                        .text_size(ui_px(12.))
                        .line_height(ui_px(17.))
                        .children(news_rule().lines().map(|line| {
                            div()
                                .whitespace_nowrap()
                                .child(SharedString::from(line.to_string()))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            ui::text_button("copy rule", "Copy the rule", ButtonKind::Plain, theme)
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.copy_rule(cx)),
                                )
                                .child(logged("copy rule button")),
                        )
                        .children(self.rule_copied.then(|| {
                            div()
                                .text_size(ui_px(13.))
                                .text_color(theme.secondary_text)
                                .child("Copied")
                        })),
                ),
        };
        Some(
            div()
                .px(px(12.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.separator)
                .bg(theme.surface)
                .child(body)
                .into_any_element(),
        )
    }

    /// The fields Tab goes through, in order: the account's that can be typed in, and the
    /// language rule's.
    fn fields(&self, cx: &App) -> Vec<FocusHandle> {
        let overrides = account::overrides(cx);
        let mut fields = Vec::new();
        if overrides.server.is_none() {
            fields.push(self.server.focus_handle(cx));
        }
        if overrides.user.is_none() {
            fields.push(self.user.focus_handle(cx));
        }
        if overrides.token.is_none() {
            fields.push(self.token.focus_handle(cx));
        }
        fields.push(self.new_pattern.focus_handle(cx));
        fields
    }

    /// Tab and ⇧Tab: the next field, or the one before, round; from the page, the first or the
    /// last.
    fn step_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields(cx);
        let at = fields.iter().position(|field| field.is_focused(window));
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % fields.len(),
            (Some(at), false) => (at + fields.len() - 1) % fields.len(),
            (None, true) => 0,
            (None, false) => fields.len() - 1,
        };
        window.focus(&fields[next], cx);
        for (field, name) in [
            (&self.server, "server"),
            (&self.user, "user"),
            (&self.new_pattern, "rule"),
        ] {
            if field.focus_handle(cx) == fields[next] {
                field.update(cx, |field, cx| field.select_all_text(window, cx));
                debug_log(format_args!("settings field: {name}"));
            }
        }
        if self.token.focus_handle(cx) == fields[next] {
            debug_log(format_args!("settings field: token"));
        }
    }

    fn reload_rules(&mut self, cx: &mut Context<Self>) {
        self.rules = cx.global::<Store>().language_rules().unwrap_or_default();
        cx.notify();
    }

    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.new_pattern.read(cx).text().to_string();
        let Some(pattern) = languages::normalize(&typed) else {
            self.error = Some(
                "Type an address (jana@example.sk), a domain (example.com) or a top-level \
                 domain (.sk)."
                    .into(),
            );
            cx.notify();
            return;
        };
        let language = self.new_language;
        if let Err(error) = cx.global::<Store>().set_language_rule(&pattern, language) {
            self.error = Some(format!("Couldn't save it: {error:#}").into());
            cx.notify();
            return;
        }
        log::info!("added language rule {pattern} {}", language.code());
        self.new_pattern
            .update(cx, |field, cx| field.set_text("", 0, cx));
        window.focus(&self.new_pattern.focus_handle(cx), cx);
        self.reload_rules(cx);
    }

    fn set_rule_language(&mut self, pattern: String, language: Language, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let result = store.set_language_rule(&pattern, language);
        result.log_err(format_args!("change the rule for {pattern}"));
        self.reload_rules(cx);
    }

    fn remove_rule(&mut self, pattern: String, cx: &mut Context<Self>) {
        let result = cx.global::<Store>().remove_language_rule(&pattern);
        result.log_err(format_args!("remove the rule for {pattern}"));
        log::info!("removed language rule {pattern}");
        self.reload_rules(cx);
    }

    fn toggle_diacritics(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let on = !spelling::adds_diacritics(cx);
        spelling::set_adds_diacritics(on, cx);
        log::info!("diacritics as you type {}", if on { "on" } else { "off" });
        cx.notify();
    }

    /// Whether Slovak words get their diacritics as they're typed: a row with a switch, a click
    /// anywhere on it turning it on or off.
    fn render_diacritics(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("add-diacritics")
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(Self::toggle_diacritics))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(ui_px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Add diacritics as you type"),
                    )
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .line_height(ui_px(17.))
                            .text_color(theme.secondary_text)
                            .child(
                                "In a Slovak message, a word typed without its diacritics gets \
                                 them when a space, a punctuation mark such as , . ? or Return \
                                 finishes it, or Tab leaves it: napriklad becomes napríklad. \
                                 Only when it's clearly one word: nas could be nás or náš, so it \
                                 stays as it is. ⌘Z takes them off again.",
                            ),
                    ),
            )
            .child(switch(spelling::adds_diacritics(cx), theme))
            .into_any_element()
    }

    fn render_rules(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rules.iter().map(|rule| {
            let pattern = rule.pattern.clone();
            let (for_language, for_remove) = (pattern.clone(), pattern.clone());
            let next = rule.language.next();
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme.separator)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        // An address or a domain, as typed in the field.
                        .child(div().text_size(ui_px(14.)).child(pattern.clone()))
                        .child(
                            div()
                                .text_size(ui_px(12.))
                                .text_color(theme.secondary_text)
                                .child(languages::describe(&pattern)),
                        ),
                )
                .child(
                    language_button(format!("rule-{pattern}"), rule.language, theme).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_rule_language(for_language.clone(), next, cx)
                        }),
                    ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("remove-{pattern}")))
                        .p(px(5.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_rule(for_remove.clone(), cx)
                        }))
                        .child(icon("icons/x.svg", 14., theme.icon)),
                )
        });
        let new_language = self.new_language;
        div()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
            .children(rows)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(8.))
                    // Return in the field adds the rule.
                    .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                        this.add_rule(window, cx)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(ui_px(14.))
                            .line_height(ui_px(20.))
                            .child(self.new_pattern.clone()),
                    )
                    .child(
                        language_button("new-rule-language".into(), new_language, theme).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.new_language = this.new_language.next();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        ui::action_button("add-rule", "icons/check.svg", "Add", None, theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.add_rule(window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }
}

/// An on/off switch, as in System Settings: the knob on the right and the track in the accent
/// color when it's on. Where it is is logged (`diacritics switch at X,Y`), for the tests to
/// click.
fn switch(on: bool, theme: &Theme) -> impl IntoElement {
    const WIDTH: f32 = 40.;
    const HEIGHT: f32 = 24.;
    const INSET: f32 = 2.;
    let (track, knob) = match (on, theme.background.l < 0.5) {
        (true, _) => (theme.accent, theme.accent_text),
        (false, false) => (theme.border, theme.surface),
        (false, true) => (theme.border, theme.secondary_text),
    };
    div()
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .p(px(INSET))
        .flex()
        .when(on, |this| this.justify_end())
        .rounded_full()
        .bg(track)
        .child(
            div()
                .size(px(HEIGHT - 2. * INSET))
                .rounded_full()
                .bg(knob)
                .shadow_sm(),
        )
        .child(
            canvas(
                |bounds, _, _| layout::log_position("diacritics switch".into(), bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}

/// Shows a language; a click switches to the next one.
fn language_button(id: String, language: Language, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .text_size(ui_px(13.))
        .child(language.label())
        .child(icon("icons/chevron-down.svg", 12., theme.icon))
}

/// A section's heading, and what it's for under it.
fn section(title: &'static str, detail: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .mt(px(40.))
        .mb(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(ui_px(21.))
                .line_height(ui_px(28.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.heading)
                .child(title),
        )
        .child(
            div()
                .text_size(ui_px(14.))
                .line_height(ui_px(20.))
                .text_color(theme.secondary_text)
                .child(detail),
        )
}

/// What the token field says while it's empty: a token's kept already, or one's wanted.
fn token_placeholder(kept: bool) -> &'static str {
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

/// A field to type in, in its box.
fn field_box(field: AnyElement, theme: &Theme) -> gpui::Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.sheet)
        .text_size(ui_px(14.))
        .line_height(ui_px(20.))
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

/// Where something is drawn, logged for the tests to click (`WHAT at X,Y`).
fn logged(what: &'static str) -> impl IntoElement {
    canvas(
        move |bounds, _, _| layout::log_position(what.into(), bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let rules = self.render_rules(&theme, cx);
        let diacritics = self.render_diacritics(&theme, cx);
        let account = self.render_account(&theme, cx);
        let contacts = self.render_contacts(&theme, cx);
        let drawn = mail_list::title_drawn(self.title_shown, window, cx);
        if drawn >= 1. {
            self.title_shown = None;
        }
        let title = mail_list::title(
            "Settings".into(),
            "settings",
            (theme.sections.settings, None),
            drawn,
            &theme,
        )
        .pb(px(mail_list::TITLE_BOTTOM));
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|this, _: &NextField, window, cx| this.step_field(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PreviousField, window, cx| {
                    this.step_field(false, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                // In the lists' and messages' column.
                div().w_full().flex().justify_center().child(
                    div()
                        .w(px(Layout::for_window(window).sheet_width))
                        // The page's room at the top, over the title, as a list's.
                        .pt(px(ui::PAGE_TOP))
                        .pb(px(120.))
                        .child(title)
                        .child(
                            section(
                                "Account",
                                "The JMAP server your mail syncs with. Fastmail makes API tokens \
                                 under Settings → Privacy & Security.",
                                &theme,
                            )
                            // The title's room under it is its line's, not a section's.
                            .mt(px(0.)),
                        )
                        .child(account)
                        .when_some(contacts, |this, contacts| {
                            this.child(section(
                                "Contacts",
                                "Fastmail's address book: whoever is on a card gets past its \
                                 spam filter, and your phone suggests them.",
                                &theme,
                            ))
                            .child(contacts)
                        })
                        .child(section(
                            "Languages",
                            "A message starts in its first recipient's language: the rule for \
                             their address, else their domain, else its top-level domain. \
                             Sending a message remembers its language for the recipients.",
                            &theme,
                        ))
                        .child(rules)
                        .children(self.error.clone().map(|error| {
                            div()
                                .mt(px(8.))
                                .text_size(ui_px(13.))
                                .child(div().text_color(theme.danger).child(error))
                        }))
                        .child(section("Writing", "Help with what you type.", &theme))
                        .child(diacritics),
                ),
            )
    }
}

//! Settings (⌘,), under its name as a list is, its line turquoise: the account the mail syncs
//! with (`account.rs`), the language rules that pick a message's language from its recipient, whether Slovak
//! words get their diacritics as they're typed, and up to how big square images are left out of a
//! message's text (`images::small_squares`). Who mail is sent as, and my signatures, are on my
//! card, under Me in Contacts (`Contact::me`).

mod account;

use std::time::Instant;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, ScrollHandle, SharedString, Subscription,
    Task, Window, actions, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::account::Connecting;
use crate::debug_log;
use crate::languages::{self, Rule};
use crate::layout::{self, Layout};
use crate::mail_list;
use crate::secret_field::{SecretField, SecretFieldEvent};
use crate::spelling::{self, Language};
use crate::store::Store;
use crate::store::cards::news_rule;
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};
use account::{FASTMAIL, Progress, token_placeholder};

actions!(settings, [NextField, PreviousField]);

pub fn bind_keys(cx: &mut App) {
    // In a field (its own Tab and ⇧Tab, a list's level, pass them on) and on the page.
    let context = Some("Settings");
    cx.bind_keys([
        KeyBinding::new("tab", NextField, context),
        KeyBinding::new("shift-tab", PreviousField, context),
    ]);
}

/// Connecting an account in Settings (`account::Connecting`), its mail replacing what's here:
/// Root asks first.
pub enum SettingsEvent {
    Replace(Connecting),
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
    /// The Contacts section was logged as drawn (for the tests).
    contacts_said: bool,
    /// The News rule was copied.
    rule_copied: bool,
    /// The check with the server, or connecting.
    _connecting: Option<Task<()>>,
    rules: Vec<Rule>,
    new_pattern: Entity<TextField>,
    new_language: Language,
    error: Option<SharedString>,
    /// Reading: up to how many pixels square images are left out (`images::small_squares`),
    /// saved as it's typed; why what's typed isn't, if it isn't.
    small_squares: Entity<TextField>,
    small_squares_error: Option<SharedString>,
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
        // My file read again: what it names now (`config.rs`), never watched.
        crate::config::reload(cx);
        let store = cx.global::<Store>();
        let rules = store.language_rules().unwrap_or_default();
        let stored = (crate::config::named(cx))
            .or_else(|| store.sync_account().log_err("read the account").flatten());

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
        let small_squares = cx.new(|cx| {
            let mut field = TextField::new("0", window, cx);
            let limit = crate::images::small_squares(cx).to_string();
            field.set_text(&limit, limit.len(), cx);
            field
        });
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
            cx.subscribe(&small_squares, |this, _, event, cx| {
                if let TextFieldEvent::Changed = event {
                    this.small_squares_typed(cx);
                }
            }),
            // Changed by an image's menu (in a message's own window, say): the field says so.
            crate::images::observe_small_squares(cx, |this: &mut Self, cx| {
                let limit = crate::images::small_squares(cx);
                let typed = this
                    .small_squares
                    .read(cx)
                    .text()
                    .trim()
                    .parse::<u32>()
                    .ok();
                if typed != Some(limit) {
                    let limit = limit.to_string();
                    (this.small_squares)
                        .update(cx, |field, cx| field.set_text(&limit, limit.len(), cx));
                }
            }),
        ];

        let overrides = crate::account::overrides(cx);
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
            contacts_said: false,
            rule_copied: false,
            _connecting: None,
            rules,
            new_pattern,
            new_language: Language::Slovak,
            error: None,
            small_squares,
            small_squares_error: None,
            title_shown: Some(crate::now(cx)),
            scroll,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    // MARK: Contacts

    fn copy_rule(&mut self, cx: &mut Context<Self>) {
        if !crate::off_screen() {
            cx.write_to_clipboard(ClipboardItem::new_string(news_rule()));
        }
        debug_log(format_args!("copied the News rule"));
        self.rule_copied = true;
        cx.notify();
    }

    /// The address book, when the account's token reaches it (Waterway keeps approved contacts
    /// there, `store/cards.rs`): the rule that files the News group's mail, to paste in
    /// Fastmail. None otherwise (the account's box says what the token can't do).
    fn render_contacts(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let access = crate::account::access(cx)?;
        if !access.can_contacts || access.read_only {
            return None;
        }
        if !self.contacts_said {
            self.contacts_said = true;
            debug_log(format_args!("settings: the address book kept there"));
        }
        let text = |text: &'static str| {
            div()
                .text_size(ui_px(14.))
                .line_height(ui_px(20.))
                .child(text)
        };
        let body = div()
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
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_rule(cx)))
                            .child(logged("copy rule button")),
                    )
                    .children(self.rule_copied.then(|| {
                        div()
                            .text_size(ui_px(13.))
                            .text_color(theme.secondary_text)
                            .child("Copied")
                    })),
            );
        Some(
            panel(theme)
                .px(px(12.))
                .py(px(12.))
                .child(body)
                .into_any_element(),
        )
    }

    /// The fields Tab goes through, in order: the account's that can be typed in, and the
    /// language rule's.
    fn fields(&self, cx: &App) -> Vec<FocusHandle> {
        let overrides = crate::account::overrides(cx);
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
        fields.push(self.small_squares.focus_handle(cx));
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
            (&self.small_squares, "small squares"),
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

    /// Up to how many pixels square images are left out, typed: saved when it's a number from 0
    /// to `rich::MOST_SMALL_SQUARE` (nothing typed, 0: none left out), every message open showing
    /// it; otherwise said under it, the last one that was kept.
    fn small_squares_typed(&mut self, cx: &mut Context<Self>) {
        let most = crate::rich::MOST_SMALL_SQUARE;
        let typed = self.small_squares.read(cx).text().trim().to_string();
        let limit = match typed.as_str() {
            "" => Some(0),
            typed => typed.parse::<u32>().ok().filter(|&limit| limit <= most),
        };
        match limit {
            Some(limit) => {
                self.small_squares_error = None;
                crate::images::set_small_squares(limit, cx);
            }
            None => {
                crate::debug_log(format_args!("small squares not taken: {typed}"));
                self.small_squares_error =
                    Some(format!("Type how many pixels: a number from 0 to {most}.").into());
            }
        }
        cx.notify();
    }

    /// Up to how big square images are left out: a row saying what it does, its field (in
    /// pixels) at its end.
    fn render_small_squares(&self, theme: &Theme) -> AnyElement {
        setting(
            "Leave out small square images",
            "Square images, or nearly, this many pixels wide or smaller don't show in a \
             message's text, nor does a link around one: a newsletter's social icons, say. 0 \
             shows them all. Right-click an image and choose Ignore Images This Size and Smaller \
             to set it to that image's size.",
            // What's typed that isn't taken: here, beside the field, never off the page.
            self.small_squares_error.clone(),
            theme,
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    field_box(self.small_squares.clone().into_any_element(), theme)
                        .flex_none()
                        .w(px(64.))
                        .child(logged("small squares field")),
                )
                .child(
                    div()
                        .text_size(ui_px(14.))
                        .text_color(theme.secondary_text)
                        .child("pixels"),
                ),
        )
        .into_any_element()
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
        setting(
            "Add diacritics as you type",
            "In a Slovak message, a word typed without its diacritics gets them when a space, a \
             punctuation mark such as , . ? or Return finishes it, or Tab leaves it: napriklad \
             becomes napríklad. Only when it's clearly one word: nas could be nás or náš, so it \
             stays as it is. ⌘Z takes them off again.",
            None,
            theme,
        )
        .id("add-diacritics")
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click(cx.listener(Self::toggle_diacritics))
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
                    ui::round_button(format!("remove-{pattern}"), true, false, theme)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_rule(for_remove.clone(), cx)
                        }))
                        .child(icon("icons/x.svg", 15., theme.icon)),
                )
        });
        let new_language = self.new_language;
        panel(theme)
            .flex()
            .flex_col()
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

/// The box a section's settings are in.
fn panel(theme: &Theme) -> gpui::Div {
    div()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.separator)
        .bg(theme.surface)
}

/// A setting in a box of its own: its name, what it does under it, and what's wrong with what's
/// typed, if anything. What sets it goes at the end.
fn setting(
    name: &'static str,
    detail: &'static str,
    error: Option<SharedString>,
    theme: &Theme,
) -> gpui::Div {
    let small = || div().text_size(ui_px(12.)).line_height(ui_px(17.));
    panel(theme)
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(12.))
        .py(px(10.))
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
                        .child(name),
                )
                .child(small().text_color(theme.secondary_text).child(detail))
                .children(error.map(|error| small().text_color(theme.danger).child(error))),
        )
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
    ui::pill_button(SharedString::from(id), ButtonKind::Plain, true, theme)
        .gap(px(5.))
        .pr(px(12.))
        .child(language.label())
        .child(icon("icons/chevron-down.svg", 13., theme.icon))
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
        let small_squares = self.render_small_squares(&theme);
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
                        .child(diacritics)
                        .child(section("Reading", "How a message's text shows.", &theme))
                        .child(small_squares),
                ),
            )
    }
}

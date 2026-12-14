//! Settings (⌘,): the language rules that pick a message's language from its recipient, and
//! whether Slovak words get their diacritics as they're typed. Who mail is sent as and my
//! signatures are on my card, under Me in Contacts (`Contact::me`): a button opens it.

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, FocusHandle, Focusable, MouseButton,
    ScrollHandle, SharedString, Subscription, Window, canvas, div, prelude::*, px,
};

use crate::LogErr;
use crate::debug_log;
use crate::languages::{self, Rule};
use crate::layout::{self, Layout};
use crate::spelling::{self, Language};
use crate::store::{Contact, Store};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui::{self, icon};

pub struct SettingsPage {
    /// Me, as mail is sent: my card in Contacts has the rest.
    me: Option<Contact>,
    rules: Vec<Rule>,
    new_pattern: Entity<TextField>,
    new_language: Language,
    error: Option<SharedString>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let store = cx.global::<Store>();
        let me = store.me().log_err("read my card").flatten();
        let rules = store.language_rules().unwrap_or_default();

        let new_pattern =
            cx.new(|cx| TextField::new("jana@example.sk, example.com or .sk", window, cx));
        let subscriptions = vec![cx.subscribe(&new_pattern, |this, _, event, cx| {
            if let TextFieldEvent::Changed = event {
                this.error = None;
                cx.notify();
            }
        })];

        Self {
            me,
            rules,
            new_pattern,
            new_language: Language::Slovak,
            error: None,
            scroll,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Who mail is sent as, and a button to my card in Contacts, where that and my signatures
    /// are edited.
    fn render_me(&self, theme: &Theme) -> AnyElement {
        let (name, address) = match &self.me {
            Some(me) => (me.shown_name().to_string(), me.primary().to_string()),
            None => Default::default(),
        };
        let id = self.me.as_ref().map(|me| me.id);
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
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
                    .child(
                        div()
                            .truncate()
                            .text_size(ui_px(13.))
                            .text_color(theme.secondary_text)
                            .child(address),
                    ),
            )
            .child(
                ui::action_button(
                    "show my card",
                    "icons/user-round.svg",
                    "My card",
                    None,
                    theme,
                )
                .relative()
                .on_click(move |_: &ClickEvent, _, cx| {
                    if let Some(id) = id {
                        crate::root::show_contact_in_main_window(id, cx);
                    }
                })
                .child(
                    canvas(
                        |bounds, _, _| {
                            layout::log_position("my card button".into(), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
            )
            .into_any_element()
    }

    /// The account this database syncs with (`sync.rs`), and how the sync is doing; or that it
    /// syncs with none.
    fn render_account(&self, theme: &Theme, cx: &App) -> AnyElement {
        let (title, detail) = match cx.try_global::<crate::sync::Sync>() {
            Some(sync) => {
                let waiting = cx.global::<Store>().pending_count().unwrap_or_default();
                let mut status = sync.status.describe();
                if waiting > 0 {
                    let changes = if waiting == 1 { "change" } else { "changes" };
                    status.push_str(&format!(" · {waiting} {changes} to send"));
                }
                (
                    format!("{} at {}", sync.account.username, sync.account.server),
                    status,
                )
            }
            None => (
                "No account".to_string(),
                "This mail is only on this Mac. Start Waterway once with --server URL --user \
                 NAME, its token in the Keychain, to sync a new database with a JMAP server."
                    .to_string(),
            ),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
            .child(
                div()
                    .truncate()
                    .text_size(ui_px(14.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .text_size(ui_px(13.))
                    .text_color(theme.secondary_text)
                    .child(detail),
            )
            .into_any_element()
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
        debug_log(format_args!(
            "added language rule {pattern} {}",
            language.code()
        ));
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
        debug_log(format_args!("removed language rule {pattern}"));
        self.reload_rules(cx);
    }

    fn toggle_diacritics(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let on = !spelling::adds_diacritics(cx);
        spelling::set_adds_diacritics(on, cx);
        debug_log(format_args!(
            "diacritics as you type {}",
            if on { "on" } else { "off" }
        ));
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

fn section(title: &'static str, detail: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .mt(px(34.))
        .mb(px(10.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(ui_px(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.heading)
                .child(title),
        )
        .child(
            div()
                .text_size(ui_px(13.))
                .text_color(theme.secondary_text)
                .child(detail),
        )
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
        let me = self.render_me(&theme);
        let account = self.render_account(&theme, cx);
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus_handle)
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
                        // With the title's own margin, the page's room at the top.
                        .pt(px(ui::PAGE_TOP - 24.))
                        .pb(px(120.))
                        .child(
                            div()
                                .mt(px(24.))
                                .text_size(ui_px(26.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child("Settings"),
                        )
                        .child(section(
                            "Sending as",
                            "Your name, addresses, picture and signatures are on your card, \
                             under Me in Contacts.",
                            &theme,
                        ))
                        .child(me)
                        .child(section(
                            "Account",
                            "Where your mail is: the server it syncs with.",
                            &theme,
                        ))
                        .child(account)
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

//! Writing a message, in a window of its own: To, Cc, Subject and the text, spellchecked in the
//! message's language, with that language's signature under it.
//!
//! The language starts as the first recipient's (the language rules: their address, their
//! domain, or its top-level domain, `.sk` being Slovak), and follows the recipient until it's
//! picked by hand (⌘L or the toolbar). The keyboard switches to it too. Sending remembers it
//! for the recipients.
//!
//! What's written is saved as a draft as you type. Closing the window keeps the draft; ⇧⌘⌫
//! discards it: it goes to the trash, and ⌘Z in the main window brings it back. ⌘Return sends.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use chrono::Utc;
use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, Focusable, KeyBinding,
    MouseButton, Pixels, ScrollHandle, SharedString, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, div, point, prelude::*, px, size,
};

use crate::address;
use crate::debug_log;
use crate::email_view::{BODY_LINE_HEIGHT, BODY_SIZE};
use crate::flight;
use crate::format;
use crate::input_source;
use crate::keys::CloseWindow;
use crate::languages;
use crate::layout;
use crate::mail::{self, MailAction, MailEvent};
use crate::spelling::{self, Language};
use crate::store::{Draft, Email, EmailState, Mailbox, Store};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, theme};
use crate::ui::{self, icon};

actions!(
    compose,
    [Send, NextField, PreviousField, ToggleLanguage, DiscardDraft]
);

pub fn bind_keys(cx: &mut App) {
    let context = Some("Compose");
    cx.bind_keys([
        KeyBinding::new("cmd-enter", Send, context),
        KeyBinding::new("tab", NextField, context),
        KeyBinding::new("shift-tab", PreviousField, context),
        KeyBinding::new("cmd-l", ToggleLanguage, context),
        KeyBinding::new("cmd-shift-backspace", DiscardDraft, context),
    ]);
}

/// Wait this long after the last keystroke before saving the draft.
const SAVE_DELAY: Duration = Duration::from_millis(600);
pub const COMPOSE_WIDTH: f32 = layout::SHEET_WIDTH;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComposeKind {
    New,
    Reply {
        id: i64,
        all: bool,
    },
    Forward(i64),
    /// A draft, to go on writing.
    Draft(i64),
}

/// What a compose window starts with.
struct Start {
    draft_id: Option<i64>,
    draft: Draft,
    /// The language was picked already (a draft's): it doesn't follow the recipient.
    language_fixed: bool,
    /// Where the cursor goes.
    focus: Field,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    To,
    Cc,
    Subject,
    Body,
}

impl Field {
    const ALL: [Field; 4] = [Field::To, Field::Cc, Field::Subject, Field::Body];

    /// The field below this one (`forward`), or above.
    fn step(self, forward: bool) -> Option<Field> {
        let index = Field::ALL.iter().position(|field| *field == self)?;
        let index = if forward {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        Field::ALL.get(index).copied()
    }

    fn placeholder(self) -> &'static str {
        match self {
            Field::To => "Recipients",
            Field::Cc => "",
            Field::Subject => "Subject",
            Field::Body => "Write your message…",
        }
    }

    /// What's written is spellchecked; addresses aren't.
    fn spellchecked(self) -> bool {
        matches!(self, Field::Subject | Field::Body)
    }
}

pub fn open(kind: ComposeKind, cx: &mut App) {
    let start = match start(kind, cx) {
        Ok(start) => start,
        Err(error) => {
            eprintln!("can't write that message: {error:#}");
            return;
        }
    };
    let bounds = gpui::Bounds::centered(None, size(px(COMPOSE_WIDTH + 80.), px(800.)), cx);
    let result = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("New Message".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(20.), px(21.))),
            }),
            window_min_size: Some(size(px(560.), px(420.))),
            use_display_p3: true,
            // The toolbar moves the window itself (`ui::TitleBar`): AppKit doesn't drag it from
            // the title bar's strip, or hold clicks there back to tell a double-click (macOS 27).
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| ComposeView::new(start, window, cx));
            let weak = view.downgrade();
            // The red button: keep what's written.
            window.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |view, cx| view.finish(cx)).ok();
                true
            });
            view
        },
    );
    match result {
        Ok(_) => debug_log(format_args!("opened compose window ({kind:?})")),
        Err(error) => eprintln!("failed to open the compose window: {error:#}"),
    }
}

fn start(kind: ComposeKind, cx: &App) -> anyhow::Result<Start> {
    let store = cx.global::<Store>();
    let original = |id: i64| -> anyhow::Result<Email> {
        store
            .email(id)?
            .ok_or_else(|| anyhow::anyhow!("message {id} is gone"))
    };
    let language_for = |email: &str| {
        let rules = store.language_rules().unwrap_or_default();
        languages::language_for(email, &rules).unwrap_or_else(|| spelling::default_language(cx))
    };
    Ok(match kind {
        ComposeKind::New => Start {
            draft_id: None,
            draft: Draft {
                to: String::new(),
                cc: String::new(),
                subject: String::new(),
                body: String::new(),
                language: spelling::default_language(cx),
                in_reply_to: None,
            },
            language_fixed: false,
            focus: Field::To,
        },
        ComposeKind::Reply { id, all } => {
            let email = original(id)?;
            let me = store.identity()?;
            let reply_to = address::parse_list(&email.reply_to);
            let to = if reply_to.is_empty() {
                vec![email.from.clone()]
            } else {
                reply_to
            };
            let cc = if all {
                address::parse_list(&format!("{}, {}", email.to, email.cc))
                    .into_iter()
                    .filter(|address| {
                        !address.email.eq_ignore_ascii_case(&me.email)
                            && !to
                                .iter()
                                .any(|to| to.email.eq_ignore_ascii_case(&address.email))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let language = to
                .first()
                .map(|to| language_for(&to.email))
                .unwrap_or_else(|| spelling::default_language(cx));
            Start {
                draft_id: None,
                draft: Draft {
                    to: address::format_list(&to),
                    cc: address::format_list(&cc),
                    subject: format::reply_subject(&email.subject),
                    body: format::reply_body(&email),
                    language,
                    in_reply_to: Some(id),
                },
                language_fixed: false,
                focus: Field::Body,
            }
        }
        ComposeKind::Forward(id) => {
            let email = original(id)?;
            Start {
                draft_id: None,
                draft: Draft {
                    to: String::new(),
                    cc: String::new(),
                    subject: format::forward_subject(&email.subject),
                    body: format::forward_body(&email),
                    language: spelling::default_language(cx),
                    in_reply_to: None,
                },
                language_fixed: false,
                focus: Field::To,
            }
        }
        ComposeKind::Draft(id) => {
            let email = original(id)?;
            Start {
                draft_id: Some(id),
                draft: Draft {
                    to: email.to,
                    cc: email.cc,
                    subject: email.subject,
                    body: email.body,
                    language: email
                        .language
                        .unwrap_or_else(|| spelling::default_language(cx)),
                    in_reply_to: email.in_reply_to,
                },
                language_fixed: true,
                focus: Field::Body,
            }
        }
    })
}

pub struct ComposeView {
    draft_id: Option<i64>,
    in_reply_to: Option<i64>,
    /// What the database holds for the draft.
    saved: Option<Draft>,
    to: Entity<TextField>,
    cc: Entity<TextField>,
    subject: Entity<TextField>,
    body: Entity<TextField>,
    language: Language,
    /// Picked by hand (or the draft's): no longer follows the recipient.
    language_fixed: bool,
    language_menu: bool,
    error: Option<SharedString>,
    /// Sent or discarded: nothing more to save.
    finished: bool,
    /// Sent, and folding up into an envelope that flies out of the window (which then closes):
    /// where the page was, and since when.
    sending: Option<(Bounds<Pixels>, Instant)>,
    scroll: ScrollHandle,
    title_bar: ui::TitleBar,
    _save_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ComposeView {
    fn new(start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let draft = start.draft;
        let language = draft.language;
        let new_field = |field: Field, text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.to_string();
            let scroll = scroll.clone();
            cx.new(|cx| {
                let mut text_field = TextField::new(field.placeholder(), window, cx);
                if field == Field::Body {
                    text_field = text_field.multiline(scroll);
                }
                if field.spellchecked() {
                    text_field = text_field.spellchecked(language);
                }
                text_field.set_text(&text, text.len(), cx);
                text_field
            })
        };
        let to = new_field(Field::To, &draft.to, window, cx);
        let cc = new_field(Field::Cc, &draft.cc, window, cx);
        let subject = new_field(Field::Subject, &draft.subject, window, cx);
        let body = new_field(Field::Body, &draft.body, window, cx);

        let mut subscriptions = Vec::new();
        for (field, entity) in Field::ALL.into_iter().zip([&to, &cc, &subject, &body]) {
            subscriptions.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event, window, cx| match event {
                    TextFieldEvent::Changed => {
                        if field == Field::To {
                            this.recipients_changed(window, cx);
                        }
                        this.edited(cx);
                    }
                    TextFieldEvent::ExitDown => {
                        if let Some(below) = field.step(true) {
                            this.focus(below, false, window, cx)
                        }
                    }
                    TextFieldEvent::ExitUp => {
                        if let Some(above) = field.step(false) {
                            this.focus(above, true, window, cx)
                        }
                    }
                    TextFieldEvent::SpellingResolved { .. } => {}
                },
            ));
        }
        subscriptions.push(window.observe_window_appearance(theme::appearance_changed));

        let mut this = Self {
            draft_id: start.draft_id,
            in_reply_to: draft.in_reply_to,
            saved: start.draft_id.map(|_| draft.clone()),
            to,
            cc,
            subject,
            body,
            language,
            language_fixed: start.language_fixed,
            language_menu: false,
            error: None,
            finished: false,
            sending: None,
            scroll,
            title_bar: ui::TitleBar::default(),
            _save_task: None,
            _subscriptions: subscriptions,
        };
        // A reply starts above the quoted text.
        let at_end = start.focus != Field::Body || start.draft_id.is_some();
        this.focus(start.focus, at_end, window, cx);
        input_source::select_for(language, window);
        this.update_title(window, cx);
        this
    }

    fn field(&self, field: Field) -> &Entity<TextField> {
        match field {
            Field::To => &self.to,
            Field::Cc => &self.cc,
            Field::Subject => &self.subject,
            Field::Body => &self.body,
        }
    }

    fn focused_field(&self, window: &Window, cx: &App) -> Option<Field> {
        Field::ALL
            .into_iter()
            .find(|field| self.field(*field).focus_handle(cx).is_focused(window))
    }

    fn focus(&mut self, field: Field, at_end: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field(field).clone();
        window.focus(&field.focus_handle(cx), cx);
        field.update(cx, |field, cx| field.move_cursor_to(at_end, window, cx));
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.focused_field(window, cx) {
            Some(Field::To) => Field::Cc,
            Some(Field::Cc) => Field::Subject,
            _ => Field::Body,
        };
        self.focus(next, next != Field::Body, window, cx);
    }

    fn previous_field(&mut self, _: &PreviousField, window: &mut Window, cx: &mut Context<Self>) {
        let previous = match self.focused_field(window, cx) {
            Some(Field::Body) => Field::Subject,
            Some(Field::Subject) => Field::Cc,
            _ => Field::To,
        };
        self.focus(previous, true, window, cx);
    }

    fn draft(&self, cx: &App) -> Draft {
        Draft {
            to: self.to.read(cx).text().trim().to_string(),
            cc: self.cc.read(cx).text().trim().to_string(),
            subject: self.subject.read(cx).text().to_string(),
            body: self.body.read(cx).text().to_string(),
            language: self.language,
            in_reply_to: self.in_reply_to,
        }
    }

    fn is_blank(draft: &Draft) -> bool {
        draft.to.is_empty()
            && draft.cc.is_empty()
            && draft.subject.trim().is_empty()
            && draft.body.trim().is_empty()
    }

    /// The language follows the first recipient with a language rule, until picked by hand.
    fn recipients_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        if self.language_fixed {
            return;
        }
        let to = self.to.read(cx).text().to_string();
        let rules = cx.global::<Store>().language_rules().unwrap_or_default();
        let language = address::parse_list(&to)
            .iter()
            .filter(|recipient| address::is_valid(&recipient.email))
            .find_map(|recipient| languages::language_for(&recipient.email, &rules));
        if let Some(language) = language
            && language != self.language
        {
            self.apply_language(language, window, cx);
        }
    }

    fn apply_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.language = language;
        for field in [&self.subject, &self.body] {
            field.update(cx, |field, cx| field.set_language(language, cx));
        }
        input_source::select_for(language, window);
        debug_log(format_args!("compose language: {}", language.code()));
        self.edited(cx);
        cx.notify();
    }

    /// Picked by hand: it stays, and new messages start in it.
    fn pick_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.language_menu = false;
        self.language_fixed = true;
        spelling::set_default_language(language, cx);
        self.apply_language(language, window, cx);
    }

    fn toggle_language(&mut self, _: &ToggleLanguage, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.language.next();
        self.pick_language(next, window, cx);
    }

    fn update_title(&self, window: &mut Window, cx: &App) {
        let subject = self.subject.read(cx).text().trim().to_string();
        window.set_window_title(if subject.is_empty() {
            "New Message"
        } else {
            &subject
        });
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        self._save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| {
                if let Err(error) = this.save(cx) {
                    this.error = Some(format!("{error:#}").into());
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Saves the draft if it changed. A message with nothing written isn't kept.
    fn save(&mut self, cx: &mut Context<Self>) -> Result<()> {
        self._save_task = None;
        if self.finished {
            return Ok(());
        }
        let draft = self.draft(cx);
        if self.saved.as_ref() == Some(&draft)
            || (self.draft_id.is_none() && Self::is_blank(&draft))
        {
            return Ok(());
        }
        let id = cx
            .global::<Store>()
            .save_draft(self.draft_id, &draft, Utc::now())
            .context("Couldn't save the draft")?;
        if self.draft_id.is_none() {
            debug_log(format_args!("saved draft {id}"));
        }
        self.draft_id = Some(id);
        self.saved = Some(draft);
        mail::draft_changed(cx);
        Ok(())
    }

    /// Closing: keeps what's written as a draft, and drops a draft that's been emptied.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let draft = self.draft(cx);
        if Self::is_blank(&draft) {
            if let Some(id) = self.draft_id.take() {
                if let Err(error) = cx.global::<Store>().delete_draft(id) {
                    eprintln!("failed to delete the emptied draft {id}: {error:#}");
                }
                mail::draft_changed(cx);
            }
        } else if let Err(error) = self.save(cx) {
            eprintln!("{error:#}");
        }
        self.finished = true;
    }

    fn close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(cx);
        window.remove_window();
    }

    /// To the trash, with what's written since it was last saved.
    fn discard(&mut self, _: &DiscardDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        if let Err(error) = self.save(cx) {
            eprintln!("{error:#}");
        }
        // Not if it's in the Trash already (moved there from another window): Delete there
        // would put it back.
        let in_drafts = |id: i64, cx: &App| {
            matches!(
                cx.global::<Store>().email_state(id),
                Ok(Some(EmailState {
                    mailbox: Mailbox::Drafts,
                    ..
                }))
            )
        };
        if let Some(id) = self.draft_id.take()
            && in_drafts(id, cx)
        {
            match mail::mail(cx).update(cx, |mail, cx| mail.perform(MailAction::Delete, id, cx)) {
                Ok(_) => debug_log(format_args!("discarded draft {id}")),
                Err(error) => eprintln!("failed to discard draft {id}: {error:#}"),
            }
        }
        self.finished = true;
        window.remove_window();
    }

    fn send(&mut self, _: &Send, window: &mut Window, cx: &mut Context<Self>) {
        if self.finished {
            return;
        }
        let draft = self.draft(cx);
        let recipients = address::parse_list(&format!("{}, {}", draft.to, draft.cc));
        if address::parse_list(&draft.to).is_empty() {
            self.error = Some("Who is it to? Add a recipient.".into());
            cx.notify();
            return;
        }
        if let Some(bad) = recipients
            .iter()
            .find(|recipient| !address::is_valid(&recipient.email))
        {
            self.error = Some(format!("“{}” isn't an e-mail address.", bad.email).into());
            cx.notify();
            return;
        }
        if let Err(error) = self.save(cx) {
            self.error = Some(format!("{error:#}").into());
            cx.notify();
            return;
        }
        let Some(id) = self.draft_id else {
            return;
        };
        let store = cx.global::<Store>();
        let sent = store
            .signature(self.language)
            .and_then(|signature| store.send_draft(id, &signature, Utc::now()));
        if let Err(error) = sent {
            self.error = Some(format!("Couldn't send it: {error:#}").into());
            cx.notify();
            return;
        }
        debug_log(format_args!("sent email {id}"));
        self.finished = true;
        let to = address::parse_list(&draft.to)
            .first()
            .map(|to| to.short().to_string())
            .unwrap_or_default();
        mail::mail(cx).update(cx, |_, cx| cx.emit(MailEvent::Sent { to }));
        self.fly_away(window, cx);
    }

    /// The page folds up into an envelope that flies out of the window, past Send; then the
    /// window closes. With Reduce Motion on, it closes at once.
    fn fly_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            window.remove_window();
            return;
        }
        // The page itself, below the toolbar.
        let viewport = window.viewport_size();
        let top = px(ui::TOOLBAR_HEIGHT);
        let page = Bounds::new(
            point(px(ui::PAGE_INSET), top),
            size(
                viewport.width - px(2. * ui::PAGE_INSET),
                (viewport.height - top).max(px(120.)),
            ),
        );
        self.sending = Some((page, Instant::now()));
        self.language_menu = false;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(flight::send_duration())
                .await;
            this.update_in(cx, |_, window, _| window.remove_window())
                .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let language = self.language;
        let menu = self.language_menu.then(|| {
            ui::dropdown(
                theme::menu_panel(cx)
                    .min_w(px(190.))
                    .children(Language::ALL.into_iter().map(|option| {
                        ui::menu_item(option.code(), &theme)
                            .child(ui::check_mark(option == language, &theme))
                            .child(option.label())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.pick_language(option, window, cx)
                            }))
                    }))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.language_menu = false;
                        cx.notify();
                    })),
            )
        });
        div()
            .id("toolbar")
            .relative()
            .flex_none()
            .h(px(ui::TOOLBAR_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .px(px(ui::TRAFFIC_LIGHTS_WIDTH))
            .font_family(theme::SANS)
            .text_size(px(14.))
            .text_color(theme.toolbar_text)
            .map(|toolbar| self.title_bar.on(toolbar))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(
                if self.in_reply_to.is_some() {
                    "Reply"
                } else {
                    "New Message"
                },
            ))
            .child(
                div()
                    .absolute()
                    .right(px(12.))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .relative()
                            .child(
                                ui::toolbar_button("language", &theme)
                                    .gap(px(6.))
                                    .px(px(10.))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.language_menu = !this.language_menu;
                                        cx.notify();
                                    }))
                                    .child(language.label())
                                    .child(icon("icons/chevron-down.svg", 14., theme.toolbar_text)),
                            )
                            .children(menu),
                    )
                    .child(
                        ui::toolbar_icon_button("discard", "icons/trash-2.svg", &theme).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.discard(&DiscardDraft, window, cx)
                            }),
                        ),
                    )
                    .child(
                        ui::toolbar_button("send", &theme)
                            .px(px(12.))
                            .gap(px(6.))
                            .bg(theme.toolbar_text)
                            .text_color(theme.toolbar)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.send(&Send, window, cx)
                            }))
                            .child(icon("icons/send.svg", 15., theme.toolbar))
                            .child("Send")
                            .child(div().opacity(0.6).child("⌘↩")),
                    ),
            )
    }

    fn render_row(&self, label: &'static str, field: Field, cx: &App) -> AnyElement {
        let theme = theme(cx);
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(theme.separator)
            .child(
                div()
                    .flex_none()
                    .w(px(64.))
                    .text_size(px(14.))
                    .text_color(theme.secondary_text)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(16.))
                    .line_height(px(23.))
                    .child(self.field(field).clone()),
            )
            .into_any_element()
    }
}

impl Render for ComposeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_title(window, cx);
        let theme = theme(cx).clone();
        // Only shown: a failed read shows none (sending reads it again, and says so).
        let signature = cx
            .global::<Store>()
            .signature(self.language)
            .unwrap_or_default();
        // Sent: the page folding up and flying off as a letter.
        let sending = self.sending.map(|(page, started)| {
            let t = started.elapsed().as_secs_f32() * 1000.;
            window.request_animation_frame();
            flight::send_frame(page, window.viewport_size(), t)
        });
        let flying = sending.flatten().map(|frame| flight::render(frame, &theme));
        div()
            .key_context("Compose")
            .on_action(cx.listener(Self::send))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::toggle_language))
            .on_action(cx.listener(Self::discard))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(|this, _: &text_field::DismissMenu, _, cx| {
                this.language_menu = false;
                cx.notify();
            }))
            // Return in a one-line field goes on to the next one.
            .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                this.next_field(&NextField, window, cx)
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::frame(&theme))
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .id("compose")
                    .flex_1()
                    .min_h_0()
                    .mx(px(ui::PAGE_INSET))
                    .rounded_t(px(ui::PAGE_RADIUS))
                    .bg(theme.background)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // Clicks below the text go to the end of the body.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus(Field::Body, true, window, cx)
                        }),
                    )
                    .when(sending.is_some(), |this| this.opacity(0.))
                    .child(
                        div().w_full().flex().justify_center().px(px(32.)).child(
                            div()
                                .w_full()
                                .max_w(px(COMPOSE_WIDTH))
                                .pt(px(ui::PAGE_TOP - 12.))
                                .pb(px(160.))
                                .child(self.render_row("To", Field::To, cx))
                                .children(self.error.clone().map(|error| {
                                    div()
                                        .pt(px(6.))
                                        .text_size(px(13.))
                                        .text_color(theme.danger)
                                        .child(error)
                                }))
                                .child(self.render_row("Cc", Field::Cc, cx))
                                .child(self.render_row("Subject", Field::Subject, cx))
                                .child(
                                    div()
                                        .pt(px(18.))
                                        .text_size(px(BODY_SIZE))
                                        .line_height(px(BODY_LINE_HEIGHT))
                                        .child(self.body.clone()),
                                )
                                .child(
                                    div()
                                        .mt(px(18.))
                                        .text_size(px(BODY_SIZE))
                                        .line_height(px(BODY_LINE_HEIGHT))
                                        .text_color(theme.secondary_text)
                                        .when(signature.trim().is_empty(), |this| {
                                            this.text_color(theme.placeholder).child(format!(
                                                "No signature for {} (Settings, ⌘,)",
                                                self.language.label()
                                            ))
                                        })
                                        .when(!signature.trim().is_empty(), |this| {
                                            this.child("-- ").children(
                                                signature
                                                    .lines()
                                                    .map(|line| div().child(line.to_string())),
                                            )
                                        }),
                                ),
                        ),
                    ),
            )
            .children(flying)
    }
}

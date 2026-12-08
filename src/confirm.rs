//! A question before doing something that lasts or that undoes a choice made: moving a sender to
//! News files their mail there from now on (`⇧N`); moving an approved sender's message to spam
//! (`x`), or blocking them (`e`), goes back on approving them (`mail::asks_first`); emptying the
//! Trash deletes what's in it for good (its Empty button). Over the page, a sheet with the question
//! and its two answers, each led by its key: Return does it, Escape doesn't (nor does a click
//! beside the sheet, or the keyboard going elsewhere: another tab, ⌘N). While it's open it has the
//! keyboard, in the `Modal` key context, where the mail shortcuts don't work (`keys::bind_keys`).

use gpui::{
    App, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle, KeyBinding,
    MouseButton, SharedString, Subscription, Window, actions, black, deferred, div, prelude::*, px,
};

use crate::address::Address;
use crate::mail::Ask;
use crate::theme::{self, theme, ui_px};
use crate::ui;

actions!(confirm, [Yes, No]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Yes, Some("Modal")),
        KeyBinding::new("escape", No, Some("Modal")),
    ]);
}

/// The question's sheet, and the room around it.
const WIDTH: f32 = 500.;
const PADDING: f32 = 32.;

/// The answer: yes, or no (Escape, a click beside it, or the keyboard gone elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

pub struct Question {
    title: SharedString,
    detail: SharedString,
    /// What the yes button says (the no button says "Cancel").
    yes: &'static str,
    focus_handle: FocusHandle,
    answered: bool,
    _blur: Subscription,
}

impl EventEmitter<Answer> for Question {}

impl Question {
    fn new(
        title: String,
        detail: String,
        yes: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        // The keyboard gone elsewhere (another tab, a new message): no.
        let blur = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.answer(Answer::No, cx)
        });
        Self {
            title: title.into(),
            detail: detail.into(),
            yes,
            focus_handle,
            answered: false,
            _blur: blur,
        }
    }

    /// Answers it, once.
    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        if !self.answered {
            self.answered = true;
            cx.emit(answer);
        }
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let button = |id: &'static str, label: &'static str, key: &'static str| {
            ui::side_button(id, label, key, true, &theme)
        };
        div()
            .id("question")
            .key_context("Modal")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Yes, _, cx| this.answer(Answer::Yes, cx)))
            .on_action(cx.listener(|this, _: &No, _, cx| this.answer(Answer::No, cx)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // Nothing under it takes the mouse; a click beside the sheet is a no.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.answer(Answer::No, cx)),
            )
            .bg(black().opacity(0.2))
            .flex()
            .items_center()
            .justify_center()
            .pb(px(80.))
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .id("question-sheet")
                    .w(px(WIDTH))
                    .p(px(PADDING))
                    .bg(theme.sheet)
                    .shadow(theme::sheet_shadow(&theme))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    // A click on the sheet stays there (and keeps the keyboard here).
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .text_size(ui_px(24.))
                            .line_height(ui_px(32.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(self.title.clone()),
                    )
                    .child(div().text_size(ui_px(16.)).line_height(ui_px(24.)).child(
                        ui::text_with_addresses(
                            self.detail.clone(),
                            theme.secondary_text,
                            gpui::FontWeight::NORMAL,
                        ),
                    ))
                    .child(
                        div()
                            .mt(px(14.))
                            .w(px(240.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(button("yes", self.yes, "↩").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| this.answer(Answer::Yes, cx),
                            )))
                            .child(button("no", "Cancel", "Esc").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| this.answer(Answer::No, cx),
                            ))),
                    ),
            )
    }
}

/// A question open over a page, and what's done with its answer.
pub struct Asking {
    question: Entity<Question>,
    _subscription: Subscription,
}

/// What's asked: the title, what it does, and the yes button.
fn words(ask: Ask, sender: &Address) -> (String, String, &'static str) {
    let name = sender.short();
    let email = &sender.email;
    match ask {
        Ask::News => (
            format!("Move {name} to News?"),
            format!(
                "Mail from {email} will arrive in News from now on, not in the inbox. What's in \
                 the inbox from them moves there now."
            ),
            "Move to News",
        ),
        Ask::Spam => (
            "Move to Spam?".to_string(),
            format!(
                "You approved {email}. This message of theirs moves to Spam; the rest of their \
                 mail stays where it is."
            ),
            "Move to Spam",
        ),
        Ask::Block => (
            format!("Block {name}?"),
            format!(
                "You approved {email}. Blocked, all their mail goes to Blocked, now and from \
                 now on, and none of it loads from the web."
            ),
            "Block",
        ),
    }
}

impl Asking {
    /// Asks `ask` about `sender`'s mail, with the keyboard. `answered` gets the answer, and
    /// whether the question still had the keyboard (to give it back to the page: no if
    /// something else took it).
    pub fn new<T: 'static>(
        ask: Ask,
        sender: &Address,
        window: &mut Window,
        cx: &mut Context<T>,
        answered: impl Fn(&mut T, Answer, bool, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let (title, detail, yes) = words(ask, sender);
        Self::with_words(title, detail, yes, window, cx, answered)
    }

    /// Asks whether to empty the Trash, `count` messages deleted for good, as `new` asks;
    /// `staying` are waiting to be sent, and stay until they've gone.
    pub fn empty_trash<T: 'static>(
        count: usize,
        staying: usize,
        window: &mut Window,
        cx: &mut Context<T>,
        answered: impl Fn(&mut T, Answer, bool, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let messages = match (count, staying) {
            (1, 0) => "the message".to_string(),
            (1, _) => "one message".to_string(),
            (count, 0) => format!("all {count} messages"),
            (count, _) => format!("{count} messages"),
        };
        let mut detail =
            format!("This permanently deletes {messages} in the Trash. It can't be undone.");
        match staying {
            0 => {}
            1 => detail.push_str(" The one waiting to be sent stays until it's gone."),
            staying => detail.push_str(&format!(
                " The {staying} waiting to be sent stay until they've gone."
            )),
        }
        Self::with_words(
            "Empty the Trash?".into(),
            detail,
            "Empty",
            window,
            cx,
            answered,
        )
    }

    fn with_words<T: 'static>(
        title: String,
        detail: String,
        yes: &'static str,
        window: &mut Window,
        cx: &mut Context<T>,
        answered: impl Fn(&mut T, Answer, bool, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let question = cx.new(|cx| Question::new(title, detail, yes, window, cx));
        let focus_handle = question.read(cx).focus_handle.clone();
        window.focus(&focus_handle, cx);
        let subscription = cx.subscribe_in(
            &question,
            window,
            move |this, question, answer: &Answer, window, cx| {
                let had_keyboard = question.read(cx).focus_handle.is_focused(window);
                answered(this, *answer, had_keyboard, window, cx);
            },
        );
        Self {
            question,
            _subscription: subscription,
        }
    }

    /// Over the page (its parent is `relative`), above menus and a flying envelope.
    pub fn render(&self) -> impl IntoElement + use<> {
        deferred(self.question.clone()).priority(ui::layer::QUESTION)
    }
}

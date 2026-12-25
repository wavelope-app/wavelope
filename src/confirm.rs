//! A question before doing something that lasts or that undoes a choice made: moving a sender to
//! News files their mail there from now on (`⇧N`); moving an approved sender's message to spam
//! (`x`), or blocking them (`e`), goes back on approving them (`mail::asks_first`); emptying the
//! Trash deletes what's in it for good (its "Permanently delete all"), and a thread's "Permanently
//! delete this thread" all of it, as emptying Spam does what's in it ("Permanently delete all
//! spam"), but for what came in the last 30 seconds; merging contacts (`m` on the index) makes
//! them one for good, what they differ in picked in the question (`choices.rs`); blocking a
//! contact (`e` on the index or their page) sends all their mail to Blocked.
//! Beside what it's about, a bubble with the question and its two answers (`references/
//! questions.html`, Bubble, by what it's about; dimmed around it: `bubble.rs`), its tail pointing
//! at it, the page dimmed but for it: the thread's subject, who wrote the message, the row, the bar
//! of marked rows, the contact's card, the button clicked. Cancel, then the answer, red when it
//! loses something: Return does it, Escape doesn't (nor does a click beside the bubble, or the
//! keyboard going elsewhere: another tab, ⌘N). While it's open it has the keyboard, in the `Modal`
//! key context, where the mail shortcuts don't work (`keys::bind_keys`). `tell` says something the
//! same way, with OK alone: Spam's "Permanently delete all spam" with nothing there from before the
//! last 30 seconds.

mod bubble;
mod choices;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnchoredPositionMode, App, AppContext, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, KeyBinding, MouseButton, Size, Subscription, Window, WindowId, actions, anchored,
    black, canvas, deferred, div, point, prelude::*, px, size,
};

use anyhow::Context as _;

pub use bubble::{About, mark};
use choices::Choices;

use crate::LogErr;
use crate::address::Address;
use crate::debug_log;
use crate::layout::log_position;
use crate::mail::{self, Ask, MailAction};
use crate::store::{
    Contact, EmailId, MailHere, MergeChoice, MergeField, MergePick, Merging, Purge,
    SPAM_GRACE_SECONDS, SpamCount, StoreContext as _, SyncAccount, TRASH_DAYS,
};
use crate::theme::{self, theme, ui_px};
use crate::ui::{self, ButtonKind};

actions!(confirm, [Yes, No]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Yes, Some("Modal")),
        KeyBinding::new("escape", No, Some("Modal")),
    ]);
    choices::bind_keys(cx);
}

/// How long the bubble takes to come up, and the page to dim around it.
const APPEAR: Duration = Duration::from_millis(170);
/// How many frames it waits, unseen, for what it's about to be drawn (one, normally), before it
/// asks in the middle of the window.
const WAIT_FRAMES: u8 = 3;

/// The answer: yes, or no (Escape, a click beside it, or the keyboard gone elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

pub struct Question {
    words: Words,
    /// What there is to pick, if anything (`Words::choices`).
    choices: Choices,
    /// What it's about, as drawn on the page: the first of them found there.
    about: Vec<About>,
    window: WindowId,
    /// The bubble's size, as it was laid out last.
    measured: Rc<Cell<Option<Size<gpui::Pixels>>>>,
    /// Frames drawn before it was placed, and when it was; what it points at (logged as it
    /// changes: something it's about can come on the page after it's asked, landing).
    waited: u8,
    shown: Option<Instant>,
    pointing: Option<Option<About>>,
    /// Where that was drawn, as of the last frame.
    found: Option<bubble::Spot>,
    focus_handle: FocusHandle,
    answered: bool,
    _blur: Subscription,
}

impl EventEmitter<Answer> for Question {}

impl Question {
    fn new(
        mut words: Words,
        about: Vec<About>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let choices = Choices::new(std::mem::take(&mut words.choices));
        let focus_handle = cx.focus_handle();
        // The keyboard gone elsewhere (another tab, a new message): no.
        let blur = cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.answer(Answer::No, cx)
        });
        // What's drawn from here on is where it is now.
        let id = window.window_handle().window_id();
        bubble::forget(id);
        Self {
            words,
            choices,
            about,
            window: id,
            measured: Rc::default(),
            waited: 0,
            shown: None,
            pointing: None,
            found: None,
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

    /// Where the bubble goes, and what it's about if that's on the page; none until it's been
    /// measured and what it's about drawn (or it's waited `WAIT_FRAMES` for it).
    fn place(
        &mut self,
        window: &mut Window,
        cx: &App,
    ) -> Option<(bubble::Placed, Option<bubble::Spot>)> {
        let viewport = window.viewport_size();
        let page = Bounds::new(
            point(px(0.), px(ui::TOOLBAR_HEIGHT)),
            size(viewport.width, viewport.height - px(ui::TOOLBAR_HEIGHT)),
        );
        let found = bubble::find(self.window, &self.about, page);
        // Drawn again in this frame, if it's still there: gone from the page, it's not pointed at
        // where it was. Where that is is known in the next one.
        bubble::forget(self.window);
        if self.found != found {
            self.found = found;
            window.request_animation_frame();
        }
        let measured = self.measured.get();
        let Some(measured) = measured.filter(|_| found.is_some() || self.waited >= WAIT_FRAMES)
        else {
            self.waited = self.waited.saturating_add(1);
            window.request_animation_frame();
            return None;
        };
        if self.shown.is_none() {
            self.shown = Some(crate::now(cx));
        }
        let pointing = found.map(|(about, _)| about);
        if self.pointing != Some(pointing) {
            self.pointing = Some(pointing);
            match pointing {
                Some(about) => debug_log(format_args!("question points at {}", about.describe())),
                None => debug_log(format_args!("question in the middle of the window")),
            }
        }
        let placed = match found {
            Some((about, at)) => bubble::Placed::beside(about, at, measured, viewport),
            None => bubble::Placed::middle(measured, viewport),
        };
        Some((placed, found))
    }
}

impl Render for Question {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let placed = self.place(window, cx);
        // Coming up, unless Reduce Motion is on.
        let shown = match self.shown {
            Some(at) if !cx.reduce_motion() => {
                let since = crate::now(cx).saturating_duration_since(at);
                (since.as_secs_f32() / APPEAR.as_secs_f32()).min(1.)
            }
            Some(_) => 1.,
            None => 0.,
        };
        if placed.is_some() && shown < 1. {
            window.request_animation_frame();
        }
        let words = &self.words;
        // Cancel, then the answer: red when it loses something, the accent's blue when not; OK
        // alone when it only says something.
        let answers = match words.tell {
            true => div().child(
                ui::small_key_button("yes", words.yes, "↩", ButtonKind::Plain, &theme).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.answer(Answer::Yes, cx)),
                ),
            ),
            false => {
                let kind = match words.loses {
                    true => ButtonKind::Destructive,
                    false => ButtonKind::Primary,
                };
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        ui::small_key_button("no", "Cancel", "Esc", ButtonKind::Plain, &theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.answer(Answer::No, cx)
                            })),
                    )
                    .child(
                        ui::small_key_button("yes", words.yes, "↩", kind, &theme).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.answer(Answer::Yes, cx)),
                        ),
                    )
            }
        };
        let choices = match self.choices.is_empty() {
            true => None,
            false => Some(self.render_choices(&theme, window, cx)),
        };
        // The keys that pick, beside the answers.
        let keys = choices.is_some().then(|| {
            div()
                .flex()
                .gap(px(4.))
                .children(["←", "→"].map(|key| ui::key_hint(key, &theme)))
                .child(
                    div()
                        .ml(px(2.))
                        .text_size(ui_px(12.5))
                        .line_height(ui_px(17.))
                        .text_color(theme.secondary_text)
                        .child("pick"),
                )
        });
        let measured = self.measured.clone();
        let tail = placed.and_then(|(placed, _)| placed.tail);
        let bubble = div()
            .id("question-bubble")
            .relative()
            .w(px(bubble::WIDTH))
            .pt(px(16.))
            .px(px(18.))
            .pb(px(14.))
            .rounded(px(16.))
            .bg(theme.tab_pill)
            .shadow(theme::bubble_shadow(&theme))
            .opacity(shown)
            // A click on it stays there (and keeps the keyboard here).
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                div()
                    .text_size(ui_px(17.))
                    .line_height(ui_px(23.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(words.title.clone()),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(ui_px(14.5))
                    .line_height(ui_px(21.))
                    .text_color(theme.secondary_text)
                    .child(words.detail.clone()),
            )
            .children(choices)
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .items_center()
                    .children(keys)
                    .child(div().flex_1())
                    .child(answers),
            )
            .children(tail.map(|(side, along)| bubble::tail(side, along, theme.tab_pill)))
            .child(
                canvas(
                    move |bounds, _, _| {
                        measured.set(Some(bounds.size));
                        log_position("question".into(), bounds.center());
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        let origin = placed.map_or(point(px(0.), px(0.)), |(placed, _)| placed.origin);
        div()
            .id("question")
            .key_context(match self.choices.is_empty() {
                true => "Modal",
                false => "Modal Choosing",
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::next_line))
            .on_action(cx.listener(Self::previous_line))
            .on_action(cx.listener(Self::next_option))
            .on_action(cx.listener(Self::previous_option))
            .on_action(cx.listener(|this, _: &Yes, _, cx| this.answer(Answer::Yes, cx)))
            .on_action(cx.listener(|this, _: &No, _, cx| this.answer(Answer::No, cx)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // Nothing under it takes the mouse; a click beside the bubble is a no.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.answer(Answer::No, cx)),
            )
            .font_family(theme::SANS)
            .text_color(theme.text)
            // The page dimmed around what it's about (all of it, about nothing found there).
            .children(placed.map(|(_, found)| {
                let dim = match found {
                    Some(_) => theme.question_dim,
                    None => black().opacity(0.2),
                };
                bubble::dim(found, dim.opacity(shown))
            }))
            .child(
                anchored()
                    .position_mode(AnchoredPositionMode::Window)
                    .position(origin)
                    .child(bubble),
            )
    }
}

/// What failed, as the log has it, when it can't be known whether a key asks first.
const CANT_ASK: &str = "read whether it asks first";

/// A question open over a page, and what's done with its answer.
pub struct Asking {
    question: Entity<Question>,
    _subscription: Subscription,
}

/// A window that asks over its page: the main window and a message's own window.
pub trait Asks: Sized + 'static {
    /// Where its open question is kept (`Asking::render` draws it).
    fn asking(&mut self) -> &mut Option<Asking>;
    /// The keyboard to the page: a question had it, and nothing before that.
    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Whether what a question's `about` is still on the page (a button is, as its page is; the
    /// subject doesn't say: the message it's asked about, beside it in `about`, does).
    fn still_shows(&self, about: About, cx: &App) -> bool;
    /// Does `action` to message `id`, asked or not.
    fn act_on(
        &mut self,
        action: MailAction,
        id: EmailId,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Does `action` to each of messages `ids` (rows marked, or a count's), asked or not.
    fn act_on_all(
        &mut self,
        action: MailAction,
        ids: &[EmailId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for &id in ids {
            self.act_on(action, id, window, cx);
        }
    }
}

/// What a question about doing `ask` to message `id` points at: what's done to its thread, at the
/// thread's subject; what's done about its sender, at who wrote it, or the subject with them off
/// the page. In a list, at its row.
fn about(ask: Ask, id: EmailId) -> Vec<About> {
    match ask {
        Ask::Trash | Ask::Spam | Ask::Discard => {
            vec![About::Subject, About::Sender(id), About::Row(id)]
        }
        Ask::News | Ask::OutOfNews | Ask::Block => {
            vec![About::Sender(id), About::Subject, About::Row(id)]
        }
    }
}

/// Does `action` to message `id`, once asked, if it asks first (`mail::asks_first`): moving a
/// sender to News or out of it, an approved sender's message to spam, blocking them, a thread to
/// the Trash. Not knowing whether it does (an error, logged), it does nothing.
pub fn act<T: Asks>(
    this: &mut T,
    action: MailAction,
    id: EmailId,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let asks = mail::asks_first(cx.store(), action, id);
    let Some(asks) = asks.log_err(CANT_ASK) else {
        return;
    };
    let Some((ask, sender)) = asks else {
        return this.act_on(action, id, window, cx);
    };
    let what = ask.what(id, &sender);
    let question = Words::about(ask, &sender);
    let about = about(ask, id);
    self::ask(
        this,
        question,
        what,
        about,
        window,
        cx,
        move |this, window, cx| this.act_on(ask.action(), id, window, cx),
    );
}

/// Does `action` to each of messages `ids`, once asked, if any of them asks first: asked once,
/// about all of them (`Words::about_many`; about the one, if it's one).
pub fn act_all<T: Asks>(
    this: &mut T,
    action: MailAction,
    ids: Vec<EmailId>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let asks = mail::any_asks_first(cx.store(), action, &ids);
    let Some(asks) = asks.log_err(CANT_ASK) else {
        return;
    };
    let Some((ask, sender)) = asks else {
        return this.act_on_all(action, &ids, window, cx);
    };
    let (what, question, about) = match ids[..] {
        [id] => (
            ask.what(id, &sender),
            Words::about(ask, &sender),
            about(ask, id),
        ),
        _ => (
            ask.what_of_many(ids.len()),
            Words::about_many(ask, ids.len()),
            vec![About::Marks, About::Row(ids[0])],
        ),
    };
    self::ask(
        this,
        question,
        what,
        about,
        window,
        cx,
        move |this, window, cx| this.act_on_all(ask.action(), &ids, window, cx),
    );
}

/// The mail changed under the page: a question about what's gone from it (moved on another
/// device, say) is a no.
pub fn mail_changed<T: Asks>(this: &mut T, cx: &mut Context<T>) {
    let Some(Asking { question, .. }) = this.asking() else {
        return;
    };
    let question = question.clone();
    let about = question.read(cx).about.clone();
    if !about.iter().any(|&about| this.still_shows(about, cx)) {
        question.update(cx, |question, cx| question.answer(Answer::No, cx));
    }
}

/// Asks `question` beside what it's `about` (the first of them on the page; none, in the middle
/// of the window), with the keyboard, and logs `asked about WHAT`. Yes logs `went ahead with WHAT`
/// and calls `yes`; no logs `cancelled WHAT`. Either way the question goes, and the keyboard back
/// to what had it before (a search's results, say, not its field), if the question still had it
/// (no if something else took it).
pub fn ask<T: Asks>(
    this: &mut T,
    question: Words,
    what: String,
    about: Vec<About>,
    window: &mut Window,
    cx: &mut Context<T>,
    yes: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) {
    ask_to_pick(
        this,
        question,
        what,
        about,
        window,
        cx,
        move |this, _, window, cx| yes(this, window, cx),
    );
}

/// `ask`, where the question has something to pick (`Words::merge_contacts`): yes calls `yes` with
/// what's picked.
pub fn ask_to_pick<T: Asks>(
    this: &mut T,
    question: Words,
    what: String,
    about: Vec<About>,
    window: &mut Window,
    cx: &mut Context<T>,
    yes: impl Fn(&mut T, Vec<MergePick>, &mut Window, &mut Context<T>) + 'static,
) {
    log::info!("asked about {what}");
    open(this, question, what, about, window, cx, yes);
}

/// Says `words` beside what they're `about`, as a question's asked, with OK alone (Return, or
/// Escape): nothing's done either way.
pub fn tell<T: Asks>(
    this: &mut T,
    words: Words,
    about: Vec<About>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let what = words.title.to_lowercase();
    open(this, words, what, about, window, cx, |_, _, _, _| {});
}

/// The question (or what's said), open over the page.
fn open<T: Asks>(
    this: &mut T,
    question: Words,
    what: String,
    about: Vec<About>,
    window: &mut Window,
    cx: &mut Context<T>,
    yes: impl Fn(&mut T, Vec<MergePick>, &mut Window, &mut Context<T>) + 'static,
) {
    let tell = question.tell;
    let question = cx.new(|cx| Question::new(question, about, window, cx));
    let focus_handle = question.read(cx).focus_handle.clone();
    let before = window.focused(cx);
    window.focus(&focus_handle, cx);
    let subscription = cx.subscribe_in(
        &question,
        window,
        move |this, question, answer: &Answer, window, cx| {
            let had_keyboard = question.read(cx).focus_handle.is_focused(window);
            *this.asking() = None;
            match &before {
                Some(before) if had_keyboard => window.focus(before, cx),
                None if had_keyboard => this.focus_page(window, cx),
                _ => {}
            }
            match (answer, tell) {
                (_, true) => log::info!("closed {what}"),
                (Answer::Yes, false) => {
                    log::info!("went ahead with {what}");
                    let picks = question.read(cx).choices.picks();
                    yes(this, picks, window, cx)
                }
                (Answer::No, false) => log::info!("cancelled {what}"),
            }
            cx.notify();
        },
    );
    *this.asking() = Some(Asking {
        question,
        _subscription: subscription,
    });
    cx.notify();
}

/// "Permanently delete this thread", under the thread of message `id` in the Trash: asks first,
/// saying how many of its messages go for good, and logs `asked about deleting the thread of
/// email N`; yes calls `yes`, which deletes it (`Mail::delete_thread`) and goes on from it. With
/// nothing in it to delete (not in the Trash), it doesn't ask.
pub fn delete_thread<T: Asks>(
    this: &mut T,
    id: EmailId,
    window: &mut Window,
    cx: &mut Context<T>,
    yes: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) {
    let store = cx.store();
    let count = (|| {
        let thread = store.thread_of(id)?.context("the message is gone")?;
        store.to_destroy(Purge::Thread(thread))
    })();
    let Some(count) = count.log_err("count the thread's messages") else {
        return;
    };
    if count == 0 {
        return;
    }
    let question = Words::delete_thread(count);
    let what = format!("deleting the thread of email {id}");
    let about = vec![About::Subject, About::Button("delete-thread")];
    ask(this, question, what, about, window, cx, yes);
}

/// What brings a draft back once it's discarded (`Words::discard_draft`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// ⌘Z.
    Undo,
    /// ⌘Z, but not here: a message's own window undoes only what's typed in it.
    UndoInMainWindow,
    /// It's gone already: there's no draft to bring back.
    Nothing,
}

/// What a question about deleting mail for good says of it: ⌘Z doesn't bring it back, and the
/// recovery archive (`recovery.rs`) has it a while still.
fn for_good() -> String {
    format!(
        "It can't be undone. A recovery copy stays on this Mac for up to {} days.",
        crate::recovery::KEPT_DAYS
    )
}

/// Asks `question` over the page of whatever window this is (the main one, or a message's own),
/// for a view in it that doesn't ask itself; yes calls `yes`.
pub fn ask_in_window(
    question: Words,
    what: String,
    about: Vec<About>,
    window: &mut Window,
    cx: &mut App,
    yes: impl Fn(&mut Window, &mut App) + 'static,
) {
    if let Some(Some(root)) = window.root::<crate::root::Root>() {
        root.update(cx, |root, cx| {
            ask(
                root,
                question,
                what,
                about,
                window,
                cx,
                move |_, window, cx| yes(window, cx),
            )
        });
    } else if let Some(Some(message)) = window.root::<crate::email_window::EmailWindow>() {
        message.update(cx, |message, cx| {
            ask(
                message,
                question,
                what,
                about,
                window,
                cx,
                move |_, window, cx| yes(window, cx),
            )
        });
    } else {
        log::error!("no window to ask in about {what}");
    }
}

/// What's asked: the title, what it does, and the yes button; whether saying yes loses
/// something (mail to Spam or Blocked, deleted for good, replaced): its button's red. Or what's
/// said (`tell`), with OK alone.
pub struct Words {
    title: String,
    detail: String,
    yes: &'static str,
    loses: bool,
    tell: bool,
    /// What there is to pick in it (`choices.rs`): merging contacts that differ.
    choices: Vec<MergeChoice>,
}

impl Words {
    fn question(
        title: impl Into<String>,
        detail: impl Into<String>,
        yes: &'static str,
        loses: bool,
    ) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            yes,
            loses,
            tell: false,
            choices: Vec::new(),
        }
    }

    /// About `sender`'s mail (`mail::asks_first`).
    fn about(ask: Ask, sender: &Address) -> Self {
        let name = sender.short();
        let email = &sender.email;
        let (title, detail, yes) = match ask {
            Ask::News => (
                format!("Move {name} to News?"),
                format!(
                    "Mail from {email} will arrive in News from now on, not in the inbox. What's \
                     in the inbox from them moves there now."
                ),
                "Move to News",
            ),
            Ask::Spam => (
                "Move to Spam?".to_string(),
                format!(
                    "You approved {email}. This message of theirs moves to Spam; the rest of \
                     their mail stays where it is."
                ),
                "Move to Spam",
            ),
            Ask::OutOfNews => (
                format!("Move {name} out of News?"),
                format!(
                    "Mail from {email} will arrive in the inbox from now on, not in News. What's \
                     in the latest news from them moves to Sort through now; News's archive and \
                     Read later keep theirs."
                ),
                "Move to Inbox",
            ),
            Ask::Block => (
                format!("Block {name}?"),
                format!(
                    "You approved {email}. Blocked, all their mail goes to Blocked, now and from \
                     now on, and none of it loads from the web."
                ),
                "Block",
            ),
            Ask::Trash => (
                "Move to Trash?".to_string(),
                format!(
                    "This message's thread moves to the Trash, where it's deleted for good after \
                     {TRASH_DAYS} days."
                ),
                "Move to Trash",
            ),
            Ask::Discard => return Words::discard_draft(Back::Undo),
        };
        let loses = ask.loses();
        Words::question(title, detail, yes, loses)
    }

    /// Whether to discard a draft, being written or in Drafts, and what would bring it `back`.
    pub fn discard_draft(back: Back) -> Self {
        let detail = match back {
            Back::Undo => "It's deleted, not moved to the Trash. ⌘Z brings it back until you quit.",
            Back::UndoInMainWindow => {
                "It's deleted, not moved to the Trash. ⌘Z in the main window brings it back until \
                 you quit."
            }
            Back::Nothing => "It was deleted elsewhere: what you've written since goes for good.",
        };
        Words::question("Discard this draft?", detail, "Discard", true)
    }

    /// About `count` messages marked at once (`MailList::targets`), some of which ask (an
    /// approved sender's to Spam, say): asked once for all of them.
    pub fn about_many(ask: Ask, count: usize) -> Self {
        let (title, detail, yes) = match ask {
            Ask::News => (
                format!("Move the senders of {count} messages to News?"),
                "Mail from them will arrive in News from now on, not in the inbox. What's in the \
                 inbox from them moves there now."
                    .to_string(),
                "Move to News",
            ),
            Ask::Spam => (
                format!("Move {count} messages to Spam?"),
                "You approved some of their senders. These messages move to Spam; the rest of \
                 their mail stays where it is."
                    .to_string(),
                "Move to Spam",
            ),
            Ask::OutOfNews => (
                format!("Move the senders of {count} messages out of News?"),
                "Mail from them will arrive in the inbox from now on, not in News. What's in the \
                 latest news from them moves to Sort through now; News's archive and Read later \
                 keep theirs."
                    .to_string(),
                "Move to Inbox",
            ),
            Ask::Block => (
                format!("Block the senders of {count} messages?"),
                "You approved some of them. Blocked, all their mail goes to Blocked, now and from \
                 now on, and none of it loads from the web."
                    .to_string(),
                "Block",
            ),
            Ask::Trash => (
                format!("Move {count} messages to Trash?"),
                format!(
                    "Their threads move to the Trash, where they're deleted for good after \
                     {TRASH_DAYS} days."
                ),
                "Move to Trash",
            ),
            Ask::Discard => (
                format!("Discard {count} drafts?"),
                "They're deleted, not moved to the Trash. ⌘Z brings them back until you quit."
                    .to_string(),
                "Discard",
            ),
        };
        let loses = ask.loses();
        Words::question(title, detail, yes, loses)
    }

    /// Whether to block `contact` (`e` on the index or their page): all their mail goes to
    /// Blocked.
    pub fn block_contact(contact: &Contact) -> Self {
        let name = contact.shown_name();
        let email = contact.first_address();
        Words::question(
            format!("Block {name}?"),
            format!(
                "All mail from {email} goes to Blocked, now and from now on, and none of it loads \
                 from the web."
            ),
            "Block",
            true,
        )
    }

    /// Whether to block `count` contacts marked on the index.
    pub fn block_contacts(count: usize) -> Self {
        Words::question(
            format!("Block {count} contacts?"),
            "All their mail goes to Blocked, now and from now on, and none of it loads \
                     from the web."
                .to_string(),
            "Block",
            true,
        )
    }

    /// Whether to connect `account` (Settings' Account), its mail replacing what's here
    /// (`Store::replace_account`): `previous`'s, if the database synced with another account.
    pub fn replace_mail(
        account: &SyncAccount,
        previous: Option<&SyncAccount>,
        here: MailHere,
    ) -> Self {
        let plural = |count: usize, one: &str, many: &str| match count {
            1 => format!("1 {one}"),
            _ => format!("{count} {many}"),
        };
        let messages = plural(here.messages, "message", "messages");
        let whose = match (previous, here.messages) {
            (Some(previous), 0) => format!("{}'s here", previous.username),
            (Some(previous), _) => format!("{}'s {messages} here", previous.username),
            (None, _) => format!("the {messages} here"),
        };
        let mut detail = format!("{}'s mail replaces {whose}", account.username);
        if here.contacts > 0 {
            let contacts = plural(here.contacts, "contact", "contacts");
            detail.push_str(&format!(", and the {contacts} but you"));
        }
        detail.push('.');
        if here.pending > 0 {
            let changes = plural(here.pending, "change", "changes");
            let are = if here.pending == 1 { "is" } else { "are" };
            detail.push_str(&format!(
                " {changes} not sent to the server yet {are} lost."
            ));
        }
        detail.push_str(" Your card, signatures and language rules stay.");
        Words::question("Replace the mail on this Mac?", detail, "Replace", true)
    }

    /// Whether to empty the Trash ("Permanently delete all", under its mail), `count` messages
    /// deleted for good.
    pub fn empty_trash(count: usize) -> Self {
        let messages = match count {
            1 => "the message".to_string(),
            count => format!("all {count} messages"),
        };
        Words::question(
            "Permanently delete all?",
            format!(
                "This permanently deletes {messages} in the Trash. {}",
                for_good()
            ),
            "Delete all",
            true,
        )
    }

    /// Whether to empty Spam ("Permanently delete all spam", under its mail): `count.doomed`
    /// messages deleted for good, and `count.kept`, come in the last `SPAM_GRACE_SECONDS`,
    /// staying.
    pub fn empty_spam(count: SpamCount) -> Self {
        let messages = match (count.doomed, count.kept) {
            (1, 0) => "the message".to_string(),
            (doomed, 0) => format!("all {doomed} messages"),
            (1, _) => "1 message".to_string(),
            (doomed, _) => format!("{doomed} messages"),
        };
        let seconds = SPAM_GRACE_SECONDS;
        let kept = match count.kept {
            0 => String::new(),
            1 => format!(" The one that came in the last {seconds} seconds stays."),
            kept => format!(" The {kept} that came in the last {seconds} seconds stay."),
        };
        Words::question(
            "Permanently delete all spam?",
            format!(
                "This permanently deletes {messages} in Spam.{kept} {}",
                for_good()
            ),
            "Delete all",
            true,
        )
    }

    /// Spam's "Permanently delete all spam" with nothing there from before the last
    /// `SPAM_GRACE_SECONDS`: why nothing's deleted, `kept` messages staying.
    pub fn nothing_to_delete_yet(kept: usize) -> Self {
        let seconds = SPAM_GRACE_SECONDS;
        let detail = match kept {
            1 => format!(
                "The message in Spam came in the last {seconds} seconds. It stays until it's been \
                 here {seconds} seconds, so you can look at it first."
            ),
            2 => format!(
                "Both messages in Spam came in the last {seconds} seconds. They stay until they've \
                 been here {seconds} seconds, so you can look at them first."
            ),
            kept => format!(
                "All {kept} messages in Spam came in the last {seconds} seconds. They stay until \
                 they've been here {seconds} seconds, so you can look at them first."
            ),
        };
        Words {
            title: "Nothing to delete yet".into(),
            detail,
            yes: "OK",
            loses: false,
            tell: true,
            choices: Vec::new(),
        }
    }

    /// Whether to delete a thread in the Trash for good ("Permanently delete this thread"),
    /// `count` messages.
    pub fn delete_thread(count: usize) -> Self {
        let messages = match count {
            1 => "its message".to_string(),
            count => format!("all {count} of its messages"),
        };
        Words::question(
            "Permanently delete this thread?",
            format!("This permanently deletes {messages}. {}", for_good()),
            "Delete thread",
            true,
        )
    }

    /// Whether to merge contacts (`m` on the index) as `merging` says, into the gold dot's (or me,
    /// or the first: `ContactList::merge`): the others' addresses go after its own, and what they
    /// differ in is picked.
    pub fn merge_contacts(merging: Merging) -> Self {
        let name = merging.into.shown_name();
        let count = merging.others.len() + 1;
        let addresses: usize = (merging.others.iter())
            .map(|other| other.addresses.len())
            .sum();
        let theirs = match addresses {
            1 => "Their address goes".to_string(),
            addresses => format!("Their {addresses} addresses go"),
        };
        // Where their mail goes is picked, or it's all the same.
        let picks_mail = (merging.choices.iter()).any(|choice| choice.field == MergeField::Mail);
        let mail = match picks_mail {
            true => String::new(),
            false => format!(", and their mail where {name}'s goes"),
        };
        let others = match count {
            2 => "The other contact goes".to_string(),
            count => format!("The other {} contacts go", count - 1),
        };
        let mut words = Words::question(
            format!("Merge {count} contacts into {name}?"),
            format!("{theirs} after {name}'s{mail}. {others}. It can't be undone."),
            "Merge",
            false,
        );
        words.choices = merging.choices;
        words
    }
}

impl Asking {
    /// Over the page (its parent is `relative`), above menus and a flying envelope: the bubble
    /// where its window has what it's about.
    pub fn render(&self) -> impl IntoElement + use<> {
        deferred(self.question.clone()).priority(ui::layer::QUESTION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ContactId, MergeOption};

    #[test]
    fn emptying_the_trash_says_how_many_go() {
        let detail = |count| Words::empty_trash(count).detail;
        assert_eq!(
            detail(1),
            "This permanently deletes the message in the Trash. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        assert_eq!(
            detail(3),
            "This permanently deletes all 3 messages in the Trash. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
    }

    #[test]
    fn emptying_spam_says_how_many_go_and_how_many_that_just_came_in_stay() {
        let detail = |doomed, kept| Words::empty_spam(SpamCount { doomed, kept }).detail;
        assert_eq!(
            detail(1, 0),
            "This permanently deletes the message in Spam. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        assert_eq!(
            detail(4, 0),
            "This permanently deletes all 4 messages in Spam. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        assert_eq!(
            detail(1, 1),
            "This permanently deletes 1 message in Spam. The one that came in the last 30 \
             seconds stays. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        assert_eq!(
            detail(4, 2),
            "This permanently deletes 4 messages in Spam. The 2 that came in the last 30 \
             seconds stay. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
    }

    #[test]
    fn deleting_a_thread_says_how_many_of_its_messages_go() {
        let detail = |count| Words::delete_thread(count).detail;
        assert_eq!(
            detail(1),
            "This permanently deletes its message. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        assert_eq!(
            detail(3),
            "This permanently deletes all 3 of its messages. It can't be undone. \
             A recovery copy stays on this Mac for up to 37 days."
        );
        let words = Words::delete_thread(1);
        assert_eq!(words.title, "Permanently delete this thread?");
        assert_eq!(words.yes, "Delete thread");
    }

    #[test]
    fn merging_contacts_names_the_one_they_merge_into() {
        let jana = Contact {
            id: ContactId(1),
            name: "Jana Nováková".into(),
            company: String::new(),
            addresses: vec!["jana@example.sk".into()],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        };
        let other = |id, addresses: &[&str]| Contact {
            id: ContactId(id),
            addresses: addresses.iter().map(ToString::to_string).collect(),
            ..jana.clone()
        };
        let merging = |others, choices| Merging {
            into: jana.clone(),
            others,
            choices,
        };
        let one = other(2, &["jana@work.example"]);
        let two = Words::merge_contacts(merging(vec![one.clone()], vec![]));
        assert_eq!(two.title, "Merge 2 contacts into Jana Nováková?");
        assert_eq!(
            two.detail,
            "Their address goes after Jana Nováková's, and their mail where Jana Nováková's goes. \
             The other contact goes. It can't be undone."
        );
        assert_eq!(two.yes, "Merge");
        let more = other(3, &["a@example.sk", "b@example.sk", "c@example.sk"]);
        let three = Words::merge_contacts(merging(vec![one.clone(), more], vec![])).detail;
        assert!(three.starts_with("Their 4 addresses go after"));
        assert!(three.contains("The other 2 contacts go."));
        // Where their mail goes is picked: it isn't said.
        let option = |id, says: &str| MergeOption {
            of: ContactId(id),
            says: says.into(),
        };
        let choice = MergeChoice {
            field: MergeField::Mail,
            options: vec![option(1, "Inbox"), option(2, "News")],
        };
        let picked = Words::merge_contacts(merging(vec![one], vec![choice]));
        assert_eq!(
            picked.detail,
            "Their address goes after Jana Nováková's. The other contact goes. It can't be \
             undone."
        );
        assert_eq!(picked.choices.len(), 1);
    }

    #[test]
    fn a_question_about_a_sender_names_them() {
        let sender = Address::new("Jana Nováková", "jana@example.com");
        let news = Words::about(Ask::News, &sender);
        assert_eq!(news.title, format!("Move {} to News?", sender.short()));
        assert!(news.detail.contains("jana@example.com"));
        assert_eq!(news.yes, "Move to News");
        assert_eq!(Words::about(Ask::Spam, &sender).yes, "Move to Spam");
        assert_eq!(Words::about(Ask::Block, &sender).yes, "Block");
        let out = Words::about(Ask::OutOfNews, &sender);
        assert_eq!(out.title, format!("Move {} out of News?", sender.short()));
        assert!(out.detail.contains("jana@example.com"));
        assert_eq!((out.yes, out.loses), ("Move to Inbox", false));
    }

    #[test]
    fn moving_to_the_trash_says_how_long_it_keeps_mail() {
        let sender = Address::new("Jana Nováková", "jana@example.com");
        let one = Words::about(Ask::Trash, &sender);
        assert_eq!(one.title, "Move to Trash?");
        assert!(one.detail.contains(&format!("after {TRASH_DAYS} days")));
        assert_eq!((one.yes, one.loses), ("Move to Trash", true));
        let three = Words::about_many(Ask::Trash, 3);
        assert_eq!(three.title, "Move 3 messages to Trash?");
        assert!(three.detail.contains(&format!("after {TRASH_DAYS} days")));
    }
}

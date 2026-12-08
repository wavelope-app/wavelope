//! A message in full, on a sheet of paper: its text and its attachments, with who wrote it beside
//! the sheet, as in a conversation (`margin.rs`): their picture, name and when, on the left; mine
//! on the right. Its subject is a heading in the middle of the page, above the sheet (a thread's,
//! its first message's, above them all: the sheets don't repeat it). When it came is under the
//! name, "3 hours ago" (a click shows the date in full, everywhere, until clicked again). A new or
//! blocked sender's whole address is in a band under the subject, with Approve and Block
//! (`render_band`). What's done to a message is done with the keys (⌘/ lists them): there are no
//! buttons beside it. In the main window or a window of its own.
//!
//! A message in a thread shows with the others, oldest first, each in full on a sheet of its
//! own, one under the other (`GAP` apart).
//!
//! The current message (the one the keys act on) is lifted, as a list's selected one is: as big as
//! a message on its own, while the others are a touch smaller (`SMALLER`), all of each, about its
//! middle. As in a list, each message's place in the column is as tall as its sheet lying with
//! the others, and lifted it grows over the gaps around it (`Sizing`): it grows as the one before
//! shrinks back, and nothing else moves. j and k go from one to the next, g and G to the first and
//! the last, the column gliding up or down until it's a little above the middle of the page, or
//! at its top if it's taller than the page (the first message: the top of everything)
//! (`glide::Glide`); a click on a sheet makes it the current one. Opened further down a thread, a
//! message is a little above the middle of the page the same way. The mouse moving over a sheet
//! makes it the current one too, as in a list (`hover`).
//!
//! An unread message's sheet has its top right corner folded down, lined blue, as in a list; read,
//! it unfolds, turning over on the fold until it lies flat (marked unread, it folds back down:
//! `fold.rs`).
//!
//! An unread message is marked read once it's been the current one for a few seconds
//! (`MARK_READ_AFTER`), from when the bottom of its sheet is on the page (read to its end): in
//! its bottom left corner, where the eye is at the end of the text, a ring fills up in green,
//! "Marking as read", and then it's gone, the folded corner unfolding. Going elsewhere sooner
//! leaves it unread.
//!
//! A reply is written at the bottom of the thread (`reply`), on a sheet under the others, with its
//! buttons along the bottom of its sheet.
//!
//! Mail from a sender who isn't approved never loads images or other remote content. (Phase 2
//! shows the text part only, so nothing remote loads for anyone yet; the band says what would.)

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use gpui::{
    Action, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle,
    Focusable, Global, Hsla, MouseButton, PathBuilder, Pixels, ScrollEvent, ScrollHandle,
    SharedString, Subscription, Task, Window, canvas, div, point, prelude::*, px,
};

use crate::address;
use crate::attachments;
use crate::compose::{self, ComposeEvent, ComposeKind, ComposeView, Place};
use crate::debug_log;
use crate::flight::Landing;
use crate::fold::{self, Folding};
use crate::format;
use crate::glide::Glide;
use crate::keys::{
    ApproveSender, FirstEmail, HalfPageDown, HalfPageUp, LastEmail, NextEmail, OpenOriginal,
    PreviousEmail, ScrollDown, ScrollUp, ToggleBlock, ToggleQuote,
};
use crate::layout::{Layout, log_position};
use crate::lift::Lifts;
use crate::mail;
use crate::margin::{self, Side, Who};
use crate::original;
use crate::power::PowerProgress;
use crate::rich::{self, Rich};
use crate::root;
use crate::store::{Attachment, Email, EmailSummary, Mailbox, Sender, Store};
use crate::text_field::{TextField, TextFieldEvent};
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

/// The space above the subject.
pub const TOP: f32 = ui::PAGE_TOP;
/// The room under the last sheet.
const BOTTOM_ROOM: f32 = 120.;
/// The subject, a heading above the sheets: its size and its line (in the interface's scale),
/// and the room under it.
const HEADING_SIZE: f32 = 30. * UI_SCALE;
const HEADING_LINE_HEIGHT: f32 = 38. * UI_SCALE;
const HEADING_GAP: f32 = 24.;
/// How often "3 minutes ago" is brought up to date.
const DATE_REFRESH: Duration = Duration::from_secs(30);
/// How long a message is the current one before it's marked read.
pub const MARK_READ_AFTER: Duration = Duration::from_secs(3);
/// The ring that fills up meanwhile, and its line.
const RING_SIZE: f32 = 13.;
const RING_STROKE: f32 = 2.;
/// Inside a sheet, around what's on it, and above its first line.
pub const SHEET_PADDING: f32 = 44.;
const SHEET_PADDING_TOP: f32 = 34.;
/// The countdown's line, in the sheet's bottom left corner (in the interface's scale).
const HEADER_LINE_HEIGHT: f32 = 24. * UI_SCALE;
/// Who wrote it, beside the sheet: how far down from its top (a little above its first line).
const MARGIN_TOP: f32 = 16.;
/// Under the band about a sender who isn't approved, before the first sheet.
const BAND_GAP: f32 = 24.;
/// An unread message's folded corner, along each edge (a list's is a little smaller).
const FOLD: f32 = 24.;
/// Between a thread's sheets: close, as a conversation.
const GAP: f32 = 16.;
/// Opened further down a thread, how many frames the column may stay hidden waiting to be laid
/// out, before the message opened is put a little above the middle of the page (one, normally).
const SETTLE_FRAMES: u8 = 4;
/// In a thread, the messages but the current one are this much smaller (a very tall one less:
/// `Sizing`).
const SMALLER: f32 = 0.98;
/// How far, at most, the current message's sheet in a thread reaches past its place in the
/// column, above and below, into the gaps around it: half of one.
const REACH: f32 = GAP / 2.;
/// The text of a message (and of one being written): its own size, not the interface's
/// (`theme::UI_SCALE`). 20/31, picked with the font in `references/message-fonts.html`.
pub const BODY_SIZE: f32 = 20.;
pub const BODY_LINE_HEIGHT: f32 = 31.;

/// Dates above messages in full ("Saturday, 5 December 2026 at 07:36") rather than how long ago.
/// A click on one switches, in every window, and it's remembered.
struct FullDates(bool);

impl Global for FullDates {}

const FULL_DATES_SETTING: &str = "full_dates";

pub fn init(cx: &mut App) {
    let full = cx
        .global::<Store>()
        .setting(FULL_DATES_SETTING)
        .ok()
        .flatten()
        .is_some_and(|full| full == "1");
    cx.set_global(FullDates(full));
}

fn full_dates(cx: &App) -> bool {
    cx.try_global::<FullDates>().is_some_and(|full| full.0)
}

fn toggle_full_dates(cx: &mut App) {
    let full = !full_dates(cx);
    cx.set_global(FullDates(full));
    cx.global::<Store>()
        .set_setting(FULL_DATES_SETTING, if full { "1" } else { "0" });
    if full {
        debug_log(format_args!("showed dates in full"));
    } else {
        debug_log(format_args!("showed dates as time ago"));
    }
    cx.refresh_windows();
}

/// A message's date, in full or as how long ago.
fn date_text(time: DateTime<Utc>, full: bool) -> String {
    if full {
        format::full_date(time)
    } else {
        format::time_ago(time, Local::now())
    }
}

/// The date in the form it isn't shown in, under the mouse. It reads which that is each time
/// it's drawn, so a click that switches them switches it too.
struct DateTooltip(DateTime<Utc>);

impl Render for DateTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::tooltip_body(date_text(self.0, !full_dates(cx)).into(), None, cx)
    }
}

/// One message of the thread, in full.
struct Message {
    email: Email,
    sender: Option<Sender>,
    /// The text to select and copy.
    texts: Texts,
    /// The quote at the end of a reply (`Rich::end_quote`) was asked for (`q`): it shows.
    quote_shown: bool,
    /// It has a quote at the end, which `q` (or the box under the text) shows and hides.
    has_quote: bool,
    /// Something went wrong opening one of its attachments.
    notice: Option<SharedString>,
    /// Where its sheet was drawn last, in the window: where it folds up from when it's archived.
    sheet_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// How big it was drawn last, and how far past its place: with `sheet_bounds`, how tall it is
    /// as big as a message on its own, and how much a change of its place moves what's below it.
    drawn: Sizing,
}

impl Message {
    fn new(email: Email, cx: &mut App) -> Self {
        let sender = sender_of(cx.global::<Store>(), &email);
        let texts = Texts::new(cx);
        let has_quote = texts.show(&email, false, cx);
        Self {
            email,
            sender,
            texts,
            quote_shown: false,
            has_quote,
            notice: None,
            sheet_bounds: Rc::default(),
            drawn: Sizing::ON_ITS_OWN,
        }
    }

    /// How tall its sheet is as big as a message on its own, from how it was drawn last. None
    /// before it's been drawn.
    fn full_height(&self) -> Option<f32> {
        let sheet = self.sheet_bounds.get()?;
        Some(sheet.size.height.as_f32() / self.drawn.scale)
    }

    /// The message as it is now, in the fields it had (keeping a selection where the text
    /// hasn't changed).
    fn update(&mut self, email: Email, cx: &mut App) {
        self.sender = sender_of(cx.global::<Store>(), &email);
        self.has_quote = self.texts.show(&email, self.quote_shown, cx);
        self.email = email;
    }
}

/// The current message, unread, on its way to being marked read: from when the bottom of its
/// sheet is on the page, `MARK_READ_AFTER`.
struct Reading {
    id: i64,
    /// Since the bottom of its sheet showed; `None` until then.
    countdown: Option<Countdown>,
}

/// A reply just sent, the message `id` now, where the reply was written: the column keeps the
/// room the reply took (`EmailView::room_below`), so nothing moves.
struct JustSent {
    id: i64,
    /// How tall the reply's sheet was.
    height: f32,
}

struct Countdown {
    started: Instant,
    /// Marks it read, when it's done.
    _timer: Task<()>,
}

pub struct EmailView {
    /// The message opened: the thread shown is its thread.
    opened: i64,
    /// The thread, oldest first, every message in full: just the one when it's on its own.
    messages: Vec<Message>,
    /// The thread's subject, its first message's: the heading above the sheets, to select and
    /// copy.
    subject: Entity<TextField>,
    /// The message the keys act on, by its place in `messages`: the one opened,
    /// until j, k, g, G or a click picks another.
    current: usize,
    /// Powering through (the strip at the bottom of the window says how far): M marks read.
    power: Option<PowerProgress>,
    scroll: ScrollHandle,
    /// In the main window: the message an undone action is flying back to. While it's one of
    /// these, its sheet stays hidden until the envelope lands.
    landing: Option<Landing>,
    reading: Option<Reading>,
    /// A reply being written, at the bottom of the thread.
    reply: Option<Entity<ComposeView>>,
    /// The reply just sent, until the message it is now has been drawn (to measure it).
    just_sent: Option<JustSent>,
    /// Below the last message, past the usual room: what a reply sent took more than the message
    /// it is now, so the column needn't move up when it goes.
    room_below: f32,
    /// Below a reply being written, past the usual room: as much as its top needs to reach the
    /// top of the page (a reply with its quote hidden is short). Kept when it's sent, so the
    /// column doesn't shrink then, and dropped when it's closed.
    reply_room: f32,
    /// The reply has the keyboard (as of the last frame): the current message, the one answered,
    /// stays lifted, and the mouse over the thread doesn't change it.
    reply_focused: bool,
    /// In a thread, the current message is lifted (`SMALLER` says how the others look).
    lifts: Lifts,
    /// The column on its way to the current message (or the end), after j, k, g or G. Scrolling
    /// by hand, Space, a click on a sheet or the reply having the keyboard stop it where it is.
    glide: Option<(Glide, Destination)>,
    /// A thread opened: the first frame lays the column out, hidden, and the next one shows it
    /// with the sheets measured (their places in the column: `Sizing`) and, further down, the
    /// message opened a little above the middle of the page (`offset_of` needs the sizes). How
    /// many frames it may still wait for them (0: settled), in case they never come.
    settling: u8,
    _reply_subscription: Option<Subscription>,
    focus_handle: FocusHandle,
    /// Keeps "3 minutes ago" up to date.
    _refresh: Task<()>,
}

struct Texts {
    /// The sender's address, in the band over a new or blocked sender's mail.
    address: Entity<TextField>,
    body: Entity<TextField>,
    /// The message the body is: a click on one of its inline images opens its attachment.
    email_id: Rc<Cell<i64>>,
    _links: Subscription,
}

impl Texts {
    fn new(cx: &mut App) -> Self {
        let mut field = || cx.new(|cx| TextField::read_only("", cx).addresses());
        let address = field();
        let body = field();
        let email_id = Rc::new(Cell::new(0));
        let id = email_id.clone();
        let _links = cx.subscribe(&body, move |_, event, cx| {
            if let TextFieldEvent::OpenLink(url) = event {
                open_link(id.get(), url, cx);
            }
        });
        Self {
            address,
            body,
            email_id,
            _links,
        }
    }

    /// Shows `email`'s text (keeping a selection where it hasn't changed): without the quote at
    /// the end of a reply unless `quote` (`Rich::without_end_quote`). Returns whether it has
    /// one, shown or not.
    fn show(&self, email: &Email, quote: bool, cx: &mut App) -> bool {
        self.email_id.set(email.id);
        let address = email.from.email.clone();
        self.address
            .update(cx, |field, cx| field.set_read_only_text(&address, cx));
        let shown = rich::shown(email);
        let without = shown.without_end_quote();
        let has_quote = without.is_some();
        let body = match without.filter(|_| !quote) {
            Some(body) => body,
            None => shown,
        };
        // Nothing in it shows as text (a picture, say): its original has it.
        let (body, muted) = if body.has_text() || email.html.is_none() {
            let muted = signature(&body);
            (body, muted)
        } else {
            let note = Rich::plain("Nothing in this message shows as text: its original has it.");
            let all = std::iter::once(0..note.text.len()).collect();
            (note, all)
        };
        self.body
            .update(cx, |field, cx| field.set_rich_text(&body, muted, cx));
        has_quote
    }
}

/// Opens a link clicked in a message: in the browser (in the background for the e2e test, which
/// sets `WATERWAY_OPEN_IN_BACKGROUND`), or for an inline image (`cid:`), its attachment.
fn open_link(email_id: i64, url: &str, cx: &mut App) {
    debug_log(format_args!("opened link {url}"));
    if let Some(content_id) = url.strip_prefix("cid:") {
        let store = cx.global::<Store>();
        let attachment = store.attachments(email_id).ok().and_then(|attachments| {
            attachments
                .into_iter()
                .find(|attachment| attachment.content_id.as_deref() == Some(content_id))
        });
        match attachment.map(|attachment| attachments::open(store, &attachment)) {
            Some(Ok(_)) => {}
            Some(Err(error)) => eprintln!("failed to open {url}: {error:#}"),
            None => eprintln!("no attachment for {url}"),
        }
    } else if std::env::var_os("WATERWAY_OPEN_IN_BACKGROUND").is_some() {
        std::process::Command::new("open")
            .args(["-g", url])
            .spawn()
            .ok();
    } else {
        cx.open_url(url);
    }
}

fn subject_line(email: &Email) -> String {
    if email.subject.trim().is_empty() {
        "(no subject)".to_string()
    } else {
        email.subject.clone()
    }
}

/// A reply going somewhere other than the sender is worth seeing when reviewing spam.
fn reply_to_line(email: &Email) -> Option<String> {
    let reply_to = address::parse_list(&email.reply_to)
        .into_iter()
        .filter(|reply_to| !reply_to.email.eq_ignore_ascii_case(&email.from.email))
        .map(|reply_to| reply_to.display())
        .collect::<Vec<_>>();
    (!reply_to.is_empty()).then(|| format!("Reply to {} (not the sender)", reply_to.join(", ")))
}

/// A message's signature, muted: from its `-- ` line to the end.
fn signature(rich: &Rich) -> Vec<Range<usize>> {
    rich.lines()
        .find(|line| matches!(rich.text[line.clone()].trim_end(), "--"))
        .map(|line| std::iter::once(line.start..rich.text.len()).collect())
        .unwrap_or_default()
}

impl EmailView {
    /// A view of the message with `id` in its thread, or `None` if it's gone.
    pub fn open(id: i64, cx: &mut App) -> Option<Entity<Self>> {
        let emails = match load_thread(cx.global::<Store>(), id) {
            Ok(emails) => emails?,
            Err(error) => {
                eprintln!("failed to load message {id}: {error:#}");
                return None;
            }
        };
        if emails.len() > 1 {
            debug_log(format_args!(
                "showed thread of email {id}: {} messages",
                emails.len()
            ));
        }
        let current = emails.iter().position(|email| email.id == id).unwrap_or(0);
        let messages: Vec<Message> = emails
            .into_iter()
            .map(|email| Message::new(email, cx))
            .collect();
        let subject = cx.new(|cx| TextField::read_only("", cx).centered());
        let settling = if messages.len() > 1 { SETTLE_FRAMES } else { 0 };
        Some(cx.new(|cx| {
            let mut this = Self {
                opened: id,
                messages,
                subject,
                current,
                power: None,
                scroll: ScrollHandle::new(),
                landing: None,
                reading: None,
                reply: None,
                just_sent: None,
                room_below: 0.,
                reply_room: 0.,
                reply_focused: false,
                lifts: Lifts::at_rest(Some(id)),
                glide: None,
                settling,
                _reply_subscription: None,
                focus_handle: cx.focus_handle(),
                _refresh: cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(DATE_REFRESH).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                }),
            };
            this.show_subject(cx);
            // Further down a thread, the message opened is at the top of the page.
            this.jump_to(current, false);
            this.start_reading();
            this
        }))
    }

    /// The current message's id: what an action is about.
    pub fn id(&self) -> i64 {
        self.current().id
    }

    /// The current message.
    pub fn email(&self) -> &Email {
        self.current()
    }

    fn current(&self) -> &Email {
        &self.messages[self.current].email
    }

    /// The messages shown, the thread's (or just the one).
    pub fn thread_ids(&self) -> Vec<i64> {
        self.messages
            .iter()
            .map(|message| message.email.id)
            .collect()
    }

    /// The part of the current message's sheet on screen, in the window. None until it's where
    /// it shows (`settling`).
    pub fn visible_sheet_bounds(&self) -> Option<Bounds<Pixels>> {
        if self.settling > 0 {
            return None;
        }
        let sheet = self.messages[self.current].sheet_bounds.get()?;
        let visible = sheet.intersect(&self.scroll.bounds());
        (visible.size.height > px(0.)).then_some(visible)
    }

    pub fn set_power(&mut self, power: Option<PowerProgress>, cx: &mut Context<Self>) {
        self.power = power;
        cx.notify();
    }

    pub fn set_landing(&mut self, landing: Landing) {
        self.landing = Some(landing);
    }

    /// Reads the thread again (another window may have changed it, or a reply joined it),
    /// keeping the current message. Returns `false` if the message opened is gone.
    pub fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        let emails = match load_thread(cx.global::<Store>(), self.opened) {
            Ok(Some(emails)) => emails,
            Ok(None) => return false,
            Err(error) => {
                eprintln!("failed to reload message {}: {error:#}", self.opened);
                return true;
            }
        };
        if emails.len() != self.messages.len() && emails.len() > 1 {
            debug_log(format_args!(
                "showed thread of email {}: {} messages",
                self.opened,
                emails.len()
            ));
        }
        let current_id = self.id();
        let mut kept: HashMap<i64, Message> = self
            .messages
            .drain(..)
            .map(|message| (message.email.id, message))
            .collect();
        self.messages = emails
            .into_iter()
            .map(|email| match kept.remove(&email.id) {
                Some(mut message) => {
                    message.update(email, cx);
                    message
                }
                None => Message::new(email, cx),
            })
            .collect();
        self.current = self
            .position(current_id)
            .or_else(|| self.position(self.opened))
            .unwrap_or(0);
        self.show_subject(cx);
        // Marked read meanwhile (M, another window): nothing left to mark.
        let current = self.current();
        if current.seen
            || self
                .reading
                .as_ref()
                .is_some_and(|reading| reading.id != current.id)
        {
            self.reading = None;
        }
        cx.notify();
        true
    }

    // MARK: Replying

    /// Writing a reply (or going on with a draft of one), at the bottom of the thread, scrolled
    /// to, with the keyboard in it. One at a time: with one there already, the keyboard goes to
    /// it. `Err` if what it answers is gone.
    pub fn reply(
        &mut self,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if let Some(reply) = self.reply.clone() {
            reply.update(cx, |reply, cx| reply.focus(window, cx));
        } else {
            let reply = ComposeView::open(kind, Place::Thread(self.scroll.clone()), window, cx)?;
            self._reply_subscription = Some(cx.subscribe_in(
                &reply,
                window,
                // Sent, closed or discarded: it goes, and the thread has the keyboard again.
                // Sent, it's in the thread now, the current message, where the reply was.
                |this, reply, event: &ComposeEvent, window, cx| {
                    let height = reply.read(cx).sheet_height();
                    this.reply = None;
                    if !matches!(event, ComposeEvent::Sent { .. }) {
                        this.reply_room = 0.;
                    }
                    window.focus(&this.focus_handle, cx);
                    if let ComposeEvent::Sent { id } = event
                        && this.reload(cx)
                        && let Some(index) = this.position(*id)
                    {
                        this.select(index, false, cx);
                        if let Some(height) = height {
                            this.keep_room_of_reply(*id, height);
                        }
                    }
                    cx.notify();
                },
            ));
            self.reply = Some(reply);
            debug_log(format_args!(
                "replying at the bottom of the thread of email {}",
                self.id()
            ));
        }
        // It's the column's child after the messages: its top at the top of the page.
        self.room_below = 0.;
        self.glide = None;
        self.scroll.scroll_to_top_of_item(self.messages.len());
        cx.notify();
        Ok(())
    }

    /// The reply just sent is the message `id` now, in its place at the bottom of the thread: the
    /// room its sheet took (`height`) stays below it (all of it until the message sent is drawn),
    /// so the column doesn't move.
    fn keep_room_of_reply(&mut self, id: i64, height: f32) {
        self.room_below = height + GAP;
        self.just_sent = Some(JustSent { id, height });
    }

    /// The room a reply sent took, made up to as much as the message it is now is shorter, once
    /// that's drawn. Returns whether it's still to be drawn (for another frame).
    fn follow_sent(&mut self) -> bool {
        let Some(sent) = &self.just_sent else {
            return false;
        };
        let drawn = self
            .messages
            .iter()
            .find(|message| message.email.id == sent.id)
            .and_then(|message| message.sheet_bounds.get());
        match drawn {
            Some(sheet) => {
                self.room_below = (sent.height - sheet.size.height.as_f32()).max(0.);
                self.just_sent = None;
                false
            }
            None => true,
        }
    }

    /// How high the message at `index` is lifted now: in a thread, 1 the current one, 0 the
    /// others; on its own, 1.
    fn lift_at(&self, index: usize, now: Instant) -> f32 {
        if self.items() > 1 {
            self.lifts.of(self.messages[index].email.id, now)
        } else {
            1.
        }
    }

    /// How each message's sheet is drawn in this frame, lifted as high as `lifts` has it, and how
    /// much taller their places in the column get than they were drawn last: those above the one
    /// with the keyboard (the current message, or the reply), its own, and all of them. A place
    /// keeps its height as a sheet is lifted or settles back (`Sizing`): it changes when a sheet
    /// is first measured, or as a reply opens under a message on its own or closes unsent.
    fn size_sheets(&mut self, lifts: &[f32]) -> (Vec<Sizing>, Growth) {
        let anchor = if self.reply_focused {
            self.messages.len()
        } else {
            self.current
        };
        // A reply under a message on its own makes a thread already: sent, it's the second
        // message, and the first one's place stays as it was (the page at its top couldn't
        // scroll to make up for it).
        let in_thread = self.items() > 1;
        let mut growth = Growth::default();
        let mut sizes = Vec::with_capacity(self.messages.len());
        for (index, (message, &lift)) in self.messages.iter_mut().zip(lifts).enumerate() {
            let full_height = message.full_height();
            let sizing = if in_thread {
                Sizing::in_thread(lift, full_height)
            } else {
                Sizing::ON_ITS_OWN
            };
            if let Some(full_height) = full_height {
                let grows = px(sizing.place(full_height) - message.drawn.place(full_height));
                growth.all += grows;
                if index < anchor {
                    growth.above += grows;
                } else if index == anchor {
                    growth.own = grows;
                }
            }
            message.drawn = sizing;
            sizes.push(sizing);
        }
        (sizes, growth)
    }

    /// Places above the one with the keyboard (the current message, or the reply) growing or
    /// shrinking by `growth` would move it down or up: the column scrolls by as much, so it stays
    /// where it is. Gliding to it, the column goes on its way there instead, as far as it is now.
    /// Returns whether it's still on its way (for another frame).
    fn keep_in_place(&mut self, growth: Growth, now: Instant) -> bool {
        let offset = self.scroll.offset();
        if let Some((glide, destination)) = self.glide {
            match self.offset_of(destination, growth) {
                Some(target) => {
                    let y = glide.offset(target.as_f32(), now);
                    self.scroll.set_offset(point(offset.x, px(y)));
                    if !glide.is_over(now) {
                        return true;
                    }
                }
                // It isn't in the column drawn last: there at once.
                None => self.jump_to(self.current, destination == Destination::End),
            }
            self.glide = None;
        } else if growth.above != px(0.) {
            self.scroll
                .set_offset(point(offset.x, (offset.y - growth.above).min(px(0.))));
        }
        false
    }

    /// The column's offset with the current message a little above the middle of the page, or at
    /// its top if it's taller than the page (the first: the top of everything); or at the end. As
    /// the sheets will be once they've grown by `growth` since they were drawn last. None before
    /// the column's been drawn.
    fn offset_of(&self, destination: Destination, growth: Growth) -> Option<Pixels> {
        let end = (self.scroll.max_offset().y + growth.all).max(px(0.));
        let target = match destination {
            Destination::End => -end,
            Destination::Offset(offset) => offset,
            Destination::Current if self.current == 0 => px(0.),
            Destination::Current => {
                let item = self.scroll.bounds_for_item(self.current)?;
                let page = self.scroll.bounds();
                // Powering through, the strip along the bottom of the window covers some of it.
                let covered = if self.power.is_some() {
                    px(root::POWER_STRIP_HEIGHT)
                } else {
                    px(0.)
                };
                offset_to_show(
                    page.top(),
                    page.size.height - covered,
                    item.top() + growth.above,
                    item.size.height + growth.own,
                )
            }
        };
        Some(target.clamp(-end, px(0.)))
    }

    /// The thread shown once the column's been laid out and its sheets measured (hidden
    /// meanwhile), as they'll be in this frame (`growth` since the frame before); the message
    /// opened further down it a little above the middle of the page. Returns whether it's still
    /// to do (in the next frame).
    fn settle(&mut self, growth: Growth) -> bool {
        if self.settling == 0 {
            return false;
        }
        let measured = self
            .messages
            .iter()
            .all(|message| message.sheet_bounds.get().is_some());
        match self
            .offset_of(Destination::Current, growth)
            .filter(|_| measured)
        {
            Some(target) => {
                self.scroll.set_offset(point(px(0.), target));
                self.settling = 0;
            }
            // Not laid out yet: another frame (shown as it is after a few).
            None => self.settling -= 1,
        }
        self.settling > 0
    }

    /// The heading: the subject of the thread's first message (keeping a selection while it's
    /// the same).
    fn show_subject(&self, cx: &mut App) {
        let subject = subject_line(&self.messages[0].email);
        self.subject
            .update(cx, |field, cx| field.set_read_only_text(&subject, cx));
    }

    /// Where the message `id` is in the thread, if it's there.
    fn position(&self, id: i64) -> Option<usize> {
        self.messages
            .iter()
            .position(|message| message.email.id == id)
    }

    /// The messages and the reply being written: a thread when there's more than one.
    fn items(&self) -> usize {
        self.messages.len() + usize::from(self.reply.is_some())
    }

    // MARK: The current message

    /// Makes the message at `index` the current one, the column gliding until it's a little above
    /// the middle of the page (or at its top: `offset_of`) with `scroll`, otherwise stopping where
    /// it is, and marks it read in a while if it's unread.
    fn select(&mut self, index: usize, scroll: bool, cx: &mut Context<Self>) {
        if index >= self.messages.len() {
            return;
        }
        if index != self.current {
            self.current = index;
            debug_log(format_args!("showed email {} in its thread", self.id()));
            self.start_reading();
        }
        if scroll {
            self.glide_to(Destination::Current, cx);
        } else {
            self.glide = None;
        }
        cx.notify();
    }

    /// The column glides to the current message (or the end), from where it is now, on the way
    /// to another already or not. With Reduce Motion, or before it's been drawn, it jumps (to
    /// the top of the message: the middle needs its size).
    fn glide_to(&mut self, destination: Destination, cx: &App) {
        let now = Instant::now();
        let offset = self.scroll.offset().y;
        self.settling = 0;
        match self.offset_of(destination, Growth::default()) {
            Some(target) if !cx.reduce_motion() => {
                self.glide = Some((
                    Glide::new(offset.as_f32(), target.as_f32(), now),
                    destination,
                ));
            }
            target => {
                self.glide = None;
                match (destination, target) {
                    (Destination::Offset(_), Some(target)) => {
                        let x = self.scroll.offset().x;
                        self.scroll.set_offset(point(x, target));
                    }
                    _ => self.jump_to(self.current, destination == Destination::End),
                }
            }
        }
    }

    /// The message at `index` at the top of the page at once (the first: the top of
    /// everything); or its end, `to_end`.
    fn jump_to(&self, index: usize, to_end: bool) {
        if to_end {
            self.scroll.scroll_to_bottom();
        } else if index == 0 {
            self.scroll.set_offset(point(px(0.), px(0.)));
        } else {
            // Each message is a child of the scrolling column, its room above it included.
            self.scroll.scroll_to_top_of_item(index);
        }
    }

    /// The mouse moved over the sheet of the message at `index`: it's the current one, lifted,
    /// as in a list (and the column stops where it is). Not while a reply's being written: the
    /// mouse goes over the thread on its way.
    fn hover(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.current && !self.reply_focused {
            self.select(index, false, cx);
        }
    }

    /// ⇧O: the current message's original, its HTML as it came, in a window of its own. Not for
    /// a blocked sender's.
    fn open_original(&mut self, _: &OpenOriginal, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(message) = self.messages.get(self.current)
            && has_original(message)
        {
            original::open(&message.email, cx);
        }
    }

    /// q: the quote at the end of the current message shown, or hidden again.
    fn toggle_quote(&mut self, _: &ToggleQuote, _: &mut Window, cx: &mut Context<Self>) {
        self.flip_quote(self.current, cx);
    }

    /// Shows the quote at the end of the message `index`, or hides it again (for as long as the
    /// view lasts: it's hidden when the message is opened again).
    fn flip_quote(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        if !message.has_quote {
            return;
        }
        message.quote_shown = !message.quote_shown;
        let email = message.email.clone();
        message.has_quote = message.texts.show(&email, message.quote_shown, cx);
        let done = if message.quote_shown { "showed" } else { "hid" };
        debug_log(format_args!("{done} the quote of email {}", email.id));
        cx.notify();
    }

    fn next_email(&mut self, _: &NextEmail, _: &mut Window, cx: &mut Context<Self>) {
        if self.current + 1 < self.messages.len() {
            self.select(self.current + 1, true, cx);
        }
    }

    fn previous_email(&mut self, _: &PreviousEmail, _: &mut Window, cx: &mut Context<Self>) {
        if self.current > 0 {
            self.select(self.current - 1, true, cx);
        }
    }

    /// g: the first message, at the top.
    fn first_email(&mut self, _: &FirstEmail, _: &mut Window, cx: &mut Context<Self>) {
        self.select(0, true, cx);
    }

    /// G: the last message; on it already, its end.
    fn last_email(&mut self, _: &LastEmail, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.messages.len() - 1;
        if self.current == last {
            self.glide_to(Destination::End, cx);
            cx.notify();
        } else {
            self.select(last, true, cx);
        }
    }

    /// The current message, if it's unread, is to be marked read: `MARK_READ_AFTER` from when
    /// the bottom of its sheet is on the page (`end_shown`), unless another becomes the current
    /// one first (or the view goes: the timer goes with it).
    fn start_reading(&mut self) {
        let email = self.current();
        let id = email.id;
        if email.seen || email.is_outgoing() {
            self.reading = None;
            return;
        }
        if self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.id == id)
        {
            return;
        }
        self.reading = Some(Reading {
            id,
            countdown: None,
        });
    }

    /// The bottom of the sheet of `id`, to be marked read, is on the page (its countdown, in
    /// the corner, all of it): the countdown starts, if it hasn't. It goes on if it goes out of
    /// sight again: it's been read to its end.
    fn end_shown(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(reading) = self
            .reading
            .as_mut()
            .filter(|reading| reading.id == id && reading.countdown.is_none())
        else {
            return;
        };
        debug_log(format_args!("marking email {id} as read"));
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARK_READ_AFTER).await;
            this.update(cx, |this, cx| this.finish_reading(id, cx)).ok();
        });
        reading.countdown = Some(Countdown {
            started: Instant::now(),
            _timer: timer,
        });
        cx.notify();
    }

    fn finish_reading(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.id == id && reading.countdown.is_some())
        {
            return;
        }
        self.reading = None;
        // Read here and now; the store follows (and the reload after it says the same).
        if let Some(index) = self.position(id) {
            self.messages[index].email.seen = true;
        }
        debug_log(format_args!(
            "email {id} seen after {} s",
            MARK_READ_AFTER.as_secs()
        ));
        cx.defer(move |cx| mail::mail(cx).update(cx, |mail, cx| mail.mark_seen(id, cx)));
        cx.notify();
    }

    fn scroll_by(&mut self, pages: f32, cx: &mut Context<Self>) {
        self.glide = None;
        let page = self.scroll.bounds().size.height * 0.85;
        let max = self.scroll.max_offset().y;
        let offset = self.scroll.offset();
        let y = (offset.y - page * pages).min(px(0.)).max(-max);
        self.scroll.set_offset(point(offset.x, y));
        cx.notify();
    }

    fn scroll_down(&mut self, _: &ScrollDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(1., cx);
    }

    fn scroll_up(&mut self, _: &ScrollUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(-1., cx);
    }

    /// ⌃D and ⌃U: half a page down (`halves` 1) or up (-1), the column gliding there, as Neovim
    /// does with smooth scrolling. Again on the way, it goes on from where it was going, so a
    /// few in a row add up. The current message stays the current one.
    fn scroll_half_pages(&mut self, halves: f32, cx: &mut Context<Self>) {
        // Powering through, the strip along the bottom of the window covers some of the page.
        let covered = if self.power.is_some() {
            px(root::POWER_STRIP_HEIGHT)
        } else {
            px(0.)
        };
        let half = (self.scroll.bounds().size.height - covered) / 2.;
        let from = match self.glide {
            Some((_, Destination::Offset(target))) => target,
            _ => self.scroll.offset().y,
        };
        let max = self.scroll.max_offset().y.max(px(0.));
        let target = (from - half * halves).clamp(-max, px(0.));
        debug_log(format_args!(
            "scrolled half a page {}",
            if halves > 0. { "down" } else { "up" }
        ));
        self.glide_to(Destination::Offset(target), cx);
        cx.notify();
    }

    fn half_page_down(&mut self, _: &HalfPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_pages(1., cx);
    }

    fn half_page_up(&mut self, _: &HalfPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_pages(-1., cx);
    }

    fn open_attachment(&mut self, index: usize, attachment: Attachment, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let store = cx.global::<Store>();
        if let Err(error) = attachments::open(store, &attachment) {
            eprintln!("failed to open {}: {error:#}", attachment.name);
            message.notice = Some(format!("Couldn't open {}: {error:#}", attachment.name).into());
        }
        if let Ok(list) = store.attachments(message.email.id) {
            message.email.attachments = list;
        }
        cx.notify();
    }

    // MARK: Rendering

    /// Who wrote the message at `index`, for the margin beside its sheet: theirs on the left,
    /// mine on the right; the name, when it came, badges (News, Spam, Trash), and a Reply-To
    /// that isn't the sender, in red (a new or blocked sender's is in the band instead). Not the
    /// address: the band has a new or blocked sender's.
    fn who(&self, index: usize, theme: &Theme, cx: &App) -> Who {
        let message = &self.messages[index];
        let email = &message.email;
        let sender = message.sender.as_ref();
        let mut badges: Vec<AnyElement> = Vec::new();
        let badge = |label: &'static str, color: Hsla, background: Hsla| {
            ui::scaled_badge(label, color, background, 1.).into_any_element()
        };
        if sender.is_some_and(|sender| sender.news) {
            badges.push(badge("News", theme.accent, theme.selected_row));
        }
        match email.mailbox {
            Mailbox::Junk => badges.push(badge("Spam", theme.danger, theme.danger_background)),
            Mailbox::Trash => badges.push(badge("Trash", theme.secondary_text, theme.hover)),
            _ => {}
        }
        let in_band = sender.is_some_and(|sender| !sender.approved);
        let warning = reply_to_line(email).filter(|_| !in_band).map(|line| {
            ui::text_with_addresses(line, theme.danger, gpui::FontWeight::NORMAL).into_any_element()
        });
        Who {
            side: if email.is_outgoing() {
                Side::Mine
            } else {
                Side::Theirs
            },
            name: email.from.short().to_string().into(),
            when: self.render_date(index, theme, cx),
            badges,
            warning,
            current: index == self.current,
        }
    }

    /// When it came, in the margin under the name: "3 hours ago", or in full. A click switches
    /// between the two (for every message); the mouse over it shows the other.
    fn render_date(&self, index: usize, theme: &Theme, cx: &App) -> AnyElement {
        let email = &self.messages[index].email;
        let id = email.id;
        let received = email.received_at;
        let shown = date_text(received, full_dates(cx));
        let hover = theme.text;
        div()
            .id(("date", id as u64))
            .relative()
            .cursor_pointer()
            .hover(move |style| style.text_color(hover))
            .on_click(|_: &ClickEvent, _, cx| toggle_full_dates(cx))
            .tooltip(move |_, cx| cx.new(|_| DateTooltip(received)).into())
            .child(shown)
            // Where it is, for the e2e test to click.
            .child(
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("date of email {id}"), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// Over a thread with a message from a sender who isn't approved (new, or blocked), under its
    /// subject: who it is, their whole address (the first thing to check on spam: C, or ⌘C with
    /// nothing selected, copies it), what of theirs doesn't load, a Reply-To that isn't them, and
    /// Approve and Block (or Unblock). A button acts on their message (it becomes the current
    /// one).
    fn render_band(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = self.messages.iter().position(|message| {
            !message.email.is_outgoing()
                && message
                    .sender
                    .as_ref()
                    .is_some_and(|sender| !sender.approved)
        })?;
        let message = &self.messages[index];
        let email = &message.email;
        let id = email.id;
        let blocked = message.sender.as_ref().is_some_and(|sender| sender.blocked);
        let count = email.remote_images;
        let what = if count == 1 {
            "1 remote image or other remote content".to_string()
        } else {
            format!("{count} remote images and other remote content")
        };
        let note = match (blocked, count) {
            (false, 0) => {
                "Nothing remote loads from their mail until you approve them.".to_string()
            }
            (false, _) => format!("Its original loads no {what} until you approve them."),
            (true, 0) => "Nothing remote loads from their mail: they're blocked.".to_string(),
            (true, _) => format!("Blocked {what}: they're blocked."),
        };
        let reply_to = reply_to_line(email).map(|line| {
            div()
                .text_size(ui_px(13.))
                .line_height(ui_px(18.))
                .child(ui::text_with_addresses(
                    line,
                    theme.danger,
                    gpui::FontWeight::NORMAL,
                ))
        });
        let button = |id: &'static str, label: &'static str, key, kind, action: Box<dyn Action>| {
            ui::key_button(id, label, key, kind, theme)
                .relative()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select(index, false, cx);
                    window.dispatch_action(action.boxed_clone(), cx);
                }))
                // Where it is, for the e2e test to click: `approve button`, `block button`.
                .child(
                    canvas(
                        move |bounds, _, _| log_position(format!("{id} button"), bounds.center()),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        };
        let (what_they_are, color, background, symbol) = if blocked {
            (
                "Blocked",
                theme.secondary_text,
                theme.hover,
                "icons/ban.svg",
            )
        } else {
            (
                "New sender",
                theme.new_sender,
                theme.new_sender_background,
                "icons/user-round-search.svg",
            )
        };
        Some(
            div()
                .id("sender-band")
                .relative()
                .mb(px(BAND_GAP))
                .pl(px(18.))
                .pr(px(16.))
                .py(px(14.))
                .rounded(px(12.))
                .bg(background)
                .flex()
                .items_center()
                .gap(px(14.))
                .child(icon(symbol, 22., color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(px(7.))
                                .text_size(ui_px(16.))
                                .line_height(ui_px(22.))
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(color)
                                        .child(what_they_are),
                                )
                                .child(ui::name_dot(theme))
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(ui_px(15.))
                                        .child(message.texts.address.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(ui_px(14.))
                                .line_height(ui_px(20.))
                                .text_color(theme.secondary_text)
                                .child(note),
                        )
                        .children(reply_to),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        .child(button(
                            "approve",
                            "Approve",
                            "Y",
                            ButtonKind::Plain,
                            Box::new(ApproveSender),
                        ))
                        .child(if blocked {
                            button(
                                "block",
                                "Unblock",
                                "B",
                                ButtonKind::Plain,
                                Box::new(ToggleBlock),
                            )
                        } else {
                            button(
                                "block",
                                "Block",
                                "B",
                                ButtonKind::Danger,
                                Box::new(ToggleBlock),
                            )
                        }),
                )
                // Where it is, for the e2e test.
                .child(
                    canvas(
                        move |bounds, _, _| {
                            log_position(format!("band of email {id}"), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .into_any_element(),
        )
    }

    /// The current message being marked read, in its sheet's bottom left corner, under its text
    /// (where the eye is when it gets to the end): a ring filling up, "Marking as read". It's
    /// counted down from when this corner is on the page, all of it (`watch`: the column is where
    /// it'll stay, not on its way somewhere or laid out hidden), and not under the power-through
    /// strip; until then it's there, unseen, to be measured. Read, it's gone (the folded corner
    /// unfolds).
    fn render_countdown(
        &self,
        index: usize,
        scale: f32,
        watch: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let z = move |value: f32| px(value * scale);
        let id = self.messages[index].email.id;
        let reading = self.reading.as_ref().filter(|reading| reading.id == id)?;
        let color = theme.success;
        let progress = match &reading.countdown {
            Some(countdown) if !cx.reduce_motion() => {
                countdown.started.elapsed().as_secs_f32() / MARK_READ_AFTER.as_secs_f32()
            }
            _ => 0.,
        };
        let counting = reading.countdown.is_some();
        let waiting = watch && !counting;
        let covered = if self.power.is_some() {
            px(root::POWER_STRIP_HEIGHT)
        } else {
            px(0.)
        };
        let this = cx.entity().downgrade();
        Some(
            div()
                .absolute()
                .left(z(SHEET_PADDING))
                .bottom(z((SHEET_PADDING - HEADER_LINE_HEIGHT) / 2.))
                .h(z(HEADER_LINE_HEIGHT))
                .flex()
                .items_center()
                .gap(z(6.))
                .text_size(z(13. * UI_SCALE))
                .line_height(z(HEADER_LINE_HEIGHT))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(color)
                .when(!counting, |this| this.opacity(0.))
                .child(progress_ring(progress.min(1.), RING_SIZE * scale, color))
                .child("Marking as read")
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            // Where it is, for the e2e test.
                            log_position(format!("countdown of email {id}"), bounds.center());
                            // On the page, all of it: read to its end.
                            let page = window.content_mask().bounds;
                            if waiting
                                && bounds.top() >= page.top()
                                && bounds.bottom() <= page.bottom() - covered
                            {
                                cx.defer(move |cx| {
                                    this.update(cx, |this, cx| this.end_shown(id, cx)).ok();
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .into_any_element(),
        )
    }

    /// A message's sheet: its text and attachments (and being marked read, the countdown in its
    /// bottom left corner), `scale` times as big, all of it, and as high as `lift` (a message on
    /// its own is 1), as wide as what it's in. In a thread, a click anywhere on it (its text too)
    /// makes it the current message.
    fn render_sheet(
        &self,
        index: usize,
        sheet: SheetStyle,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let SheetStyle {
            scale,
            lift,
            watch,
            folding,
            ..
        } = sheet;
        let z = move |value: f32| px(value * scale);
        let message = &self.messages[index];
        let id = message.email.id;
        let body = render_body(message, scale);
        let quote = message
            .has_quote
            .then(|| render_quote_button(index, id, message.quote_shown, scale, theme, cx));
        let original =
            has_original(message).then(|| render_original_button(index, id, scale, theme, cx));
        let footer = (quote.is_some() || original.is_some()).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .mt(z(14.))
                .child(div().flex().children(quote))
                .children(original)
        });
        let attachments = self.render_attachments(index, scale, theme, cx);
        let countdown = self.render_countdown(index, scale, watch, theme, cx);
        let sheet_bounds = message.sheet_bounds.clone();
        let in_thread = self.messages.len() > 1;
        // Hidden while an envelope flies back to it.
        let landing = self
            .landing
            .as_ref()
            .is_some_and(|landing| landing.get() == Some(id));
        div()
            .id(("sheet", id as u64))
            .relative()
            .when(landing, |this| this.opacity(0.))
            .w_full()
            .px(z(SHEET_PADDING))
            .pt(z(SHEET_PADDING_TOP))
            .pb(z(SHEET_PADDING))
            .bg(theme.sheet)
            .shadow(theme::thread_shadow(theme, lift))
            .when(in_thread, |this| {
                this.on_mouse_move(cx.listener(move |this, _, _, cx| this.hover(index, cx)))
                    .capture_any_mouse_down(
                        cx.listener(move |this, _, _, cx| this.select(index, false, cx)),
                    )
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        sheet_bounds.set(Some(bounds));
                        // In its top margin, for the e2e test to click.
                        if in_thread {
                            let margin = point(bounds.center().x, bounds.top() + px(14. * scale));
                            log_position(format!("email {id} in its thread"), margin);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(body)
            .children(footer)
            .children(attachments)
            .children(countdown)
            .children(folding.and_then(|folding| fold::corner(folding, FOLD, scale, theme)))
            .into_any_element()
    }

    /// A message in the column: the room above it (the first: the subject, the thread's
    /// heading, and the band about a sender who isn't approved; the others: the gap after the
    /// sheet before), and its sheet, as high as `lift` (and as big), with who wrote it beside it.
    fn render_message(
        &self,
        index: usize,
        style: SheetStyle,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = style.layout;
        let width = layout.sheet_width;
        let first = index == 0;
        let sheet = self.render_sheet(index, style, theme, cx);
        let band = if first {
            self.render_band(theme, cx)
        } else {
            None
        };
        // Smaller, it stays in the middle of the column; lifted, it grows about the middle of its
        // place, over the gaps around it.
        let scale = style.scale;
        let who = self.who(index, theme, cx);
        let sheet = margin::beside(sheet, width * scale, who, layout, MARGIN_TOP * scale, theme)
            .ml(px(width * (1. - scale) / 2.))
            .my(px(-style.reach));
        let heading = first.then(|| {
            div()
                .pt(px(TOP))
                .pb(px(HEADING_GAP))
                .flex()
                .justify_center()
                .text_size(px(HEADING_SIZE))
                .line_height(px(HEADING_LINE_HEIGHT))
                .font_weight(gpui::FontWeight::BOLD)
                // No wider than the sheet: a long subject wraps, each line in the middle. (On its
                // own, the field would keep the width of its longest line in a flex row.)
                .child(div().min_w(px(0.)).child(self.subject.clone()))
        });
        div()
            .flex_none()
            .w_full()
            .flex()
            .justify_center()
            .child(
                // A column of its own: the sheet's margins, reaching past its place, stay in it.
                div()
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .when(!first, |this| this.pt(px(GAP)))
                    .children(heading)
                    .children(band)
                    .child(sheet),
            )
            .into_any_element()
    }

    /// The reply being written, at the bottom of the thread, on a sheet under the others, with me
    /// beside it on the right (what it is under my name, where a message's date is).
    fn render_reply(
        &self,
        reply: &Entity<ComposeView>,
        layout: Layout,
        theme: &Theme,
        cx: &App,
    ) -> AnyElement {
        let who = compose::me(reply.read(cx).heading(), cx);
        div()
            .flex_none()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(layout.sheet_width))
                    .pt(px(GAP))
                    .child(margin::beside(
                        div()
                            .relative()
                            .child(reply.clone())
                            // In its top margin, as a message's in its thread, for the e2e test.
                            .child(
                                canvas(
                                    |bounds, _, _| {
                                        let margin =
                                            point(bounds.center().x, bounds.top() + px(14.));
                                        log_position("reply in its thread".into(), margin);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .into_any_element(),
                        layout.sheet_width,
                        who,
                        layout,
                        compose::MARGIN_TOP,
                        theme,
                    )),
            )
            .into_any_element()
    }

    fn render_attachments(
        &self,
        index: usize,
        scale: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let z = move |value: f32| px(value * scale);
        let message = &self.messages[index];
        if message.email.attachments.is_empty() {
            return None;
        }
        let count = message.email.attachments.len();
        let rows = message.email.attachments.iter().map(|attachment| {
            let downloaded = attachment.path.as_ref().is_some_and(|path| path.exists());
            let state = if downloaded {
                "Downloaded"
            } else {
                "Not downloaded"
            };
            let attachment_for_click = attachment.clone();
            let attachment_id = attachment.id;
            div()
                .id(("attachment", attachment.id as u64))
                .relative()
                .flex()
                .items_center()
                .gap(z(12.))
                .px(z(12.))
                .py(z(9.))
                .rounded(z(9.))
                .border_1()
                .border_color(theme.separator)
                .bg(theme.sheet)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_attachment(index, attachment_for_click.clone(), cx)
                }))
                // Where it is, for the e2e test to click (logged once per position).
                .child(
                    canvas(
                        move |bounds, _, _| {
                            log_position(format!("attachment {attachment_id}"), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(icon("icons/file.svg", 20. * scale, theme.icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(z(14. * UI_SCALE))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .truncate()
                                .child(attachment.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(z(12. * UI_SCALE))
                                .text_color(theme.secondary_text)
                                .child(format!("{} · {state}", format::size(attachment.size))),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(z(13. * UI_SCALE))
                        .text_color(theme.accent)
                        .child(if downloaded {
                            "Open"
                        } else {
                            "Download and open"
                        }),
                )
        });
        Some(
            div()
                .mt(z(28.))
                .flex()
                .flex_col()
                .gap(z(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(z(6.))
                        .text_size(z(13. * UI_SCALE))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.secondary_text)
                        .child(icon("icons/paperclip.svg", 14. * scale, theme.icon))
                        .child(if count == 1 {
                            "1 attachment".to_string()
                        } else {
                            format!("{count} attachments")
                        }),
                )
                .children(rows)
                .children(message.notice.clone().map(|notice| {
                    div()
                        .text_size(z(13. * UI_SCALE))
                        .text_color(theme.danger)
                        .child(notice)
                }))
                .into_any_element(),
        )
    }
}

/// Under a reply's text, the box that shows the quote at the end, hidden until it's asked for,
/// and hides it again: a click, or `q`.
fn render_quote_button(
    index: usize,
    id: i64,
    shown: bool,
    scale: f32,
    theme: &Theme,
    cx: &mut Context<EmailView>,
) -> AnyElement {
    let label = if shown {
        "Hide quoted text"
    } else {
        "Reveal quoted text"
    };
    footer_button(("quote", id as u64), label, "Q", scale, theme)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.flip_quote(index, cx)))
        // Where it is, for the e2e test to click.
        .child(
            canvas(
                move |bounds, _, _| log_position(format!("quote of email {id}"), bounds.center()),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// Whether a message has an original to show (`original.rs`): an HTML part, and a sender who
/// isn't blocked.
fn has_original(message: &Message) -> bool {
    message.email.html.is_some() && !message.sender.as_ref().is_some_and(|sender| sender.blocked)
}

/// Under the text, on the right: the button that opens the message's original, or `⇧O`.
fn render_original_button(
    index: usize,
    id: i64,
    scale: f32,
    theme: &Theme,
    cx: &mut Context<EmailView>,
) -> AnyElement {
    footer_button(("original", id as u64), "Original", "⇧O", scale, theme)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(message) = this.messages.get(index) {
                original::open(&message.email, cx);
            }
        }))
        .into_any_element()
}

/// A quiet button under a message's text (or a reply's being written), with its key.
pub fn footer_button(
    id: (&'static str, u64),
    label: &'static str,
    key: &'static str,
    scale: f32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let z = move |value: f32| px(value * scale);
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(z(8.))
        .px(z(10.))
        .py(z(4.))
        .rounded(z(6.))
        .bg(theme.hover)
        .text_size(z(13. * UI_SCALE))
        .text_color(theme.secondary_text)
        .cursor_pointer()
        .hover(|style| style.text_color(theme.text))
        .child(label)
        .child(ui::scaled_key_hint(key, theme, scale))
}

fn render_body(message: &Message, scale: f32) -> AnyElement {
    let z = move |value: f32| px(value * scale);
    let id = message.email.id;
    let body = message.texts.body.clone();
    div()
        .relative()
        .text_size(z(BODY_SIZE))
        .line_height(z(BODY_LINE_HEIGHT))
        .child(message.texts.body.clone())
        // Where its first word is, for the e2e test to double-click, and its first link.
        .child(
            canvas(
                move |bounds, _, cx| {
                    let first_word = bounds.origin + point(z(6.), z(BODY_LINE_HEIGHT / 2.));
                    log_position(format!("text of email {id}"), first_word);
                    if let Some(link) = body.read(cx).first_link_position() {
                        log_position(format!("link of email {id}"), link);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// The thread of the message with `id`, every message in full, oldest first (just it when it's
/// on its own), or `None` if it's gone.
fn load_thread(store: &Store, id: i64) -> Result<Option<Vec<Email>>> {
    let Some(email) = store.email(id)? else {
        return Ok(None);
    };
    let thread = thread_of(store, id);
    if thread.len() <= 1 {
        return Ok(Some(vec![email]));
    }
    let mut emails = Vec::with_capacity(thread.len());
    for summary in thread {
        if summary.id == id {
            emails.push(email.clone());
        } else if let Some(other) = store.email(summary.id)? {
            emails.push(other);
        }
    }
    Ok(Some(emails))
}

fn thread_of(store: &Store, id: i64) -> Vec<EmailSummary> {
    store.thread(id).unwrap_or_else(|error| {
        eprintln!("failed to load the thread of message {id}: {error:#}");
        Vec::new()
    })
}

fn sender_of(store: &Store, email: &Email) -> Option<Sender> {
    if email.is_outgoing() {
        return None;
    }
    store.sender(&email.from.email).unwrap_or_else(|error| {
        eprintln!("failed to load the sender: {error:#}");
        None
    })
}

impl Focusable for EmailView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for EmailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let layout = Layout::for_window(window);
        // The ring in the sheet's corner fills up.
        if self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.countdown.is_some())
            && !cx.reduce_motion()
        {
            window.request_animation_frame();
        }
        self.reply_focused = self
            .reply
            .as_ref()
            .is_some_and(|reply| reply.read(cx).has_focus(window, cx));
        // Room for the reply's top to reach the top of the page, as it was drawn last.
        if self.reply.is_some()
            && let Some(reply) = self.scroll.bounds_for_item(self.messages.len())
        {
            let page = self.scroll.bounds().size.height;
            self.reply_room = (page - reply.size.height - px(BOTTOM_ROOM))
                .max(px(0.))
                .as_f32();
        }
        // In a thread, the current message is lifted, while a reply's written too: it stays the
        // one answered. (On its own it's as big, but kept lifted, so a reply opening under it
        // doesn't shrink it to lift it again.)
        let now = Instant::now();
        let lifted = Some(self.id());
        if self.lifts.update(lifted, now, cx.reduce_motion()) {
            window.request_animation_frame();
        }
        let lifts: Vec<f32> = (0..self.messages.len())
            .map(|index| self.lift_at(index, now))
            .collect();
        if self.reply_focused {
            self.glide = None;
        }
        let (sizes, growth) = self.size_sheets(&lifts);
        if self.settle(growth) || self.keep_in_place(growth, now) {
            window.request_animation_frame();
        }
        if self.follow_sent() {
            window.request_animation_frame();
        }
        // Whether the bottom of a message's sheet is on the page counts once the column is where
        // it'll stay: not laid out hidden, nor on its way to another message.
        let watch = self.settling == 0 && self.glide.is_none();
        // Unread, a message's corner is folded down; read, it unfolds. (Sent, it has none.)
        let foldings: Vec<Option<Folding>> = self
            .messages
            .iter()
            .map(|message| {
                let email = &message.email;
                (!email.is_outgoing()).then(|| fold::folding(email.id, !email.seen, window, cx))
            })
            .collect();
        let messages: Vec<AnyElement> = lifts
            .iter()
            .zip(sizes)
            .zip(foldings)
            .enumerate()
            .map(|(index, ((&lift, sizing), folding))| {
                let style = SheetStyle {
                    scale: sizing.scale,
                    reach: sizing.reach,
                    lift,
                    layout,
                    watch,
                    folding,
                };
                self.render_message(index, style, &theme, cx)
            })
            .collect();
        let reply = self
            .reply
            .as_ref()
            .map(|reply| self.render_reply(reply, layout, &theme, cx));
        div()
            .id("email-view")
            .key_context("EmailView")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::scroll_down))
            .on_action(cx.listener(Self::scroll_up))
            .on_action(cx.listener(Self::half_page_down))
            .on_action(cx.listener(Self::half_page_up))
            .on_action(cx.listener(Self::toggle_quote))
            .on_action(cx.listener(Self::open_original))
            .on_action(cx.listener(Self::next_email))
            .on_action(cx.listener(Self::previous_email))
            .on_action(cx.listener(Self::first_email))
            .on_action(cx.listener(Self::last_email))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                // Each message is a child of its own, for `scroll_to`.
                div()
                    .id("email-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // Scrolled by hand: it's where it should be.
                    .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.glide = None))
                    .when(self.settling > 0, |this| this.opacity(0.))
                    .flex()
                    .flex_col()
                    .children(messages)
                    .children(reply)
                    .child(
                        div()
                            .flex_none()
                            .h(px(BOTTOM_ROOM + self.room_below + self.reply_room)),
                    ),
            )
    }
}

/// How a message's sheet is drawn: `scale` times as big as a message on its own, reaching
/// `reach` past its place (`Sizing`), as high as `lift`, in a column as `layout` has it; `watch`,
/// whether its bottom being on the page counts; and how far its corner is folded down (`None`:
/// sent, it has none).
#[derive(Clone, Copy)]
struct SheetStyle {
    scale: f32,
    reach: f32,
    lift: f32,
    layout: Layout,
    watch: bool,
    folding: Option<Folding>,
}

/// How much taller the messages' places in the column get in a frame than they were drawn last:
/// those above the current message (or the reply with the keyboard), its own, and all of them.
#[derive(Clone, Copy, Debug, Default)]
struct Growth {
    above: Pixels,
    own: Pixels,
    all: Pixels,
}

/// How much of the room a message leaves on the page goes above it: a little less than half, so
/// it sits a little above the middle, where the eye expects it.
const ROOM_ABOVE: f32 = 0.4;

/// The column's offset that shows a message (`top` in the column as it's laid out, unscrolled,
/// and `height` tall, the gap above its sheet included) a little above the middle of a page
/// `room` tall from `page_top` (`ROOM_ABOVE`): its sheet. Taller than that, it's at the top of
/// the page, the gap above it with it. (Not yet within what the column can scroll: `offset_of`
/// sees to that.)
fn offset_to_show(page_top: Pixels, room: Pixels, top: Pixels, height: Pixels) -> Pixels {
    let at_top = page_top - top;
    let shown = height - px(GAP);
    if shown <= room {
        at_top - px(GAP) + (room - shown) * ROOM_ABOVE
    } else {
        at_top
    }
}

/// Where the column glides to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Destination {
    /// The current message a little above the middle of the page (or at its top).
    Current,
    /// The end of the thread (G on the last message).
    End,
    /// The column's offset (⌃D and ⌃U, half a page down or up).
    Offset(Pixels),
}

/// How a message's sheet is drawn: `scale` times as big as a message on its own, and reaching
/// `reach` past its place in the column, above and below (into the gaps around it).
///
/// In a thread, as in a list, a message's place keeps its height whichever message is the current
/// one: as tall as its sheet lying with the others, `SMALLER` times as big. Lifted, the sheet grows
/// over the gaps around it, about its middle, and nothing else moves. A sheet so tall that it'd
/// then reach more than `REACH` past its place is smaller by less, as much as gets it there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sizing {
    scale: f32,
    reach: f32,
}

impl Sizing {
    /// A message on its own: as big as it gets, in its place.
    const ON_ITS_OWN: Sizing = Sizing {
        scale: 1.,
        reach: 0.,
    };

    /// A message in a thread, lifted as high as `lift` (0 to 1): the current one as big as a
    /// message on its own, the others smaller. `full_height` is how tall its sheet is as big as
    /// that, once it's been drawn (before, it's as a short one's, in its place).
    fn in_thread(lift: f32, full_height: Option<f32>) -> Sizing {
        let full_height = full_height.filter(|&height| height > 0.);
        let smaller = full_height.map_or(SMALLER, |height| SMALLER.max(1. - 2. * REACH / height));
        let scale = smaller + (1. - smaller) * lift;
        let reach = full_height.map_or(0., |height| height * (scale - smaller) / 2.);
        Sizing { scale, reach }
    }

    /// How tall its place in the column is, for a sheet `full_height` tall as big as a message on
    /// its own.
    fn place(self, full_height: f32) -> f32 {
        full_height * self.scale - 2. * self.reach
    }
}

/// A ring `size` across, filled clockwise from the top as far as `progress` (0 to 1), over a
/// faint one.
fn progress_ring(progress: f32, size: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width.min(bounds.size.height) / 2. - px(RING_STROKE / 2.);
            let radii = point(radius, radius);
            let top = point(center.x, center.y - radius);
            let bottom = point(center.x, center.y + radius);
            let mut track = PathBuilder::stroke(px(RING_STROKE));
            track.move_to(top);
            track.arc_to(radii, px(0.), false, true, bottom);
            track.arc_to(radii, px(0.), false, true, top);
            if let Ok(path) = track.build() {
                window.paint_path(path, color.opacity(0.25));
            }
            if progress > 0. {
                let angle = progress.min(0.999) * TAU;
                let end = point(
                    center.x + radius * angle.sin(),
                    center.y - radius * angle.cos(),
                );
                let mut arc = PathBuilder::stroke(px(RING_STROKE));
                arc.move_to(top);
                arc.arc_to(radii, px(0.), angle > PI, true, end);
                if let Ok(path) = arc.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .flex_none()
    .size(px(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn a_body_mutes_its_signature() {
        let body = rich::from_text("Hi,\n\nYes.\n> Can you?\n\n-- \nMe\n\n", Default::default());
        let muted: Vec<&str> = signature(&body)
            .iter()
            .map(|range| &body.text[range.clone()])
            .collect();
        assert_eq!(muted, ["-- \nMe"]);
        assert!(signature(&rich::from_text("No -- signature", Default::default())).is_empty());
    }

    #[test]
    fn a_message_shows_a_little_above_the_middle_of_the_page_or_at_its_top() {
        let (page_top, room) = (px(56.), px(800.));
        // 300 tall at 1000 in the column, the gap above its sheet included: the sheet a little
        // above the middle of the page, 40% of the room left above it, 60% below.
        let (top, height) = (px(1000.), px(300.));
        let offset = offset_to_show(page_top, room, top, height);
        let above = (top + px(GAP) + offset - page_top).as_f32();
        let below = (room - (top + height + offset - page_top)).as_f32();
        assert!(
            (above / (above + below) - ROOM_ABOVE).abs() < 1e-4,
            "{above} {below}"
        );
        assert!(above < below);
        // Taller than the page: at its top, the gap above it too.
        let offset = offset_to_show(page_top, room, top, px(1200.));
        assert_eq!(top + offset, page_top);
        // As tall as the page: the same either way.
        let fits = px(800. + GAP);
        assert_eq!(
            offset_to_show(page_top, room, top, fits),
            page_top - top - px(GAP)
        );
    }

    #[test]
    fn a_sheet_in_a_thread_grows_over_the_gaps_and_its_place_keeps_its_height() {
        // Lying with the others, `SMALLER`; lifted, as big as a message on its own.
        let short = 500.;
        let lying = Sizing::in_thread(0., Some(short));
        let lifted = Sizing::in_thread(1., Some(short));
        assert_eq!((lying.scale, lying.reach), (SMALLER, 0.));
        assert_eq!(lifted.scale, 1.);
        // It grows about its middle, as much above as below: its place is as tall either way,
        // and on its way up too, so nothing around it moves.
        let place = lying.place(short);
        for lift in [0.25, 0.5, 1.] {
            let sizing = Sizing::in_thread(lift, Some(short));
            assert!((sizing.place(short) - place).abs() < 1e-3, "{lift}");
        }
        assert!((lifted.reach - short * (1. - SMALLER) / 2.).abs() < 1e-3);
        assert!(lifted.reach < REACH);
        // A very tall one is smaller by less: lifted, it reaches no further than `REACH` past
        // its place, into the gaps around it, and its place still keeps its height.
        let tall = 4000.;
        let lying = Sizing::in_thread(0., Some(tall));
        let lifted = Sizing::in_thread(1., Some(tall));
        assert!(lying.scale > SMALLER && lying.scale < 1.);
        assert!((lifted.reach - REACH).abs() < 1e-3);
        assert!((lifted.place(tall) - lying.place(tall)).abs() < 1e-2);
        // Not drawn yet, it can't reach past its place: it's measured first (`settling`).
        assert_eq!(Sizing::in_thread(1., None).reach, 0.);
        // On its own, as big as it gets, in its place.
        assert_eq!(Sizing::ON_ITS_OWN.place(short), short);
    }

    #[test]
    fn a_thread_shows_every_message_in_full() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let id = |subject: &str| {
            store
                .search(subject, 10)
                .unwrap()
                .into_iter()
                .find(|email| email.subject == subject)
                .unwrap()
                .id
        };
        // The contract follows the proposal and the reply to it: all three, in full.
        let contract = id("Contract for the redesign");
        let thread = load_thread(&store, contract).unwrap().unwrap();
        let subjects: Vec<&str> = thread.iter().map(|email| email.subject.as_str()).collect();
        assert_eq!(
            subjects,
            [
                "Proposal: website redesign",
                "Re: Proposal: website redesign",
                "Contract for the redesign"
            ]
        );
        assert!(thread.iter().all(|email| !email.body.is_empty()));
        // A message on its own is just itself; one that's gone, nothing.
        let q4 = id("Q4 numbers");
        assert_eq!(load_thread(&store, q4).unwrap().unwrap().len(), 1);
        assert!(load_thread(&store, i64::MAX).unwrap().is_none());
    }
}

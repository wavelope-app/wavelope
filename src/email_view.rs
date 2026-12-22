//! A message in full, on a sheet of paper: its text and its attachments, with who wrote it beside
//! the sheet, as in a conversation (`margin.rs`): their picture, name and when, on the left; mine
//! on the right. Its subject is a heading in the middle of the page, above the sheet (a thread's,
//! its first message's, above them all: the sheets don't repeat it). When it came is under the
//! name, "3 hours ago" (a click shows the date in full, everywhere, until clicked again). A new or
//! blocked sender's whole address is in a band under the subject, with Approve and Block; in Spam,
//! anyone's, in a red band, with Not spam alone (`render_band`). What's done to a message is
//! done with the keys (⌘/ lists them): there are no buttons beside it. In the main window or a
//! window of its own.
//!
//! A message in a thread shows with the others, oldest first, each in full on a sheet of its
//! own, one under the other (`GAP` apart).
//!
//! Every sheet is as big as a message on its own. The current message (the one the keys act on)
//! has a gold dot beside its first line, in its sheet's padding, as a list's selected one has
//! (`ui::selection_dot`). j and k go from one to the next, g and G to the first and the last, the
//! column gliding up or down until it's a little above the middle of the page, or at its top if
//! it's taller than the page (the first message: the top of everything) (`glide::Glide`); a click
//! on a sheet makes it the current one. Opened further down a thread, a
//! message is a little above the middle of the page the same way. The mouse moving over a sheet
//! makes it the current one too, as in a list (`hover`).
//!
//! An unread message's sheet has its top right corner folded down, lined blue, as in a list; read,
//! it unfolds, turning over on the fold until it lies flat (marked unread, it folds back down:
//! `fold.rs`).
//!
//! An unread message is marked read once it's been the current one for a few seconds
//! (`MARK_READ_AFTER`), from when the bottom of its sheet is on the page (read to its end): on
//! its bottom edge a pill fills up in green, "Marking as read", and then it's gone, the folded
//! corner unfolding (`reading.rs`). Going elsewhere sooner leaves it unread.
//!
//! A message forwarded in another (`Rich::split_forwards`: Gmail's, HEY's, Thunderbird's, Apple
//! Mail's, Outlook's, ours) is on the same sheet, under what was written over it, in a hairline
//! box let out into the sheet's padding, its text where the message's is, "Forwarded" on its top
//! line, its header a memo (From, Sent, To, Cc, and its subject where it isn't the thread's:
//! `memo::render_forward`); who wrote it is its From, not in the margin
//! (`references/forwarded-outline.html`, Bead). A forward in it is in a box under that in turn.
//! It isn't a message of its own: j, k and the mouse pass it by, the gold dot staying beside the
//! message it came in, which the keys act on. With nothing written over it, the message's part
//! is its memo alone.
//!
//! A reply is written at the bottom of the thread (`reply`), on a sheet under the others, with its
//! buttons along the bottom of its sheet, the column gliding to it as to a message (`ToReply`).
//!
//! Mail from a sender who isn't approved never loads images or other remote content. The sheet
//! loads a message's images, and draws them in its text, only for my own mail and an approved
//! sender's (`images_load`, from `Store::remote_content`); for anyone else, an image is a chip.
//! The original's window loads them for the same mail.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use gpui::{
    Action, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle,
    Focusable, Global, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollEvent,
    ScrollHandle, SharedString, Subscription, Task, Window, canvas, div, point, prelude::*, px,
};

use crate::LogErr;
use crate::compose::{self, ComposeEvent, ComposeKind, ComposeView, Place};
use crate::confirm::{self, About};
use crate::debug_log;
use crate::flight::Landing;
use crate::fold::{self, Corner, Folding};
use crate::format;
use crate::glide::{Glide, StillMouse};
use crate::hover_card::Of;
use crate::keys::{
    DeleteThread, FirstEmail, LastEmail, NextEmail, OpenOriginal, PreviousEmail, ToggleQuote,
};
use crate::layout::{Layout, log_position};
use crate::mail_list;
use crate::margin::{self, Side, Who};
use crate::memo::{self, Memo};
use crate::original;
use crate::quote_button;
use crate::shake;
use crate::store::{Attachment, Email, EmailId, Mailbox, Sender, Store, ThreadId, Unsent};
use crate::text_field::TextField;
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, icon};

mod band;
mod files;
mod finding;
mod image_menu;
mod reading;
mod scrolling;
mod texts;

use reading::{Fading, PILL_FADE, PILL_HEIGHT, Reading};
use scrolling::{Destination, JustSent, ToReply};
use texts::{ForwardText, Texts, images_load};

/// The space above the subject: its middle level with a list's name's, so going from a list to a
/// thread and back the heading stays where it is (`references/heading-top.html`, Level and close).
pub const TOP: f32 =
    ui::PAGE_TOP + mail_list::TITLE_TOP + (mail_list::TITLE_LINE_HEIGHT - HEADING_LINE_HEIGHT) / 2.;
/// The room under the last sheet: as much as the drawers take over it (in the main window), and
/// the half of the pill marking it read that's under its edge, a little clear of them.
const BOTTOM_ROOM: f32 = ui::DRAWERS_HEIGHT + PILL_HEIGHT / 2. + 8.;
/// The subject, a heading above the sheets: its size and its line (in the interface's scale),
/// and the room under it.
const HEADING_SIZE: f32 = 30. * UI_SCALE;
const HEADING_LINE_HEIGHT: f32 = 38. * UI_SCALE;
const HEADING_GAP: f32 = 20.;
/// How often "3 minutes ago" is brought up to date.
const DATE_REFRESH: Duration = Duration::from_secs(30);
/// How long a message is the current one before it's marked read.
pub const MARK_READ_AFTER: Duration = Duration::from_secs(3);
/// Inside a sheet, around what's on it, above its first line and under its last (as much: the
/// pill's over its edge, not in it).
pub const SHEET_PADDING: f32 = 44.;
const SHEET_PADDING_TOP: f32 = 34.;
const SHEET_PADDING_BOTTOM: f32 = SHEET_PADDING_TOP;
/// Under the band about a sender who isn't approved, before the first sheet.
const BAND_GAP: f32 = 24.;
/// An unread message's folded corner, along each edge (a list's is a little smaller).
const FOLD: f32 = 24.;
/// Between a thread's sheets: close, as a conversation.
const GAP: f32 = 16.;
/// Between a thread's last sheet and its "Permanently delete this thread", in the Trash: more,
/// it's for all of them.
const DELETE_THREAD_ABOVE: f32 = 36.;
/// Opened further down a thread, how many frames the column may stay hidden waiting to be laid
/// out, before the message opened is put a little above the middle of the page (one, normally).
const SETTLE_FRAMES: u8 = 4;
/// A message forwarded in another, on its sheet under what was written over it, in a hairline
/// box (`references/forwarded-outline.html`, Bead): the box let out into the sheet's padding, its
/// line `BOX_INSET` in from the sheet's sides (halfway, where the gold dot is), the forward's text
/// where the message's is; the room over the first box and between boxes; its corners; inside
/// it, over its first line.
pub(crate) const BOX_INSET: f32 = 22.;
pub(crate) const BOX_LINE: f32 = 1.;
pub(crate) const BOX_ABOVE: f32 = 36.;
const BOX_BETWEEN: f32 = 28.;
const BOX_RADIUS: f32 = 10.;
pub(crate) const BOX_TOP: f32 = 26.;
/// "Forwarded" on the box's top line, parting it, its icon over the text's edge.
pub(crate) const LABEL_HEIGHT: f32 = 20.;
pub(crate) const LABEL_PADDING: f32 = 8.;
/// A box in a forward's (its attachments'): its line this far in from the forward's, and from
/// its bottom.
const NESTED_INSET: f32 = 12.;
/// An attachment's row: over and under its text; the download at its right, square, its glyph,
/// and how far out it goes so the glyph's edge is the text's.
pub(crate) const ROW_PADDING: f32 = 9.;
pub(crate) const ROW_BUTTON: f32 = 32.;
pub(crate) const ROW_GLYPH: f32 = 18.;
pub(crate) const ROW_BUTTON_OUT: f32 = (ROW_BUTTON - ROW_GLYPH) / 2.;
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
        .set_setting(FULL_DATES_SETTING, if full { "1" } else { "0" })
        .log_err("save how dates show");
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
    /// Who it went to, at the top of its sheet (`memo.rs`): `None` for mail naming no one.
    memo: Option<Memo>,
    /// The text to select and copy.
    texts: Texts,
    /// The quote at the end of a reply (`Rich::end_quote`) was asked for (`⌃Q`): it shows.
    quote_shown: bool,
    /// It has a quote at the end, which `⌃Q` (or the button where it folds) shows and hides.
    has_quote: bool,
    /// When its quote was last shown or hidden: the button's chevrons turn (`quote_button`).
    quote_turned: Option<Instant>,
    /// Something went wrong opening one of its attachments, or saving them.
    notice: Option<SharedString>,
    /// Its attachments saved to Downloads while it's shown (`EmailView::save_attachment`): their
    /// rows say so.
    saved: HashSet<i64>,
    /// Its attachments known to be downloaded (`is_downloaded`): not looked for again each
    /// frame.
    downloaded: RefCell<HashSet<i64>>,
    /// Where its sheet was drawn last, in the window: where it folds up from when it's archived.
    sheet_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Message {
    fn new(email: Email, cx: &mut App) -> Self {
        let sender = sender_of(cx.global::<Store>(), &email);
        let memo = read_memo(&email, None, cx);
        log_unsent(&email, None);
        let mut texts = Texts::new(cx);
        let has_quote = texts.show(&email, false, cx);
        Self {
            email,
            sender,
            memo,
            texts,
            quote_shown: false,
            has_quote,
            quote_turned: None,
            notice: None,
            saved: HashSet::new(),
            downloaded: RefCell::default(),
            sheet_bounds: Rc::default(),
        }
    }

    /// The message as it is now, in the fields it had (keeping a selection where the text
    /// hasn't changed).
    fn update(&mut self, email: Email, cx: &mut App) {
        self.sender = sender_of(cx.global::<Store>(), &email);
        // A contact's name edited, say.
        self.memo = read_memo(&email, self.memo.as_ref(), cx);
        // Sent meanwhile, or refused.
        log_unsent(&email, Some(&self.email.unsent));
        // Its text again only if what it says changed: read, or moved, it stays as it was (and
        // what's selected in it, selected).
        // Or if its images load now, or don't: its sender approved, or blocked. Or if up to how
        // big square images are left out changed.
        let old = &self.email;
        let same = email.id == old.id
            && email.from.email == old.from.email
            && email.body == old.body
            && email.rich == old.rich
            && email.has_html == old.has_html
            && images_load(cx.global::<Store>(), &email) == self.texts.images_load
            && crate::images::small_squares(cx) == self.texts.small_squares;
        if !same {
            self.has_quote = self.texts.show(&email, self.quote_shown, cx);
        } else {
            self.texts.read_forward_memos(&email, cx);
        }
        self.email = email;
        self.downloaded.take();
    }

    /// Its attachments as they are now: opened or saved, one's downloaded.
    fn read_attachments(&mut self, cx: &App) {
        let read = cx.global::<Store>().attachments(self.email.id);
        if let Some(attachments) = read.log_err("read the attachments") {
            self.email.attachments = attachments;
        }
    }

    /// Whether `attachment`, one of its, is downloaded. An inline image drawn was, to be drawn,
    /// after the message was read.
    fn is_downloaded(&self, attachment: &Attachment, cx: &App) -> bool {
        if self.downloaded.borrow().contains(&attachment.id) {
            return true;
        }
        let downloaded = attachment.path.as_ref().is_some_and(|path| path.exists())
            || (attachment.content_id.is_some()
                && cx.global::<Store>().downloaded(attachment).is_some());
        if downloaded {
            self.downloaded.borrow_mut().insert(attachment.id);
        }
        downloaded
    }
}

pub struct EmailView {
    /// The message opened: the thread shown is its thread.
    opened: EmailId,
    /// The thread shown.
    thread: ThreadId,
    /// Held out of the thread it was written in (`Store::hold_out`): the message to open that
    /// thread at, the last before it (`Store::written_in`), and its subject.
    written_in: Option<(EmailId, SharedString)>,
    /// The thread, oldest first, every message in full: just the one when it's on its own.
    messages: Vec<Message>,
    /// The thread's subject, its first message's: the heading above the sheets, to select and
    /// copy.
    subject: Entity<TextField>,
    /// The message the keys act on, by its place in `messages`: the one opened,
    /// until j, k, g, G or a click picks another.
    current: usize,
    scroll: ScrollHandle,
    /// In the main window: the message an undone action is flying back to. While it's one of
    /// these, its sheet stays hidden until the envelope lands.
    landing: Option<Landing>,
    reading: Option<Reading>,
    fading: Option<Fading>,
    /// A reply being written, at the bottom of the thread.
    reply: Option<Entity<ComposeView>>,
    /// In the main window, the inbox's drawers are over the bottom of the page (but while a
    /// reply's being written): a sheet's end is on the page only above them.
    under_drawers: bool,
    /// The reply just sent, until the message it is now has been drawn (to measure it).
    just_sent: Option<JustSent>,
    /// Below the last message, past the usual room: after a reply's sent, all the reply took
    /// until the message it is now is drawn, then as much as that one needs for its top to reach
    /// the top of the page (`follow_sent`), so the column needn't move when the reply goes and
    /// can glide to the message sent.
    room_below: f32,
    /// Below a reply being written, past the usual room: as much as its top needs to reach the
    /// top of the page (a reply with its quote hidden is short). Kept when it's sent until the
    /// message sent has room of its own (`follow_sent`), and dropped when it's closed.
    reply_room: f32,
    /// The reply has the keyboard (as of the last frame): the current message, the one answered,
    /// stays the current one (its dot too), and the mouse over the thread doesn't change it.
    reply_focused: bool,
    /// The column on its way to the current message (or the end), after j, k, g or G. Scrolling
    /// by hand, Space, a click on a sheet or the reply having the keyboard stop it where it is.
    glide: Option<(Glide, Destination)>,
    /// A reply opened (or gone back to), which the column glides to once it's been laid out: as
    /// j and k put a message, a little above the middle of the page.
    to_reply: Option<ToReply>,
    /// Words being found in the thread (⌘F, `finding.rs`), and where they are.
    finding: Option<finding::Finding>,
    /// Where the column goes to show the match gone to, as it was laid out last.
    found_target: Option<Pixels>,
    /// Where the mouse was as ⌃D or ⌃U scrolled the column under it: the messages going by under
    /// it don't become the current one.
    still_mouse: StillMouse,
    /// The page went on from it (its thread sorted): it's only drawn now, fading out
    /// (`Root::went_on`), nothing on it marked read nor picked by the mouse.
    left: bool,
    /// A thread opened: the first frame lays the column out, hidden, and the next one shows it
    /// with, further down, the message opened a little above the middle of the page (`offset_of`
    /// needs the sheets measured). How many frames it may still wait for them (0: settled), in
    /// case they never come.
    settling: u8,
    _reply_subscription: Option<Subscription>,
    /// Up to how big square images are left out changed (`images::small_squares`): every
    /// message shows again.
    _small_squares: Subscription,
    focus_handle: FocusHandle,
    /// Keeps "3 minutes ago" up to date.
    _refresh: Task<()>,
}

/// Where thread `thread` was written, if it's held out of a thread: the message there to open it
/// at, and its subject.
fn written_in(thread: ThreadId, cx: &App) -> Option<(EmailId, SharedString)> {
    let found = cx.global::<Store>().written_in(thread);
    let (id, subject) = found.log_err("read where a thread was written")??;
    Some((id, subject.into()))
}

fn subject_line(email: &Email) -> String {
    if email.subject.trim().is_empty() {
        "(no subject)".to_string()
    } else {
        email.subject.clone()
    }
}

/// Who `email` went to (`Memo::read`), logged as it shows first and as it changes from
/// `before`: `memo of email N: to you, Jana Nováková; …`.
fn read_memo(email: &Email, before: Option<&Memo>, cx: &App) -> Option<Memo> {
    let memo = Memo::read(email, cx.global::<Store>());
    if let Some(memo) = memo.as_ref().filter(|memo| Some(*memo) != before) {
        debug_log(format_args!(
            "memo of email {}: {}",
            email.id,
            memo.describe()
        ));
    }
    memo
}

/// Mine not sent yet, as the time beside its sheet says it (`EmailView::render_date`), logged as
/// it shows first and as it changes from `before`: `date of email N: Waiting to be sent`, `…:
/// Not sent: why. Trying again at 15:04.`, and `date of email N: sent` once it is.
fn log_unsent(email: &Email, before: Option<&Option<Unsent>>) {
    if before.is_some_and(|before| *before == email.unsent) {
        return;
    }
    match (&email.unsent, before) {
        (Some(unsent), _) => debug_log(format_args!(
            "date of email {}: {}",
            email.id,
            unsent.describe(Utc::now())
        )),
        (None, Some(_)) => debug_log(format_args!("date of email {}: sent", email.id)),
        (None, None) => {}
    }
}

impl EmailView {
    /// A view of the message with `id` in its thread, or `None` if it's gone.
    pub fn open(id: EmailId, cx: &mut App) -> Option<Entity<Self>> {
        let store = cx.global::<Store>();
        let thread = store.thread_of(id).and_then(|thread| match thread {
            Some(thread) => Ok(Some((thread, store.thread_emails(thread)?))),
            None => Ok(None),
        });
        let (thread, emails) = match thread {
            Ok(thread) => thread.filter(|(_, emails)| !emails.is_empty())?,
            Err(error) => {
                log::error!("failed to load message {id}: {error:#}");
                return None;
            }
        };
        if emails.len() > 1 {
            log::debug!("showed thread of email {id}: {} messages", emails.len());
        }
        let current = emails.iter().position(|email| email.id == id).unwrap_or(0);
        let messages: Vec<Message> = emails
            .into_iter()
            .map(|email| Message::new(email, cx))
            .collect();
        let subject = cx.new(|cx| TextField::read_only("", cx).centered());
        let settling = if messages.len() > 1 { SETTLE_FRAMES } else { 0 };
        let written_in = written_in(thread, cx);
        Some(cx.new(|cx| {
            let mut this = Self {
                opened: id,
                thread,
                written_in,
                messages,
                subject,
                current,
                scroll: ScrollHandle::new(),
                landing: None,
                reading: None,
                fading: None,
                reply: None,
                under_drawers: false,
                just_sent: None,
                room_below: 0.,
                reply_room: 0.,
                reply_focused: false,
                glide: None,
                to_reply: None,
                finding: None,
                found_target: None,
                still_mouse: StillMouse::default(),
                left: false,
                settling,
                _reply_subscription: None,
                _small_squares: crate::images::observe_small_squares(cx, |this: &mut Self, cx| {
                    if this.reload(cx) {
                        cx.notify();
                    }
                }),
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
    pub fn id(&self) -> EmailId {
        self.current().id
    }

    /// The thread shown.
    pub fn thread_id(&self) -> ThreadId {
        self.thread
    }

    /// The current message.
    pub fn email(&self) -> &Email {
        self.current()
    }

    fn current(&self) -> &Email {
        &self.messages[self.current].email
    }

    /// The drawer the thread is in (`drawer_of`), pulled out over it in the main window.
    pub fn drawer(&self) -> Option<Mailbox> {
        drawer_of(self.current().thread_mailbox)
    }

    /// The messages shown, the thread's (or just the one).
    pub fn thread_ids(&self) -> Vec<EmailId> {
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

    /// The page went on from it, its thread sorted (`left`): what it was counting down to marking
    /// read isn't marked.
    pub fn leave(&mut self) {
        self.left = true;
        self.reading = None;
    }

    /// Another page is shown over it: what it was counting down to marking read isn't, till it's
    /// shown again and its end is (`end_shown`).
    pub fn pause_reading(&mut self) {
        if let Some(reading) = &mut self.reading {
            reading.countdown = None;
        }
    }

    /// The page went on from it (`leave`): only drawn as it fades out.
    pub fn has_left(&self) -> bool {
        self.left
    }

    pub fn set_landing(&mut self, landing: Landing) {
        self.landing = Some(landing);
    }

    /// The drawers are over the bottom of its page (`root/drawers.rs`).
    pub fn set_under_drawers(&mut self, under: bool) {
        self.under_drawers = under;
    }

    /// A reply is being written at the bottom of the thread: the drawers make way for it.
    pub fn writing_reply(&self) -> bool {
        self.reply.is_some()
    }

    /// Reads the thread again (another window may have changed it, or a reply joined it),
    /// keeping the current message. Returns `false` if the thread is gone.
    pub fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        let emails = match cx.global::<Store>().thread_emails(self.thread) {
            Ok(emails) if emails.is_empty() => return false,
            Ok(emails) => emails,
            Err(error) => {
                log::error!("failed to reload message {}: {error:#}", self.opened);
                return true;
            }
        };
        if emails.len() != self.messages.len() && emails.len() > 1 {
            log::debug!(
                "showed thread of email {}: {} messages",
                self.opened,
                emails.len()
            );
        }
        let current_id = self.id();
        let mut kept: HashMap<EmailId, Message> = self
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
        self.written_in = written_in(self.thread, cx);
        // Gone (held out of the thread), the one after it, or the last.
        let after = self.current.min(self.messages.len() - 1);
        self.current = self
            .position(current_id)
            .or_else(|| self.position(self.opened))
            .unwrap_or(after);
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
        // Another's the current one now (the one before went to another thread).
        if self.id() != current_id {
            self.start_reading();
        }
        self.find_again(cx);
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
                // Sent, it's in the thread now, the current message, where the reply was (and
                // the column glides to it once it's drawn: `follow_sent`).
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
            log::debug!(
                "replying at the bottom of the thread of email {}",
                self.id()
            );
        }
        // The column glides to it once it's been laid out (`ToReply`).
        self.room_below = 0.;
        self.glide = None;
        self.to_reply = Some(ToReply::Opened);
        cx.notify();
        Ok(())
    }

    /// The heading: the subject of the thread's first message (keeping a selection while it's
    /// the same).
    fn show_subject(&self, cx: &mut App) {
        let subject = subject_line(&self.messages[0].email);
        self.subject
            .update(cx, |field, cx| field.set_read_only_text(&subject, cx));
    }

    /// The message `id` is in the thread shown.
    pub fn shows(&self, id: EmailId) -> bool {
        self.position(id).is_some()
    }

    /// Where the message `id` is in the thread, if it's there.
    fn position(&self, id: EmailId) -> Option<usize> {
        self.messages
            .iter()
            .position(|message| message.email.id == id)
    }

    fn message_mut(&mut self, id: EmailId) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .find(|message| message.email.id == id)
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

    /// j, k, g and G have somewhere to go from one message to the next (and the gold dot says
    /// where): forwards aren't stops, only the messages they came in.
    fn has_stops(&self) -> bool {
        self.messages.len() > 1
    }

    /// The mouse moved over the sheet of the message at `index`, to `position`: it's the current
    /// one, as in a list (and the column stops where it is). Not while a reply's being written:
    /// the mouse goes over the thread on its way; nor if it's only been nudged since ⌃D or ⌃U.
    fn hover(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.left
            && index != self.current
            && !self.reply_focused
            && self.still_mouse.moved(position)
        {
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

    /// ⌃Q: the quote at the end of the current message shown, or hidden again.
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
        message.quote_turned = Some(crate::now(cx));
        let email = message.email.clone();
        message.has_quote = message.texts.show(&email, message.quote_shown, cx);
        let done = if message.quote_shown { "showed" } else { "hid" };
        debug_log(format_args!("{done} the quote of email {}", email.id));
        // What's found was marked in the text it had.
        self.find_again(cx);
        cx.notify();
    }

    /// j: the next message.
    fn next_email(&mut self, _: &NextEmail, _: &mut Window, cx: &mut Context<Self>) {
        if self.current + 1 < self.messages.len() {
            self.select(self.current + 1, true, cx);
        }
    }

    /// k: the message before.
    fn previous_email(&mut self, _: &PreviousEmail, _: &mut Window, cx: &mut Context<Self>) {
        if self.current > 0 {
            self.select(self.current - 1, true, cx);
        }
    }

    /// g: the first message, at the top.
    fn first_email(&mut self, _: &FirstEmail, _: &mut Window, cx: &mut Context<Self>) {
        self.select(0, true, cx);
    }

    /// G: the last message; there already, its end.
    fn last_email(&mut self, _: &LastEmail, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.messages.len() - 1;
        if self.current == last {
            self.glide_to(Destination::End, cx);
            cx.notify();
        } else {
            self.select(last, true, cx);
        }
    }

    // MARK: Rendering

    /// Who wrote the message at `index`, for the margin beside its sheet: theirs on the left,
    /// mine on the right; the name and when it came. Not the address: the band has a new or
    /// blocked sender's. Nor where it is: that's the drawer pulled out under it. Nor a
    /// Reply-To that isn't them: that's in its memo, at the top of its sheet (`memo.rs`).
    fn who(&self, index: usize, cx: &App) -> Who {
        let message = &self.messages[index];
        let email = &message.email;
        // Mine, me (`Contact::me`); theirs, its sender.
        let contact = match email.is_outgoing() {
            true => crate::avatars::me(cx),
            false => message.sender.as_ref().map(|sender| sender.contact_id),
        };
        Who {
            side: if email.is_outgoing() {
                Side::Mine
            } else {
                Side::Theirs
            },
            name: email.from.short().to_string().into(),
            when: self.render_date(index, cx),
            current: index == self.current,
            contact: contact.map(|contact| margin::Link {
                of: Of::new(contact, email.from.email.clone()),
                email: email.id,
            }),
            picture: contact.and_then(|contact| crate::avatars::of(contact, cx)),
            found: self.found_in(index),
            email: Some(email.id),
        }
    }

    /// When it came, in the margin under the name: "3 hours ago", or in full. A click switches
    /// between the two (for every message); the mouse over it shows the other. Mine not sent yet
    /// (`Unsent`, a database that syncs) says that there instead: waiting to be sent, as a time
    /// is said, or, in the color of what warns, not sent, why, and when it's tried again.
    fn render_date(&self, index: usize, cx: &App) -> AnyElement {
        let email = &self.messages[index].email;
        let id = email.id;
        let received = email.received_at;
        let unsent = (email.unsent.as_ref()).map(|unsent| unsent.describe(Utc::now()));
        let warns = email.unsent.as_ref().is_some_and(Unsent::warns);
        let shown = unsent.unwrap_or_else(|| date_text(received, full_dates(cx)));
        let theme = theme(cx);
        let hover = theme.text;
        div()
            .id(("date", id.0 as u64))
            .relative()
            .cursor_pointer()
            .when(warns, |this| this.text_color(theme.danger))
            .when(!warns, |this| {
                this.hover(move |style| style.text_color(hover))
            })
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

    /// A message's sheet: its text and attachments (and being marked read, the countdown on its
    /// bottom edge), as wide as what it's in; the current one in a thread, with the gold
    /// dot beside its first line. In a thread, a click anywhere on it (its text too) makes it the
    /// current message. What it forwards is under its text, on the same sheet, each forward in a
    /// box (`render_forward`), the message's attachments at the end of the last one.
    fn render_sheet(
        &self,
        index: usize,
        sheet: SheetStyle,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let SheetStyle {
            dot,
            watch,
            folding,
            shake,
            layout: _,
        } = sheet;
        let message = &self.messages[index];
        let id = message.email.id;
        let only_forwards = message.texts.only_forwards;
        let memo = (message.memo.as_ref()).map(|memo| match only_forwards {
            true => memo::render_alone(memo, id, theme),
            false => memo::render(memo, id, theme),
        });
        // Where its quote folds, the button that shows and hides it, in the room the text leaves
        // there. The original has no button: `⇧O` opens it.
        let button = (message.has_quote).then(|| render_quote_button(index, message, theme, cx));
        let body = (!only_forwards).then(|| render_body(message, button));
        let image_notice = render_image_notice(message, theme);
        let forwards = &message.texts.forwards;
        let folded = !forwards.is_empty();
        let mut attachments = self.render_attachments(index, folded, theme, cx);
        let has_memo = memo.is_some();
        let own: Vec<AnyElement> = memo.into_iter().chain(body).chain(image_notice).collect();
        let content: Vec<AnyElement> = if folded {
            // Its own text in the sheet's padding; the boxes under it, out in the padding.
            let top = div().px(px(SHEET_PADDING)).children(own).into_any_element();
            let last = forwards.len();
            std::iter::once(top)
                .chain(forwards.iter().enumerate().map(|(at, text)| {
                    let number = at + 1;
                    let attachments = attachments.take().filter(|_| number == last);
                    self.render_forward(index, number, text, attachments, theme)
                }))
                .collect()
        } else {
            own.into_iter().chain(attachments).collect()
        };
        let countdown = self.render_countdown(index, watch, theme, cx);
        // Beside the first line on the sheet (its memo's, or its text's), in the middle of the
        // padding on its left.
        let first_line = match has_memo {
            true => (
                SHEET_PADDING_TOP - memo::PULL_UP,
                memo::LINE_HEIGHT * UI_SCALE,
            ),
            false => (SHEET_PADDING_TOP, BODY_LINE_HEIGHT),
        };
        let dot = dot.then(|| {
            ui::selection_dot(theme)
                .absolute()
                .left(px((SHEET_PADDING - ui::SELECTION_DOT) / 2.))
                .top(px(first_line.0 + (first_line.1 - ui::SELECTION_DOT) / 2.))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            log_position(
                                format!("gold dot on the sheet of email {id}"),
                                bounds.center(),
                            )
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        });
        let sheet_bounds = message.sheet_bounds.clone();
        let in_thread = self.messages.len() > 1;
        let stops = self.has_stops();
        let received = folding.is_some();
        // Hidden while an envelope flies back to it, its text fading in once the envelope's
        // grown back into its paper.
        let shown = self
            .landing
            .as_ref()
            .and_then(|landing| landing.get())
            .filter(|arrival| arrival.id == id)
            .map(|arrival| arrival.shown(crate::now(cx)));
        div()
            .id(("sheet", id.0 as u64))
            .relative()
            .when_some(shown, |this, shown| this.opacity(shown))
            .w_full()
            // With forwards, its own text and their boxes have their own sides.
            .when(!folded, |this| this.px(px(SHEET_PADDING)))
            .pt(px(SHEET_PADDING_TOP))
            .pb(px(SHEET_PADDING_BOTTOM))
            .map(|this| {
                let shadow = theme::sheet_shadow(theme);
                fold::sheet(this, folding, Corner::BOTH, FOLD, shadow, theme)
            })
            .left(shake)
            .when(stops, |this| {
                this.on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    this.hover(index, event.position, cx)
                }))
                .capture_any_mouse_down(
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.select(index, false, cx)
                    }),
                )
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        sheet_bounds.set(Some(bounds));
                        // In its top margin, for the e2e test to click.
                        if in_thread {
                            let margin = point(bounds.center().x, bounds.top() + px(14.));
                            log_position(format!("email {id} in its thread"), margin);
                        }
                        // Where its corner folds up from, unread, for the tests to look at.
                        if received {
                            let corner = bounds.bottom_left();
                            log_position(format!("bottom left corner of email {id}"), corner);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children(content)
            .children(countdown)
            .children(dot)
            .children(folding.into_iter().flat_map(|folding| {
                (Corner::BOTH.iter())
                    .filter_map(move |&corner| fold::corner(folding, corner, FOLD, theme))
            }))
            .into_any_element()
    }

    /// The forward `number` (from 1) on the sheet of the message at `index`, its `text`, in a
    /// hairline box let out into the sheet's padding, its text where the message's is
    /// (`references/forwarded-outline.html`, Bead): "Forwarded" on its top line, over the text's
    /// edge; its memo and its text, and in the last, the message's `attachments`. It's no stop for
    /// j and k: the gold dot stays beside the message's own. Who wrote it is its memo's From: no
    /// one is in the margin beside it.
    fn render_forward(
        &self,
        index: usize,
        number: usize,
        text: &ForwardText,
        attachments: Option<AnyElement>,
        theme: &Theme,
    ) -> AnyElement {
        let id = self.messages[index].email.id;
        let memo = (text.memo.as_ref()).map(|memo| memo::render_forward(memo, id, number, theme));
        // Over its first line: the memo is pulled up, as a message's is.
        let top = BOX_LINE + BOX_TOP + if memo.is_some() { memo::PULL_UP } else { 0. };
        let body = render_text(
            text.body.clone(),
            format!("forward {number} of email {id}"),
            None,
        );
        // Its sides, the line's included: the text where the message's is.
        let inside = SHEET_PADDING - BOX_INSET;
        let line = box_line(theme);
        let label = box_label("icons/forward.svg", "Forwarded", inside, theme);
        div()
            .relative()
            .mx(px(BOX_INSET))
            .mt(px(if number == 1 { BOX_ABOVE } else { BOX_BETWEEN }))
            .px(px(inside))
            .pt(px(top))
            .pb(px(inside))
            .child(
                canvas(
                    move |part, _, _| {
                        // Under its label, for the tests to click.
                        let under = point(part.center().x, part.top() + px(BOX_TOP / 2.));
                        log_position(format!("part of forward {number} of email {id}"), under);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(line)
            .child(label)
            .children(memo)
            .child(body)
            .children(attachments)
            .into_any_element()
    }

    /// A message in the column: the room above it (the first: the subject, the thread's
    /// heading, and the band about a sender who isn't approved, or about spam; the others: the gap
    /// after the sheet before), and its sheet, with who wrote it beside it.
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
        // Held out of a thread, with no band (an approved sender's), it says so on its own.
        let band = if first {
            self.render_band(theme, cx).or_else(|| {
                self.render_written_in(theme).map(|line| {
                    div()
                        .mb(px(BAND_GAP))
                        .px(px(18.))
                        .child(line)
                        .into_any_element()
                })
            })
        } else {
            None
        };
        let who = self.who(index, cx);
        let sheet = margin::beside(sheet, width, who, layout, theme);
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
                // A column of its own: the sheet's margins stay in it.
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
                        theme,
                    )),
            )
            .into_any_element()
    }
}

/// A box's hairline, round what's in it (`references/forwarded-outline.html`, Bead): drawn
/// before what's on it, as a div's own border is drawn over its children.
pub(crate) fn box_line(theme: &Theme) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .border(px(BOX_LINE))
        .border_color(theme.forward_line)
        .rounded(px(BOX_RADIUS))
}

/// What a box is, on its top line at the left, parting it: its icon and `words`, in the
/// forward's ink, the icon over the text's edge (`inside` in from the box's).
pub(crate) fn box_label(
    path: &'static str,
    words: impl Into<SharedString>,
    inside: f32,
    theme: &Theme,
) -> gpui::Div {
    div()
        .absolute()
        .top(px((BOX_LINE - LABEL_HEIGHT) / 2.))
        .left(px(inside - LABEL_PADDING))
        .h(px(LABEL_HEIGHT))
        .px(px(LABEL_PADDING))
        .flex()
        .items_center()
        .gap(px(6.))
        .bg(theme.sheet)
        .text_size(ui_px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.forward_ink)
        .child(icon(path, 15., theme.forward_ink))
        .child(words.into())
}

/// Where the quote at the end of a reply folds, the round button that shows it, hidden until
/// it's asked for, and hides it again: a click, or `⌃Q` (`quote_button.rs`). In the room the
/// text leaves there (`Texts::show`), it stays put as the quote opens under it. A click on it
/// makes its message the current one first, as one on the sheet would.
fn render_quote_button(
    index: usize,
    message: &Message,
    theme: &Theme,
    cx: &mut Context<EmailView>,
) -> AnyElement {
    let id = message.email.id;
    let (turn, _) = quote_button::turn(message.quote_shown, message.quote_turned, cx);
    let button = quote_button::button(("quote", id.0 as u64), message.quote_shown, turn, theme)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if this.has_stops() {
                this.select(index, false, cx);
            }
            this.flip_quote(index, cx)
        }))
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
        );
    quote_button::in_gap(message.texts.body.read(cx).gap_at(), button).into_any_element()
}

/// Whether a message has an original to show (`original.rs`): an HTML part, and a sender who
/// isn't blocked.
fn has_original(message: &Message) -> bool {
    message.email.has_html && !message.sender.as_ref().is_some_and(|sender| sender.blocked)
}

/// What went wrong opening or saving one of a message's images, from its menu, under its text.
fn render_image_notice(message: &Message, theme: &Theme) -> Option<AnyElement> {
    let notice = message.texts.image_notice.borrow().clone()?;
    Some(
        div()
            .mt(px(12.))
            .text_size(ui_px(13.))
            .text_color(theme.danger)
            .child(notice)
            .into_any_element(),
    )
}

/// A message's text, and the button for its quote, if it has one, where the quote folds.
fn render_body(message: &Message, button: Option<AnyElement>) -> AnyElement {
    let id = message.email.id;
    render_text(message.texts.body.clone(), format!("email {id}"), button)
}

/// A text on a sheet, `field`: a message's, or a forward's in it (`what` it is, for the log);
/// and what's drawn in the room it leaves (`in_gap`), after it.
fn render_text(field: Entity<TextField>, what: String, in_gap: Option<AnyElement>) -> AnyElement {
    let body = field.clone();
    div()
        .relative()
        .text_size(px(BODY_SIZE))
        .line_height(px(BODY_LINE_HEIGHT))
        .child(field)
        // Where its first word is, for the e2e test to double-click, and its first link: known
        // once the text is drawn, so the frame after it's first drawn (which it asks for).
        .child(
            canvas(
                move |bounds, window, cx| {
                    let first_word = bounds.origin + point(px(6.), px(BODY_LINE_HEIGHT / 2.));
                    log_position(format!("text of {what}"), first_word);
                    let body = body.read(cx);
                    match body.first_link_position() {
                        Some(link) => log_position(format!("link of {what}"), link),
                        None if body.has_link() => window.request_animation_frame(),
                        None => {}
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .children(in_gap)
        .into_any_element()
}

/// Who `email` came from (`Store::sender_of`): none for mine, nor for mail without an address.
fn sender_of(store: &Store, email: &Email) -> Option<Sender> {
    store
        .sender_of(email.id)
        .log_err("load the sender")
        .flatten()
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
        // A quote's button turning.
        if (self.messages.iter())
            .any(|message| quote_button::turn(message.quote_shown, message.quote_turned, cx).1)
        {
            window.request_animation_frame();
        }
        // The pill on the sheet's edge fills up, then fades.
        let fading = (self.fading).is_some_and(|fading| {
            crate::now(cx).saturating_duration_since(fading.since) < PILL_FADE
        });
        if !fading {
            self.fading = None;
        }
        if (self.reading.as_ref()).is_some_and(|reading| reading.countdown.is_some())
            && !cx.reduce_motion()
            || fading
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
        // The reply having the keyboard stops the column where it is, but on its way to the reply.
        if self.reply_focused && !matches!(self.glide, Some((_, Destination::Reply))) {
            self.glide = None;
        }
        // A reply opened: laid out in this frame, then the column glides to it (or, with the
        // thread still settling, is put there: `settle`).
        match self.to_reply {
            Some(ToReply::Opened) if self.reply.is_some() => {
                self.to_reply = Some(ToReply::Drawn);
                window.request_animation_frame();
            }
            Some(ToReply::Drawn) if self.settling == 0 => {
                self.to_reply = None;
                self.glide_to(Destination::Reply, cx);
            }
            Some(_) if self.reply.is_none() => self.to_reply = None,
            _ => {}
        }
        self.follow_found(cx);
        if self.settle() || self.keep_gliding(crate::now(cx)) {
            window.request_animation_frame();
        }
        if self.follow_sent(cx) {
            window.request_animation_frame();
        }
        // Whether the bottom of a message's sheet is on the page counts once the column is where
        // it'll stay: not laid out hidden, nor on its way to another message.
        let watch = self.settling == 0 && self.glide.is_none();
        // Unread, a message's corner is folded down; read, it unfolds. (Sent, it has none.) A move
        // it refuses shakes it.
        let foldings: Vec<(Option<Folding>, Pixels)> = self
            .messages
            .iter()
            .map(|message| {
                let email = &message.email;
                let folding = (!email.is_outgoing())
                    .then(|| fold::folding(email.id, !email.seen, window, cx));
                (folding, shake::offset(email.id, window, cx))
            })
            .collect();
        // In a thread, the current message has the dot (never a forward in it), while a reply's
        // written too: it stays the one answered.
        let stops = self.has_stops();
        let messages: Vec<AnyElement> = foldings
            .into_iter()
            .enumerate()
            .map(|(index, (folding, shake))| {
                let style = SheetStyle {
                    dot: stops && index == self.current,
                    layout,
                    watch,
                    folding,
                    shake,
                };
                self.render_message(index, style, &theme, cx)
            })
            .collect();
        let reply = self
            .reply
            .as_ref()
            .map(|reply| self.render_reply(reply, layout, &theme, cx));
        // In the Trash: "Permanently delete this thread", under it (not while a reply's written).
        let delete = (self.current().thread_mailbox == Some(Mailbox::Trash)
            && self.reply.is_none())
        .then(|| render_delete_thread(self.id(), &theme));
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
                    .children(delete)
                    .child(
                        div()
                            .flex_none()
                            .h(px(BOTTOM_ROOM + self.room_below + self.reply_room)),
                    ),
            )
            // Over the column, out of its scrolling: where what's found is.
            .children(self.render_ticks(&theme, cx))
    }
}

/// Under a thread in the Trash, in the middle: "Permanently delete this thread", outlined in red.
/// The window asks first (`DeleteThread`: `Root::delete_thread`, `EmailWindow::delete_thread`).
/// `id` is the current message's, for the log.
fn render_delete_thread(id: EmailId, theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .pt(px(DELETE_THREAD_ABOVE))
        .flex()
        .justify_center()
        .child(
            ui::danger_button("delete-thread", "Permanently delete this thread", theme)
                .on_click(|_, window, cx| window.dispatch_action(DeleteThread.boxed_clone(), cx))
                .child(confirm::mark(About::Button("delete-thread")))
                // Where it is, for the e2e test to click.
                .child(
                    canvas(
                        move |bounds, _, _| {
                            let what = format!("delete thread button of email {id}");
                            log_position(what, bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    // From its top left: the button's padding would push it over.
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
        )
        .into_any_element()
}

/// How a message's sheet is drawn: with the gold dot (`dot`: the current one in a thread), in a
/// column as `layout` has it; `watch`, whether its bottom being on the page counts; and how far
/// its corner is folded down (`None`: sent, it has none).
#[derive(Clone, Copy)]
struct SheetStyle {
    dot: bool,
    layout: Layout,
    watch: bool,
    folding: Option<Folding>,
    /// How far to the side a move it refused shakes it now (`shake.rs`).
    shake: Pixels,
}

/// The drawer a thread in `mailbox` is in, pulled out over its page (`root/drawers.rs`): the
/// Inbox's or News's. None for a thread in no drawer (mine, in Sent).
fn drawer_of(mailbox: Option<Mailbox>) -> Option<Mailbox> {
    mailbox.filter(|mailbox| Mailbox::DRAWERS.contains(mailbox) || mailbox.is_news())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_is_in_the_drawer_it_is_in() {
        for mailbox in Mailbox::DRAWERS.into_iter().chain(Mailbox::NEWS) {
            assert_eq!(drawer_of(Some(mailbox)), Some(mailbox));
        }
        // In none: mine in no drawer.
        assert_eq!(drawer_of(None), None);
    }
    use crate::sample;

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
        let thread_of = |id| store.thread_of(id).unwrap().unwrap();
        let contract = id("Contract for the redesign");
        let thread = store.thread_emails(thread_of(contract)).unwrap();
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
        // Each with its own attachments, as it has them on its own.
        for email in &thread {
            assert_eq!(email, &store.email(email.id).unwrap().unwrap());
        }
        assert!(thread.iter().any(|email| !email.attachments.is_empty()));
        // A message on its own is just itself; one that's gone, nothing.
        let q4 = id("Q4 numbers");
        assert_eq!(store.thread_emails(thread_of(q4)).unwrap().len(), 1);
        assert!(store.thread_of(EmailId(i64::MAX)).unwrap().is_none());
        assert!(store.thread_emails(ThreadId(i64::MAX)).unwrap().is_empty());
    }
}

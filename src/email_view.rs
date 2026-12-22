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
//! (`MARK_READ_AFTER`), from when the bottom of its sheet is on the page (read to its end): in
//! its bottom left corner, where the eye is at the end of the text, a ring fills up in green,
//! "Marking as read", and then it's gone, the folded corner unfolding. Going elsewhere sooner
//! leaves it unread.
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
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use gpui::{
    Action, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle,
    Focusable, Global, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder, Pixels,
    Point, ScrollEvent, ScrollHandle, SharedString, Subscription, Task, Window, canvas, div, point,
    prelude::*, px, relative,
};

use crate::LogErr;
use crate::address::{self, Address};
use crate::attachments;
use crate::compose::{self, ComposeEvent, ComposeKind, ComposeView, Place};
use crate::confirm::{self, About};
use crate::debug_log;
use crate::flight::Landing;
use crate::fold::{self, Corner, Folding};
use crate::format;
use crate::glide::{Glide, StillMouse};
use crate::hover_card::Of;
use crate::images::ImageRequest;
use crate::keys::{
    ApproveSender, Block, DeleteThread, FirstEmail, HalfPageDown, HalfPageUp, LastEmail, NextEmail,
    OpenOriginal, PreviousEmail, ScrollDown, ScrollUp, ToggleQuote,
};
use crate::layout::{Layout, log_position};
use crate::mail;
use crate::mail_list;
use crate::margin::{self, Side, Who};
use crate::memo::{self, ForwardMemo, Memo};
use crate::original;
use crate::quote_button;
use crate::rich::{self, Forward, Rich};
use crate::root;
use crate::shake;
use crate::store::{
    Attachment, Email, EmailId, Mailbox, RemoteContent, Sender, Store, ThreadId, Unsent,
};
use crate::text_field::{TextField, TextFieldEvent};
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, ButtonKind, icon};

/// The space above the subject: its middle level with a list's name's, so going from a list to a
/// thread and back the heading stays where it is (`references/heading-top.html`, Level and close).
pub const TOP: f32 =
    ui::PAGE_TOP + mail_list::TITLE_TOP + (mail_list::TITLE_LINE_HEIGHT - HEADING_LINE_HEIGHT) / 2.;
mod finding;
mod image_menu;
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
/// Meanwhile, a pill on the sheet's bottom edge, centred, half over the paper and half over the
/// page, filling up (`references/read-countdown.html`, Tint): its height, in the interface's
/// scale, and the room on either side of its words.
const PILL_HEIGHT: f32 = 25. * UI_SCALE;
const PILL_PADDING: f32 = 13.;
/// How long the pill takes to show as it starts, and to go once it's read.
const PILL_FADE: Duration = Duration::from_millis(260);
/// Inside a sheet, around what's on it, above its first line and under its last (as much: the
/// pill's over its edge, not in it).
pub const SHEET_PADDING: f32 = 44.;
const SHEET_PADDING_TOP: f32 = 34.;
const SHEET_PADDING_BOTTOM: f32 = SHEET_PADDING_TOP;
/// Under the band about a sender who isn't approved, before the first sheet.
const BAND_GAP: f32 = 24.;
/// The border around a new sender's band.
const BAND_BORDER: f32 = 1.;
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
/// The text of a message (and of one being written): its own size, not the interface's
/// (`theme::UI_SCALE`). 20/31, picked with the font in `references/message-fonts.html`.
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
/// An attachment's row, for its download to come up under the mouse (`group_hover`).
const ATTACHMENT_ROW: &str = "attachment row";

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

/// The current message, unread, on its way to being marked read: from when the bottom of its
/// sheet is on the page, `MARK_READ_AFTER`.
struct Reading {
    id: EmailId,
    /// Since the bottom of its sheet showed; `None` until then.
    countdown: Option<Countdown>,
}

/// A reply just sent, the message `id` now, where the reply was written: the column keeps the
/// room the reply took (`EmailView::room_below`), so nothing moves until it's drawn; then it
/// glides to it, as j and k do (`EmailView::follow_sent`).
#[derive(Clone, Copy)]
struct JustSent {
    id: EmailId,
    /// Drawn, with the room below it made what it needs: the column glides to it once it's laid
    /// out with that room.
    room_made: bool,
}

struct Countdown {
    started: Instant,
    /// Marks it read, when it's done.
    _timer: Task<()>,
}

/// A message just marked read: its pill, full, fading (`PILL_FADE`).
#[derive(Clone, Copy)]
struct Fading {
    id: EmailId,
    since: Instant,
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

struct Texts {
    /// The sender's address, in the band over a new or blocked sender's mail.
    address: Entity<TextField>,
    body: Entity<TextField>,
    /// The message the body is: a click on one of its inline images' chips opens its attachment.
    email_id: Rc<Cell<EmailId>>,
    /// Its images load (`images_load`): drawn, not chips.
    images_load: bool,
    /// Up to how big its square images were left out as it was shown (`images::small_squares`).
    small_squares: u32,
    /// The inline images (`cid:`) its text shows, forwards and quote included, decoration too,
    /// whether they load or not: their content ids, with their alt text
    /// (`Rich::inline_images`). Those that don't name their file aren't listed under it
    /// (`attachments::listed`).
    inline: HashMap<String, String>,
    /// The content ids of its inline images that couldn't be downloaded or decoded: listed under
    /// it, their chips in the text.
    failed: Rc<RefCell<HashSet<String>>>,
    /// What went wrong opening or saving one of its images, from its menu: under its text.
    image_notice: image_menu::Notice,
    /// The messages forwarded in it, each on its part of the sheet, folded under the one before.
    forwards: Vec<ForwardText>,
    /// Nothing's written in it but what it forwards: its part of the sheet is its memo alone.
    only_forwards: bool,
    /// Its own text with the quote at its end, while the quote's hidden (`body` is without it):
    /// what's found there is counted (`finding.rs`).
    with_quote: Option<String>,
    _links: Subscription,
    _contact: Subscription,
}

/// A message forwarded in another's text, on its part of the sheet.
struct ForwardText {
    /// What its header says (its text is in `body`).
    forward: Forward,
    /// Its header, as a memo; logged as it shows first and as it changes.
    memo: Option<ForwardMemo>,
    /// Its text, to select and copy.
    body: Entity<TextField>,
    _links: Subscription,
}

impl ForwardText {
    /// A forward's text field, a link in it opening as the message's do.
    fn new(
        email_id: Rc<Cell<EmailId>>,
        failed: Rc<RefCell<HashSet<String>>>,
        notice: image_menu::Notice,
        cx: &mut App,
    ) -> Self {
        let body = cx.new(|cx| TextField::read_only("", cx));
        let _links = cx.subscribe(&body, move |field, event, cx| {
            body_event(
                email_id.get(),
                &failed,
                &notice,
                field.entity_id(),
                event,
                cx,
            )
        });
        Self {
            forward: Forward::default(),
            memo: None,
            body,
            _links,
        }
    }
}

/// What the band's address links to: its contact's page, by the address after it. Never opened
/// as a URL: the field only says it was clicked (`TextFieldEvent::OpenLink`).
const CONTACT_LINK: &str = "contact:";

impl Texts {
    fn new(cx: &mut App) -> Self {
        let mut field = || cx.new(|cx| TextField::read_only("", cx));
        let address = field();
        let body = field();
        let email_id = Rc::new(Cell::new(EmailId(0)));
        let failed = Rc::new(RefCell::new(HashSet::new()));
        let image_notice = image_menu::Notice::default();
        let (id, failing, notice) = (email_id.clone(), failed.clone(), image_notice.clone());
        let _links = cx.subscribe(&body, move |field, event, cx| {
            body_event(id.get(), &failing, &notice, field.entity_id(), event, cx)
        });
        // The band's address is a link to its contact's page (`CONTACT_LINK`).
        let _contact = cx.subscribe(&address, |_, event, cx| {
            if let TextFieldEvent::OpenLink(url) = event
                && let Some(address) = url.strip_prefix(CONTACT_LINK)
                && let Some(id) = cx
                    .global::<Store>()
                    .contact_of(address)
                    .log_err("find a contact")
                    .flatten()
            {
                crate::root::show_contact_in_main_window(id, cx);
            }
        });
        Self {
            address,
            body,
            email_id,
            images_load: false,
            small_squares: 0,
            inline: HashMap::new(),
            failed,
            image_notice,
            forwards: Vec::new(),
            only_forwards: false,
            with_quote: None,
            _links,
            _contact,
        }
    }

    /// The memos of the forwards in `email` (`ForwardMemo::read`), read again (a contact's name
    /// edited, say), logged as they show first and as they change: `forward 1 of email N: from
    /// Tom Baker; sent …`.
    fn read_forward_memos(&mut self, email: &Email, cx: &App) {
        let store = cx.global::<Store>();
        for (index, text) in self.forwards.iter_mut().enumerate() {
            let memo = ForwardMemo::read(&text.forward, &email.subject, store);
            if text.memo.as_ref() != Some(&memo) {
                debug_log(format_args!(
                    "forward {} of email {}: {}",
                    index + 1,
                    email.id,
                    memo.describe()
                ));
                text.memo = Some(memo);
            }
        }
    }

    /// Shows `email`'s text (keeping a selection where it hasn't changed): without the quote at
    /// the end of a reply unless `quote` (`Rich::without_end_quote`). Its images drawn where they
    /// load (`images_load`); elsewhere chips, and its decoration not there. Returns whether it
    /// has a quote, shown or not.
    fn show(&mut self, email: &Email, quote: bool, cx: &mut App) -> bool {
        if self.email_id.get() != email.id {
            self.failed.borrow_mut().clear();
        }
        self.email_id.set(email.id);
        // A link: a click on it (not a drag) shows its contact's page.
        let address = &email.from.email;
        let mut linked = Rich::plain(address);
        linked.spans.push(rich::Span {
            range: 0..address.len(),
            style: rich::Style::Link(format!("{CONTACT_LINK}{address}")),
        });
        self.address
            .update(cx, |field, cx| field.set_rich_text(&linked, Vec::new(), cx));
        self.images_load = images_load(cx.global::<Store>(), email);
        self.small_squares = crate::images::small_squares(cx);
        let all = rich::shown(email);
        self.inline = all.inline_images();
        let shown = match self.images_load {
            true => all,
            false => all.without_decoration(),
        };
        // Square images as big as the setting or smaller (social networks' icons), where the
        // HTML says how big they are, leave nothing: not loaded, nor a chip. The rest are drawn,
        // or not once they're loaded (the field's `set_small_squares`).
        let images = |rich: &Rich| {
            (rich.spans.iter())
                .filter(|span| matches!(span.style, rich::Style::Image(_)))
                .count()
        };
        let before = images(&shown);
        let shown = shown.without_small_squares(self.small_squares);
        let left_out = before - images(&shown);
        if left_out > 0 {
            debug_log(format_args!(
                "left out small squares of email {}: {left_out}",
                email.id
            ));
        }
        // What it forwards, apart; the quote at the end is looked for in its own text. (All of it
        // forwarded, its own is no paragraph at all: one, empty.)
        let (shown, forwards) = shown.split_forwards(&email.subject);
        let shown = some_paragraph(shown);
        let without = shown.without_end_quote();
        let has_quote = without.is_some();
        // Where it folds, the same line hidden or shown: its button's room there.
        let fold = shown.end_quote_fold();
        let body = match without.filter(|_| !quote) {
            Some(body) => {
                self.with_quote = Some(shown.text);
                body
            }
            None => {
                self.with_quote = None;
                shown
            }
        };
        self.only_forwards = !forwards.is_empty() && !body.has_text();
        // Nothing in it shows as text (a picture, say): its original has it, and with no button
        // for it, the note says its key, muted.
        let (body, muted, faint, fold) =
            if body.has_text() || !email.has_html || !forwards.is_empty() {
                let faint = signature(&body, &sender_names(&email.from, cx.global::<Store>()));
                (body, Vec::new(), faint, fold)
            } else {
                let note =
                    Rich::plain("Nothing in this message shows as text: its original has it (⇧O).");
                let all = std::iter::once(0..note.text.len()).collect();
                (note, all, Vec::new(), None)
            };
        let gap = fold.map(|line| {
            let next = match body.lines().nth(line) {
                // Half a line high, as the field draws it.
                Some(next) if body.text[next.clone()].trim().is_empty() => {
                    quote_button::Next::Blank
                }
                Some(_) => quote_button::Next::Text,
                None => quote_button::Next::Nothing,
            };
            (line, quote_button::gap(next))
        });
        let drawn = match self.images_load {
            true => pictures(&body, email, self.body.downgrade(), &self.failed, cx),
            false => HashMap::new(),
        };
        let small_squares = self.small_squares;
        self.body.update(cx, |field, cx| {
            field.set_rich_text(&body, muted, cx);
            field.set_faint(faint, cx);
            field.set_small_squares(small_squares, cx);
            field.set_pictures(drawn, cx);
            field.set_gap(gap, cx);
        });
        // Each forward in a field of its own (kept, with what's selected in it, where there was
        // one), its images as the message's.
        if self.forwards.len() > forwards.len() {
            self.forwards.truncate(forwards.len());
        }
        while self.forwards.len() < forwards.len() {
            let text = ForwardText::new(
                self.email_id.clone(),
                self.failed.clone(),
                self.image_notice.clone(),
                cx,
            );
            self.forwards.push(text);
        }
        for (text, mut forward) in self.forwards.iter_mut().zip(forwards) {
            let body = some_paragraph(std::mem::take(&mut forward.body));
            let names = (address::parse_list(&forward.from).into_iter().next())
                .map(|from| sender_names(&from, cx.global::<Store>()))
                .unwrap_or_default();
            let faint = signature(&body, &names);
            let drawn = match self.images_load {
                true => pictures(&body, email, text.body.downgrade(), &self.failed, cx),
                false => HashMap::new(),
            };
            text.body.update(cx, |field, cx| {
                field.set_rich_text(&body, Vec::new(), cx);
                field.set_faint(faint, cx);
                field.set_small_squares(small_squares, cx);
                field.set_pictures(drawn, cx);
            });
            if text.forward != forward {
                text.memo = None;
            }
            text.forward = forward;
        }
        self.read_forward_memos(email, cx);
        has_quote
    }
}

/// `rich`, or with no paragraph at all (all of a message forwarded, a forward with no text), an
/// empty one: what a text field and the quote's search take.
fn some_paragraph(rich: Rich) -> Rich {
    match rich.paragraphs.is_empty() {
        true => Rich::plain(""),
        false => rich,
    }
}

/// Whether a message's images load: an approved sender's, or mine (`Store::remote_content`, as
/// its original's do). Anyone else's never load anything.
fn images_load(store: &Store, email: &Email) -> bool {
    store.remote_content(email) == RemoteContent::Allowed
}

/// Whether message `id`'s images still load, as one downloaded for it comes: its sender may have
/// been blocked meanwhile.
fn still_load(id: EmailId, cx: &App) -> bool {
    let store = cx.global::<Store>();
    let email = store.email(id).log_err("read a message").flatten();
    email.is_some_and(|email| images_load(store, &email))
}

/// What to load for each image of `rich`, the text of `email`, by its source: one from the web,
/// an inline one (`cid:`) from its attachment's file, or one written into the HTML (`data:`)
/// from itself, decoded as it loads. One with nothing to load stays a chip. An inline one not
/// downloaded yet comes from the server in the background (`downloads::fetch`), and is drawn in
/// `body` once it has; one that can't be is `failed` (by content id), a chip.
fn pictures(
    rich: &Rich,
    email: &Email,
    body: gpui::WeakEntity<TextField>,
    failed: &Rc<RefCell<HashSet<String>>>,
    cx: &mut App,
) -> HashMap<String, ImageRequest> {
    let mut pictures = HashMap::new();
    let mut attachments: Option<Vec<Attachment>> = None;
    for span in &rich.spans {
        let rich::Style::Image(picture) = &span.style else {
            continue;
        };
        let source = &picture.source;
        if pictures.contains_key(source) {
            continue;
        }
        let scheme = source
            .split_once(':')
            .map(|(scheme, rest)| (scheme.to_lowercase(), rest));
        let request = match scheme {
            Some((scheme, _)) if scheme == "http" || scheme == "https" => {
                Some(ImageRequest::Web(source.clone().into()))
            }
            Some((scheme, _)) if scheme == "data" => {
                Some(ImageRequest::Data(source.clone().into()))
            }
            Some((scheme, content_id)) if scheme == "cid" => {
                let attachments = attachments.get_or_insert_with(|| {
                    (cx.global::<Store>().attachments(email.id))
                        .log_err("read the attachments")
                        .unwrap_or_default()
                });
                let attachment = (attachments.iter())
                    .find(|attachment| attachment.content_id.as_deref() == Some(content_id))
                    .cloned();
                // At once (downloaded, the sample's): here; from the server: drawn as it comes.
                let now = Rc::new(std::cell::RefCell::new(None));
                if let Some(attachment) = attachment {
                    let asking = Rc::new(Cell::new(true));
                    let (source, body) = (source.clone(), body.clone());
                    let (slot, during) = (now.clone(), asking.clone());
                    let (failed, content_id) = (failed.clone(), content_id.to_string());
                    let email_id = email.id;
                    crate::downloads::fetch(&attachment, cx, move |result, cx| {
                        let Some(path) = (result.as_ref())
                            .log_err(format_args!("download the inline image {source}"))
                        else {
                            // Listed under the text now: drawn again.
                            failed.borrow_mut().insert(content_id.clone());
                            if !during.get() {
                                body.update(cx, |_, cx| cx.notify()).ok();
                            }
                            return;
                        };
                        let request = ImageRequest::File(path.clone().into());
                        if during.get() {
                            *slot.borrow_mut() = Some(request);
                        } else if still_load(email_id, cx) {
                            body.update(cx, |field, cx| field.add_picture(source, request, cx))
                                .ok();
                        }
                    });
                    asking.set(false);
                }
                now.take()
            }
            _ => None,
        };
        if let Some(request) = request {
            pictures.insert(source.clone(), request);
        }
    }
    pictures
}

/// What a message's text field (or a forward's in it) says, for message `email_id`: a link
/// clicked, in the browser, or an inline image's chip (`cid:`), its attachment (`open_inline`);
/// a drawn image double-clicked, the same; an image that couldn't be decoded (`failed`: listed
/// under the text now, so `field` is drawn again, and the view with it), an item picked in a
/// drawn image's menu (what goes wrong doing it, in `notice`).
fn body_event(
    email_id: EmailId,
    failed: &RefCell<HashSet<String>>,
    notice: &image_menu::Notice,
    field: gpui::EntityId,
    event: &TextFieldEvent,
    cx: &mut App,
) {
    match event {
        TextFieldEvent::OpenLink(url) => match rich::content_id(url) {
            Some(content_id) => open_inline(email_id, content_id, field, notice, cx),
            None if rich::external_link(url) => {
                debug_log(format_args!("opened link {url}"));
                crate::opening::url(url).log_err("open a link");
            }
            None => {}
        },
        // One from the web or written into the HTML is no file of the message's: nothing.
        TextFieldEvent::OpenPicture(source) => {
            if let Some(content_id) = rich::content_id(source) {
                debug_log(format_args!("opened picture {source}"));
                open_inline(email_id, content_id, field, notice, cx);
            }
        }
        TextFieldEvent::ImageChosen {
            source,
            request,
            choice,
            square,
        } => {
            let chosen = image_menu::Chosen {
                source,
                request,
                choice: *choice,
                square: *square,
            };
            image_menu::chosen(email_id, field, notice, chosen, cx)
        }
        TextFieldEvent::PictureFailed(source) => {
            if let Some(content_id) = rich::content_id(source)
                && failed.borrow_mut().insert(content_id.to_string())
            {
                debug_log(format_args!(
                    "inline image {content_id} of email {email_id} failed: listed"
                ));
                cx.notify(field);
            }
        }
        _ => {}
    }
}

/// Opens message `email_id`'s inline image `content_id`, clicked in `field`, downloaded first, in
/// its app. Only a picture (`attachments::is_picture`): the message says what's an image in its
/// text, so anything else it calls one opens from its row under the text alone, by its name. What
/// goes wrong is said under the text (`notice`).
fn open_inline(
    email_id: EmailId,
    content_id: &str,
    field: gpui::EntityId,
    notice: &image_menu::Notice,
    cx: &mut App,
) {
    let attachments = cx.global::<Store>().attachments(email_id);
    let attachment = (attachments
        .log_err("read the attachments")
        .unwrap_or_default())
    .into_iter()
    .find(|attachment| attachment.content_id.as_deref() == Some(content_id));
    let Some(attachment) = attachment else {
        log::warn!("no attachment for an inline image of email {email_id}");
        return;
    };
    let name = attachment.name.clone();
    if !attachments::is_picture(&attachment) {
        log::warn!("attachment {} is no picture: not opened", attachment.id);
        let what = format!("{name} isn't an image. It's listed under the text.");
        return image_menu::say(field, notice, what, cx);
    }
    let notice = notice.clone();
    attachments::open(attachment, cx, move |opened, cx| {
        if let Err(error) = opened {
            log::error!("failed to open {name}: {error:#}");
            let what = format!("Couldn't open {name}: {error:#}.");
            image_menu::say(field, &notice, what, cx);
        }
    });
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

/// A message's signature, faint (`Theme::signature`): from its `-- ` line to the end, or to the
/// quote at the end when it's shown under it (`Rich::end_quote`), and the line that signs it off
/// with its sender's name (`Rich::sign_off`; `names`, theirs: `sender_names`).
fn signature(rich: &Rich, names: &[String]) -> Vec<Range<usize>> {
    let lines: Vec<Range<usize>> = rich.lines().collect();
    let sign_off = (rich.sign_off(names)).and_then(|index| lines.get(index).cloned());
    let signature = (0..lines.len())
        .find(|&index| matches!(rich.text[lines[index].clone()].trim_end(), "--"))
        .map(|index| {
            // Above the quote: to its last line before the quote (`Rich::end_quote_fold`).
            let fold = rich.end_quote_fold().filter(|&fold| fold > index);
            lines[index].start..fold.map_or(rich.text.len(), |fold| lines[fold - 1].end)
        });
    sign_off.into_iter().chain(signature).collect()
}

/// The names `from` may sign a message with (`Rich::sign_off`): the From's, and their contact's.
fn sender_names(from: &Address, store: &Store) -> Vec<String> {
    let contact = (store.sender(&from.email))
        .log_err("read a sender's name")
        .flatten()
        .map(|sender| sender.name);
    std::iter::once(from.name.clone())
        .chain(contact)
        .filter(|name| !name.trim().is_empty())
        .collect()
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

    /// The reply just sent is the message `id` now, in its place at the bottom of the thread: the
    /// room its sheet took (`height`) stays below it until the message sent is drawn, so the
    /// column doesn't move before it glides to it (`follow_sent`).
    fn keep_room_of_reply(&mut self, id: EmailId, height: f32) {
        self.room_below = height + GAP;
        self.just_sent = Some(JustSent {
            id,
            room_made: false,
        });
    }

    /// A reply sent, once the message it is now has been drawn: the room below it made as much as
    /// its top needs to reach the top of the page (and more if it's above it now, so the column
    /// doesn't move), in place of the reply's (`reply_room`, which may be out of date: it's
    /// measured as this view is drawn, not as the reply's sheet changes). The next frame, laid
    /// out with that room, the column glides to it, a little above the middle of the page as j
    /// and k put a message, if it's still the current one (the mouse may have picked another).
    /// Returns whether there's more to do (in another frame).
    fn follow_sent(&mut self, cx: &App) -> bool {
        let Some(JustSent { id, room_made }) = self.just_sent else {
            return false;
        };
        if room_made {
            self.just_sent = None;
            if self.id() == id {
                self.glide_to(Destination::Current, cx);
            }
            return self.glide.is_some();
        }
        let Some(index) = self.position(id) else {
            self.just_sent = None;
            return false;
        };
        let drawn = self.messages[index].sheet_bounds.get().is_some();
        let Some(item) = self.scroll.bounds_for_item(index).filter(|_| drawn) else {
            return true;
        };
        let page = self.scroll.bounds();
        // How far its top is above the top of the page (the item's bounds are the column's
        // unscrolled; the offset is negative further down).
        let above = (page.top() - (item.top() + self.scroll.offset().y)).max(px(0.));
        self.room_below = (page.size.height + above - item.size.height - px(BOTTOM_ROOM))
            .max(px(0.))
            .as_f32();
        self.reply_room = 0.;
        self.just_sent = Some(JustSent {
            id,
            room_made: true,
        });
        true
    }

    /// Gliding to the current message (or the end), the column goes on its way there, as far as
    /// it is now. Returns whether it's still on its way (for another frame).
    fn keep_gliding(&mut self, now: Instant) -> bool {
        let Some((glide, destination)) = self.glide else {
            return false;
        };
        match self.offset_of(destination) {
            Some(target) => {
                let offset = self.scroll.offset();
                let y = glide.offset(target.as_f32(), now);
                self.scroll.set_offset(point(offset.x, px(y)));
                if !glide.is_over(now) {
                    return true;
                }
            }
            // It isn't in the column drawn last: there at once.
            None => self.jump(destination),
        }
        self.glide = None;
        false
    }

    /// The column's offset with the current message a little above the middle of the page, or at
    /// its top if it's taller than the page (the first: the top of everything); or at the end.
    /// None before the column's been drawn.
    fn offset_of(&self, destination: Destination) -> Option<Pixels> {
        let end = self.scroll.max_offset().y.max(px(0.));
        let target = match destination {
            Destination::End => -end,
            Destination::Offset(offset) => offset,
            Destination::Found => self.found_target?,
            Destination::Current if self.current == 0 => px(0.),
            Destination::Current | Destination::Reply => {
                // The reply is the column's child after the messages.
                let index = match destination {
                    Destination::Reply => self.messages.len(),
                    _ => self.current,
                };
                let item = self.scroll.bounds_for_item(index)?;
                let page = self.scroll.bounds();
                offset_to_show(page.top(), page.size.height, item.top(), item.size.height)
            }
        };
        Some(target.clamp(-end, px(0.)))
    }

    /// The thread shown once the column's been laid out and its sheets measured (hidden
    /// meanwhile); the message opened further down it a little above the middle of the page.
    /// Returns whether it's still to do (in the next frame).
    fn settle(&mut self) -> bool {
        if self.settling == 0 {
            return false;
        }
        let measured = self
            .messages
            .iter()
            .all(|message| message.sheet_bounds.get().is_some());
        // A reply opened with the thread (`r` in a list), once it's been laid out: there.
        let destination = match self.to_reply {
            Some(ToReply::Opened) => return true,
            Some(ToReply::Drawn) => Destination::Reply,
            None => Destination::Current,
        };
        match self.offset_of(destination).filter(|_| measured) {
            Some(target) => {
                self.scroll.set_offset(point(px(0.), target));
                self.settling = 0;
                if destination == Destination::Reply {
                    self.to_reply = None;
                }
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

    /// The column glides to the current message (or the end), from where it is now, on the way
    /// to another already or not. With Reduce Motion, or before it's been drawn, it jumps (to
    /// the top of the message: the middle needs its size).
    fn glide_to(&mut self, destination: Destination, cx: &App) {
        let now = crate::now(cx);
        let offset = self.scroll.offset().y;
        self.settling = 0;
        match self.offset_of(destination) {
            Some(target) if !cx.reduce_motion() => {
                self.glide = Some((
                    Glide::new(offset.as_f32(), target.as_f32(), now),
                    destination,
                ));
            }
            target => {
                self.glide = None;
                let at = match (destination, target) {
                    (
                        Destination::Offset(_) | Destination::Reply | Destination::Found,
                        Some(target),
                    ) => Some(target),
                    _ => None,
                };
                match at {
                    Some(target) => {
                        let x = self.scroll.offset().x;
                        self.scroll.set_offset(point(x, target));
                    }
                    None => self.jump(destination),
                }
            }
        }
    }

    /// At `destination` at once, its top at the top of the page (or the end's at the bottom).
    fn jump(&self, destination: Destination) {
        match destination {
            Destination::Reply => self.jump_to(self.messages.len(), false),
            _ => self.jump_to(self.current, destination == Destination::End),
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

    /// The current message, if it's unread, is to be marked read: `MARK_READ_AFTER` from when
    /// the bottom of its sheet is on the page (`end_shown`), unless another becomes the current
    /// one first (or the view goes: the timer goes with it).
    fn start_reading(&mut self) {
        let email = self.current();
        let id = email.id;
        if email.seen || email.is_outgoing() || self.left {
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
    fn end_shown(&mut self, id: EmailId, cx: &mut Context<Self>) {
        let Some(reading) = self
            .reading
            .as_mut()
            .filter(|reading| reading.id == id && reading.countdown.is_none())
        else {
            return;
        };
        log::debug!("marking email {id} as read");
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARK_READ_AFTER).await;
            this.update(cx, |this, cx| this.finish_reading(id, cx)).ok();
        });
        reading.countdown = Some(Countdown {
            started: crate::now(cx),
            _timer: timer,
        });
        cx.notify();
    }

    fn finish_reading(&mut self, id: EmailId, cx: &mut Context<Self>) {
        if !self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.id == id && reading.countdown.is_some())
        {
            return;
        }
        self.reading = None;
        if !cx.reduce_motion() {
            let since = crate::now(cx);
            self.fading = Some(Fading { id, since });
        }
        // Read here and now; the store follows (and the reload after it says the same).
        if let Some(index) = self.position(id) {
            self.messages[index].email.seen = true;
        }
        log::debug!("email {id} seen after {} s", MARK_READ_AFTER.as_secs());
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
    /// few in a row add up. The current message goes as far (`current_after_half_page`), as
    /// Neovim's cursor does, so j and k go on from what's on the page; the mouse picks none as
    /// they go by under it.
    fn scroll_half_pages(&mut self, halves: f32, window: &Window, cx: &mut Context<Self>) {
        let page = self.scroll.bounds();
        let half = page.size.height / 2.;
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
        self.still_mouse.hold(window.mouse_position());
        // The messages in the column as it's laid out (unscrolled), and the page as it is at
        // `from` in those terms.
        let messages: Option<Vec<(f32, f32)>> = (0..self.messages.len())
            .map(|index| {
                let item = self.scroll.bounds_for_item(index)?;
                Some((item.top().as_f32(), item.bottom().as_f32()))
            })
            .collect();
        if let Some(messages) = messages
            && !self.reply_focused
        {
            let (top, bottom) = (
                (page.top() - from).as_f32(),
                (page.bottom() - from).as_f32(),
            );
            let index = current_after_half_page(
                &messages,
                self.current,
                (top, bottom),
                (half * halves).as_f32(),
            );
            // Not gliding to it: the column glides half a page, from `from`.
            self.select(index, false, cx);
        }
        self.glide_to(Destination::Offset(target), cx);
        cx.notify();
    }

    fn half_page_down(&mut self, _: &HalfPageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_pages(1., window, cx);
    }

    fn half_page_up(&mut self, _: &HalfPageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_pages(-1., window, cx);
    }

    /// Opens an attachment, downloaded first if it isn't (from the server, in the background:
    /// its row shows how far it's come).
    fn open_attachment(&mut self, index: usize, attachment: Attachment, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let view = cx.entity().downgrade();
        let name = attachment.name.clone();
        attachments::open(attachment, cx, move |opened, cx| {
            // Closed meanwhile: nothing to show it on.
            view.update(cx, |this, cx| {
                this.opened_attachment(email_id, &name, opened, cx)
            })
            .ok();
        });
        cx.notify();
    }

    /// What became of opening the attachment `name` of message `email_id`: a notice if it
    /// failed, and its row as it is now (downloaded).
    fn opened_attachment(
        &mut self,
        email_id: EmailId,
        name: &str,
        opened: Result<()>,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.message_mut(email_id) else {
            return;
        };
        if let Err(error) = opened {
            log::error!("failed to open {name}: {error:#}");
            message.notice = Some(format!("Couldn't open {name}: {error:#}.").into());
        }
        message.read_attachments(cx);
        cx.notify();
    }

    /// Saves a copy of `attachment` of the message at `index` to Downloads, downloading it
    /// first if it isn't, under a name that isn't taken there (`attachments::save_copy`).
    fn save_attachment(&mut self, index: usize, attachment: Attachment, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let view = cx.entity().downgrade();
        let dir = attachments::downloads_dir(cx);
        crate::downloads::fetch(&attachment.clone(), cx, move |result, cx| {
            let saved = (result.clone())
                .map_err(anyhow::Error::msg)
                .and_then(|path| attachments::save_copy(&path, &dir, &attachment.name));
            if let Ok(path) = &saved {
                log::info!("saved attachment {} to Downloads", attachment.id);
                debug_log(format_args!(
                    "saved attachment {} as {}",
                    attachment.id,
                    path.display()
                ));
            }
            let outcome = vec![(attachment, saved.map(|_| ()))];
            cx.defer(move |cx| Self::saved_attachments(view, email_id, outcome, cx));
        });
        cx.notify();
    }

    /// Saves all the attachments of the message at `index` (as listed: `listed_attachments`) to
    /// a new folder in Downloads named after its subject (`attachments::make_folder`),
    /// downloading those that aren't first. The folder is made once they've come, if any has.
    fn save_all_attachments(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.notice = None;
        let email_id = message.email.id;
        let subject = message.email.subject.clone();
        let listed: Vec<Attachment> = listed_attachments(message).into_iter().cloned().collect();
        let view = cx.entity().downgrade();
        let dir = attachments::downloads_dir(cx);
        crate::downloads::fetch_each(listed, cx, move |fetched, cx| {
            let any = fetched.iter().any(|(_, result)| result.is_ok());
            let folder = match any {
                true => {
                    attachments::make_folder(&dir, &subject).map_err(|error| format!("{error:#}"))
                }
                false => Err(String::new()),
            };
            let outcome: Vec<(Attachment, Result<()>)> = fetched
                .into_iter()
                .map(|(attachment, result)| {
                    let saved = result
                        .and_then(|path| folder.clone().map(|folder| (path, folder)))
                        .map_err(anyhow::Error::msg)
                        .and_then(|(path, folder)| {
                            attachments::save_copy(&path, &folder, &attachment.name)
                        });
                    (attachment, saved.map(|_| ()))
                })
                .collect();
            if let Ok(folder) = &folder {
                let count = match outcome.iter().filter(|(_, saved)| saved.is_ok()).count() {
                    1 => "1 attachment".to_string(),
                    count => format!("{count} attachments"),
                };
                log::info!("saved {count} of email {email_id} to a folder in Downloads");
                debug_log(format_args!(
                    "saved the attachments of email {email_id} in {}",
                    folder.display()
                ));
            }
            cx.defer(move |cx| Self::saved_attachments(view, email_id, outcome, cx));
        });
        cx.notify();
    }

    /// What became of saving attachments of message `email_id` to Downloads: each row saved
    /// says so, and those that weren't, why, under them.
    fn saved_attachments(
        view: gpui::WeakEntity<Self>,
        email_id: EmailId,
        outcome: Vec<(Attachment, Result<()>)>,
        cx: &mut App,
    ) {
        let updated = view.update(cx, |this, cx| {
            let Some(message) = this.message_mut(email_id) else {
                return;
            };
            let mut failed = Vec::new();
            for (attachment, saved) in outcome {
                match saved {
                    Ok(()) => {
                        message.saved.insert(attachment.id);
                    }
                    Err(error) => {
                        log::error!("failed to save {}: {error:#}", attachment.name);
                        failed.push(format!("Couldn't save {}: {error:#}.", attachment.name));
                    }
                }
            }
            if !failed.is_empty() {
                message.notice = Some(failed.join(" ").into());
            }
            message.read_attachments(cx);
            cx.notify();
        });
        // Closed meanwhile: nothing to show it on.
        updated.ok();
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

    /// Over a thread with a message from a sender who isn't approved (new, or blocked), under its
    /// subject: who it is, their whole address (the first thing to check on spam: C, or ⌘C with
    /// nothing selected, copies it), what of theirs doesn't load, and Approve and Block (blocked,
    /// Approve alone). In Spam, over anyone's, approved or not (spam goes before a sender being
    /// new), in red: Spam, and Not spam alone (`e` still blocks them). A button acts on their
    /// message (it becomes the current one). A Reply-To that isn't them is in red at the top of
    /// its sheet (`memo.rs`).
    fn render_band(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let spam = (self.messages.first())
            .is_some_and(|message| message.email.thread_mailbox == Some(Mailbox::Junk));
        let index = self.messages.iter().position(|message| {
            !message.email.is_outgoing()
                && (spam
                    || message
                        .sender
                        .as_ref()
                        .is_some_and(|sender| !sender.approved))
        })?;
        let message = &self.messages[index];
        let email = &message.email;
        let id = email.id;
        let blocked = message.sender.as_ref().is_some_and(|sender| sender.blocked);
        // The same for every message: what isn't loaded isn't counted.
        let note = if spam {
            "Nothing remote loads from mail in Spam."
        } else if blocked {
            "Nothing remote loads from their mail: they're blocked."
        } else {
            "Nothing remote loads from their mail until you approve them."
        };
        let button = |id: &'static str, label: &'static str, key, kind, action: Box<dyn Action>| {
            ui::key_button(id, label, key, kind, theme)
                .relative()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select(index, false, cx);
                    window.dispatch_action(action.boxed_clone(), cx);
                }))
                // Where it is, for the e2e test to click: `approve button`, `not spam button`,
                // `block button`.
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
        let (what_they_are, color, background, border, symbol) = if spam {
            (
                "Spam",
                theme.danger,
                theme.danger_background,
                Some(theme.danger_border),
                "icons/shield-alert.svg",
            )
        } else if blocked {
            (
                "Blocked",
                theme.secondary_text,
                theme.hover,
                None,
                "icons/ban.svg",
            )
        } else {
            (
                "New sender",
                theme.new_sender,
                theme.new_sender_background,
                Some(theme.new_sender_border),
                "icons/user-round-search.svg",
            )
        };
        // A border takes its width from the padding: the band is the same size with one or not.
        let edge = if border.is_some() { BAND_BORDER } else { 0. };
        Some(
            div()
                .id("sender-band")
                .relative()
                .mb(px(BAND_GAP))
                .pl(px(18. - edge))
                .pr(px(16. - edge))
                .py(px(14. - edge))
                .rounded(px(12.))
                .bg(background)
                .when_some(border, |this, border| {
                    this.border(px(BAND_BORDER)).border_color(border)
                })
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
                                .child({
                                    let address = message.texts.address.clone();
                                    let theirs = email.from.email.clone();
                                    div()
                                        .id("band's address")
                                        // Their card, as the mouse rests on it.
                                        .on_hover(move |hovered: &bool, window, cx| {
                                            crate::hover_card::over_address(
                                                &theirs, *hovered, window, cx,
                                            )
                                        })
                                        .relative()
                                        .min_w_0()
                                        .text_size(ui_px(15.))
                                        .child(address.clone())
                                        // Where its link is, for the tests to click: known
                                        // once it's drawn.
                                        .child(
                                            canvas(
                                                move |_, window, cx| match address
                                                    .read(cx)
                                                    .first_link_position()
                                                {
                                                    Some(at) => log_position(
                                                        format!("address of email {id}"),
                                                        at,
                                                    ),
                                                    None => window.request_animation_frame(),
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full(),
                                        )
                                }),
                        )
                        .child(
                            div()
                                .text_size(ui_px(14.))
                                .line_height(ui_px(20.))
                                .text_color(theme.secondary_text)
                                .child(note),
                        )
                        .children(self.render_written_in(theme)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        // In Spam, q takes it out (`mail::not_spam`), approving no one.
                        .child(if spam {
                            button(
                                "not spam",
                                "Not spam",
                                "Q",
                                ButtonKind::Plain,
                                Box::new(ApproveSender),
                            )
                        } else {
                            button(
                                "approve",
                                "Approve",
                                "Q",
                                ButtonKind::Plain,
                                Box::new(ApproveSender),
                            )
                        })
                        // Blocked, Approve lets them in: there's no unblocking (e does nothing).
                        // In Spam, Not spam alone: `e` blocks them still, without a button.
                        .children((!blocked && !spam).then(|| {
                            button("block", "Block", "E", ButtonKind::Danger, Box::new(Block))
                        })),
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

    /// Held out of the thread it was written in (Spam and Blocked are about who sent it): "Wrote
    /// in *subject*", a click opening that thread in the main window.
    fn render_written_in(&self, theme: &Theme) -> Option<AnyElement> {
        let (open, subject) = self.written_in.clone()?;
        let id = self.id();
        let link = div()
            .id("written-in")
            .relative()
            .min_w_0()
            .text_color(theme.text)
            .underline()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                cx.defer(move |cx| root::show_in_main_window(open, cx));
            })
            .child(subject)
            // Where it is, for the e2e test to click: `written in link of email N`.
            .child(
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("written in link of email {id}"), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(5.))
                .text_size(ui_px(14.))
                .line_height(ui_px(20.))
                .text_color(theme.secondary_text)
                .child("Wrote in")
                .child(link)
                .into_any_element(),
        )
    }

    /// The current message being marked read, on its sheet's bottom edge, centred, half over the
    /// paper and half over the page (`references/read-countdown.html`, Tint): a pill, "Marking as
    /// read", filling up in green from its left. It's counted down from when the pill is on the
    /// page, all of it, above the drawers if they're there (`watch`: the column is where it'll
    /// stay, not on its way somewhere or laid out hidden); until then it's there, unseen, to be
    /// measured. It shows as it starts; read, it fades (the folded corners unfold).
    fn render_countdown(
        &self,
        index: usize,
        watch: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.messages[index].email.id;
        let now = crate::now(cx);
        let motion = !cx.reduce_motion();
        let part = |since: Duration, of: Duration| since.as_secs_f32() / of.as_secs_f32();
        let reading = self.reading.as_ref().filter(|reading| reading.id == id);
        let (progress, opacity) = match reading.map(|reading| reading.countdown.as_ref()) {
            Some(Some(countdown)) => match motion {
                true => {
                    let since = now.saturating_duration_since(countdown.started);
                    (part(since, MARK_READ_AFTER), part(since, PILL_FADE))
                }
                false => (0., 1.),
            },
            Some(None) => (0., 0.),
            None => {
                let fading = self.fading.filter(|fading| fading.id == id)?;
                let since = now.saturating_duration_since(fading.since);
                (1., 1. - part(since, PILL_FADE))
            }
        };
        if opacity <= 0. && reading.is_none() {
            return None;
        }
        let waiting = watch && reading.is_some_and(|reading| reading.countdown.is_none());
        // The drawers and the page under them cover its bottom, if they're there.
        let covered = if self.under_drawers && !self.writing_reply() {
            px(ui::DRAWERS_HEIGHT)
        } else {
            px(0.)
        };
        let this = cx.entity().downgrade();
        let pill = div()
            .relative()
            .h(px(PILL_HEIGHT))
            .px(px(PILL_PADDING))
            .flex()
            .items_center()
            .rounded_full()
            .bg(theme.sheet)
            .shadow(theme::card_shadow(theme))
            .opacity(opacity.clamp(0., 1.))
            .text_size(ui_px(13.))
            .line_height(px(PILL_HEIGHT))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.success)
            .child(pill_fill(progress.clamp(0., 1.), theme.read_fill))
            .child(div().relative().child("Marking as read"))
            // Its ring, over what fills it.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.read_ring),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        // Where it is, for the e2e test.
                        log_position(format!("countdown of email {id}"), bounds.center());
                        // On the page, all of it, above the drawers: read to its end.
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
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(-PILL_HEIGHT / 2.))
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }

    /// A message's sheet: its text and attachments (and being marked read, the countdown in its
    /// bottom left corner), as wide as what it's in; the current one in a thread, with the gold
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

    /// The attachments of the message at `index` (not the inline images its text draws), in a
    /// hairline box as a forward's (`references/attachments-outline.html`, Rows): how many on its
    /// top line at the left, "Save all to Downloads" at its right (into a folder named after its
    /// subject); a row each, hairlines between them, its kind's icon, name, size and state, and
    /// what went wrong under them. A row is no button: a double-click downloads and opens it, as
    /// a file in Finder, and the mouse over it brings up the download at its right (a copy to
    /// Downloads). Let out into the sheet's padding as a forward's box is; `nested` in the last
    /// forward's (they came with it), its line `NESTED_INSET` in from that one's.
    fn render_attachments(
        &self,
        index: usize,
        nested: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let message = &self.messages[index];
        let listed = listed_attachments(message);
        if listed.is_empty() {
            return None;
        }
        let id = message.email.id;
        let count = listed.len();
        let words = match count {
            1 => "1 attachment".to_string(),
            count => format!("{count} attachments"),
        };
        let mut rows = Vec::new();
        for (at, attachment) in listed.into_iter().enumerate() {
            if at > 0 {
                rows.push(memo::hairline(theme));
            }
            let saved = message.saved.contains(&attachment.id);
            rows.push(self.render_attachment_row(index, attachment, saved, theme, cx));
        }
        // Its sides, the line's included: the files where the text is (nested, in from it).
        let inside = SHEET_PADDING - BOX_INSET;
        let out = match nested {
            true => inside - NESTED_INSET,
            false => inside,
        };
        let save_all = div()
            .id(("save all attachments", id.0 as u64))
            .absolute()
            .top(px((BOX_LINE - LABEL_HEIGHT) / 2.))
            .right(px(inside - LABEL_PADDING))
            .h(px(LABEL_HEIGHT))
            .px(px(LABEL_PADDING))
            .flex()
            .items_center()
            .bg(theme.sheet)
            .text_size(ui_px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.accent)
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 1 {
                    this.save_all_attachments(index, cx);
                }
            }))
            .child("Save all to Downloads")
            .child(
                canvas(
                    move |bounds, _, _| {
                        let what = format!("save all attachments of email {id}");
                        log_position(what, bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        let notice = message.notice.clone().map(|notice| {
            div()
                .mt(px(12.))
                .text_size(ui_px(13.))
                .text_color(theme.danger)
                .child(notice)
        });
        Some(
            div()
                .relative()
                .mt(px(BOX_ABOVE))
                .mx(px(-out))
                .when(nested, |this| this.mb(px(-out)))
                .px(px(inside))
                .pt(px(BOX_LINE + BOX_TOP))
                .pb(px(inside))
                .child(box_line(theme))
                .child(box_label("icons/paperclip.svg", words, inside, theme))
                .child(save_all)
                .child(div().flex().flex_col().children(rows))
                .children(notice)
                .into_any_element(),
        )
    }

    /// `attachment`'s row: its kind's icon, its name over its size and state (`saved`: to
    /// Downloads), and along its foot, while it downloads, how far it's come. A double-click
    /// downloads and opens it; the mouse over it brings up the download at its right.
    fn render_attachment_row(
        &self,
        index: usize,
        attachment: &Attachment,
        saved: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = crate::downloads::progress(attachment.id, cx);
        let state: SharedString = match progress {
            Some(bytes) if attachment.size > 0 => {
                format!("Downloading… {}%", (bytes * 100 / attachment.size).min(99)).into()
            }
            Some(_) => "Downloading…".into(),
            None if saved => "Saved to Downloads".into(),
            None if self.messages[index].is_downloaded(attachment, cx) => "Downloaded".into(),
            None => "Not downloaded".into(),
        };
        let come = progress
            .filter(|_| attachment.size > 0)
            .map(|bytes| (bytes as f32 / attachment.size as f32).clamp(0., 1.));
        let id = attachment.id;
        let (opened, saving) = (attachment.clone(), attachment.clone());
        let hover = theme.hover;
        let save = div()
            .id(("save attachment", id as u64))
            .flex_none()
            .size(px(ROW_BUTTON))
            .mr(px(-ROW_BUTTON_OUT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .invisible()
            .group_hover(ATTACHMENT_ROW, |style| style.visible())
            .tooltip(ui::tooltip_text("Save to Downloads"))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // Not the row's: a second click there would open it.
                cx.stop_propagation();
                if event.click_count() == 1 {
                    this.save_attachment(index, saving.clone(), cx);
                }
            }))
            .child(icon("icons/download.svg", ROW_GLYPH, theme.accent))
            .child(
                // Never "… attachment {id} at": the tests find a row by that, in any line.
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("attachment {id}'s download"), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        div()
            .id(("attachment", id as u64))
            .group(ATTACHMENT_ROW)
            .relative()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(ROW_PADDING))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.open_attachment(index, opened.clone(), cx);
                }
            }))
            // Where it is, for the tests to double-click (logged once per position).
            .child(
                canvas(
                    move |bounds, _, _| log_position(format!("attachment {id}"), bounds.center()),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(icon(attachments::kind_icon(attachment), 20., theme.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(ui_px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .truncate()
                            .child(attachment.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(ui_px(12.))
                            .text_color(theme.secondary_text)
                            .child(format!("{} · {state}", format::size(attachment.size))),
                    ),
            )
            .child(save)
            .children(come.map(|come| {
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(px(2.))
                    .w(relative(come))
                    .rounded(px(1.))
                    .bg(theme.accent)
            }))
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

/// A message's attachments as listed under it (`attachments::listed`): its files, and those of
/// its inline images that name their file or failed to load.
fn listed_attachments(message: &Message) -> Vec<&Attachment> {
    let failed = message.texts.failed.borrow();
    (message.email.attachments.iter())
        .filter(|attachment| attachments::listed(attachment, &message.texts.inline, &failed))
        .collect()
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

/// ⌃D or ⌃U: the message that's the current one as the column goes half a page (`half` down, or
/// up less than 0) from a `page` that's from `page.0` to `page.1` down it. `messages` are where
/// each is in the column, top and bottom (the gap above its sheet included), as it's laid out.
/// The current one goes as far as the page does, as Neovim's cursor does: from its place nearest
/// the reading line, `ROOM_ABOVE` of the page down (where j and k put a message: a short one
/// covers it, and a tall one the whole page), on the page, to the message there, or past the
/// thread's top or end (where the column can't go as far) the first or the last. So, as the
/// page goes, the current message is the one at its reading line; off the page (scrolled away
/// from), it goes from the page's nearest edge.
fn current_after_half_page(
    messages: &[(f32, f32)],
    current: usize,
    page: (f32, f32),
    half: f32,
) -> usize {
    let Some(&(top, bottom)) = messages.get(current) else {
        return current;
    };
    let line = page.0 + (page.1 - page.0) * ROOM_ABOVE;
    let from = line.clamp(top, bottom).clamp(page.0, page.1.max(page.0));
    let to = from + half;
    let away = |&(top, bottom): &(f32, f32)| (top - to).max(to - bottom).max(0.);
    messages
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
        .map_or(current, |(index, _)| index)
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
    /// The reply being written, as the current message: a little above the middle of the page
    /// (or at its top).
    Reply,
    /// The match gone to in a find (`finding.rs`), as a message is put.
    Found,
}

/// A reply opened, on its way to being glided to: in the column drawn next, then laid out (its
/// bounds, as the column was drawn last, are its own: before, the child after the messages is the
/// room under them).
#[derive(Clone, Copy, Debug, PartialEq)]
enum ToReply {
    Opened,
    Drawn,
}

/// What's filled of a pill (as wide as what it's drawn in, its ends round), from its left to
/// `progress` of the way across, in `color`.
fn pill_fill(progress: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if let Some(Ok(path)) = pill_part(bounds, progress).map(PathBuilder::build) {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The part of a pill in `bounds` left of `progress` of the way across: a slice of its left end,
/// that end and what's straight, or all that and a slice of its right end.
fn pill_part(bounds: Bounds<Pixels>, progress: f32) -> Option<PathBuilder> {
    if progress <= 0. {
        return None;
    }
    let radius = bounds.size.height / 2.;
    let radii = point(radius, radius);
    let (left, right) = (bounds.left(), bounds.right());
    let (top, bottom, middle) = (bounds.top(), bounds.bottom(), bounds.center().y);
    let x = left + bounds.size.width * progress.min(1.);
    // How far above and below the middle a round end's edge is, `across` from its centre.
    let half = |across: Pixels| {
        let (across, radius) = (f32::from(across), f32::from(radius));
        px((radius * radius - across * across).max(0.).sqrt())
    };
    let mut path = PathBuilder::fill();
    if x <= left + radius {
        let edge = half(left + radius - x);
        path.move_to(point(x, middle - edge));
        path.arc_to(radii, px(0.), false, false, point(x, middle + edge));
    } else if x <= right - radius {
        path.move_to(point(x, top));
        path.line_to(point(left + radius, top));
        path.arc_to(radii, px(0.), false, false, point(left + radius, bottom));
        path.line_to(point(x, bottom));
    } else {
        let edge = half(x - (right - radius));
        path.move_to(point(left + radius, top));
        path.line_to(point(right - radius, top));
        path.arc_to(radii, px(0.), false, true, point(x, middle - edge));
        path.line_to(point(x, middle + edge));
        path.arc_to(radii, px(0.), false, true, point(right - radius, bottom));
        path.line_to(point(left + radius, bottom));
        path.arc_to(radii, px(0.), false, true, point(left + radius, top));
    }
    path.close();
    Some(path)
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
    fn a_body_mutes_its_signature() {
        let muted = |text: &str, names: &[&str]| {
            let body = rich::from_text(text, Default::default());
            let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
            (signature(&body, &names).iter())
                .map(|range| body.text[range.clone()].to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            muted("Hi,\n\nYes.\n> Can you?\n\n-- \nMe\n\n", &[]),
            ["-- \nMe"]
        );
        assert!(muted("No -- signature", &[]).is_empty());
        // The line that signs it off with the sender's name, and the signature under it.
        let signed = "Hi,\n\nYes.\n—Tom\n\n-- \nTom Baker\nAcme";
        assert_eq!(
            muted(signed, &["Tom Baker"]),
            ["—Tom", "-- \nTom Baker\nAcme"]
        );
        assert_eq!(muted(signed, &["Jana"]), ["-- \nTom Baker\nAcme"]);
        // Above the quote at the end, shown: to the quote, not into it. Under it, to the end.
        let reply = "Yes.\n\n-- \nMe\n\nOn Friday, Jana wrote:\n> Lunch?\n>\n> -- \n> Jana";
        assert_eq!(muted(reply, &["Me"]), ["-- \nMe"]);
        let under = "Yes.\n\nOn Friday, Jana wrote:\n> Lunch?\n\n-- \nMe";
        assert_eq!(muted(under, &["Me"]), ["-- \nMe"]);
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
    fn the_current_message_goes_half_a_page_with_the_column() {
        // A long first message, a short reply, and a long answer, the page 800 tall.
        let messages = [(0., 900.), (900., 1300.), (1300., 3300.)];
        let page = |top: f32| (top, top + 800.);
        let half = 400.;
        // From the top, the first going on past the reading line: still the first.
        assert_eq!(current_after_half_page(&messages, 0, page(0.), half), 0);
        // Its end near the reading line: the reply, which comes up to it.
        assert_eq!(current_after_half_page(&messages, 0, page(400.), half), 1);
        // From the reply, a little above the middle of the page: the answer.
        assert_eq!(current_after_half_page(&messages, 1, page(700.), half), 2);
        // Up from the answer at the top of the page: the reply, which comes down to the line.
        assert_eq!(current_after_half_page(&messages, 2, page(1300.), -half), 1);
        // Within a message taller than the page: still it, up or down.
        assert_eq!(current_after_half_page(&messages, 2, page(1700.), half), 2);
        assert_eq!(current_after_half_page(&messages, 2, page(2100.), -half), 2);
        // At the end, the column going nowhere: the last still.
        assert_eq!(current_after_half_page(&messages, 2, page(2500.), half), 2);
        // At the top, the column going nowhere: on to the first.
        assert_eq!(current_after_half_page(&messages, 1, page(0.), -half), 0);
        // Off the page (scrolled away from): from its nearest edge, on the page as it'll be.
        assert_eq!(current_after_half_page(&messages, 0, page(2000.), half), 2);
        assert_eq!(current_after_half_page(&messages, 2, page(0.), half), 1);
        // Not laid out: as it is.
        assert_eq!(current_after_half_page(&[], 0, page(0.), half), 0);
    }

    #[test]
    fn a_sender_signs_off_with_the_froms_name_or_their_contacts() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let names = |name: &str, email: &str| sender_names(&Address::new(name, email), &store);
        // A From with no name: their contact's.
        assert_eq!(names("", "sarah@millerlabs.io"), ["Sarah Miller"]);
        assert_eq!(
            names("S. M.", "sarah@millerlabs.io"),
            ["S. M.", "Sarah Miller"]
        );
        // No contact: the From's alone, or none.
        assert_eq!(names("Pat Doe", "pat@example.com"), ["Pat Doe"]);
        assert!(names(" ", "pat@example.com").is_empty());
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

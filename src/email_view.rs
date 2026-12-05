//! A message in full, on a sheet of paper: who sent it (name, full address, whether they're
//! approved), its text, and its attachments. When it came is above the sheet, "3 hours ago" (a
//! click shows the date in full, everywhere, until clicked again). What can be done to it floats
//! beside the sheet, on the right, each button led by its key. In the main window or a window of
//! its own.
//!
//! A message in a thread shows with the others, oldest first, each on a sheet of its own, the
//! others folded to a line of their text (a click opens one instead). A line joins them, from
//! one date to the next, with a dot on it at each: the open message's in the accent color.
//! Before a long thread's open message, all but the last two fold into one row.
//!
//! Mail from a sender who isn't approved never loads images or other remote content. (Phase 2
//! shows the text part only, so nothing remote loads for anyone yet; the notice says what would.)

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable,
    Global, Hsla, MouseButton, Pixels, ScrollHandle, SharedString, Task, Window, canvas, div,
    point, prelude::*, px,
};

use crate::address;
use crate::attachments;
use crate::debug_log;
use crate::format;
use crate::mail;
use crate::keys::{
    ApproveSender, Archive, Delete, Forward, OpenInNewWindow, Reply, ReplyAll, ScrollDown,
    ScrollUp, ToggleNews, ToggleRead, ToggleSpam,
};
use crate::store::{Attachment, Email, EmailSummary, Mailbox, Sender, Store};
use crate::text_field::TextField;
use crate::theme::{self, Theme, theme};
use crate::ui::{self, Tooltip, icon};

/// The sheet's width, at most.
pub const SHEET_WIDTH: f32 = 760.;
/// Narrower than this, the sheet doesn't get: the buttons beside it lose their labels first.
const SHEET_MIN_WIDTH: f32 = 680.;
/// The buttons beside the sheet, with their labels (room for "Power through"), or only their
/// keys.
const ACTIONS_WIDTH: f32 = 164.;
const ACTIONS_COMPACT_WIDTH: f32 = 38.;
/// Between the sheet and the buttons, and between the buttons and the window's edge.
const ACTIONS_GAP: f32 = 18.;
const EDGE: f32 = 10.;
/// The space above the sheet (or the power through bar).
const TOP: f32 = ui::PAGE_TOP;
/// When it came, above the sheet: its line, and the room under it.
const DATELINE_HEIGHT: f32 = 20.;
const DATELINE_GAP: f32 = 10.;
/// The power through bar over a message being powered through, and the room under it.
const POWER_HEIGHT: f32 = 38.;
const POWER_GAP: f32 = 14.;
/// How often "3 minutes ago" is brought up to date.
const DATELINE_REFRESH: Duration = Duration::from_secs(30);
/// Inside a sheet, around what's on it.
const SHEET_PADDING: f32 = 44.;
/// The sender's initial, at the top left of a sheet.
const AVATAR_SIZE: f32 = 38.;
/// A thread: the room between one message's sheet and the next one's date; the line joining
/// them, under the senders' initials; the dot on it at each date.
const THREAD_GAP: f32 = 26.;
const LINE_X: f32 = SHEET_PADDING + AVATAR_SIZE / 2.;
const DOT_SIZE: f32 = 9.;
/// Before the open message, at most this many others show; more fold into a row but the last
/// two.
const MAX_EARLIER: usize = 3;
/// The text of a message.
pub const BODY_SIZE: f32 = 18.;
pub const BODY_LINE_HEIGHT: f32 = 28.;

/// How the sheet and the buttons beside it fit in the width there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub sheet_width: f32,
    /// The buttons show their labels (otherwise only their keys, with tooltips).
    pub labels: bool,
}

impl Layout {
    /// For a window: its page is the window less the frame's blue down its sides.
    pub fn for_window(window: &Window) -> Self {
        Self::for_width(window.viewport_size().width.as_f32() - 2. * ui::PAGE_INSET)
    }

    pub fn for_width(available: f32) -> Self {
        let side = |actions: f32| 2. * (actions + ACTIONS_GAP + EDGE);
        if available - side(ACTIONS_WIDTH) >= SHEET_MIN_WIDTH {
            Layout {
                sheet_width: (available - side(ACTIONS_WIDTH)).min(SHEET_WIDTH),
                labels: true,
            }
        } else {
            Layout {
                sheet_width: (available - side(ACTIONS_COMPACT_WIDTH)).clamp(320., SHEET_WIDTH),
                labels: false,
            }
        }
    }
}

/// Buttons beside a column of `layout.sheet_width` in the middle of the page, on its right,
/// `top` down from the top. They stay where they are as the column scrolls. (A message's, and
/// the inbox's Power through.)
pub fn beside_column(layout: Layout, top: f32, buttons: AnyElement) -> AnyElement {
    let width = if layout.labels {
        ACTIONS_WIDTH
    } else {
        ACTIONS_COMPACT_WIDTH
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .justify_center()
        .child(div().w(px(layout.sheet_width)))
        .child(
            div()
                .w(px(0.))
                .child(div().w(px(width)).ml(px(ACTIONS_GAP)).pt(px(top)).child(buttons)),
        )
        .into_any_element()
}

/// Dates above messages in full ("Saturday, 5 December 2026 at 07:36") rather than how long ago.
/// A click on one switches, in every window, and it's remembered.
struct FullDates(bool);

impl Global for FullDates {}

const FULL_DATES_SETTING: &str = "full_dates";

pub fn init(cx: &mut App) {
    let full = cx.global::<Store>().setting(FULL_DATES_SETTING).as_deref() == Some("1");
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

/// Where powering through is: the message's place among the new ones from approved senders,
/// or from new senders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerProgress {
    pub position: usize,
    pub total: usize,
    pub new_senders: bool,
}

pub struct EmailView {
    /// The message open, in full.
    email: Email,
    sender: Option<Sender>,
    /// Its thread, oldest first, with it: just it when it's on its own.
    thread: Vec<EmailSummary>,
    /// A long thread's messages before the open one all show (they're folded into a row).
    show_earlier: bool,
    /// Shown in a window of its own (no button to open it in one).
    in_window: bool,
    power: Option<PowerProgress>,
    /// Something went wrong opening an attachment.
    notice: Option<SharedString>,
    scroll: ScrollHandle,
    /// Where the sheet was drawn last, in the window: where it folds up from when it's archived.
    sheet_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// In the main window: the message an undone action is flying back to. While it's this
    /// one, the sheet stays hidden until the envelope lands.
    landing: Option<crate::flight::Landing>,
    /// The text to select and copy: subject, the sender's address, where a reply goes, the
    /// recipients, and the body.
    texts: Texts,
    focus_handle: FocusHandle,
    /// Keeps "3 minutes ago" up to date.
    _refresh: Task<()>,
}

struct Texts {
    subject: Entity<TextField>,
    address: Entity<TextField>,
    reply_to: Entity<TextField>,
    recipients: Entity<TextField>,
    body: Entity<TextField>,
}

impl Texts {
    fn new(cx: &mut App) -> Self {
        let mut field = || cx.new(|cx| TextField::read_only("", cx));
        Self {
            subject: field(),
            address: field(),
            reply_to: field(),
            recipients: field(),
            body: field(),
        }
    }

    /// Shows `email`'s text (keeping a selection where it hasn't changed).
    fn show(&self, email: &Email, cx: &mut App) {
        let plain = |field: &Entity<TextField>, text: String, cx: &mut App| {
            field.update(cx, |field, cx| field.set_read_only_text(&text, vec![], vec![], cx));
        };
        plain(&self.subject, subject_line(email), cx);
        plain(&self.address, email.from.email.clone(), cx);
        plain(&self.reply_to, reply_to_line(email).unwrap_or_default(), cx);
        plain(&self.recipients, recipients_line(email), cx);
        let body = BodyText::of(&email.body);
        self.body.update(cx, |field, cx| {
            field.set_read_only_text(&body.text, body.muted, body.barred, cx)
        });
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

fn recipients_line(email: &Email) -> String {
    let mut line = format!("To {}", or_none(&email.to));
    if !email.cc.trim().is_empty() {
        line.push_str(&format!(" · Cc {}", email.cc.trim()));
    }
    line
}

/// A message's text as its field shows it: quoted lines (`>`) and the signature (from "-- ")
/// muted, the quoted lines with a bar at their left.
#[derive(Debug, PartialEq)]
struct BodyText {
    text: String,
    muted: Vec<Range<usize>>,
    /// Lines, by index.
    barred: Vec<usize>,
}

impl BodyText {
    fn of(body: &str) -> Self {
        let text = body.replace("\r\n", "\n").trim_end().to_string();
        let mut muted = Vec::new();
        let mut barred = Vec::new();
        let mut in_signature = false;
        let mut start = 0;
        for (index, line) in text.split('\n').enumerate() {
            let end = start + line.len();
            if line == "-- " || line == "--" {
                in_signature = true;
            }
            let quoted = line.starts_with('>');
            if quoted {
                barred.push(index);
            }
            if (quoted || in_signature) && end > start {
                muted.push(start..end);
            }
            start = end + 1;
        }
        Self { text, muted, barred }
    }
}

impl EmailView {
    /// A view of the message with `id`, or `None` if it's gone.
    pub fn open(id: i64, in_window: bool, cx: &mut App) -> Option<Entity<Self>> {
        let store = cx.global::<Store>();
        let email = match store.email(id) {
            Ok(email) => email?,
            Err(error) => {
                eprintln!("failed to load message {id}: {error:#}");
                return None;
            }
        };
        let sender = sender_of(store, &email);
        let thread = thread_of(store, id);
        if thread.len() > 1 {
            debug_log(format_args!("showed thread of email {id}: {} messages", thread.len()));
        }
        let texts = Texts::new(cx);
        texts.show(&email, cx);
        Some(cx.new(|cx| Self {
            email,
            sender,
            thread,
            show_earlier: false,
            in_window,
            power: None,
            notice: None,
            scroll: ScrollHandle::new(),
            sheet_bounds: Rc::default(),
            landing: None,
            texts,
            focus_handle: cx.focus_handle(),
            _refresh: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(DATELINE_REFRESH).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }),
        }))
    }

    pub fn id(&self) -> i64 {
        self.email.id
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    /// The part of the sheet on screen, in the window.
    pub fn visible_sheet_bounds(&self) -> Option<Bounds<Pixels>> {
        let sheet = self.sheet_bounds.get()?;
        let visible = sheet.intersect(&self.scroll.bounds());
        (visible.size.height > px(0.)).then_some(visible)
    }

    pub fn set_power(&mut self, power: Option<PowerProgress>, cx: &mut Context<Self>) {
        self.power = power;
        cx.notify();
    }

    /// Reads the message again (another window may have changed it). Returns `false` if it's
    /// gone.
    pub fn set_landing(&mut self, landing: crate::flight::Landing) {
        self.landing = Some(landing);
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        let store = cx.global::<Store>();
        match store.email(self.email.id) {
            Ok(Some(email)) => {
                self.sender = sender_of(store, &email);
                let thread = thread_of(store, email.id);
                if thread.len() != self.thread.len() && thread.len() > 1 {
                    debug_log(format_args!(
                        "showed thread of email {}: {} messages",
                        email.id,
                        thread.len()
                    ));
                }
                self.thread = thread;
                self.texts.show(&email, cx);
                self.email = email;
                cx.notify();
                true
            }
            Ok(None) => false,
            Err(error) => {
                eprintln!("failed to reload message {}: {error:#}", self.email.id);
                true
            }
        }
    }

    /// Opens another message of the thread in full (a click on its folded sheet), and marks it
    /// read, as opening it from a list does.
    fn show_in_thread(&mut self, id: i64, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let email = match store.email(id) {
            Ok(Some(email)) => email,
            Ok(None) => return,
            Err(error) => {
                eprintln!("failed to load message {id}: {error:#}");
                return;
            }
        };
        self.sender = sender_of(store, &email);
        self.texts.show(&email, cx);
        self.email = email;
        self.notice = None;
        debug_log(format_args!("showed email {id} in its thread"));
        cx.defer(move |cx| mail::mail(cx).update(cx, |mail, cx| mail.mark_seen(id, cx)));
        cx.notify();
    }

    fn scroll_by(&mut self, pages: f32, cx: &mut Context<Self>) {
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

    fn open_attachment(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        self.notice = None;
        if let Err(error) = attachments::open(cx.global::<Store>(), &attachment) {
            eprintln!("failed to open {}: {error:#}", attachment.name);
            self.notice = Some(format!("Couldn't open {}: {error:#}", attachment.name).into());
        }
        if let Ok(list) = cx.global::<Store>().attachments(self.email.id) {
            self.email.attachments = list;
        }
        cx.notify();
    }

    fn render_power(&self, power: PowerProgress, theme: &Theme) -> AnyElement {
        // From a new sender, the question is whether to approve them.
        let hints = if power.new_senders {
            [("Y", "approve"), ("A", "archive"), ("S", "spam"), ("J", "skip"), ("Esc", "stop")]
        } else {
            [("M", "read"), ("A", "archive"), ("S", "spam"), ("J", "skip"), ("Esc", "stop")]
        };
        let title = if power.new_senders {
            "Powering through new senders"
        } else {
            "Powering through"
        };
        div()
            .mb(px(POWER_GAP))
            .h(px(POWER_HEIGHT))
            .px(px(14.))
            .rounded(px(10.))
            .bg(theme.selected_row)
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(13.))
            .child(icon("icons/zap.svg", 16., theme.accent))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{title} · {} of {}", power.position, power.total)),
            )
            .child(div().flex_1())
            .children(hints.into_iter().map(|(key, label)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(theme.secondary_text)
                    .child(ui::key_hint(key, theme))
                    .child(label)
            }))
            .into_any_element()
    }

    /// What can be done to the message: a column of buttons beside the sheet, in groups (what
    /// happens to it, answering it, opening it elsewhere), each led by its key.
    fn render_actions(&self, labels: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.email;
        let outgoing = email.is_outgoing();
        let approved = self.sender.as_ref().is_none_or(|sender| sender.approved);
        let news = self.sender.as_ref().is_some_and(|sender| sender.news);
        // The groups: what happens to it, answering it, opening it elsewhere.
        let mut groups: [Vec<AnyElement>; 3] = Default::default();
        let mut group = 0;
        let mut add = |group: usize,
                       id: &'static str,
                       label: &'static str,
                       key: &'static str,
                       action: Box<dyn gpui::Action>| {
            let button = ui::side_button(id, label, key, labels, theme)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.dispatch_action(action.boxed_clone(), cx)
                });
            let button = if labels {
                button
            } else {
                button.tooltip(move |_, cx| Tooltip::view(label, Some(key), cx))
            };
            groups[group].push(button.into_any_element());
        };
        let in_trash = email.mailbox == Mailbox::Trash;
        if !outgoing && !in_trash {
            if email.mailbox == Mailbox::Archive {
                add(group, "archive", "To Inbox", "A", Box::new(Archive));
            } else {
                add(group, "archive", "Archive", "A", Box::new(Archive));
            }
            if email.seen {
                add(group, "read", "Unread", "M", Box::new(ToggleRead));
            } else {
                add(group, "read", "Mark read", "M", Box::new(ToggleRead));
            }
            let spam = if email.mailbox == Mailbox::Junk {
                "Not spam"
            } else {
                "Spam"
            };
            add(group, "spam", spam, "S", Box::new(ToggleSpam));
        }
        if in_trash {
            add(group, "delete", "Put back", "D", Box::new(Delete));
        } else {
            add(group, "delete", "Delete", "D", Box::new(Delete));
        }
        if !outgoing && !in_trash {
            if !approved {
                add(group, "approve", "Approve", "Y", Box::new(ApproveSender));
            }
            let news_label = if news { "Not News" } else { "To News" };
            add(group, "news", news_label, "N", Box::new(ToggleNews));
        }
        group += 1;
        if !outgoing {
            add(group, "reply", "Reply", "R", Box::new(Reply));
            add(group, "reply-all", "Reply all", "⇧R", Box::new(ReplyAll));
        }
        add(group, "forward", "Forward", "F", Box::new(Forward));
        if !self.in_window {
            group += 1;
            add(
                group,
                "open-in-window",
                "New window",
                "O",
                Box::new(OpenInNewWindow),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(
                groups
                    .into_iter()
                    .filter(|group| !group.is_empty())
                    .map(|group| div().flex().flex_col().gap(px(2.)).children(group)),
            )
            .into_any_element()
    }

    /// The top of the sheet: the subject, and who it's from, compactly: the name and badges, the
    /// whole address, where a reply would go if not there, then the recipients.
    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.email;
        let outgoing = email.is_outgoing();
        let name = email.from.short().to_string();
        let sender = &self.sender;
        let mut badges: Vec<AnyElement> = Vec::new();
        if let Some(sender) = sender {
            if !sender.approved {
                badges.push(
                    ui::badge("New sender", theme.new_sender, theme.new_sender_background)
                        .into_any_element(),
                );
            }
            if sender.news {
                badges.push(ui::badge("News", theme.accent, theme.selected_row).into_any_element());
            }
        }
        match email.mailbox {
            Mailbox::Junk => badges.push(
                ui::badge("Spam", theme.danger, theme.danger_background).into_any_element(),
            ),
            Mailbox::Trash => badges.push(
                ui::badge("Trash", theme.secondary_text, theme.hover).into_any_element(),
            ),
            _ => {}
        }
        let has_reply_to = reply_to_line(email).is_some();

        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(px(25.))
                    .line_height(px(32.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(self.texts.subject.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(
                        avatar(
                            &name,
                            sender.as_ref().is_some_and(|sender| !sender.approved),
                            theme,
                        )
                        .mt(px(2.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_shrink(1.)
                                            .min_w_0()
                                            .text_size(px(16.))
                                            .line_height(px(22.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(if outgoing {
                                                format!("From you ({name})")
                                            } else {
                                                name.clone()
                                            }),
                                    )
                                    .children(badges),
                            )
                            // The whole address, always: the first thing to check on spam.
                            // C (or ⌘C with nothing selected) copies it.
                            .child(
                                div()
                                    .id("sender-address")
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(theme.text)
                                    .child(self.texts.address.clone()),
                            )
                            .when(has_reply_to, |this| {
                                this.child(
                                    div()
                                        .text_size(px(13.))
                                        .line_height(px(19.))
                                        .text_color(theme.danger)
                                        .child(self.texts.reply_to.clone()),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .text_color(theme.secondary_text)
                                    .child(self.texts.recipients.clone()),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// When it came, above the sheet: "3 hours ago", or in full. A click switches between the
    /// two (for every message); the mouse over it shows the other. In a thread, it's beside the
    /// line, with a dot on the line (the open message's in the accent color).
    fn render_dateline(
        &self,
        id: i64,
        received: DateTime<Utc>,
        dot: Option<Hsla>,
        theme: &Theme,
        cx: &App,
    ) -> AnyElement {
        let shown = date_text(received, full_dates(cx));
        let hover = theme.text;
        let date = div()
            .id(("dateline", id as u64))
            .relative()
            .cursor_pointer()
            .text_size(px(14.))
            .line_height(px(DATELINE_HEIGHT))
            .text_color(theme.secondary_text)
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
            );
        let row = div()
            .h(px(DATELINE_HEIGHT))
            .mb(px(DATELINE_GAP))
            .flex()
            .items_center();
        match dot {
            Some(color) => row
                .child(thread_dot(color, theme))
                .child(date)
                .into_any_element(),
            None => row.px(px(2.)).child(date).into_any_element(),
        }
    }

    /// The open message's sheet: its header, text and attachments.
    fn render_sheet(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let header = self.render_header(cx);
        let remote = self.render_remote_notice(theme);
        let body = self.render_body();
        let attachments = self.render_attachments(cx);
        let sheet_bounds = self.sheet_bounds.clone();
        let landing = self
            .landing
            .as_ref()
            .is_some_and(|landing| landing.get() == Some(self.email.id));
        div()
            .id("sheet")
            .relative()
            .when(landing, |this| this.opacity(0.))
            .px(px(SHEET_PADDING))
            .pt(px(34.))
            .pb(px(SHEET_PADDING))
            .rounded(px(10.))
            .bg(theme.sheet)
            .shadow(theme::sheet_shadow(theme))
            .child(
                canvas(
                    move |bounds, _, _| sheet_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(header)
            .child(div().my(px(20.)).h(px(1.)).bg(theme.separator))
            .children(remote)
            .child(body)
            .children(attachments)
            .into_any_element()
    }

    /// Another message of the thread, folded: who it's from and the start of its text. A click
    /// opens it instead.
    fn render_folded(&self, email: &EmailSummary, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = email.id;
        let outgoing = email.is_outgoing();
        let name = if outgoing {
            "You".to_string()
        } else {
            email.from.short().to_string()
        };
        let new_sender = !outgoing && !email.sender_approved;
        let unread = !outgoing && !email.seen;
        let preview = email.preview.split_whitespace().collect::<Vec<_>>().join(" ");
        div()
            .id(("thread-email", id as u64))
            .relative()
            .px(px(SHEET_PADDING))
            .py(px(14.))
            .rounded(px(10.))
            .bg(theme.sheet)
            .shadow(theme::sheet_shadow(theme))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(12.))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_in_thread(id, cx)))
            .child(avatar(&name, new_sender, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_shrink(1.)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(16.))
                                    .line_height(px(22.))
                                    .font_weight(if unread {
                                        gpui::FontWeight::BOLD
                                    } else {
                                        gpui::FontWeight::SEMIBOLD
                                    })
                                    .child(name),
                            )
                            .when(new_sender, |this| {
                                this.child(ui::badge(
                                    "New sender",
                                    theme.new_sender,
                                    theme.new_sender_background,
                                ))
                            })
                            .child(div().flex_1())
                            .when(email.attachments > 0, |this| {
                                this.child(icon("icons/paperclip.svg", 14., theme.icon))
                            }),
                    )
                    .when(!preview.is_empty(), |this| {
                        this.child(
                            div()
                                .truncate()
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .text_color(theme.secondary_text)
                                .child(preview),
                        )
                    }),
            )
            // Where it is, for the e2e test to click.
            .child(
                canvas(
                    move |bounds, _, _| {
                        log_position(format!("email {id} in its thread"), bounds.center())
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

    /// The thread, oldest first: each message's date on the line that joins them, then its
    /// sheet, the open one in full. Before it in a long thread, all but the last two fold into
    /// one row.
    fn render_thread(&self, theme: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self
            .thread
            .iter()
            .position(|email| email.id == self.email.id)
            .unwrap_or(0);
        let blocks = thread_blocks(self.thread.len(), open, self.show_earlier);
        let last = blocks.len() - 1;
        blocks
            .into_iter()
            .enumerate()
            .map(|(position, block)| {
                let gap = if position == 0 { 0. } else { THREAD_GAP };
                // From the first dot down to the last, behind the sheets between them.
                let top = if position == 0 { DATELINE_HEIGHT / 2. } else { 0. };
                let line = div()
                    .absolute()
                    .left(px(LINE_X - 1.))
                    .w(px(2.))
                    .top(px(top))
                    .bg(theme.border);
                let line = if position == last {
                    line.h(px(gap + DATELINE_HEIGHT / 2. - top))
                } else {
                    line.bottom_0()
                };
                let (dateline, sheet) = match block {
                    Block::Folded(count) => (self.render_folded_row(count, theme, cx), None),
                    Block::Message(index) => {
                        let email = &self.thread[index];
                        let is_open = email.id == self.email.id;
                        let dot = if is_open { theme.accent } else { theme.placeholder };
                        let dateline =
                            self.render_dateline(email.id, email.received_at, Some(dot), theme, cx);
                        let sheet = if is_open {
                            self.render_sheet(theme, cx)
                        } else {
                            self.render_folded(email, theme, cx)
                        };
                        (dateline, Some(sheet))
                    }
                };
                div()
                    .relative()
                    .pt(px(gap))
                    .child(line)
                    .child(dateline)
                    .children(sheet)
                    .into_any_element()
            })
            .collect()
    }

    /// The messages folded away at the start of a long thread: how many, on the line. A click
    /// shows them.
    fn render_folded_row(&self, count: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = theme.text;
        div()
            .h(px(DATELINE_HEIGHT))
            .flex()
            .items_center()
            .child(thread_dot(theme.placeholder, theme))
            .child(
                div()
                    .id("earlier")
                    .cursor_pointer()
                    .text_size(px(14.))
                    .line_height(px(DATELINE_HEIGHT))
                    .text_color(theme.secondary_text)
                    .hover(move |style| style.text_color(hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_earlier = true;
                        cx.notify();
                    }))
                    .child(format!("{count} earlier messages")),
            )
            .into_any_element()
    }

    /// Remote images and assets stay blocked for a sender who isn't approved.
    fn render_remote_notice(&self, theme: &Theme) -> Option<AnyElement> {
        let sender = self.sender.as_ref()?;
        if sender.approved || self.email.remote_images == 0 {
            return None;
        }
        let count = self.email.remote_images;
        let what = if count == 1 {
            "1 remote image or other remote content".to_string()
        } else {
            format!("{count} remote images and other remote content")
        };
        Some(
            div()
                .mb(px(18.))
                .px(px(14.))
                .py(px(9.))
                .rounded(px(10.))
                .bg(theme.new_sender_background)
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(13.))
                .text_color(theme.text)
                .child(icon("icons/image-off.svg", 16., theme.new_sender))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(format!("Blocked {what}: this sender isn't approved yet.")),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(ui::key_hint("Y", theme))
                        .child(div().text_color(theme.secondary_text).child("approves")),
                )
                .into_any_element(),
        )
    }

    fn render_body(&self) -> AnyElement {
        let id = self.email.id;
        div()
            .relative()
            .text_size(px(BODY_SIZE))
            .line_height(px(BODY_LINE_HEIGHT))
            .child(self.texts.body.clone())
            // Where its first word is, for the e2e test to double-click.
            .child(
                canvas(
                    move |bounds, _, _| {
                        let first_word = bounds.origin + point(px(6.), px(BODY_LINE_HEIGHT / 2.));
                        log_position(format!("text of email {id}"), first_word);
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

    fn render_attachments(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = theme(cx);
        if self.email.attachments.is_empty() {
            return None;
        }
        let count = self.email.attachments.len();
        let rows = self.email.attachments.iter().map(|attachment| {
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
                .gap(px(12.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(9.))
                .border_1()
                .border_color(theme.separator)
                .bg(theme.sheet)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_attachment(attachment_for_click.clone(), cx)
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
                .child(icon("icons/file.svg", 20., theme.icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .truncate()
                                .child(attachment.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.secondary_text)
                                .child(format!("{} · {state}", format::size(attachment.size))),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(theme.accent)
                        .child(if downloaded { "Open" } else { "Download and open" }),
                )
        });
        Some(
            div()
                .mt(px(28.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.secondary_text)
                        .child(icon("icons/paperclip.svg", 14., theme.icon))
                        .child(if count == 1 {
                            "1 attachment".to_string()
                        } else {
                            format!("{count} attachments")
                        }),
                )
                .children(rows)
                .children(self.notice.clone().map(|notice| {
                    div()
                        .text_size(px(13.))
                        .text_color(theme.danger)
                        .child(notice)
                }))
                .into_any_element(),
        )
    }
}

fn thread_of(store: &Store, id: i64) -> Vec<EmailSummary> {
    store.thread(id).unwrap_or_else(|error| {
        eprintln!("failed to load the thread of message {id}: {error:#}");
        Vec::new()
    })
}

fn sender_of(store: &Store, email: &Email) -> Option<Sender> {
    if email.mailbox.is_outgoing() {
        return None;
    }
    store.sender(&email.from.email).unwrap_or_else(|error| {
        eprintln!("failed to load the sender: {error:#}");
        None
    })
}

thread_local! {
    static LOGGED_POSITIONS: RefCell<HashMap<String, (i32, i32)>> = RefCell::default();
}

/// `WHAT at X,Y`, in the window's points, for the e2e test to click: `attachment N` (the
/// middle of its row), `text of email N` (in the first word of the body), `date of email N`
/// (the date above the sheet), `email N in its thread` (a folded sheet of the thread), and the
/// list's `power through button`. Logged once per position.
pub fn log_position(what: String, at: gpui::Point<Pixels>) {
    let position = (at.x.as_f32() as i32, at.y.as_f32() as i32);
    let changed = LOGGED_POSITIONS
        .with(|logged| logged.borrow_mut().insert(what.clone(), position) != Some(position));
    if changed {
        debug_log(format_args!("{what} at {},{}", position.0, position.1));
    }
}

fn or_none(text: &str) -> String {
    if text.trim().is_empty() {
        "(nobody)".into()
    } else {
        text.to_string()
    }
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
        let power = self.power.map(|power| self.render_power(power, &theme));
        let actions = self.render_actions(layout.labels, cx);
        let messages: Vec<AnyElement> = if self.thread.len() > 1 {
            self.render_thread(&theme, cx)
        } else {
            vec![
                self.render_dateline(self.email.id, self.email.received_at, None, &theme, cx),
                self.render_sheet(&theme, cx),
            ]
        };
        // The buttons start level with the top of the (first) sheet.
        let sheet_top = TOP
            + DATELINE_HEIGHT
            + DATELINE_GAP
            + if self.power.is_some() {
                POWER_HEIGHT + POWER_GAP
            } else {
                0.
            };
        div()
            .id("email-view")
            .key_context("EmailView")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::scroll_down))
            .on_action(cx.listener(Self::scroll_up))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .relative()
            .size_full()
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div()
                    .id("email-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div().w_full().flex().justify_center().child(
                            div()
                                .w(px(layout.sheet_width))
                                .pt(px(TOP))
                                .pb(px(120.))
                                .children(power)
                                .children(messages),
                        ),
                    ),
            )
            // The buttons, beside the sheet on its right, stay where they are as it scrolls.
            .child(beside_column(layout, sheet_top, actions))
    }
}

/// What a thread shows, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    /// The first this many messages, folded into one row.
    Folded(usize),
    /// A message, by its place in the thread.
    Message(usize),
}

/// A thread of `len` messages with the one at `open` open: each message, but before the open
/// one, when there are more than `MAX_EARLIER`, all but the last two fold into a row (unless
/// they're to show, `show_earlier`).
fn thread_blocks(len: usize, open: usize, show_earlier: bool) -> Vec<Block> {
    let folded = if !show_earlier && open > MAX_EARLIER {
        open - 2
    } else {
        0
    };
    (folded > 0)
        .then_some(Block::Folded(folded))
        .into_iter()
        .chain((folded..len).map(Block::Message))
        .collect()
}

/// A sender's initial in a circle, at the top left of a sheet: amber for a new sender.
fn avatar(name: &str, new_sender: bool, theme: &Theme) -> gpui::Div {
    let initial: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into());
    div()
        .flex_none()
        .size(px(AVATAR_SIZE))
        .rounded_full()
        .bg(if new_sender {
            theme.new_sender_background
        } else {
            theme.selected_row
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(17.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.secondary_text)
        .child(initial)
}

/// A dot on a thread's line, with a ring of the page around it so it sits on the line, and room
/// after it for the date.
fn thread_dot(color: Hsla, theme: &Theme) -> impl IntoElement {
    let ring = 3.;
    let size = DOT_SIZE + 2. * ring;
    div()
        .flex_none()
        .ml(px(LINE_X - size / 2.))
        .mr(px(10.))
        .size(px(size))
        .rounded_full()
        .border(px(ring))
        .border_color(theme.background)
        .bg(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_mutes_its_quotes_and_signature() {
        let body = BodyText::of("Hi,\r\n\r\nYes.\n> Can you?\n>> Sure\n\n-- \nMe\n\n");
        assert_eq!(body.text, "Hi,\n\nYes.\n> Can you?\n>> Sure\n\n-- \nMe");
        let muted: Vec<&str> = body.muted.iter().map(|range| &body.text[range.clone()]).collect();
        assert_eq!(muted, ["> Can you?", ">> Sure", "-- ", "Me"]);
        assert_eq!(body.barred, [3, 4]);
    }

    #[test]
    fn a_long_thread_folds_what_came_well_before_the_open_message() {
        use Block::*;
        // Short: everything shows.
        assert_eq!(thread_blocks(3, 2, false), [Message(0), Message(1), Message(2)]);
        assert_eq!(
            thread_blocks(4, 3, false),
            [Message(0), Message(1), Message(2), Message(3)]
        );
        // Long: the two before the open one show, the rest fold; what comes after shows.
        assert_eq!(
            thread_blocks(7, 5, false),
            [Folded(3), Message(3), Message(4), Message(5), Message(6)]
        );
        // Unless they're to show, or the open one is early.
        assert_eq!(thread_blocks(7, 5, true).len(), 7);
        assert_eq!(thread_blocks(7, 0, false).len(), 7);
    }

    #[test]
    fn the_sheet_makes_room_for_the_buttons() {
        // Wide: the sheet at its widest, the buttons with their labels.
        let wide = Layout::for_width(1400.);
        assert_eq!(wide, Layout { sheet_width: SHEET_WIDTH, labels: true });
        // The default window: a little narrower sheet, labels still.
        let default = Layout::for_width(1100. - 2. * ui::PAGE_INSET);
        assert!(default.labels);
        assert!(default.sheet_width >= SHEET_MIN_WIDTH && default.sheet_width < SHEET_WIDTH);
        // Narrow (a message's own window): icons only, and the sheet keeps its room.
        let narrow = Layout::for_width(860. - 2. * ui::PAGE_INSET);
        assert!(!narrow.labels);
        assert!(narrow.sheet_width > SHEET_MIN_WIDTH);
    }
}

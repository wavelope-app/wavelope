//! A message in full, on a sheet of paper: who sent it (name, full address, how long they've
//! been writing, whether they're approved), its text, and its attachments. What can be done to
//! it floats beside the sheet, on the right. In the main window or a window of its own.
//!
//! Mail from a sender who isn't approved never loads images or other remote content. (Phase 2
//! shows the text part only, so nothing remote loads for anyone yet; the notice says what would.)

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable,
    MouseButton, Pixels, ScrollHandle, SharedString, Window, canvas, div, point, prelude::*, px,
};

use crate::address;
use crate::attachments;
use crate::debug_log;
use crate::format;
use crate::keys::{
    ApproveSender, Archive, CopySenderAddress, Delete, Forward, OpenInNewWindow, Reply, ReplyAll,
    ScrollDown, ScrollUp, ToggleNews, ToggleRead, ToggleSpam,
};
use crate::store::{Attachment, Email, Mailbox, Sender, Store};
use crate::text_field::TextField;
use crate::theme::{self, Theme, theme};
use crate::ui::{self, Tooltip, icon};

/// The sheet's width, at most.
pub const SHEET_WIDTH: f32 = 760.;
/// Narrower than this, the sheet doesn't get: the buttons beside it lose their labels first.
const SHEET_MIN_WIDTH: f32 = 680.;
/// The buttons beside the sheet, with their labels, or only their icons.
const ACTIONS_WIDTH: f32 = 150.;
const ACTIONS_COMPACT_WIDTH: f32 = 38.;
/// Between the sheet and the buttons, and between the buttons and the window's edge.
const ACTIONS_GAP: f32 = 20.;
const EDGE: f32 = 14.;
/// The space above the sheet (or the power through bar).
const TOP: f32 = ui::PAGE_TOP;
/// The text of a message.
pub const BODY_SIZE: f32 = 18.;
pub const BODY_LINE_HEIGHT: f32 = 28.;

/// How the sheet and the buttons beside it fit in the width there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub sheet_width: f32,
    /// The buttons show their labels (otherwise only icons, with tooltips).
    pub labels: bool,
}

impl Layout {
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

/// Where powering through is: the message's place among the new ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerProgress {
    pub position: usize,
    pub total: usize,
}

pub struct EmailView {
    email: Email,
    sender: Option<Sender>,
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
        let texts = Texts::new(cx);
        texts.show(&email, cx);
        Some(cx.new(|cx| Self {
            email,
            sender,
            in_window,
            power: None,
            notice: None,
            scroll: ScrollHandle::new(),
            sheet_bounds: Rc::default(),
            landing: None,
            texts,
            focus_handle: cx.focus_handle(),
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
        let hints = [("M", "read"), ("A", "archive"), ("S", "spam"), ("J", "skip"), ("Esc", "stop")];
        div()
            .mb(px(14.))
            .px(px(14.))
            .py(px(9.))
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
                    .child(format!("Powering through · {} of {}", power.position, power.total)),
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
    /// happens to it, answering it, opening it elsewhere). Each says its key.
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
                       path: &'static str,
                       label: &'static str,
                       key: &'static str,
                       action: Box<dyn gpui::Action>| {
            let button = ui::side_button(id, path, label, key, labels, theme)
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
                add(group, "archive", "icons/inbox.svg", "To Inbox", "A", Box::new(Archive));
            } else {
                add(group, "archive", "icons/archive.svg", "Archive", "A", Box::new(Archive));
            }
            if email.seen {
                add(group, "read", "icons/mail.svg", "Unread", "M", Box::new(ToggleRead));
            } else {
                add(group, "read", "icons/mail-open.svg", "Mark read", "M", Box::new(ToggleRead));
            }
            let spam = if email.mailbox == Mailbox::Junk {
                "Not spam"
            } else {
                "Spam"
            };
            add(group, "spam", "icons/ban.svg", spam, "S", Box::new(ToggleSpam));
        }
        if in_trash {
            add(group, "delete", "icons/undo-2.svg", "Put back", "D", Box::new(Delete));
        } else {
            add(group, "delete", "icons/trash-2.svg", "Delete", "D", Box::new(Delete));
        }
        if !outgoing && !in_trash {
            if !approved {
                add(group, "approve", "icons/user-check.svg", "Approve", "Y", Box::new(ApproveSender));
            }
            let news_label = if news { "Not News" } else { "To News" };
            add(group, "news", "icons/newspaper.svg", news_label, "N", Box::new(ToggleNews));
        }
        group += 1;
        if !outgoing {
            add(group, "reply", "icons/reply.svg", "Reply", "R", Box::new(Reply));
            add(group, "reply-all", "icons/reply-all.svg", "Reply all", "⇧R", Box::new(ReplyAll));
        }
        add(group, "forward", "icons/forward.svg", "Forward", "F", Box::new(Forward));
        if !self.in_window {
            group += 1;
            add(
                group,
                "open-in-window",
                "icons/external-link.svg",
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

    /// The top of the sheet: the subject, and who it's from, compactly: the name and badges with
    /// the date, the whole address with Copy and the sender's history, then the recipients.
    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.email;
        let outgoing = email.is_outgoing();
        let name = email.from.short().to_string();
        let initial: String = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "?".into());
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
        let history = sender.as_ref().map(|sender| {
            let domain = address::domain(&sender.address);
            let since = sender
                .first_seen_at
                .map(format::short_date)
                .unwrap_or_default();
            match sender.email_count {
                0 | 1 => format!("First message from this sender · {domain}"),
                count => format!("{count} messages since {since} · {domain}"),
            }
        });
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
                        div()
                            .flex_none()
                            .mt(px(2.))
                            .size(px(38.))
                            .rounded_full()
                            .bg(if sender.as_ref().is_some_and(|sender| !sender.approved) {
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
                            .child(initial),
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
                                    .children(badges)
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(13.))
                                            .text_color(theme.secondary_text)
                                            .child(format::full_date(email.received_at)),
                                    ),
                            )
                            // The whole address, always: the first thing to check on spam.
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("sender-address")
                                            .flex_none()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .text_color(theme.text)
                                            .child(self.texts.address.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("copy-address")
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .px(px(6.))
                                            .rounded(px(5.))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .text_color(theme.secondary_text)
                                            .hover(|style| style.bg(theme.hover))
                                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                                window.prevent_default()
                                            })
                                            .on_click(|_: &ClickEvent, window, cx| {
                                                window.dispatch_action(
                                                    Box::new(CopySenderAddress),
                                                    cx,
                                                )
                                            })
                                            .child(icon("icons/copy.svg", 12., theme.icon))
                                            .child("Copy")
                                            .child(ui::key_hint("C", theme)),
                                    )
                                    .children(history.map(|history| {
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(theme.secondary_text)
                                            .child(history)
                                    })),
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
/// middle of its row) and `text of email N` (in the first word of the body). Logged once per
/// position.
fn log_position(what: String, at: gpui::Point<Pixels>) {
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
        // The page this lies on is the window less the toolbar's blue down its sides.
        let available = window.viewport_size().width.as_f32() - 2. * ui::PAGE_INSET;
        let layout = Layout::for_width(available);
        let power = self.power.map(|power| self.render_power(power, &theme));
        let actions = self.render_actions(layout.labels, cx);
        let header = self.render_header(cx);
        let remote = self.render_remote_notice(&theme);
        let body = self.render_body();
        let attachments = self.render_attachments(cx);
        let sheet_bounds = self.sheet_bounds.clone();
        let landing = self
            .landing
            .as_ref()
            .is_some_and(|landing| landing.get() == Some(self.email.id));
        let actions_width = if layout.labels {
            ACTIONS_WIDTH
        } else {
            ACTIONS_COMPACT_WIDTH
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
                                .child(
                                    div()
                                        .id("sheet")
                                        .relative()
                                        .when(landing, |this| this.opacity(0.))
                                        .px(px(44.))
                                        .pt(px(34.))
                                        .pb(px(44.))
                                        .rounded(px(10.))
                                        .bg(theme.sheet)
                                        .shadow(theme::sheet_shadow(&theme))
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
                                        .children(attachments),
                                ),
                        ),
                    ),
            )
            // The buttons, beside the sheet on its right, stay where they are as it scrolls.
            .child(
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
                            .child(
                                div()
                                    .w(px(actions_width))
                                    .ml(px(ACTIONS_GAP))
                                    .pt(px(TOP))
                                    .child(actions),
                            ),
                    ),
            )
    }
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

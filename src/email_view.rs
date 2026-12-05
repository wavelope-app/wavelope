//! A message in full: who sent it (name, full address, how long they've been writing, whether
//! they're approved), its text, and its attachments. In the main window or a window of its own.
//!
//! Mail from a sender who isn't approved never loads images or other remote content. (Phase 2
//! shows the text part only, so nothing remote loads for anyone yet; the notice says what would.)

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable,
    Hsla, MouseButton, Pixels, ScrollHandle, SharedString, Window, canvas, div, point,
    prelude::*, px,
};

use crate::address;
use crate::attachments;
use crate::debug_log;
use crate::format;
use crate::keys::{
    ApproveSender, Archive, CopySenderAddress, Forward, OpenInNewWindow, Reply, ReplyAll,
    ScrollDown, ScrollUp, ToggleNews, ToggleRead, ToggleSpam,
};
use crate::store::{Attachment, Email, Mailbox, Sender, Store};
use crate::theme::{self, Theme, theme};
use crate::ui::{self, icon};

/// Width of the reading column.
pub const READING_WIDTH: f32 = 760.;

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
    focus_handle: FocusHandle,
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
        Some(cx.new(|cx| Self {
            email,
            sender,
            in_window,
            power: None,
            notice: None,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }))
    }

    pub fn id(&self) -> i64 {
        self.email.id
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    pub fn set_power(&mut self, power: Option<PowerProgress>, cx: &mut Context<Self>) {
        self.power = power;
        cx.notify();
    }

    /// Reads the message again (another window may have changed it). Returns `false` if it's
    /// gone.
    pub fn reload(&mut self, cx: &mut Context<Self>) -> bool {
        let store = cx.global::<Store>();
        match store.email(self.email.id) {
            Ok(Some(email)) => {
                self.sender = sender_of(store, &email);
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
            .mb(px(18.))
            .px(px(14.))
            .py(px(10.))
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

    fn render_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.email;
        let outgoing = email.mailbox.is_outgoing();
        let approved = self.sender.as_ref().is_none_or(|sender| sender.approved);
        let news = self.sender.as_ref().is_some_and(|sender| sender.news);
        let mut buttons: Vec<AnyElement> = Vec::new();
        let mut add = |id: &'static str,
                       path: &'static str,
                       label: &str,
                       key: &'static str,
                       action: Box<dyn gpui::Action>| {
            buttons.push(
                ui::action_button(id, path, label.to_string(), Some(key), theme)
                    .on_click(move |_: &ClickEvent, window, cx| {
                        window.dispatch_action(action.boxed_clone(), cx)
                    })
                    .into_any_element(),
            );
        };
        if !outgoing {
            let archive = if email.mailbox == Mailbox::Archive {
                "Move to Inbox"
            } else {
                "Archive"
            };
            add("archive", "icons/archive.svg", archive, "A", Box::new(Archive));
            let (path, read) = if email.seen {
                ("icons/mail.svg", "Mark unread")
            } else {
                ("icons/mail-open.svg", "Mark read")
            };
            add("read", path, read, "M", Box::new(ToggleRead));
            let spam = if email.mailbox == Mailbox::Junk {
                "Not spam"
            } else {
                "Spam"
            };
            add("spam", "icons/ban.svg", spam, "S", Box::new(ToggleSpam));
            if !approved {
                add(
                    "approve",
                    "icons/user-check.svg",
                    "Approve sender",
                    "Y",
                    Box::new(ApproveSender),
                );
            }
            let news_label = if news { "Sender to Inbox" } else { "Sender to News" };
            add("news", "icons/newspaper.svg", news_label, "N", Box::new(ToggleNews));
            add("reply", "icons/reply.svg", "Reply", "R", Box::new(Reply));
            add("reply-all", "icons/reply-all.svg", "Reply all", "⇧R", Box::new(ReplyAll));
        }
        add("forward", "icons/forward.svg", "Forward", "F", Box::new(Forward));
        if !self.in_window {
            add(
                "open-in-window",
                "icons/external-link.svg",
                "New window",
                "O",
                Box::new(OpenInNewWindow),
            );
        }
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .mb(px(22.))
            .children(buttons)
            .into_any_element()
    }

    fn render_sender(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.email;
        let outgoing = email.mailbox.is_outgoing();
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
        if email.mailbox == Mailbox::Junk {
            badges.push(ui::badge("Spam", theme.danger, theme.danger_background).into_any_element());
        }
        let history = sender.as_ref().map(|sender| {
            let domain = address::domain(&sender.address);
            let since = sender
                .first_seen_at
                .map(|time| format::short_date(time))
                .unwrap_or_default();
            match sender.email_count {
                0 | 1 => format!("First message from this sender · {domain}"),
                count => format!("{count} messages since {since} · {domain}"),
            }
        });
        // A reply going somewhere other than the sender is worth seeing when reviewing spam.
        let reply_to = address::parse_list(&email.reply_to)
            .into_iter()
            .filter(|reply_to| !reply_to.email.eq_ignore_ascii_case(&email.from.email))
            .map(|reply_to| reply_to.display())
            .collect::<Vec<_>>();

        let detail_row = |label: &'static str, value: String, color: Hsla| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(13.))
                .line_height(px(19.))
                .child(
                    div()
                        .flex_none()
                        .w(px(64.))
                        .text_color(theme.placeholder)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().text_color(color).child(value))
        };

        div()
            .p(px(16.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.separator)
            .bg(theme.surface)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(44.))
                            .rounded_full()
                            .bg(if sender.as_ref().is_some_and(|sender| !sender.approved) {
                                theme.new_sender_background
                            } else {
                                theme.selected_row
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(19.))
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
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(16.))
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
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("sender-address")
                                            .text_size(px(14.))
                                            .text_color(theme.text)
                                            .child(email.from.email.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("copy-address")
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .px(px(6.))
                                            .py(px(1.))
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
                                    ),
                            )
                            .children(history.map(|history| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.secondary_text)
                                    .child(history)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(!reply_to.is_empty(), |this| {
                        this.child(detail_row(
                            "Reply to",
                            format!("{} (not the sender)", reply_to.join(", ")),
                            theme.danger,
                        ))
                    })
                    .child(detail_row("To", or_none(&email.to), theme.text))
                    .when(!email.cc.trim().is_empty(), |this| {
                        this.child(detail_row("Cc", email.cc.clone(), theme.text))
                    })
                    .child(detail_row(
                        "Date",
                        format::full_date(email.received_at),
                        theme.text,
                    )),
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
                .mt(px(14.))
                .px(px(14.))
                .py(px(10.))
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
                        .child(format!("Blocked {what}: this sender isn't approved yet.")),
                )
                .child(ui::key_hint("Y", theme))
                .child(div().text_color(theme.secondary_text).child("approves"))
                .into_any_element(),
        )
    }

    fn render_body(&self, theme: &Theme) -> AnyElement {
        let mut in_signature = false;
        let lines = self.email.body.lines().map(|line| {
            if line == "-- " || line == "--" {
                in_signature = true;
            }
            let quoted = line.starts_with('>');
            let color = if quoted || in_signature {
                theme.secondary_text
            } else {
                theme.text
            };
            if line.trim().is_empty() {
                div().h(px(12.)).into_any_element()
            } else {
                div()
                    .text_color(color)
                    .when(quoted, |this| {
                        this.pl(px(10.)).border_l_2().border_color(theme.border)
                    })
                    .child(line.to_string())
                    .into_any_element()
            }
        });
        div()
            .mt(px(24.))
            .text_size(px(15.))
            .line_height(px(23.))
            .flex()
            .flex_col()
            .children(lines)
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
                .bg(theme.surface)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_attachment(attachment_for_click.clone(), cx)
                }))
                // Where it is, for the e2e test to click (logged once per position).
                .child(
                    canvas(
                        move |bounds, _, _| log_position(attachment_id, bounds),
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
    static LOGGED_POSITIONS: RefCell<HashMap<i64, (i32, i32)>> = RefCell::default();
}

/// `attachment N at X,Y`: the middle of its row, in the window's points.
fn log_position(id: i64, bounds: Bounds<Pixels>) {
    let center = bounds.center();
    let position = (center.x.as_f32() as i32, center.y.as_f32() as i32);
    let changed = LOGGED_POSITIONS
        .with(|logged| logged.borrow_mut().insert(id, position) != Some(position));
    if changed {
        debug_log(format_args!(
            "attachment {id} at {},{}",
            position.0, position.1
        ));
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let subject = if self.email.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            self.email.subject.clone()
        };
        let power = self.power.map(|power| self.render_power(power, &theme));
        let actions = self.render_actions(cx);
        let sender = self.render_sender(cx);
        let remote = self.render_remote_notice(&theme);
        let body = self.render_body(&theme);
        let attachments = self.render_attachments(cx);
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
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .font_family(theme::SANS)
            .text_color(theme.text)
            .child(
                div().w_full().flex().justify_center().px(px(40.)).child(
                    div()
                        .w_full()
                        .max_w(px(READING_WIDTH))
                        .pt(px(24.))
                        .pb(px(120.))
                        .children(power)
                        .child(actions)
                        .child(
                            div()
                                .mb(px(16.))
                                .text_size(px(26.))
                                .line_height(px(33.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(subject),
                        )
                        .child(sender)
                        .children(remote)
                        .child(body)
                        .children(attachments),
                ),
            )
    }
}

//! A mailbox's messages, or search results. j/k (or ↓/↑) move a selection, Return opens it.
//!
//! The inbox comes in sections: mail from new senders (not approved yet), then new mail, then
//! what's been read. Once nothing in it is new, the latest news shows underneath.

use chrono::Local;
use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    ListAlignment, ListState, MouseButton, SharedString, Window, actions, div, list, prelude::*, px,
};

use crate::address;
use crate::debug_log as log;
use crate::format;
use crate::store::{EmailSummary, Mailbox, Store};
use crate::theme::{self, theme};
use crate::ui::{self, icon};

actions!(mail_list, [SelectNext, SelectPrevious, OpenSelected]);

pub fn bind_keys(cx: &mut App) {
    let context = Some("MailList");
    cx.bind_keys([
        KeyBinding::new("j", SelectNext, context),
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("k", SelectPrevious, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("enter", OpenSelected, context),
    ]);
}

/// Width of the reading column.
pub const COLUMN_WIDTH: f32 = 780.;
/// More than anyone keeps in one mailbox for now. (Phase 3 pages through big mailboxes.)
const LIMIT: usize = 2000;
const SEARCH_LIMIT: usize = 200;
/// How many news messages show under an empty inbox.
const LATEST_NEWS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum ListMode {
    Mailbox(Mailbox),
    Search(String),
}

pub enum MailListEvent {
    Open(i64),
    /// ⌘-click: in its own window.
    OpenInWindow(i64),
    PowerThrough,
}

enum Row {
    Header {
        title: SharedString,
        detail: Option<SharedString>,
        /// The new mail's header has a button to power through it.
        power_through: bool,
    },
    Email(usize),
    Empty {
        headline: SharedString,
        detail: SharedString,
    },
}

pub struct MailList {
    mode: ListMode,
    /// In the order they show, which is the order j and k go.
    emails: Vec<EmailSummary>,
    rows: Vec<Row>,
    selected: Option<i64>,
    list_state: ListState,
    focus_handle: FocusHandle,
}

impl EventEmitter<MailListEvent> for MailList {}

impl MailList {
    pub fn new(mode: ListMode, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            mode,
            emails: Vec::new(),
            rows: Vec::new(),
            selected: None,
            list_state: ListState::new(0, ListAlignment::Top, px(1000.)),
            focus_handle: cx.focus_handle(),
        };
        this.reload(cx);
        this
    }

    pub fn set_mode(&mut self, mode: ListMode, cx: &mut Context<Self>) {
        if mode != self.mode {
            self.mode = mode;
            self.selected = None;
            self.reload(cx);
            self.list_state.scroll_to_reveal_item(0);
        }
    }

    pub fn selected(&self) -> Option<i64> {
        self.selected
            .filter(|id| self.emails.iter().any(|email| email.id == *id))
    }

    /// Reads the list again, keeping the selection on the same message, or on the one that
    /// took its place if it's gone (archived, say).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let selected_index = self.selected_index();
        let store = cx.global::<Store>();
        let (emails, rows) = match &self.mode {
            ListMode::Mailbox(Mailbox::Inbox) => inbox(store),
            ListMode::Mailbox(mailbox) => mailbox_rows(store, *mailbox),
            ListMode::Search(query) => search_rows(store, query),
        };
        self.emails = emails;
        self.rows = rows;
        self.list_state.reset(self.rows.len());
        match &self.mode {
            ListMode::Mailbox(mailbox) => log(format_args!(
                "loaded {} emails in {}",
                self.emails.len(),
                mailbox.code()
            )),
            ListMode::Search(query) => log(format_args!(
                "loaded {} emails for search {query:?}",
                self.emails.len()
            )),
        }
        // Something is always selected, for the keyboard: the first message to start with.
        if self.selected().is_none() && !self.emails.is_empty() {
            let index = selected_index.unwrap_or(0).min(self.emails.len() - 1);
            self.set_selected(self.emails[index].id);
        }
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected?;
        self.emails.iter().position(|email| email.id == id)
    }

    /// Selects a message, if it's in the list.
    pub fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(index) = self.emails.iter().position(|email| email.id == id) {
            self.select_index(index, cx);
        }
    }

    pub fn select_first(&mut self, cx: &mut Context<Self>) {
        self.select_index(0, cx);
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(email) = self.emails.get(index) else {
            return;
        };
        self.set_selected(email.id);
        if let Some(row) = self.row_of(index) {
            self.list_state.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    fn set_selected(&mut self, id: i64) {
        if self.selected != Some(id) {
            log(format_args!("selected email {id}"));
        }
        self.selected = Some(id);
    }

    fn row_of(&self, index: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Email(i) if *i == index))
    }

    /// The message after (or before) `id` in the list, for j and k while reading.
    pub fn neighbor(&self, id: i64, forward: bool) -> Option<i64> {
        let index = self.emails.iter().position(|email| email.id == id)?;
        let next = if forward {
            index.checked_add(1)
        } else {
            index.checked_sub(1)
        }?;
        self.emails.get(next).map(|email| email.id)
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.selected_index().map_or(0, |index| index + 1);
        self.select_index(next.min(self.emails.len().saturating_sub(1)), cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .selected_index()
            .map_or(0, |index| index.saturating_sub(1));
        self.select_index(previous, cx);
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected() {
            cx.emit(MailListEvent::Open(id));
        }
    }

    fn render_row(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let content = match &self.rows[index] {
            Row::Header {
                title,
                detail,
                power_through,
            } => self.render_header(index, title.clone(), detail.clone(), *power_through, cx),
            Row::Email(email) => self.render_email(*email, window, cx),
            Row::Empty { headline, detail } => render_empty(headline.clone(), detail.clone(), cx),
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(40.))
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).child(content))
            .into_any_element()
    }

    fn render_header(
        &self,
        index: usize,
        title: SharedString,
        detail: Option<SharedString>,
        power_through: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        div()
            .pt(px(if index == 0 { 18. } else { 34. }))
            .pb(px(6.))
            .flex()
            .items_end()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.secondary_text)
                            .child(title),
                    )
                    .children(detail.map(|detail| {
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme.placeholder)
                            .child(detail)
                    })),
            )
            .when(power_through, |this| {
                this.child(
                    ui::action_button(
                        "power-through",
                        "icons/zap.svg",
                        "Power through",
                        Some("P"),
                        theme,
                    )
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(MailListEvent::PowerThrough)
                    })),
                )
            })
            .into_any_element()
    }

    fn render_email(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.emails[index];
        let id = email.id;
        let selected = self.selected == Some(id) && self.focus_handle.is_focused(window);
        let outgoing = email.mailbox.is_outgoing();
        let who = if outgoing {
            let recipients = address::parse_list(&email.to);
            match recipients.as_slice() {
                [] => "No recipients".to_string(),
                [one] => format!("To {}", one.display()),
                [first, rest @ ..] => format!("To {} and {} more", first.display(), rest.len()),
            }
        } else {
            format!("<{}>", email.from.email)
        };
        let subject = if email.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            email.subject.clone()
        };
        let preview = email.preview.split_whitespace().collect::<Vec<_>>().join(" ");
        let new_sender = !email.sender_approved && !outgoing;
        let searching = matches!(self.mode, ListMode::Search(_));
        let unread = !email.seen && !outgoing;

        div()
            .id(("email", id as u64))
            .relative()
            .flex()
            .gap(px(10.))
            .mx(px(-16.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(10.))
            .cursor_pointer()
            .when(selected, |this| this.bg(theme.selected_row))
            .when(!selected, |this| this.hover(|style| style.bg(theme.hover)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.set_selected(id);
                if event.modifiers().platform {
                    cx.emit(MailListEvent::OpenInWindow(id));
                } else {
                    cx.emit(MailListEvent::Open(id));
                }
            }))
            // The unread dot, as in the sketch: level with the subject.
            .child(
                div()
                    .flex_none()
                    .w(px(10.))
                    .pt(px(7.))
                    .when(unread, |this| {
                        this.child(div().size(px(8.)).rounded_full().bg(theme.accent))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_shrink(1.)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(15.))
                                    .line_height(px(21.))
                                    .font_weight(if unread {
                                        gpui::FontWeight::BOLD
                                    } else {
                                        gpui::FontWeight::MEDIUM
                                    })
                                    .child(subject),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(px(320.))
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(theme.secondary_text)
                                    .child(who),
                            )
                            .child(div().flex_1())
                            .when(new_sender, |this| {
                                this.child(ui::badge(
                                    "New sender",
                                    theme.new_sender,
                                    theme.new_sender_background,
                                ))
                            })
                            .when(searching, |this| {
                                this.child(ui::badge(
                                    email.mailbox.name(),
                                    theme.secondary_text,
                                    theme.hover,
                                ))
                            })
                            .when(email.attachments > 0, |this| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .gap(px(2.))
                                        .text_size(px(12.))
                                        .text_color(theme.secondary_text)
                                        .child(icon("icons/paperclip.svg", 13., theme.icon))
                                        .when(email.attachments > 1, |this| {
                                            this.child(email.attachments.to_string())
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(theme.secondary_text)
                                    .child(format::list_time(email.received_at, Local::now())),
                            ),
                    )
                    .when(!preview.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .text_color(theme.secondary_text)
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(preview),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn render_empty(headline: SharedString, detail: SharedString, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(90.))
        .pb(px(30.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(22.))
                .line_height(px(30.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(headline),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(theme.secondary_text)
                .child(detail),
        )
        .into_any_element()
}

fn load(store: &Store, mailbox: Mailbox, limit: usize) -> Vec<EmailSummary> {
    store.emails(mailbox, limit).unwrap_or_else(|error| {
        eprintln!("failed to load {}: {error:#}", mailbox.code());
        Vec::new()
    })
}

/// The inbox's sections: new senders, new, read; and the latest news once nothing is new.
fn inbox(store: &Store) -> (Vec<EmailSummary>, Vec<Row>) {
    let all = load(store, Mailbox::Inbox, LIMIT);
    let (new_senders, approved): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|email| !email.sender_approved);
    let (unread, read): (Vec<_>, Vec<_>) = approved.into_iter().partition(|email| !email.seen);
    let nothing_new = unread.is_empty() && new_senders.iter().all(|email| email.seen);
    let mut emails = Vec::new();
    let mut rows = Vec::new();
    let section = |emails: &mut Vec<EmailSummary>, rows: &mut Vec<Row>, header: Row, list| {
        let list: Vec<EmailSummary> = list;
        if list.is_empty() {
            return;
        }
        rows.push(header);
        for email in list {
            rows.push(Row::Email(emails.len()));
            emails.push(email);
        }
    };
    let new_count = new_senders.len();
    section(
        &mut emails,
        &mut rows,
        Row::Header {
            title: format!("New senders · {new_count}").into(),
            detail: Some(
                "Not approved yet: their images and remote content don't load. \
                 Y approves a sender, S marks the message as spam."
                    .into(),
            ),
            power_through: false,
        },
        new_senders,
    );
    let unread_count = unread.len();
    section(
        &mut emails,
        &mut rows,
        Row::Header {
            title: format!("New · {unread_count}").into(),
            detail: None,
            power_through: true,
        },
        unread,
    );
    section(
        &mut emails,
        &mut rows,
        Row::Header {
            title: "Seen".into(),
            detail: None,
            power_through: false,
        },
        read,
    );
    if emails.is_empty() {
        rows.push(Row::Empty {
            headline: "Inbox zero".into(),
            detail: "Nothing in the inbox. Here's the latest news.".into(),
        });
    }
    if nothing_new {
        section(
            &mut emails,
            &mut rows,
            Row::Header {
                title: "Latest news".into(),
                detail: Some("All caught up, so here's what came in the news.".into()),
                power_through: false,
            },
            load(store, Mailbox::News, LATEST_NEWS),
        );
    }
    (emails, rows)
}

fn mailbox_rows(store: &Store, mailbox: Mailbox) -> (Vec<EmailSummary>, Vec<Row>) {
    let emails = load(store, mailbox, LIMIT);
    let rows = if emails.is_empty() {
        let detail = match mailbox {
            Mailbox::News => "Press N on a message to send its sender's mail here.",
            Mailbox::Junk => "No spam. S on a message moves it here.",
            Mailbox::Drafts => "Messages you start writing are kept here until you send them.",
            Mailbox::Sent => "Nothing sent yet. ⌘N writes a new message.",
            _ => "Nothing here.",
        };
        vec![Row::Empty {
            headline: format!("{} is empty", mailbox.name()).into(),
            detail: detail.into(),
        }]
    } else {
        (0..emails.len()).map(Row::Email).collect()
    };
    let mut rows = rows;
    if mailbox == Mailbox::Junk && !emails.is_empty() {
        rows.insert(
            0,
            Row::Header {
                title: format!("Spam · {}", emails.len()).into(),
                detail: Some(
                    "Check the sender's address before trusting a message. C copies it, \
                     S moves a message back to the inbox."
                        .into(),
                ),
                power_through: false,
            },
        );
    }
    (emails, rows)
}

fn search_rows(store: &Store, query: &str) -> (Vec<EmailSummary>, Vec<Row>) {
    if query.trim().is_empty() {
        return (
            Vec::new(),
            vec![Row::Empty {
                headline: "Search all mail".into(),
                detail: "Subjects, senders, recipients and text; the best matches first.".into(),
            }],
        );
    }
    let emails = store.search(query, SEARCH_LIMIT).unwrap_or_else(|error| {
        eprintln!("failed to search for {query:?}: {error:#}");
        Vec::new()
    });
    let rows = if emails.is_empty() {
        vec![Row::Empty {
            headline: format!("Nothing matches “{}”", query.trim()).into(),
            detail: "Search looks for words starting with what you type.".into(),
        }]
    } else {
        let count = emails.len();
        let title = if count == 1 {
            "1 message".to_string()
        } else {
            format!("{count} messages")
        };
        std::iter::once(Row::Header {
            title: title.into(),
            detail: Some("Best matches first".into()),
            power_through: false,
        })
        .chain((0..count).map(Row::Email))
        .collect()
    };
    (emails, rows)
}

impl Focusable for MailList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MailList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("MailList")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::open_selected))
            // A click in the list gives it the keyboard.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .size_full()
            .font_family(theme::SANS)
            .text_color(theme(cx).text)
            .child(
                list(
                    self.list_state.clone(),
                    cx.processor(|this, index, window, cx| this.render_row(index, window, cx)),
                )
                .size_full()
                .pb(px(48.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn inbox_sections_and_the_news_once_nothing_is_new() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let (emails, rows) = inbox(&store);
        let titles: Vec<String> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Header { title, .. } => Some(title.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, ["New senders · 2", "New · 5", "Seen"]);
        assert!(emails.iter().take(2).all(|email| !email.sender_approved));

        for email in &emails {
            let state = store.email_state(email.id).unwrap().unwrap();
            store
                .set_email_state(email.id, crate::store::EmailState { seen: true, ..state })
                .unwrap();
        }
        let (emails, rows) = inbox(&store);
        assert!(matches!(rows.last(), Some(Row::Email(_))));
        assert!(rows.iter().any(|row| matches!(
            row,
            Row::Header { title, .. } if title.as_ref() == "Latest news"
        )));
        assert_eq!(emails.last().unwrap().mailbox, Mailbox::News);
    }
}

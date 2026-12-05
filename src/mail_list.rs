//! A mailbox's messages, or search results. j/k (or ↓/↑) move a selection, Return opens it;
//! h/l jump to the previous or next section (the inbox's, or the archive's dates). The message
//! selected has a dot beside it; mail already read is dimmer.
//!
//! The inbox is the home page: everything in it, read or not, from approved senders first, then
//! from new senders (not approved yet). Archiving takes a message out. At inbox zero, the latest
//! news shows instead.
//!
//! The other mailboxes load a page at a time as they scroll. The archive is divided by date:
//! Today, Yesterday, Last week, October 2025.

use chrono::{DateTime, Local};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ListAlignment, ListState, MouseButton, Pixels, SharedString, Window, actions, div,
    list, point, prelude::*, px, size,
};

use crate::address;
use crate::debug_log as log;
use crate::format;
use crate::store::{EmailSummary, Mailbox, Store};
use crate::theme::{self, theme};
use crate::ui::{self, icon};

actions!(
    mail_list,
    [SelectNext, SelectPrevious, SelectNextSection, SelectPreviousSection, OpenSelected]
);

pub fn bind_keys(cx: &mut App) {
    let context = Some("MailList");
    cx.bind_keys([
        KeyBinding::new("j", SelectNext, context),
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("k", SelectPrevious, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("l", SelectNextSection, context),
        KeyBinding::new("h", SelectPreviousSection, context),
        KeyBinding::new("enter", OpenSelected, context),
    ]);
}

/// Width of the reading column.
pub const COLUMN_WIDTH: f32 = 780.;
/// Room on each side of the column.
const ROW_INSET: f32 = 40.;
/// How far a row reaches past the column on each side: room for the dot that marks the
/// selected message, and where a row folds up from when it's archived.
const CARD_BLEED: f32 = 16.;
/// The inbox is listed whole (it's divided into sections); more than anyone keeps there.
const INBOX_LIMIT: usize = 2000;
/// The other mailboxes load this many at a time, the next page as the list nears its end.
const PAGE: usize = 100;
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

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Header {
        title: SharedString,
        detail: Option<SharedString>,
        /// The new mail's header has a button to power through it.
        power_through: bool,
    },
    /// A date over the archive's messages from then: Today, Last week, October 2025.
    Divider(SharedString),
    Email(usize),
    Empty {
        headline: SharedString,
        detail: SharedString,
    },
    /// The end of what's loaded, with more to come: showing it loads the next page.
    More,
}

pub struct MailList {
    mode: ListMode,
    /// In the order they show, which is the order j and k go.
    emails: Vec<EmailSummary>,
    rows: Vec<Row>,
    /// A paged mailbox has more than what's loaded.
    has_more: bool,
    /// The next page is on its way.
    loading_more: bool,
    selected: Option<i64>,
    list_state: ListState,
    focus_handle: FocusHandle,
    /// A message an undone action is flying back to: its row is hidden until it lands.
    pub landing: crate::flight::Landing,
}

impl EventEmitter<MailListEvent> for MailList {}

impl MailList {
    pub fn new(mode: ListMode, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            mode,
            emails: Vec::new(),
            rows: Vec::new(),
            has_more: false,
            loading_more: false,
            selected: None,
            list_state: ListState::new(0, ListAlignment::Top, px(1000.)),
            focus_handle: cx.focus_handle(),
            landing: Default::default(),
        };
        this.reload(cx);
        this
    }

    pub fn set_mode(&mut self, mode: ListMode, cx: &mut Context<Self>) {
        if mode != self.mode {
            self.mode = mode;
            self.selected = None;
            self.emails.clear();
            self.reload(cx);
            self.list_state.scroll_to_reveal_item(0);
        }
    }

    pub fn selected(&self) -> Option<i64> {
        self.selected
            .filter(|id| self.emails.iter().any(|email| email.id == *id))
    }

    /// Reads the list again (as many pages as were loaded), keeping the scroll position, and the
    /// selection on the same message, or on the one that took its place if it's gone (archived,
    /// say).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let selected_index = self.selected_index();
        let scroll_top = self.list_state.logical_scroll_top();
        let store = cx.global::<Store>();
        let (emails, rows, has_more) = match &self.mode {
            ListMode::Mailbox(Mailbox::Inbox) => {
                let (emails, rows) = inbox(store);
                (emails, rows, false)
            }
            ListMode::Mailbox(mailbox) => {
                let limit = self.emails.len().max(PAGE);
                let emails = load(store, *mailbox, None, limit);
                let has_more = emails.len() == limit;
                let rows = mailbox_rows(store, *mailbox, &emails, has_more, Local::now());
                (emails, rows, has_more)
            }
            ListMode::Search(query) => {
                let (emails, rows) = search_rows(store, query);
                (emails, rows, false)
            }
        };
        self.emails = emails;
        self.rows = rows;
        self.has_more = has_more;
        self.list_state.reset(self.rows.len());
        self.list_state.scroll_to(scroll_top);
        self.log_loaded();
        // Something is always selected, for the keyboard: the first message to start with.
        if self.selected().is_none() && !self.emails.is_empty() {
            let index = selected_index.unwrap_or(0).min(self.emails.len() - 1);
            self.set_selected(self.emails[index].id);
        }
        cx.notify();
    }

    fn log_loaded(&self) {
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
    }

    /// The next page of a paged mailbox, added below what's there.
    fn load_more(&mut self, cx: &mut Context<Self>) {
        self.loading_more = false;
        let ListMode::Mailbox(mailbox) = self.mode else {
            return;
        };
        if !self.has_more || mailbox == Mailbox::Inbox {
            return;
        }
        let store = cx.global::<Store>();
        let more = load(store, mailbox, self.emails.last(), PAGE);
        self.has_more = more.len() == PAGE;
        self.emails.extend(more);
        let rows = mailbox_rows(store, mailbox, &self.emails, self.has_more, Local::now());
        // The rows so far stay as they are, but for the end, which moves down.
        let kept = self
            .rows
            .iter()
            .zip(&rows)
            .take_while(|(old, new)| old == new)
            .count();
        let old_len = self.rows.len();
        self.rows = rows;
        self.list_state.splice(kept..old_len, self.rows.len() - kept);
        self.log_loaded();
        cx.notify();
    }

    /// Loads the next page when `index` is the last message loaded, so j and k go on past it.
    fn load_more_after(&mut self, index: usize, cx: &mut Context<Self>) {
        if index + 1 >= self.emails.len() && self.has_more {
            self.load_more(cx);
        }
    }

    /// Where the message's row is on screen, in the window: where an animation of it starts.
    pub fn row_bounds(&self, id: i64) -> Option<Bounds<Pixels>> {
        let index = self.emails.iter().position(|email| email.id == id)?;
        let row = self.list_state.bounds_for_item(self.row_of(index)?)?;
        // The row's card: the column in the middle, and a little past it (see `render_email`).
        let width = (row.size.width - px(2. * ROW_INSET)).min(px(COLUMN_WIDTH)) + px(2. * CARD_BLEED);
        let card = Bounds::new(
            point(row.center().x - width / 2., row.origin.y),
            size(width, row.size.height),
        );
        let visible = card.intersect(&self.list_state.viewport_bounds());
        (visible.size.height > px(0.)).then_some(visible)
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
        if let Some(index) = self.selected_index() {
            self.load_more_after(index, cx);
        }
        self.select_index(next.min(self.emails.len().saturating_sub(1)), cx);
    }

    /// The message after (or before) `id`, loading the next page if it's the last one loaded.
    pub fn neighbor_loading(&mut self, id: i64, forward: bool, cx: &mut Context<Self>) -> Option<i64> {
        if forward && let Some(index) = self.emails.iter().position(|email| email.id == id) {
            self.load_more_after(index, cx);
        }
        self.neighbor(id, forward)
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .selected_index()
            .map_or(0, |index| index.saturating_sub(1));
        self.select_index(previous, cx);
    }

    /// l: the first message of the next section, loading pages until there's one (the archive's
    /// month may go on past the page).
    fn select_next_section(&mut self, _: &SelectNextSection, _: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected_index() else {
            return;
        };
        loop {
            if let Some(next) = section_neighbor(&section_starts(&self.rows), index, true) {
                return self.select_index(next, cx);
            }
            if !self.has_more {
                return;
            }
            self.load_more(cx);
        }
    }

    /// h: the first message of the section before.
    fn select_previous_section(
        &mut self,
        _: &SelectPreviousSection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.selected_index() else {
            return;
        };
        if let Some(previous) = section_neighbor(&section_starts(&self.rows), index, false) {
            self.select_index(previous, cx);
        }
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
            Row::Divider(title) => render_divider(index, title.clone(), cx),
            Row::Email(email) => self.render_email(*email, window, cx),
            Row::Empty { headline, detail } => render_empty(headline.clone(), detail.clone(), cx),
            Row::More => {
                // Shown (or about to be: the list draws ahead of the scroll): load the next page.
                if !self.loading_more {
                    self.loading_more = true;
                    cx.spawn(async move |this, cx| {
                        this.update(cx, |this, cx| this.load_more(cx)).ok();
                    })
                    .detach();
                }
                render_more(cx)
            }
        };
        let landing = match self.rows[index] {
            Row::Email(email) => self.landing.get() == Some(self.emails[email].id),
            _ => false,
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(ROW_INSET))
            .when(landing, |this| this.opacity(0.))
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
            .pt(px(if index == 0 { ui::PAGE_TOP } else { 34. }))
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
        let outgoing = email.is_outgoing();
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
        // Mail already read is dimmer. What you sent or are writing has nothing to read.
        let read = email.seen && !outgoing;
        let (subject_color, preview_color) = if read {
            (theme.read_text, theme.read_secondary_text)
        } else {
            (theme.text, theme.secondary_text)
        };
        let group: SharedString = format!("email-{id}").into();

        div()
            .id(("email", id as u64))
            .group(group.clone())
            .relative()
            .flex()
            .gap(px(10.))
            .mx(px(-CARD_BLEED))
            .px(px(CARD_BLEED))
            .py(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.set_selected(id);
                if event.modifiers().platform {
                    cx.emit(MailListEvent::OpenInWindow(id));
                } else {
                    cx.emit(MailListEvent::Open(id));
                }
            }))
            // The dot marks the message selected, level with the subject; under the mouse, a
            // faint one.
            .child(
                div().flex_none().w(px(10.)).pt(px(8.)).child(
                    div()
                        .size(px(9.))
                        .rounded_full()
                        .when(selected, |this| this.bg(theme.accent))
                        .when(!selected, |this| {
                            this.group_hover(group, |style| style.bg(theme.border))
                        }),
                ),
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
                                    .text_size(px(17.))
                                    .line_height(px(25.))
                                    .text_color(subject_color)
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
                                    .text_size(px(14.))
                                    .text_color(preview_color)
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
                                        .text_color(preview_color)
                                        .child(icon("icons/paperclip.svg", 13., theme.icon))
                                        .when(email.attachments > 1, |this| {
                                            this.child(email.attachments.to_string())
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(13.))
                                    .text_color(preview_color)
                                    .child(format::list_time(email.received_at, Local::now())),
                            ),
                    )
                    .when(!preview.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(16.))
                                .line_height(px(23.))
                                .text_color(preview_color)
                                .truncate()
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

/// A date heading in the archive, with a line to the right.
fn render_divider(index: usize, title: SharedString, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(if index == 0 { ui::PAGE_TOP } else { 26. }))
        .pb(px(4.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.secondary_text)
                .child(title),
        )
        .child(div().flex_1().h(px(1.)).bg(theme.separator))
        .into_any_element()
}

fn render_more(cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .py(px(16.))
        .flex()
        .justify_center()
        .text_size(px(13.))
        .text_color(theme.placeholder)
        .child("Loading more…")
        .into_any_element()
}

/// Where each section starts: the first message (its index in the list's messages) under each
/// header or date heading.
fn section_starts(rows: &[Row]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut new_section = true;
    for row in rows {
        match row {
            Row::Header { .. } | Row::Divider(_) | Row::Empty { .. } => new_section = true,
            Row::Email(index) => {
                if new_section {
                    starts.push(*index);
                }
                new_section = false;
            }
            Row::More => {}
        }
    }
    starts
}

/// The first message of the section after (or before) the one the message at `index` is in.
/// Before the first section is the first section's start.
fn section_neighbor(starts: &[usize], index: usize, forward: bool) -> Option<usize> {
    let current = starts.iter().rposition(|&start| start <= index)?;
    if forward {
        starts.get(current + 1).copied()
    } else {
        Some(starts[current.saturating_sub(1)])
    }
}

/// A page of a mailbox's messages, after `after` (the last one loaded).
fn load(
    store: &Store,
    mailbox: Mailbox,
    after: Option<&EmailSummary>,
    limit: usize,
) -> Vec<EmailSummary> {
    store
        .emails_after(mailbox, after, limit)
        .unwrap_or_else(|error| {
            eprintln!("failed to load {}: {error:#}", mailbox.code());
            Vec::new()
        })
}

/// The inbox, the home page: new mail from approved senders, then everything from new senders
/// (read or not: they're waiting to be approved or marked as spam). Read mail from approved
/// senders isn't listed. Once nothing is new, the latest news.
fn inbox(store: &Store) -> (Vec<EmailSummary>, Vec<Row>) {
    // Everything in the inbox stays listed, read or not, until it's archived (or moved): the
    // way to inbox zero is archiving.
    let all = load(store, Mailbox::Inbox, None, INBOX_LIMIT);
    let anything_new = all.iter().any(|email| !email.seen);
    let (new_senders, approved): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|email| !email.sender_approved);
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
    // Power through sits on the first section, while there's something new.
    let approved_first = !approved.is_empty();
    let approved_count = approved.len();
    section(
        &mut emails,
        &mut rows,
        Row::Header {
            title: format!("From approved senders · {approved_count}").into(),
            detail: None,
            power_through: anything_new,
        },
        approved,
    );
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
            power_through: anything_new && !approved_first,
        },
        new_senders,
    );
    if emails.is_empty() {
        rows.push(Row::Empty {
            headline: "Inbox zero".into(),
            detail: "Everything's archived. Here's the latest news.".into(),
        });
        section(
            &mut emails,
            &mut rows,
            Row::Header {
                title: "Latest news".into(),
                detail: None,
                power_through: false,
            },
            load(store, Mailbox::News, None, LATEST_NEWS),
        );
    }
    (emails, rows)
}

/// The rows of a mailbox other than the inbox: its messages (the archive's under date
/// headings), and the end of what's loaded when there's more.
fn mailbox_rows(
    store: &Store,
    mailbox: Mailbox,
    emails: &[EmailSummary],
    has_more: bool,
    now: DateTime<Local>,
) -> Vec<Row> {
    if emails.is_empty() {
        let detail = match mailbox {
            Mailbox::News => "Press N on a message to send its sender's mail here.",
            Mailbox::Junk => "No spam. S on a message moves it here.",
            Mailbox::Trash => "D on a message, or ⇧⌘⌫ on a draft, moves it here.",
            Mailbox::Drafts => "Messages you start writing are kept here until you send them.",
            Mailbox::Sent => "Nothing sent yet. ⌘N writes a new message.",
            _ => "Nothing here.",
        };
        return vec![Row::Empty {
            headline: format!("{} is empty", mailbox.name()).into(),
            detail: detail.into(),
        }];
    }
    let mut rows = Vec::new();
    let total = || store.count(mailbox).unwrap_or(emails.len());
    match mailbox {
        Mailbox::Junk => rows.push(Row::Header {
            title: format!("Spam · {}", total()).into(),
            detail: Some(
                "Check the sender's address before trusting a message. C copies it, \
                 S moves a message back to the inbox."
                    .into(),
            ),
            power_through: false,
        }),
        Mailbox::Trash => rows.push(Row::Header {
            title: format!("Trash · {}", total()).into(),
            detail: Some(
                "Deleted messages and discarded drafts. D puts one back where it was.".into(),
            ),
            power_through: false,
        }),
        _ => {}
    }
    let mut heading: Option<String> = None;
    for (index, email) in emails.iter().enumerate() {
        if mailbox == Mailbox::Archive {
            let this = format::date_heading(email.received_at, now);
            if heading.as_ref() != Some(&this) {
                rows.push(Row::Divider(this.clone().into()));
                heading = Some(this);
            }
        }
        rows.push(Row::Email(index));
    }
    if has_more {
        rows.push(Row::More);
    }
    rows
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
            .on_action(cx.listener(Self::select_next_section))
            .on_action(cx.listener(Self::select_previous_section))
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
    fn inbox_lists_approved_senders_then_new_senders_read_or_not_and_the_news_at_inbox_zero() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let titles = |rows: &[Row]| -> Vec<String> {
            rows.iter()
                .filter_map(|row| match row {
                    Row::Header { title, .. } => Some(title.to_string()),
                    _ => None,
                })
                .collect()
        };
        let (emails, rows) = inbox(&store);
        let in_inbox = store.count(Mailbox::Inbox).unwrap();
        assert_eq!(emails.len(), in_inbox);
        let approved = emails.iter().filter(|email| email.sender_approved).count();
        assert_eq!(
            titles(&rows),
            [
                format!("From approved senders · {approved}"),
                format!("New senders · {}", in_inbox - approved)
            ]
        );
        assert!(emails.iter().any(|email| email.seen), "read mail is listed too");
        assert!(matches!(rows[0], Row::Header { power_through: true, .. }));

        // Reading everything leaves it all where it was, without Power through.
        for email in &emails {
            let state = store.email_state(email.id).unwrap().unwrap();
            store
                .set_email_state(email.id, crate::store::EmailState { seen: true, ..state })
                .unwrap();
        }
        let (read, rows) = inbox(&store);
        assert_eq!(
            read.iter().map(|email| email.id).collect::<Vec<_>>(),
            emails.iter().map(|email| email.id).collect::<Vec<_>>()
        );
        assert!(matches!(rows[0], Row::Header { power_through: false, .. }));

        // Archiving everything is inbox zero, with the latest news under it.
        for email in &emails {
            let state = store.email_state(email.id).unwrap().unwrap();
            store
                .set_email_state(
                    email.id,
                    crate::store::EmailState { mailbox: Mailbox::Archive, ..state },
                )
                .unwrap();
        }
        let (news, rows) = inbox(&store);
        assert!(matches!(&rows[0], Row::Empty { headline, .. } if headline.as_ref() == "Inbox zero"));
        assert_eq!(titles(&rows), ["Latest news"]);
        assert!(!news.is_empty() && news.iter().all(|email| email.mailbox == Mailbox::News));
    }

    #[test]
    fn h_and_l_go_from_section_to_section() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let (emails, rows) = inbox(&store);
        let starts = section_starts(&rows);
        let approved = emails.iter().filter(|email| email.sender_approved).count();
        // The approved senders' mail, then the new senders'.
        assert_eq!(starts, [0, approved]);
        assert_eq!(section_neighbor(&starts, 0, true), Some(approved));
        assert_eq!(section_neighbor(&starts, 3, true), Some(approved));
        assert_eq!(section_neighbor(&starts, approved + 1, true), None);
        assert_eq!(section_neighbor(&starts, approved + 1, false), Some(0));
        assert_eq!(section_neighbor(&starts, 2, false), Some(0));

        // The archive's dates are sections too; a heading on the next page doesn't repeat.
        let archive = load(&store, Mailbox::Archive, None, PAGE);
        let rows = mailbox_rows(&store, Mailbox::Archive, &archive, true, Local::now());
        let dividers = rows.iter().filter(|row| matches!(row, Row::Divider(_))).count();
        assert_eq!(section_starts(&rows).len(), dividers);
        // Without headings (Sent), one section: nowhere to jump.
        let sent = load(&store, Mailbox::Sent, None, PAGE);
        let rows = mailbox_rows(&store, Mailbox::Sent, &sent, false, Local::now());
        assert_eq!(section_starts(&rows), [0]);
        assert_eq!(section_neighbor(&[0], 1, true), None);
    }

    #[test]
    fn the_archive_pages_under_date_headings() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let now = Local::now();
        let first = load(&store, Mailbox::Archive, None, PAGE);
        assert_eq!(first.len(), PAGE);
        let rows = mailbox_rows(&store, Mailbox::Archive, &first, true, now);
        assert!(matches!(rows.first(), Some(Row::Divider(_))));
        assert_eq!(rows.last(), Some(&Row::More));
        let dividers = |rows: &[Row]| -> Vec<String> {
            rows.iter()
                .filter_map(|row| match row {
                    Row::Divider(title) => Some(title.to_string()),
                    _ => None,
                })
                .collect()
        };
        let headings = dividers(&rows);
        let unique: std::collections::HashSet<_> = headings.iter().collect();
        assert_eq!(unique.len(), headings.len(), "each date heading once: {headings:?}");

        // The next page continues below: the rows so far stay, but for the end.
        let mut all = first.clone();
        all.extend(load(&store, Mailbox::Archive, first.last(), PAGE));
        let more = mailbox_rows(&store, Mailbox::Archive, &all, true, now);
        assert_eq!(more[..rows.len() - 1], rows[..rows.len() - 1]);
        assert_eq!(all.iter().map(|email| email.id).collect::<std::collections::HashSet<_>>().len(), 2 * PAGE);
        // The sample goes back more than a year, so a heading names last year.
        let last_year = (now.date_naive() - chrono::Days::new(366)).format("%Y").to_string();
        let mut everything = all;
        while let page = load(&store, Mailbox::Archive, everything.last(), PAGE)
            && !page.is_empty()
        {
            everything.extend(page);
        }
        let rows = mailbox_rows(&store, Mailbox::Archive, &everything, false, now);
        assert_ne!(rows.last(), Some(&Row::More));
        assert!(dividers(&rows).iter().any(|title| title.ends_with(&last_year)));
    }
}

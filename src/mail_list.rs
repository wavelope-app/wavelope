//! A mailbox's messages, or search results. j/k (or ↓/↑) move a selection, and so does the
//! mouse moving over a message; Return opens it;
//! h/l jump to the previous or next section (the inbox's, or the archive's dates), g/G to the
//! first and the last message. Each message is on a sheet of paper, as it is open, with square
//! corners. The one selected is lifted: a little bigger in place, with a bigger shadow, over
//! the sheets around it, which stay where they are; it rises and the one before settles back
//! as the selection moves. Mail already read is dimmer. A message in a thread shows how many it
//! has on a little stack of two cards.
//!
//! The inbox is the home page: everything in it, read or not, from approved senders first, then
//! under "New senders" the mail from senders not approved yet. Archiving takes a message out.
//! At inbox zero, the latest news shows instead. While there's something new, a button beside
//! the list powers through it.
//!
//! The other mailboxes load a page at a time as they scroll, under headings by date: Today,
//! Yesterday, Last week, October 2025.
//!
//! The column is as wide as a message's sheet (`layout::Layout`), with room on its right for
//! the buttons, as beside a message.

use std::time::Instant;

use chrono::{DateTime, Local};
use gpui::{
    AnyElement, App, Background, Bounds, ClickEvent, ColorSpace, Context, EventEmitter,
    FocusHandle, Focusable, KeyBinding, ListAlignment, ListState, MouseButton, PathBuilder, Pixels,
    Point, SharedString, Window, actions, canvas, div, linear_color_stop, linear_gradient, list,
    point, prelude::*, px, size,
};

use crate::address;
use crate::debug_log as log;
use crate::format;
use crate::layout::{self, Layout};
use crate::lift::Lifts;
use crate::store::{EmailSummary, Mailbox, Store};
use crate::theme::{self, Theme, theme};
use crate::ui::{self, Tooltip, icon};

actions!(
    mail_list,
    [
        SelectNext,
        SelectPrevious,
        SelectNextSection,
        SelectPreviousSection,
        SelectFirst,
        SelectLast,
        OpenSelected
    ]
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
        KeyBinding::new("g", SelectFirst, context),
        KeyBinding::new("shift-g", SelectLast, context),
        KeyBinding::new("enter", OpenSelected, context),
    ]);
}

/// The widest the reading column gets.
pub const COLUMN_WIDTH: f32 = layout::SHEET_WIDTH;
/// A heading over a section: bigger than the subjects under it, room above it, and in line
/// with the text on the sheets.
const HEADING_SIZE: f32 = 26.;
const HEADING_GAP: f32 = 26.;
const HEADING_BOTTOM: f32 = 12.;
/// A message's subject and the start of its text.
const SUBJECT_SIZE: f32 = 19.;
const SUBJECT_LINE_HEIGHT: f32 = 27.;
const PREVIEW_SIZE: f32 = 17.;
const PREVIEW_LINE_HEIGHT: f32 = 25.;
const LINE_GAP: f32 = 2.;
/// A message's sheet, as wide as the column: the room inside it, around the text, and between
/// one sheet and the next.
const SHEET_PADDING_X: f32 = 28.;
const SHEET_PADDING_Y: f32 = 16.;
const SHEET_GAP: f32 = 8.;
/// The selected message's sheet, lifted: this much bigger, all of it, about its middle.
const LIFTED_SCALE: f32 = 1.03;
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
    /// A heading over a section: "New senders", or a date over the messages from then: Today,
    /// Last week, October 2025.
    Heading(SharedString),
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
    /// The inbox has new mail to power through: the button beside the list shows.
    anything_new: bool,
    /// How wide the column was drawn last.
    column_width: f32,
    selected: Option<i64>,
    list_state: ListState,
    focus_handle: FocusHandle,
    /// A message an undone action is flying back to: its row is hidden until it lands.
    pub landing: crate::flight::Landing,
    /// The message under the mouse (which selected it as it moved over it).
    hovered: Option<i64>,
    /// The selected message's sheet is lifted, while the list has the keyboard; otherwise the
    /// one under the mouse.
    lifts: Lifts,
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
            anything_new: false,
            column_width: COLUMN_WIDTH,
            selected: None,
            list_state: ListState::new(0, ListAlignment::Top, px(1000.)),
            focus_handle: cx.focus_handle(),
            landing: Default::default(),
            hovered: None,
            lifts: Lifts::default(),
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
    /// The drafts' list: the one a draft being written changes.
    pub fn shows_drafts(&self) -> bool {
        self.mode == ListMode::Mailbox(Mailbox::Drafts)
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let selected_index = self.selected_index();
        let scroll_top = self.list_state.logical_scroll_top();
        let store = cx.global::<Store>();
        self.anything_new = false;
        let (emails, rows, has_more) = match &self.mode {
            ListMode::Mailbox(Mailbox::Inbox) => {
                let inbox = inbox(store);
                self.anything_new = inbox.anything_new;
                (inbox.emails, inbox.rows, false)
            }
            ListMode::Mailbox(mailbox) => {
                let limit = self.emails.len().max(PAGE);
                let emails = load(store, *mailbox, None, limit);
                let has_more = emails.len() == limit;
                let rows = mailbox_rows(*mailbox, &emails, has_more, Local::now());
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
        let rows = mailbox_rows(mailbox, &self.emails, self.has_more, Local::now());
        // The rows so far stay as they are, but for the end, which moves down.
        let kept = self
            .rows
            .iter()
            .zip(&rows)
            .take_while(|(old, new)| old == new)
            .count();
        let old_len = self.rows.len();
        self.rows = rows;
        self.list_state
            .splice(kept..old_len, self.rows.len() - kept);
        self.log_loaded();
        cx.notify();
    }

    /// The rest of a paged mailbox, all of it: G goes to its very last message.
    fn load_rest(&mut self, cx: &mut Context<Self>) {
        let ListMode::Mailbox(mailbox) = self.mode else {
            return;
        };
        if !self.has_more || mailbox == Mailbox::Inbox {
            return;
        }
        let store = cx.global::<Store>();
        let rest = load(store, mailbox, self.emails.last(), usize::MAX >> 1);
        self.has_more = false;
        self.loading_more = false;
        self.emails.extend(rest);
        self.rows = mailbox_rows(mailbox, &self.emails, false, Local::now());
        self.list_state.reset(self.rows.len());
        self.log_loaded();
        cx.notify();
    }

    /// Loads the next page when `index` is the last message loaded, so j and k go on past it.
    fn load_more_after(&mut self, index: usize, cx: &mut Context<Self>) {
        if index + 1 >= self.emails.len() && self.has_more {
            self.load_more(cx);
        }
    }

    /// Where the message's sheet is on screen, in the window, as big as it's drawn (lifted, if
    /// it's selected): where an animation of it starts.
    pub fn row_bounds(&self, id: i64) -> Option<Bounds<Pixels>> {
        let index = self.emails.iter().position(|email| email.id == id)?;
        let row = self.list_state.bounds_for_item(self.row_of(index)?)?;
        // The sheet is the column in the middle, at the top of its row (see `render_email`).
        let scale = lift_scale(self.lift_of(id, Instant::now()));
        let (width, height) = (px(self.column_width * scale), px(SHEET_HEIGHT * scale));
        let middle = point(row.center().x, row.origin.y + px(SHEET_HEIGHT / 2.));
        let sheet = Bounds::new(
            point(middle.x - width / 2., middle.y - height / 2.),
            size(width, height),
        );
        let visible = sheet.intersect(&self.list_state.viewport_bounds());
        (visible.size.height > px(0.)).then_some(visible)
    }

    /// How high a message's sheet is lifted now: 0 lying with the others, 1 selected.
    fn lift_of(&self, id: i64, now: Instant) -> f32 {
        self.lifts.of(id, now)
    }

    /// Lifts the selected message's sheet (or without the keyboard, the one under the mouse),
    /// and lets the one lifted before settle back, when the selection moves, or the list gets or
    /// loses the keyboard. With Reduce Motion, at once.
    fn update_lift(&mut self, window: &mut Window, cx: &App) {
        let lifted = if self.focus_handle.is_focused(window) {
            self.selected()
        } else {
            self.hovered
                .filter(|id| self.emails.iter().any(|email| email.id == *id))
        };
        if self
            .lifts
            .update(lifted, Instant::now(), cx.reduce_motion())
        {
            window.request_animation_frame();
        }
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

    /// The mouse moved over a message's sheet: it's selected, and lifts, as with j and k (but
    /// the list stays where it is).
    fn hover(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.hovered == Some(id) && self.selected == Some(id) {
            return;
        }
        self.hovered = Some(id);
        self.set_selected(id);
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
    pub fn neighbor_loading(
        &mut self,
        id: i64,
        forward: bool,
        cx: &mut Context<Self>,
    ) -> Option<i64> {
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
    fn select_next_section(
        &mut self,
        _: &SelectNextSection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    /// g: the first message.
    fn select_first_action(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select_index(0, cx);
    }

    /// G: the last message, loading what's left of a paged mailbox.
    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.load_rest(cx);
        self.select_index(self.emails.len().saturating_sub(1), cx);
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected() {
            cx.emit(MailListEvent::Open(id));
        }
    }

    fn render_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let content = match &self.rows[index] {
            Row::Heading(title) => render_heading(index, title.clone(), cx),
            Row::Email(email) => self.render_email(*email, cx),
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
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(div().w(px(self.column_width)).child(content))
            .into_any_element()
    }

    /// Power through, beside the inbox on its right (where a message's buttons are), while
    /// there's something new.
    fn render_power_through(&self, layout: Layout, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.mode != ListMode::Mailbox(Mailbox::Inbox) || !self.anything_new {
            return None;
        }
        let theme = theme(cx);
        let button = ui::side_button("power-through", "Power through", "P", layout.labels, theme)
            .relative()
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MailListEvent::PowerThrough)))
            .when(!layout.labels, |this| {
                this.tooltip(|_, cx| Tooltip::view("Power through", Some("P"), cx))
            })
            // Where it is, for the e2e test to click.
            .child(
                canvas(
                    |bounds, _, _| {
                        layout::log_position("power through button".into(), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(layout::beside_column(
            layout,
            ui::PAGE_TOP,
            button.into_any_element(),
        ))
    }

    /// A message's sheet, at the top of its row, which is as tall as the sheet lying flat:
    /// lifted, it grows about its middle over what's around it, and nothing else moves.
    fn render_email(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let email = &self.emails[index];
        let id = email.id;
        let lift = self.lift_of(id, Instant::now());
        // Everything on the sheet grows with it, in proportion.
        let scale = lift_scale(lift);
        let z = |value: f32| px(value * scale);
        let outgoing = email.is_outgoing();
        let subject = if email.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            email.subject.clone()
        };
        let preview = email
            .preview
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let new_sender = !email.sender_approved && !outgoing;
        let searching = matches!(self.mode, ListMode::Search(_));
        // Read or not, every sheet's text is alike, bold and in full color: easier to read. What's
        // unread has its corner folded down. What you sent or are writing has nothing to read.
        let (subject_color, preview_color) = (theme.text, theme.secondary_text);
        let unread = !email.seen && !outgoing;
        // An envelope flying back to it: hidden until it lands.
        let landing = self.landing.get() == Some(id);
        let (width, height) = (self.column_width, SHEET_HEIGHT);

        let subject_line = div()
            .h(z(SUBJECT_LINE_HEIGHT))
            .flex()
            .items_center()
            .gap(z(8.))
            .min_w_0()
            .child(
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .truncate()
                    .text_size(z(SUBJECT_SIZE))
                    .line_height(z(SUBJECT_LINE_HEIGHT))
                    .text_color(subject_color)
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(subject),
            )
            .child(
                render_who(email, theme, scale)
                    .text_size(z(15.))
                    .line_height(z(SUBJECT_LINE_HEIGHT))
                    .text_color(preview_color),
            )
            .child(div().flex_1())
            .when(new_sender, |this| {
                this.child(ui::scaled_badge(
                    "New sender",
                    theme.new_sender,
                    theme.new_sender_background,
                    scale,
                ))
            })
            .when(searching, |this| {
                this.child(ui::scaled_badge(
                    email.mailbox.name(),
                    theme.secondary_text,
                    theme.hover,
                    scale,
                ))
            })
            // In a thread: how many messages it has.
            .when(email.thread_size > 1, |this| {
                this.child(thread_stack(email.thread_size, preview_color, scale, cx))
            })
            .when(email.attachments > 0, |this| {
                this.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(z(2.))
                        .text_size(z(12.))
                        .text_color(preview_color)
                        .child(icon("icons/paperclip.svg", 13. * scale, theme.icon))
                        .when(email.attachments > 1, |this| {
                            this.child(email.attachments.to_string())
                        }),
                )
            });
        // Every sheet has room for the start of the text, so they're all the same size.
        let preview_line = div()
            .h(z(PREVIEW_LINE_HEIGHT))
            .text_size(z(PREVIEW_SIZE))
            .line_height(z(PREVIEW_LINE_HEIGHT))
            .text_color(preview_color)
            .truncate()
            .child(preview);

        let sheet = div()
            .id(("email", id as u64))
            .absolute()
            .left(px(-width * (scale - 1.) / 2.))
            .top(px(-height * (scale - 1.) / 2.))
            .w(px(width * scale))
            .h(px(height * scale))
            .px(z(SHEET_PADDING_X))
            .py(z(SHEET_PADDING_Y))
            .flex()
            .flex_col()
            .gap(z(LINE_GAP))
            .bg(theme.sheet)
            .shadow(theme::card_shadow(theme, lift))
            .when(landing, |this| this.opacity(0.))
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |this, _, _, cx| this.hover(id, cx)))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if !hovered && this.hovered == Some(id) {
                    this.hovered = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.set_selected(id);
                if event.modifiers().platform {
                    cx.emit(MailListEvent::OpenInWindow(id));
                } else {
                    cx.emit(MailListEvent::Open(id));
                }
            }))
            .child(subject_line)
            .child(preview_line)
            .when(unread, |this| this.child(folded_corner(scale, theme)));
        div()
            .relative()
            .h(px(height))
            .mb(px(SHEET_GAP))
            // Lifted, it's drawn after the sheets below it, over their tops.
            .child(if lift > 0. {
                ui::on_top(sheet).into_any_element()
            } else {
                sheet.into_any_element()
            })
            .into_any_element()
    }
}

/// Who a message in a list is from, beside its subject: the sender's address; or, sent, whom
/// it's to: `To Jana · jana@example.sk and 2 more` (the dot faint, the address in the monospaced
/// font). At most `WHO_WIDTH` wide (`scale` times), the address cut short with an ellipsis
/// first (a name, only past `WHO_NAME_WIDTH`).
fn render_who(email: &EmailSummary, theme: &Theme, scale: f32) -> gpui::Div {
    let z = |value: f32| px(value * scale);
    let part = |text: String| div().flex_shrink(1.).min_w_0().truncate().child(text);
    let fixed = |text: String| div().flex_none().child(text);
    let name = |text: String| fixed(text).max_w(z(WHO_NAME_WIDTH)).truncate();
    let address = |text: String| part(text).font_family(theme::MONO);
    let who = div()
        .flex_shrink_0()
        .max_w(z(WHO_WIDTH))
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(z(5.));
    if !email.is_outgoing() {
        return who.child(address(email.from.email.clone()));
    }
    let recipients = address::parse_list(&email.to);
    let Some((first, rest)) = recipients.split_first() else {
        return who.child(fixed("No recipients".into()));
    };
    let name_text = first.name.trim();
    who.child(fixed("To".into()))
        .when(!name_text.is_empty(), |this| {
            this.child(name(name_text.to_string()))
                .child(ui::name_dot(theme))
        })
        .child(address(first.email.clone()))
        .when(!rest.is_empty(), |this| {
            this.child(fixed(format!("and {} more", rest.len())))
        })
}

/// Who a message in a list is from (or to), beside its subject: at most this wide, a name in it
/// at most `WHO_NAME_WIDTH`.
const WHO_WIDTH: f32 = 380.;
const WHO_NAME_WIDTH: f32 = 170.;

/// How much bigger a sheet is, lifted as high as `lift` (0 to 1).
fn lift_scale(lift: f32) -> f32 {
    1. + (LIFTED_SCALE - 1.) * lift
}

/// An unread message's sheet has its top right corner folded down over it, this far along each
/// edge (`scale` times, lifted), showing the paper's blue lining.
const FOLD: f32 = 20.;
/// The shadow the turned-down corner casts on the sheet, down and to the left: two layers of
/// `Theme::fold_shadow`, how far (`scale` times) and how dark.
const FOLD_SHADOW: [(f32, f32, f32); 2] = [(-0.5, 1., 0.6), (-1., 2., 0.3)];

/// The folded corner, over the sheet's top right corner: the corner cut away (painted in the
/// page's color), its shadow, and the corner turned down, its lining from light at the fold to
/// deep at the tip.
fn folded_corner(scale: f32, theme: &Theme) -> impl IntoElement {
    let (page, shadow) = (theme.background, theme.fold_shadow);
    let lining = linear_gradient(
        225.,
        linear_color_stop(theme.fold_lining_light, 0.),
        linear_color_stop(theme.fold_lining, 1.),
    )
    .color_space(ColorSpace::Oklab);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let fold = Fold::new(bounds);
            paint_triangle(fold.cut, page, window);
            for (x, y, alpha) in FOLD_SHADOW {
                let offset = point(px(x * scale), px(y * scale));
                let flap = fold.flap.map(|corner| corner + offset);
                paint_triangle(flap, shadow.opacity(alpha), window);
            }
            paint_triangle(fold.flap, lining, window);
        },
    )
    .absolute()
    .top_0()
    .right_0()
    .size(px(FOLD * scale))
}

/// A folded corner's two triangles, in its square (`bounds`), on either side of the fold, which
/// goes from the square's top left to its bottom right.
#[derive(Debug, PartialEq)]
struct Fold {
    /// What's folded away, above the fold: a pixel past the sheet's top and right edges, over
    /// the hairline of its shadow there.
    cut: [Point<Pixels>; 3],
    /// The corner turned down, below the fold: the cut mirrored in it.
    flap: [Point<Pixels>; 3],
}

impl Fold {
    fn new(bounds: Bounds<Pixels>) -> Self {
        let (left, top) = (bounds.left(), bounds.top());
        let (right, bottom) = (bounds.right(), bounds.bottom());
        let edge = px(1.);
        Self {
            cut: [
                point(left - edge, top - edge),
                point(right + edge, top - edge),
                point(right + edge, bottom + edge),
            ],
            flap: [point(left, top), point(left, bottom), point(right, bottom)],
        }
    }
}

fn paint_triangle(corners: [Point<Pixels>; 3], color: impl Into<Background>, window: &mut Window) {
    let mut path = PathBuilder::fill();
    path.move_to(corners[0]);
    path.line_to(corners[1]);
    path.line_to(corners[2]);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A message's sheet lying flat: the subject's line and the preview's, and the room around them.
const SHEET_HEIGHT: f32 =
    2. * SHEET_PADDING_Y + SUBJECT_LINE_HEIGHT + LINE_GAP + PREVIEW_LINE_HEIGHT;

/// How many messages a thread has, on a little stack of two cards: the count on the front one,
/// another peeking out from behind it, up and to the right ("there's more"). `scale` times as
/// big, on a lifted sheet.
fn thread_stack(count: usize, color: gpui::Hsla, scale: f32, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let z = |value: f32| px(value * scale);
    let offset = 3.;
    let card = || {
        div()
            .min_w(z(20.))
            .h(z(17.))
            .px(z(5.))
            .rounded(z(5.))
            .border_1()
            .border_color(color.opacity(0.55))
    };
    div()
        .flex_none()
        .relative()
        .mt(z(-offset))
        .pt(z(offset))
        .pr(z(offset))
        .child(
            // The one behind, as wide as the front one.
            card()
                .absolute()
                .top_0()
                .right_0()
                .bottom(z(offset))
                .left(z(offset)),
        )
        .child(
            card()
                .relative()
                .bg(theme.sheet)
                .flex()
                .items_center()
                .justify_center()
                .text_size(z(11.))
                .line_height(z(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color)
                .child(count.to_string()),
        )
        .into_any_element()
}

fn render_empty(headline: SharedString, detail: SharedString, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(50.))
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

/// A section's heading: "New senders", a date. Big enough not to need a line; it starts where
/// the text on the sheets does.
fn render_heading(index: usize, title: SharedString, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(if index == 0 { 0. } else { HEADING_GAP }))
        .pb(px(HEADING_BOTTOM))
        .px(px(SHEET_PADDING_X))
        .text_size(px(HEADING_SIZE))
        .line_height(px(34.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme.text)
        .child(title)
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
/// heading, and the first of all (the inbox's approved senders have no heading).
fn section_starts(rows: &[Row]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut new_section = true;
    for row in rows {
        match row {
            Row::Heading(_) | Row::Empty { .. } => new_section = true,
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

/// The inbox as the home page lists it.
struct Inbox {
    emails: Vec<EmailSummary>,
    rows: Vec<Row>,
    /// Something in it is unread: there's something to power through.
    anything_new: bool,
}

/// The inbox, the home page: everything in it from approved senders, read or not, then under
/// "New senders" everything from senders not approved yet (waiting to be approved or marked as
/// spam). Once it's empty, the latest news.
fn inbox(store: &Store) -> Inbox {
    // Everything in the inbox stays listed, read or not, until it's archived (or moved): the
    // way to inbox zero is archiving.
    let all = load(store, Mailbox::Inbox, None, INBOX_LIMIT);
    let anything_new = all.iter().any(|email| !email.seen);
    let (new_senders, approved): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|email| !email.sender_approved);
    let mut emails = Vec::new();
    let mut rows = Vec::new();
    let section = |emails: &mut Vec<EmailSummary>,
                   rows: &mut Vec<Row>,
                   heading: Option<&str>,
                   list: Vec<EmailSummary>| {
        if list.is_empty() {
            return;
        }
        rows.extend(heading.map(|heading| Row::Heading(heading.to_string().into())));
        for email in list {
            rows.push(Row::Email(emails.len()));
            emails.push(email);
        }
    };
    // The approved senders' mail is what the inbox is for: it needs no heading.
    section(&mut emails, &mut rows, None, approved);
    section(&mut emails, &mut rows, Some("New senders"), new_senders);
    if emails.is_empty() {
        rows.push(Row::Empty {
            headline: "Inbox zero".into(),
            detail: "Everything's archived. Here's the latest news.".into(),
        });
        let news = load(store, Mailbox::News, None, LATEST_NEWS);
        section(&mut emails, &mut rows, Some("Latest news"), news);
    }
    Inbox {
        emails,
        rows,
        anything_new,
    }
}

/// The rows of a mailbox other than the inbox: its messages under headings by date, and the
/// end of what's loaded when there's more.
fn mailbox_rows(
    mailbox: Mailbox,
    emails: &[EmailSummary],
    has_more: bool,
    now: DateTime<Local>,
) -> Vec<Row> {
    if emails.is_empty() {
        let detail = match mailbox {
            Mailbox::News => "Press ⇧N on a message to send its sender's mail here.",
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
    let mut heading: Option<String> = None;
    for (index, email) in emails.iter().enumerate() {
        let this = format::date_heading(email.received_at, now);
        if heading.as_ref() != Some(&this) {
            rows.push(Row::Heading(this.clone().into()));
            heading = Some(this);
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
        // Best matches first.
        std::iter::once(Row::Heading(title.into()))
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = Layout::for_window(window);
        self.column_width = layout.sheet_width;
        self.update_lift(window, cx);
        let power_through = self.render_power_through(layout, cx);
        div()
            .key_context("MailList")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next_section))
            .on_action(cx.listener(Self::select_previous_section))
            .on_action(cx.listener(Self::select_first_action))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::open_selected))
            // A click in the list gives it the keyboard.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
            )
            .relative()
            .size_full()
            .font_family(theme::SANS)
            .text_color(theme(cx).text)
            .child(
                list(
                    self.list_state.clone(),
                    cx.processor(|this, index, _, cx| this.render_row(index, cx)),
                )
                .size_full()
                .pt(px(ui::PAGE_TOP))
                .pb(px(48.)),
            )
            .children(power_through)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    fn headings(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Heading(title) => Some(title.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn inbox_lists_approved_senders_then_new_senders_read_or_not_and_the_news_at_inbox_zero() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let inbox_now = inbox(&store);
        let emails = inbox_now.emails;
        let in_inbox = store.count(Mailbox::Inbox).unwrap();
        assert_eq!(emails.len(), in_inbox);
        let approved = emails.iter().filter(|email| email.sender_approved).count();
        // The approved senders' mail starts the list, without a heading; then the new senders'.
        assert_eq!(inbox_now.rows[0], Row::Email(0));
        assert_eq!(inbox_now.rows[approved], Row::Heading("New senders".into()));
        assert_eq!(headings(&inbox_now.rows), ["New senders"]);
        assert!(emails[..approved].iter().all(|email| email.sender_approved));
        assert!(
            emails.iter().any(|email| email.seen),
            "read mail is listed too"
        );
        assert!(inbox_now.anything_new);

        // Reading everything leaves it all where it was, with nothing to power through.
        for email in &emails {
            let state = store.email_state(email.id).unwrap().unwrap();
            store
                .set_email_state(
                    email.id,
                    crate::store::EmailState {
                        seen: true,
                        ..state
                    },
                )
                .unwrap();
        }
        let read = inbox(&store);
        assert_eq!(
            read.emails.iter().map(|email| email.id).collect::<Vec<_>>(),
            emails.iter().map(|email| email.id).collect::<Vec<_>>()
        );
        assert!(!read.anything_new);

        // Archiving everything is inbox zero, with the latest news under it.
        for email in &emails {
            let state = store.email_state(email.id).unwrap().unwrap();
            store
                .set_email_state(
                    email.id,
                    crate::store::EmailState {
                        mailbox: Mailbox::Archive,
                        ..state
                    },
                )
                .unwrap();
        }
        let zero = inbox(&store);
        assert!(
            matches!(&zero.rows[0], Row::Empty { headline, .. } if headline.as_ref() == "Inbox zero")
        );
        assert_eq!(headings(&zero.rows), ["Latest news"]);
        assert!(
            !zero.emails.is_empty()
                && zero
                    .emails
                    .iter()
                    .all(|email| email.mailbox == Mailbox::News)
        );
    }

    #[test]
    fn a_lifted_sheet_is_bigger() {
        // Lifted, it's bigger; lying flat, as wide as the column (`lift.rs` tests the rising).
        assert_eq!(lift_scale(0.), 1.);
        assert_eq!(lift_scale(1.), LIFTED_SCALE);
    }

    #[test]
    fn a_folded_corner_turns_the_corner_down_over_the_sheet() {
        let bounds = Bounds::new(point(px(860.), px(40.)), size(px(FOLD), px(FOLD)));
        let fold = Fold::new(bounds);
        // Which side of the fold (top left to bottom right) a point is on: above it, negative.
        let side = |p: Point<Pixels>| (p.y - bounds.top()) - (p.x - bounds.left());
        assert!(fold.cut.iter().all(|&p| side(p) <= px(0.)));
        assert!(fold.flap.iter().all(|&p| side(p) >= px(0.)));
        // The flap is the sheet's corner mirrored in the fold: its tip is at the bottom left.
        let mirrored = |p: Point<Pixels>| {
            point(
                bounds.left() + (p.y - bounds.top()),
                bounds.top() + (p.x - bounds.left()),
            )
        };
        assert!(fold.flap.contains(&mirrored(bounds.top_right())));
        assert!(fold.flap.contains(&bounds.bottom_left()));
        // The cut reaches past the sheet's top and right edges.
        assert!(
            fold.cut
                .iter()
                .all(|p| p.y < bounds.top() || p.x > bounds.right())
        );
        assert!(
            fold.cut
                .iter()
                .any(|p| p.y < bounds.top() && p.x > bounds.right())
        );
    }

    #[test]
    fn h_and_l_go_from_section_to_section() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let Inbox { emails, rows, .. } = inbox(&store);
        let starts = section_starts(&rows);
        let approved = emails.iter().filter(|email| email.sender_approved).count();
        // The approved senders' mail, then the new senders'.
        assert_eq!(starts, [0, approved]);
        assert_eq!(section_neighbor(&starts, 0, true), Some(approved));
        assert_eq!(section_neighbor(&starts, 3, true), Some(approved));
        assert_eq!(section_neighbor(&starts, approved + 1, true), None);
        assert_eq!(section_neighbor(&starts, approved + 1, false), Some(0));
        assert_eq!(section_neighbor(&starts, 2, false), Some(0));

        // Every mailbox's dates are sections; a heading on the next page doesn't repeat.
        for mailbox in [
            Mailbox::Archive,
            Mailbox::Sent,
            Mailbox::News,
            Mailbox::Junk,
        ] {
            let emails = load(&store, mailbox, None, PAGE);
            let rows = mailbox_rows(mailbox, &emails, true, Local::now());
            assert!(matches!(rows[0], Row::Heading(_)), "{mailbox:?}");
            assert_eq!(
                section_starts(&rows).len(),
                headings(&rows).len(),
                "{mailbox:?}"
            );
        }
        // Search results are one section: nowhere to jump.
        let (_, rows) = search_rows(&store, "redesign");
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
        let rows = mailbox_rows(Mailbox::Archive, &first, true, now);
        assert!(matches!(rows.first(), Some(Row::Heading(_))));
        assert_eq!(rows.last(), Some(&Row::More));
        let dividers = headings;
        let headings = dividers(&rows);
        let unique: std::collections::HashSet<_> = headings.iter().collect();
        assert_eq!(
            unique.len(),
            headings.len(),
            "each date heading once: {headings:?}"
        );

        // The next page continues below: the rows so far stay, but for the end.
        let mut all = first.clone();
        all.extend(load(&store, Mailbox::Archive, first.last(), PAGE));
        let more = mailbox_rows(Mailbox::Archive, &all, true, now);
        assert_eq!(more[..rows.len() - 1], rows[..rows.len() - 1]);
        assert_eq!(
            all.iter()
                .map(|email| email.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            2 * PAGE
        );
        // The sample goes back more than a year, so a heading names last year.
        let last_year = (now.date_naive() - chrono::Days::new(366))
            .format("%Y")
            .to_string();
        let mut everything = all;
        while let page = load(&store, Mailbox::Archive, everything.last(), PAGE)
            && !page.is_empty()
        {
            everything.extend(page);
        }
        let rows = mailbox_rows(Mailbox::Archive, &everything, false, now);
        assert_ne!(rows.last(), Some(&Row::More));
        assert!(
            dividers(&rows)
                .iter()
                .any(|title| title.ends_with(&last_year))
        );
    }
}

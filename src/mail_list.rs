//! A mailbox's messages, or search results. j/k (or ↓/↑) move a selection, and so does the
//! mouse moving over a message; Return or Space opens it;
//! h/l jump to the previous or next section (the inbox's, or the archive's dates), g/G to the
//! first and the last message. ⌃D/⌃U glide half a page down or up (`half_page`), the selection
//! going as far, keeping its place on the page. Each message is on a sheet of paper, as it is
//! open, with square corners, all of them alike: the one selected has a gold dot beside its first
//! line, in the sheet's padding (`ui::selection_dot`). An unread message's sheet has its corner
//! folded down (`fold.rs`). On its first line, the subject, and after it how many messages its
//! thread has, on a little stack of two cards, and its attachments; on the second, who it's from
//! (their name, or their address without one), a faint chevron and the start of its text.
//!
//! The inbox is the home page, in three drawers (`root/drawers.rs`), each list headed by its
//! drawer's name, centered and underlined in its color (`underline.rs`, drawn in as the drawer
//! opens). Sort through: everything in the inbox, read or not, newest first; a sender not approved
//! yet is no different but for their name in purple, a question mark in a circle before it. Get
//! back to: what `d` put there, newest first. Archive: as the other mailboxes, by date. News's
//! drawers are the same: Read later as Get back to; the latest news and the news archive by date.
//! Empty, a drawer says so, and nothing more. The drawers are over every list (the Drafts' and
//! search results too): it leaves room at its bottom for them.
//!
//! The other mailboxes load a page at a time as they scroll, under headings by date: Today,
//! Yesterday, Last week, October 2025.
//!
//! The column is as wide as a message's sheet (`layout::Layout`), who wrote each in its margin.
//!
//! As in Vim (`marks.rs`): a count before j, k, g or G goes that far (`3j`, `5G` to the fifth);
//! `v` marks rows from the cursor as it moves, or as they're clicked, `v` again keeps them, another stretch can follow,
//! Escape unmarks them; a marked row's sheet is gold. What a key does to a message, it does to
//! every row marked, or to as many rows as its count from the cursor down (`targets`).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use chrono::{DateTime, Local};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ListAlignment, ListOffset, ListState, MouseButton, MouseMoveEvent, Pixels,
    ScrollEvent, SharedString, Window, actions, canvas, div, list, point, prelude::*, px, size,
};

use crate::LogErr;
use crate::address;
use crate::confirm::{self, About};
use crate::contact_card::{self, ContactCard};
use crate::debug_log as log;
use crate::empty;
use crate::flight::{self, Lift};
use crate::fold::{self, Corner};
use crate::format;
use crate::glide::{Glide, StillMouse};
use crate::keys::{HalfPageDown, HalfPageUp};
use crate::layout::{self, Layout};
use crate::list_scroll;
use crate::margin;
use crate::marks::{self, Marks};
use crate::shake;
use crate::spelling::Language;
use crate::store::{
    Contact, ContactId, EmailId, EmailSummary, Mailbox, Store, StoreContext as _, TRASH_DAYS,
    ThreadId,
};
use crate::theme::{self, Theme, UI_SCALE, theme, ui_px};
use crate::ui::{self, icon};
use crate::underline;

actions!(
    mail_list,
    [
        SelectNext,
        SelectPrevious,
        SelectNextSection,
        SelectPreviousSection,
        SelectFirst,
        SelectLast,
        OpenSelected,
        ToggleMarking,
        UnmarkSelected,
        Unmark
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
        KeyBinding::new("space", OpenSelected, context),
        // Half a page, gliding there, the selection going as far, as in Neovim.
        KeyBinding::new("ctrl-d", HalfPageDown, context),
        KeyBinding::new("ctrl-u", HalfPageUp, context),
        // Rows marked, as Vim's visual mode marks lines; Escape unmarks them (and, with none,
        // goes on to the page's Escape).
        KeyBinding::new("v", ToggleMarking, context),
        KeyBinding::new("shift-v", UnmarkSelected, context),
        KeyBinding::new("escape", Unmark, context),
    ]);
}

/// The widest the reading column gets.
pub const COLUMN_WIDTH: f32 = layout::SHEET_WIDTH;
/// A heading over a section (a date): the interface's own size, in capitals, regular, in line
/// with the text on the sheets, a faint line after it to the column's edge; room above it.
const HEADING_SIZE: f32 = 15. * UI_SCALE;
pub const HEADING_LINE_HEIGHT: f32 = 22. * UI_SCALE;
pub const HEADING_GAP: f32 = 26.;
pub const HEADING_BOTTOM: f32 = 10.;
/// Between a heading and its line.
const HEADING_LINE_GAP: f32 = 14.;
/// The list's name over it: big, in the middle of the column, nothing over it but the page's own
/// room (`ui::PAGE_TOP`), with room under it for its line (`underline.rs`); a date under it has a
/// little more (`references/heading-top.html`, Level and close).
const TITLE_SIZE: f32 = 32. * UI_SCALE;
pub const TITLE_LINE_HEIGHT: f32 = 40. * UI_SCALE;
pub const TITLE_TOP: f32 = 0.;
pub const TITLE_BOTTOM: f32 = 26.;
pub const HEADING_UNDER_TITLE: f32 = 4.;
/// What the Trash and Spam say under their name (`days_note`): a line in small type, closer to the
/// name than the rows are, and room under it.
const NOTE_SIZE: f32 = 14. * UI_SCALE;
const NOTE_LINE_HEIGHT: f32 = 20. * UI_SCALE;
const NOTE_ABOVE: f32 = 18.;
const NOTE_BOTTOM: f32 = 22.;
/// The room between the Trash's (or Spam's) last row and its "Permanently delete all"
/// (`Row::DeleteAll`), more than between rows: it's for all of them.
const DELETE_ALL_ABOVE: f32 = 28.;
/// A message's subject and the start of its text, in the interface's scale.
const SUBJECT_SIZE: f32 = 19. * UI_SCALE;
const SUBJECT_LINE_HEIGHT: f32 = 27. * UI_SCALE;
const PREVIEW_SIZE: f32 = 17. * UI_SCALE;
const PREVIEW_LINE_HEIGHT: f32 = 25. * UI_SCALE;
const LINE_GAP: f32 = 2.;
/// A message's sheet, as wide as the column: the room inside it, around the text, and between
/// one sheet and the next.
pub const SHEET_PADDING_X: f32 = 28.;
const SHEET_PADDING_Y: f32 = 16.;
pub const SHEET_GAP: f32 = 8.;
/// Sort through and Get back to are listed whole (`whole_list`), up to this many: more than
/// anyone keeps there.
const INBOX_LIMIT: usize = 2000;
/// The other mailboxes load this many at a time, the next page as the list nears its end.
const PAGE: usize = 100;
/// No limit, as SQLite takes one.
const ALL: usize = usize::MAX >> 1;
const SEARCH_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ListMode {
    Mailbox(Mailbox),
    Search(String),
    /// A contact's page: their card, and their mail under it (`Store::contact_emails_after`).
    Contact(ContactId),
}

pub enum MailListEvent {
    Open(EmailId),
    /// ⌘-click: in its own window.
    OpenInWindow(EmailId),
    /// The Trash's "Permanently delete all": everything in it deleted for good, once asked.
    EmptyTrash,
    /// Spam's "Permanently delete all spam": what's in it deleted for good, once asked, but for
    /// what came there in the last 30 seconds (`Store::destroy_spam`).
    EmptySpam,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    /// The list's name over it, a drawer's or a tab's (not a search's), underlined in its color
    /// (`Theme::section`); the Trash's with what it does with old mail.
    Title(Mailbox),
    /// A contact's card, over their mail, this tall (`contact_card::height`).
    Card(f32),
    /// A heading over a section: a date over the messages from then (Today, Last week, October
    /// 2025), small and in capitals, a faint line after it.
    Heading(SharedString),
    Email(usize),
    /// What an empty list says, in one line: under a drawing of its mailbox's, if it's one's (not
    /// the search's or a contact's).
    Empty {
        words: SharedString,
        drawing: Option<Mailbox>,
    },
    /// The end of what's loaded, with more to come: showing it loads the next page.
    More,
    /// The Trash's last row, under its mail, in the middle: "Permanently delete all", outlined in
    /// red (`MailListEvent::EmptyTrash`: it asks first); Spam's, "Permanently delete all spam"
    /// (`MailListEvent::EmptySpam`).
    DeleteAll,
    /// A message's row leaving the list (`MailList::leaving`), by its place there.
    Leaving(usize),
}

/// A message's row leaving the list, its thread sorted into another drawer or mailbox: it shrinks
/// into its envelope where it was, the rows under it rising into its room (`flight::room`), and
/// it's gone once that's closed up.
struct Leaving {
    /// The message as it was listed.
    email: EmailSummary,
    /// Where it is: before the first of the rows that were under it that's still listed (the
    /// nearest first), or after the first of those above it (a date heading over it alone, or
    /// the end of the list, goes too).
    below: Vec<RowKey>,
    above: Vec<RowKey>,
    started: Instant,
    /// Going to Spam: it turns red.
    spam: bool,
    /// Where its envelope is drawn, for the flight to take it from as it lifts off.
    lift: Lift,
}

impl Leaving {
    /// Row `row` of `rows` (its messages in `emails`, `leaving` the rows leaving already),
    /// leaving the list from `started`; `None` if it isn't a message's.
    fn of(
        row: usize,
        rows: &[Row],
        emails: &[EmailSummary],
        leaving: &[Leaving],
        started: Instant,
        spam: bool,
    ) -> Option<Self> {
        let Row::Email(index) = rows[row] else {
            return None;
        };
        let key = |row: &Row| row_key(row, emails, leaving);
        Some(Self {
            email: emails[index].clone(),
            below: rows[row + 1..].iter().map(key).collect(),
            above: rows[..row].iter().rev().map(key).collect(),
            started,
            spam,
            lift: Lift::default(),
        })
    }
}

/// What a row is, whichever message a thread's shows, and wherever it is: a leaving row's place
/// among the others (`Leaving::below`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RowKey {
    Title(Mailbox),
    Card,
    Heading(SharedString),
    Thread(ThreadId),
    Empty,
    More,
    DeleteAll,
    Leaving(EmailId),
}

/// A row moving: leaving the list, or coming back to it as an undo's envelope lands
/// (`flight::Landing`), and how far into its moves away it is (`flight::Flight::frame`).
struct Moving {
    row: MovingRow,
    away: f32,
    spam: f32,
    dotted: bool,
    lift: Option<Lift>,
}

enum MovingRow {
    /// By its place in `MailList::leaving`.
    Leaving(usize),
    /// By its place in `MailList::emails`.
    Landing(usize),
}

pub struct MailList {
    mode: ListMode,
    /// The contact whose page it is (`ListMode::Contact`), and their card.
    contact: Option<Contact>,
    card: Option<gpui::Entity<ContactCard>>,
    /// Mine (`Contact::me`): my signatures, on my card, as tall as they make it.
    signatures: Vec<(Language, String)>,
    /// Their card folding onto their picture as it flies to another drawer, or back
    /// (`fold_card`): which way, since when, and where the picture is.
    card_moving: Option<(flight::Direction, Instant, Lift)>,
    /// In the order they show, which is the order j and k go.
    emails: Vec<EmailSummary>,
    /// What the list shows: `listed`, with the rows leaving it among them.
    rows: Vec<Row>,
    /// The mailbox's rows as they are (or the search's): its messages, headings and the rest.
    listed: Vec<Row>,
    /// Rows leaving the list, shrinking into their envelopes where they were (`Leaving`).
    leaving: Vec<Leaving>,
    /// A paged mailbox has more than what's loaded.
    has_more: bool,
    /// The next page is on its way.
    loading_more: bool,
    /// How wide the column was drawn last.
    column_width: f32,
    selected: Option<EmailId>,
    list_state: ListState,
    focus_handle: FocusHandle,
    /// A message an undone action is flying back to: its row grows out of the envelope as it
    /// lands, its room opening as it comes, and closed until then.
    pub landing: flight::Landing,
    /// The rows landing with it, undone together (`land_with`), and where each one's envelope is
    /// to land: they move as it does, as long as there's one landing.
    landing_with: Vec<(EmailId, Lift)>,
    /// The message under the mouse (which selected it as it moved over it).
    hovered: Option<EmailId>,
    /// ⌃D or ⌃U: the list on its way half a page down or up, to that far down (`scroll_of`).
    glide: Option<(Glide, f32)>,
    /// Where the mouse was as ⌃D or ⌃U scrolled the list under it: the messages going by
    /// under it aren't selected.
    still_mouse: StillMouse,
    /// When the list's name showed: the line under it is drawn in from then.
    title_shown: Option<Instant>,
    /// Threads marked (`v`), to do something to all of them.
    marks: Marks<ThreadId>,
    /// The threads marked as the list was drawn last: their sheets are gold.
    marked_rows: HashSet<ThreadId>,
    /// The rows marked as last logged (`marked emails: …`).
    logged_marks: Vec<EmailId>,
    /// The message with the gold dot as last logged (`gold dot on email N`, `no gold dot on an
    /// email`).
    logged_dot: Option<EmailId>,
}

impl EventEmitter<MailListEvent> for MailList {}

impl MailList {
    pub fn new(mode: ListMode, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            mode,
            contact: None,
            card: None,
            signatures: Vec::new(),
            card_moving: None,
            emails: Vec::new(),
            rows: Vec::new(),
            listed: Vec::new(),
            leaving: Vec::new(),
            has_more: false,
            loading_more: false,
            column_width: COLUMN_WIDTH,
            selected: None,
            list_state: ListState::new(0, ListAlignment::Top, px(1000.)),
            focus_handle: cx.focus_handle(),
            landing: Default::default(),
            landing_with: Vec::new(),
            hovered: None,
            glide: None,
            still_mouse: StillMouse::default(),
            title_shown: None,
            marks: Marks::default(),
            marked_rows: HashSet::new(),
            logged_marks: Vec::new(),
            logged_dot: None,
        };
        this.reload(cx);
        this
    }

    pub fn set_mode(&mut self, mode: ListMode, cx: &mut Context<Self>) {
        if mode != self.mode {
            self.title_shown = matches!(mode, ListMode::Mailbox(_)).then(|| crate::now(cx));
            self.mode = mode;
            self.selected = None;
            // Another list: nothing of it is under the mouse until the mouse moves.
            self.hovered = None;
            self.glide = None;
            self.marks.clear();
            self.emails.clear();
            self.leaving.clear();
            self.reload(cx);
            self.list_state.scroll_to_reveal_item(0);
        }
    }

    pub fn selected(&self) -> Option<EmailId> {
        self.selected
            .filter(|id| self.emails.iter().any(|email| email.id == *id))
    }

    /// Nothing selected, and nothing picked by the mouse: the search shown, its field has the
    /// keyboard, and no gold dot is left on a row from before. Return or ↓ selects the first
    /// result (`select_first`), and the mouse moving over one picks it.
    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.hovered = None;
        cx.notify();
    }

    pub fn mode(&self) -> &ListMode {
        &self.mode
    }

    /// The contact whose page it is.
    pub fn contact(&self) -> Option<&Contact> {
        self.contact.as_ref()
    }

    /// The messages listed (as many as are loaded), in the order they show.
    pub fn ids(&self) -> Vec<EmailId> {
        self.emails.iter().map(|email| email.id).collect()
    }

    /// The drafts' list: the one a draft being written changes.
    pub fn shows_drafts(&self) -> bool {
        self.mode == ListMode::Mailbox(Mailbox::Drafts)
    }

    /// Reads the list again (as many pages as were loaded), keeping the scroll position, and the
    /// selection on the same thread (its row may show another of its messages now), or on the
    /// one that took its place if it's gone (archived, say).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let selected_index = self.selected_index();
        let selected_thread = selected_index.map(|index| self.emails[index].thread_id);
        let scroll_top = self.list_state.logical_scroll_top();
        let store = cx.store();
        let (emails, rows, has_more) = match &self.mode {
            ListMode::Mailbox(mailbox @ (Mailbox::Inbox | Mailbox::Later | Mailbox::ReadLater)) => {
                let (emails, rows) = whole_list(store, *mailbox);
                (emails, rows, false)
            }
            ListMode::Mailbox(_) | ListMode::Contact(_) => {
                self.contact = match self.mode {
                    ListMode::Contact(id) => store.contact(id).log_err("read a contact").flatten(),
                    _ => None,
                };
                // My page is my card alone: no mail under it.
                let mine = self.contact.as_ref().is_some_and(|contact| contact.me);
                self.signatures = match mine {
                    true => (store.signatures().log_err("read the signatures")).unwrap_or_default(),
                    false => Vec::new(),
                };
                let (emails, has_more) = match mine {
                    true => (Vec::new(), false),
                    false => self.load_again(store),
                };
                let rows = self.paged_rows(&emails, has_more);
                (emails, rows, has_more)
            }
            ListMode::Search(query) => {
                let (emails, rows) = search_rows(store, query);
                (emails, rows, false)
            }
        };
        self.emails = emails;
        self.listed = rows;
        self.has_more = has_more;
        // Undone before it had left: it isn't leaving any more, it's back.
        let listed: HashSet<ThreadId> = self.emails.iter().map(|email| email.thread_id).collect();
        self.leaving
            .retain(|leaving| !listed.contains(&leaving.email.thread_id));
        self.update_card(cx);
        self.show_rows(scroll_top);
        self.log_loaded();
        if self.selected().is_none()
            && let Some(row) = selected_thread.and_then(|thread| self.row_of_thread(thread))
        {
            self.set_selected(row);
        }
        // Something is always selected, for the keyboard: the first message to start with. Not
        // in a search's results while none is (the keyboard's in the field, `deselect`).
        let waits = selected_index.is_none() && matches!(self.mode, ListMode::Search(_));
        if self.selected().is_none() && !self.emails.is_empty() && !waits {
            let index = selected_index.unwrap_or(0).min(self.emails.len() - 1);
            self.set_selected(self.emails[index].id);
        }
        self.marks.keep(&self.threads());
        self.note_marks();
        cx.notify();
    }

    /// A paged list again, as far as it was loaded: to the last message it had, whatever came
    /// above it (all of it, if it was all loaded), so the row the cursor's on is still there. And
    /// whether there's more.
    fn load_again(&self, store: &Store) -> (Vec<EmailSummary>, bool) {
        let whole = !self.has_more && self.emails.len() >= PAGE;
        let mut limit = match whole {
            true => ALL,
            false => self.emails.len().max(PAGE),
        };
        let mut emails = load(store, &self.mode, None, limit);
        let mut has_more = emails.len() == limit;
        let before = (self.emails.last()).map(|last| (last.received_at, last.id.0));
        while has_more
            && let (Some(before), Some(last)) = (before, emails.last())
            && (last.received_at, last.id.0) > before
        {
            limit = PAGE;
            let more = load(store, &self.mode, Some(last), limit);
            has_more = more.len() == limit;
            emails.extend(more);
        }
        (emails, has_more)
    }

    /// The threads listed, in order: what `marks` go by.
    fn threads(&self) -> Vec<ThreadId> {
        self.emails.iter().map(|email| email.thread_id).collect()
    }

    /// The thread the cursor's on.
    fn cursor_thread(&self) -> Option<ThreadId> {
        self.selected_index()
            .map(|index| self.emails[index].thread_id)
    }

    /// The rows marked, by the message each shows, in the list's order.
    fn marked(&self) -> Vec<EmailId> {
        if self.marks.is_empty() {
            return Vec::new();
        }
        let threads: HashSet<ThreadId> = (self.marks)
            .all(self.cursor_thread().as_ref(), &self.threads())
            .into_iter()
            .collect();
        (self.emails.iter())
            .filter(|email| threads.contains(&email.thread_id))
            .map(|email| email.id)
            .collect()
    }

    /// Logs the rows marked as they change: `marked emails: 4, 7`, or `none`.
    fn note_marks(&mut self) {
        if self.marks.is_empty() && self.logged_marks.is_empty() {
            return;
        }
        let marked = self.marked();
        if marked != self.logged_marks {
            let ids: Vec<String> = marked.iter().map(ToString::to_string).collect();
            let ids = if ids.is_empty() {
                "none".to_string()
            } else {
                ids.join(", ")
            };
            log(format_args!("marked emails: {ids}"));
            self.logged_marks = marked;
        }
    }

    /// What a key that does something to a message does it to, if it's more than the row the
    /// cursor's on: every row marked; or, with a `count` over 1, as many rows from the cursor down.
    pub fn targets(&self, count: Option<usize>) -> Option<Vec<EmailId>> {
        if !self.marks.is_empty() {
            return Some(self.marked()).filter(|marked| !marked.is_empty());
        }
        let count = count.filter(|count| *count > 1)?;
        let index = self.selected_index()?;
        let rows = &self.emails[index..(index + count).min(self.emails.len())];
        Some(rows.iter().map(|email| email.id).collect())
    }

    /// Of messages `ids`, the one whose thread's row is highest in the list (`row_for`'s
    /// message).
    pub fn first_of(&self, ids: &[EmailId], cx: &App) -> Option<EmailId> {
        let threads: Vec<ThreadId> = (ids.iter())
            .filter_map(|&id| cx.store().thread_of(id).ok().flatten())
            .collect();
        (self.emails.iter())
            .find(|email| threads.contains(&email.thread_id))
            .map(|email| email.id)
    }

    /// Done with the rows marked but `ids` (an action refused them): only they stay marked, `v`
    /// off.
    pub fn keep_marked(&mut self, ids: &[EmailId], cx: &mut Context<Self>) {
        let threads: Vec<ThreadId> = (self.emails.iter())
            .filter(|email| ids.contains(&email.id))
            .map(|email| email.thread_id)
            .collect();
        let cursor = self.cursor_thread();
        self.marks
            .narrow(&threads, cursor.as_ref(), &self.threads());
        self.note_marks();
        cx.notify();
    }

    /// Done with the rows marked: none are, `v` off.
    pub fn unmark(&mut self, cx: &mut Context<Self>) {
        if self.marks.clear() {
            self.note_marks();
            cx.notify();
        }
    }

    /// How many rows are marked, and whether `v` is on, for the page to say.
    pub fn marks_status(&self) -> Option<(usize, bool)> {
        (!self.marks.is_empty()).then(|| (self.marked().len(), self.marks.marking()))
    }

    /// `v`: marking from the row the cursor's on, or, marking, stopped, those rows kept.
    fn toggle_marking(&mut self, _: &ToggleMarking, _: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.cursor_thread();
        if cursor.is_none() {
            return;
        }
        self.marks.toggle(cursor.as_ref(), &self.threads());
        match (self.marks.marking(), self.selected()) {
            (true, Some(id)) => log(format_args!("marking from email {id}")),
            _ => log(format_args!("stopped marking")),
        }
        self.note_marks();
        cx.notify();
    }

    /// `⇧V`: the row the cursor's on unmarked (marking, it stops there, the others kept).
    fn unmark_selected(&mut self, _: &UnmarkSelected, _: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.cursor_thread();
        if !self.marks.unmark(cursor.as_ref(), &self.threads()) {
            return;
        }
        if let Some(id) = self.selected() {
            log(format_args!("unmarked email {id}"));
        }
        self.note_marks();
        cx.notify();
    }

    /// Escape: none marked; with none, the page's Escape.
    fn unmark_action(&mut self, _: &Unmark, _: &mut Window, cx: &mut Context<Self>) {
        if self.marks.is_empty() {
            return cx.propagate();
        }
        self.unmark(cx);
    }

    /// Shows the rows listed with those leaving among them, scrolled as far down as `scroll_top`
    /// says (as gpui's list has it: a row and how far into it).
    fn show_rows(&mut self, scroll_top: ListOffset) {
        self.rows = with_leaving(&self.listed, &self.emails, &self.leaving);
        self.list_state.reset(self.rows.len());
        self.list_state.scroll_to(scroll_top);
    }

    /// Reads the list again after the threads of messages `ids` were sorted (moved into another
    /// drawer or mailbox, the envelope flying off from `started`): each row that's gone from the
    /// list shrinks into its envelope where it was, the rows under it rising into its room
    /// (`Leaving`). Returns where the list draws the envelope of each, in `ids`' order, for the
    /// flight to take them from: none if none has left (or was listed).
    pub fn send_off(
        &mut self,
        ids: &[EmailId],
        started: Instant,
        spam: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Lift> {
        let mut seen = HashSet::new();
        let leaving: Vec<Leaving> = ids
            .iter()
            // Each row leaves once, however often it's named.
            .filter(|id| seen.insert(**id))
            .filter_map(|id| {
                let index = self.emails.iter().position(|email| email.id == *id)?;
                let row = (self.rows.iter())
                    .position(|row| matches!(row, Row::Email(i) if *i == index))?;
                Leaving::of(row, &self.rows, &self.emails, &self.leaving, started, spam)
            })
            .collect();
        // As it was, with the rows in it: the rows around them stay where they are as they go.
        let scroll_top = self.list_state.logical_scroll_top();
        self.reload(cx);
        let mut lifts = Vec::new();
        for leaving in leaving {
            if self.row_of_thread(leaving.email.thread_id).is_some() {
                continue;
            }
            lifts.push(leaving.lift.clone());
            self.leaving.push(leaving);
        }
        if !lifts.is_empty() {
            self.show_rows(scroll_top);
            cx.notify();
        }
        lifts
    }

    /// Reads the list again after what was done to messages `ids` together was undone. Returns the
    /// rows that are back in it, top down: those of their threads that weren't listed.
    pub fn bring_back(&mut self, ids: &[EmailId], cx: &mut Context<Self>) -> Vec<EmailId> {
        let listed: HashSet<ThreadId> = self.emails.iter().map(|email| email.thread_id).collect();
        self.reload(cx);
        let threads: HashSet<ThreadId> = (ids.iter())
            .filter_map(|&id| cx.store().thread_of(id).ok().flatten())
            .filter(|thread| !listed.contains(thread))
            .collect();
        (self.emails.iter())
            .filter(|email| threads.contains(&email.thread_id))
            .map(|email| email.id)
            .collect()
    }

    /// The rows of messages `ids` land with the one an envelope's about to fly back to
    /// (`landing`), and no others do.
    pub fn land_with(&mut self, ids: &[EmailId]) {
        self.landing_with = ids.iter().map(|&id| (id, Lift::default())).collect();
    }

    /// Where the envelopes of the rows landing with that one are to land, as the list draws them.
    pub fn landing_lifts(&self) -> Vec<Lift> {
        (self.landing_with.iter())
            .map(|(_, lift)| lift.clone())
            .collect()
    }

    /// Rows that have left (their room closed up) are gone, the rows around them staying where
    /// they are.
    fn drop_left(&mut self, now: Instant) {
        let left = |leaving: &Leaving| {
            flight::room(
                SHEET_HEIGHT,
                SHEET_GAP,
                flight::elapsed(leaving.started, now),
            ) <= 0.
        };
        if !self.leaving.iter().any(left) {
            return;
        }
        let gone: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row, Row::Leaving(index) if left(&self.leaving[*index])))
            .map(|(row, _)| row)
            .collect();
        self.leaving.retain(|leaving| !left(leaving));
        self.rows = with_leaving(&self.listed, &self.emails, &self.leaving);
        // Last first: each splice leaves the rows before it where they are.
        for row in gone.into_iter().rev() {
            self.list_state.splice(row..row + 1, 0);
        }
    }

    /// Row `index` if it's moving: leaving the list, or coming back to it as an envelope lands.
    fn moving(&self, index: usize, window: &Window, now: Instant) -> Option<Moving> {
        match self.rows[index] {
            Row::Leaving(leaving) => {
                let row = &self.leaving[leaving];
                Some(Moving {
                    row: MovingRow::Leaving(leaving),
                    away: flight::elapsed(row.started, now),
                    spam: flight::redness(row.spam, flight::elapsed(row.started, now)),
                    dotted: false,
                    lift: Some(row.lift.clone()),
                })
            }
            Row::Email(email) => {
                let id = self.emails[email].id;
                let arrival = self.landing.get()?;
                let lift = (self.landing_with.iter())
                    .find_map(|(with, lift)| (*with == id).then_some(lift));
                if arrival.id != id && lift.is_none() {
                    return None;
                }
                Some(Moving {
                    row: MovingRow::Landing(email),
                    away: arrival.away(now),
                    spam: arrival.redness(now),
                    dotted: self.dotted(window) == Some(id),
                    lift: lift.cloned(),
                })
            }
            _ => None,
        }
    }

    /// The row a thread has in the list: the message it shows.
    fn row_of_thread(&self, thread: ThreadId) -> Option<EmailId> {
        self.emails
            .iter()
            .find(|email| email.thread_id == thread)
            .map(|email| email.id)
    }

    /// The row a message is in: its own, or its thread's (which shows another of its messages).
    pub fn row_for(&self, id: EmailId, cx: &App) -> Option<EmailId> {
        if self.emails.iter().any(|email| email.id == id) {
            return Some(id);
        }
        let thread = cx.store().thread_of(id).ok().flatten()?;
        self.row_of_thread(thread)
    }

    /// Shows the contact whose page it is on their card (as they are now: renamed, say), or
    /// none.
    fn update_card(&mut self, cx: &mut Context<Self>) {
        match (&self.contact, &self.card) {
            (Some(contact), Some(card)) => {
                let contact = contact.clone();
                card.update(cx, |card, cx| card.set(contact, cx));
            }
            (Some(contact), None) => {
                let contact = contact.clone();
                self.card = Some(cx.new(|cx| ContactCard::page(contact, cx)));
            }
            (None, _) => {
                self.card = None;
                self.card_moving = None;
            }
        }
    }

    /// The contact whose page it is moved to another drawer (or back, `direction`), their picture
    /// flying from `started`: their card folds onto it where it is, and unfolds again
    /// (`flight::card`). Returns where the picture is, for its flight; `None` without a card.
    pub fn fold_card(
        &mut self,
        direction: flight::Direction,
        started: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Lift> {
        self.card.as_ref()?;
        let lift = Lift::default();
        self.card_moving = Some((direction, started, lift.clone()));
        cx.notify();
        Some(lift)
    }

    /// The contact's card heading their page: as it is, or folding onto their picture as it
    /// flies (`fold_card`), or unfolding again.
    fn render_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (Some(card), Some(contact)) = (&self.card, &self.contact) else {
            return div().into_any_element();
        };
        let moment = self
            .card_moving
            .as_ref()
            .and_then(|(direction, started, _)| {
                let t = flight::elapsed(*started, crate::now(cx));
                flight::card(*direction, true, t)
            });
        let Some(moment) = moment else {
            self.card_moving = None;
            return card.clone().into_any_element();
        };
        window.request_animation_frame();
        let theme = theme(cx);
        let lift = self.card_moving.as_ref().map(|(_, _, lift)| lift.clone());
        let image = margin::picture_of(
            contact_card::PICTURE,
            crate::avatars::of(contact.id, cx),
            theme,
        );
        // Its paper the card's blue, its shadow the card's (`contact_card::on_card`).
        let paper = Theme {
            sheet: theme.contact_card,
            ..contact_card::on_card(theme)
        };
        flight::render_fold(
            card.clone().into_any_element(),
            size(
                px(self.column_width),
                px(contact_card::sheet_height(contact, &self.signatures)),
            ),
            contact_card::RADIUS,
            contact_card::picture_bounds(),
            image.into_any_element(),
            moment.folded,
            moment.opacity,
            lift,
            &paper,
        )
    }

    /// A paged list's rows: a mailbox's (`mailbox_rows`), or a contact's, their card over their
    /// mail by date.
    fn paged_rows(&self, emails: &[EmailSummary], has_more: bool) -> Vec<Row> {
        match (&self.mode, &self.contact) {
            (ListMode::Mailbox(mailbox), _) => {
                mailbox_rows(*mailbox, emails, has_more, Local::now())
            }
            (_, Some(contact)) => {
                contact_rows(contact, &self.signatures, emails, has_more, Local::now())
            }
            _ => Vec::new(),
        }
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
            ListMode::Contact(id) => log(format_args!(
                "loaded {} emails for contact {id}",
                self.emails.len()
            )),
        }
        // Mine not sent yet, as their rows say: `email N in the list: not sent`.
        for email in &self.emails {
            if let Some(unsent) = &email.unsent {
                let state = unsent.short().to_lowercase();
                log(format_args!("email {} in the list: {state}", email.id));
            }
        }
    }

    /// The next page of a paged mailbox, added below what's there.
    fn load_more(&mut self, cx: &mut Context<Self>) {
        self.loading_more = false;
        // A list loaded whole (`whole_list`, a search) has no more.
        if !self.has_more {
            return;
        }
        let store = cx.store();
        let more = load(store, &self.mode, self.emails.last(), PAGE);
        self.has_more = more.len() == PAGE;
        self.emails.extend(more);
        self.listed = self.paged_rows(&self.emails, self.has_more);
        let rows = with_leaving(&self.listed, &self.emails, &self.leaving);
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
        if !self.has_more {
            return;
        }
        let store = cx.store();
        let rest = load(store, &self.mode, self.emails.last(), ALL);
        self.has_more = false;
        self.loading_more = false;
        self.emails.extend(rest);
        self.listed = self.paged_rows(&self.emails, false);
        self.rows = with_leaving(&self.listed, &self.emails, &self.leaving);
        self.list_state.reset(self.rows.len());
        self.glide = None;
        self.log_loaded();
        cx.notify();
    }

    /// Loads the next page when `index` is the last message loaded, so j and k go on past it.
    fn load_more_after(&mut self, index: usize, cx: &mut Context<Self>) {
        if index + 1 >= self.emails.len() && self.has_more {
            self.load_more(cx);
        }
    }

    /// Where the message's sheet is on screen, in the window: where an animation of it starts.
    /// Its envelope's, where it'll land, while an envelope's flying back to it (its room closed
    /// up until then, opening as it comes: `landing`).
    pub fn row_bounds(&self, id: EmailId) -> Option<Bounds<Pixels>> {
        let index = self.emails.iter().position(|email| email.id == id)?;
        let row = self.list_state.bounds_for_item(self.row_of(index)?)?;
        if self.landing.get().is_some_and(|arrival| arrival.id == id) {
            let room = flight::room(SHEET_HEIGHT, SHEET_GAP, flight::SHRINK_END);
            let envelope = Bounds::centered_at(
                point(row.center().x, row.origin.y + px(room / 2.)),
                size(px(flight::ENVELOPE.0), px(flight::ENVELOPE.1)),
            );
            let visible = envelope.intersect(&self.list_state.viewport_bounds());
            return (visible.size.height > px(0.)).then_some(envelope);
        }
        // The sheet is the column in the middle, at the top of its row (see `render_email`).
        let (width, height) = (px(self.column_width), px(SHEET_HEIGHT));
        let middle = point(row.center().x, row.origin.y + px(SHEET_HEIGHT / 2.));
        let sheet = Bounds::new(
            point(middle.x - width / 2., middle.y - height / 2.),
            size(width, height),
        );
        let visible = sheet.intersect(&self.list_state.viewport_bounds());
        (visible.size.height > px(0.)).then_some(visible)
    }

    /// The message with the gold dot: the selected one while the list has the keyboard;
    /// otherwise the one under the mouse.
    fn dotted(&self, window: &Window) -> Option<EmailId> {
        if self.focus_handle.is_focused(window) {
            self.selected()
        } else {
            self.hovered
                .filter(|id| self.emails.iter().any(|email| email.id == *id))
        }
    }

    /// Logs the gold dot when it moves, or goes.
    fn note_dot(&mut self, window: &Window) {
        let dotted = self.dotted(window);
        if dotted != self.logged_dot {
            self.logged_dot = dotted;
            match dotted {
                Some(id) => log(format_args!("gold dot on email {id}")),
                None => log(format_args!("no gold dot on an email")),
            }
        }
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected?;
        self.emails.iter().position(|email| email.id == id)
    }

    /// Selects a message's row, if it's in the list: its own, or its thread's.
    pub fn select(&mut self, id: EmailId, cx: &mut Context<Self>) {
        let row = self.row_for(id, cx);
        if let Some(index) =
            row.and_then(|row| self.emails.iter().position(|email| email.id == row))
        {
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
            self.glide = None;
            self.list_state.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    /// The mouse moved over a message's sheet, to `position`: it's selected, as with j and k (but
    /// the list stays where it is). Not if it's only been nudged since ⌃D or ⌃U, nor while `v`
    /// marks: a click does then.
    fn hover(&mut self, id: EmailId, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if self.marks.marking()
            || self.hovered == Some(id) && self.selected == Some(id)
            || !self.still_mouse.moved(position)
        {
            return;
        }
        self.hovered = Some(id);
        self.set_selected(id);
        cx.notify();
    }

    fn set_selected(&mut self, id: EmailId) {
        if self.selected != Some(id) {
            log(format_args!("selected email {id}"));
        }
        self.selected = Some(id);
        // Marking, the cursor takes the rows it passes.
        self.note_marks();
    }

    fn row_of(&self, index: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Email(i) if *i == index))
    }

    /// The message after (or before) `id` in the list, for j and k while reading.
    pub fn neighbor(&self, id: EmailId, forward: bool) -> Option<EmailId> {
        let index = self.emails.iter().position(|email| email.id == id)?;
        let next = if forward {
            index.checked_add(1)
        } else {
            index.checked_sub(1)
        }?;
        self.emails.get(next).map(|email| email.id)
    }

    /// j (`3j`: three).
    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let steps = marks::take(cx).unwrap_or(1);
        let next = (self.selected_index()).map_or(0, |index| index.saturating_add(steps));
        self.select_loading(next, cx);
    }

    /// The message after (or before) `id`, loading the next page if it's the last one loaded.
    pub fn neighbor_loading(
        &mut self,
        id: EmailId,
        forward: bool,
        cx: &mut Context<Self>,
    ) -> Option<EmailId> {
        if forward && let Some(index) = self.emails.iter().position(|email| email.id == id) {
            self.load_more_after(index, cx);
        }
        self.neighbor(id, forward)
    }

    /// k (`3k`: three).
    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let steps = marks::take(cx).unwrap_or(1);
        let previous = self
            .selected_index()
            .map_or(0, |index| index.saturating_sub(steps));
        self.select_index(previous, cx);
    }

    /// With a count, g and G go to that row (`5G`: the fifth), loading as far.
    fn select_counted(&mut self, count: usize, cx: &mut Context<Self>) {
        self.select_loading(count.saturating_sub(1), cx);
    }

    /// The row at `index`, loading pages as far as it is; past the end, the last.
    fn select_loading(&mut self, index: usize, cx: &mut Context<Self>) {
        while index >= self.emails.len() && self.has_more {
            self.load_more(cx);
        }
        self.select_index(index.min(self.emails.len().saturating_sub(1)), cx);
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
        if let Some(count) = marks::take(cx) {
            return self.select_counted(count, cx);
        }
        self.select_index(0, cx);
    }

    /// G: the last message, loading what's left of a paged mailbox.
    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(count) = marks::take(cx) {
            return self.select_counted(count, cx);
        }
        self.load_rest(cx);
        self.select_index(self.emails.len().saturating_sub(1), cx);
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected() {
            cx.emit(MailListEvent::Open(id));
        }
    }

    /// ⌃D and ⌃U: half a page down or up, the list gliding there (`half_page`), the selection
    /// going as far (`selected_after_half_page`), so it keeps its place on the page and j and k
    /// go on from there. Again on the way, it goes on from where it was going, so a few add up.
    /// The mouse picks nothing as the list goes by under it.
    fn scroll_half_page(&mut self, down: bool, window: &Window, cx: &mut Context<Self>) {
        let page = self.list_state.viewport_bounds().size.height.as_f32() - ui::PAGE_TOP;
        if page <= 0. {
            return;
        }
        let now = scroll_of(&self.rows, self.list_state.logical_scroll_top());
        let from = self.glide.map_or(now, |(_, target)| target);
        let to = half_page(&self.rows, from, page, LIST_BOTTOM, down);
        log(format_args!(
            "scrolled half a page {}",
            if down { "down" } else { "up" }
        ));
        let selected = self.selected_index().and_then(|index| self.row_of(index));
        if let Some(index) = selected_after_half_page(&self.rows, selected, from, page, down) {
            self.load_more_after(index, cx);
            self.set_selected(self.emails[index].id);
        }
        self.still_mouse.hold(window.mouse_position());
        if cx.reduce_motion() {
            self.glide = None;
            self.list_state.scroll_to(list_offset(&self.rows, to));
        } else {
            self.glide = Some((Glide::new(now, to, crate::now(cx)), to));
        }
        cx.notify();
    }

    fn half_page_down(&mut self, _: &HalfPageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_page(true, window, cx);
    }

    fn half_page_up(&mut self, _: &HalfPageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_half_page(false, window, cx);
    }

    /// On its way half a page down or up, the list goes on as far as it's got by now.
    fn keep_gliding(&mut self, window: &mut Window, cx: &App) {
        let Some((glide, target)) = self.glide else {
            return;
        };
        let now = crate::now(cx);
        self.list_state
            .scroll_to(list_offset(&self.rows, glide.offset(target, now)));
        if glide.is_over(now) {
            self.glide = None;
        } else {
            window.request_animation_frame();
        }
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A row's room, as it leaves or comes back, takes a little less (or more) each frame.
        if let Some(moving) = self.moving(index, window, crate::now(cx)) {
            window.request_animation_frame();
            let room = flight::room(SHEET_HEIGHT, SHEET_GAP, moving.away);
            return div()
                .w_full()
                .h(px(room))
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(self.column_width))
                        .h_full()
                        .child(self.render_moving(moving, window, cx)),
                )
                .into_any_element();
        }
        let content = match &self.rows[index] {
            Row::Title(mailbox) => self.render_title(*mailbox, window, cx),
            Row::Card(_) => self.render_card(window, cx),
            Row::Heading(title) => {
                render_heading(heading_above(&self.rows, index), title.clone(), cx)
            }
            Row::Email(email) => self.render_email(*email, window, cx),
            Row::Empty { words, drawing } => {
                render_empty(words.clone(), drawing.map(empty::Drawn::Mailbox), cx)
            }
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
            Row::DeleteAll => self.render_delete_all(cx),
            // Drawn as it moves, above.
            Row::Leaving(_) => div().into_any_element(),
        };
        let row = &self.rows[index];
        div()
            .w_full()
            .flex()
            .justify_center()
            // A message's or a heading's row is as tall as `row_height` says (as its parts make
            // it anyway), so where each is in the list is known without laying it out.
            .when(
                matches!(
                    row,
                    Row::Email(_) | Row::Heading(_) | Row::Title(_) | Row::Card(_) | Row::DeleteAll
                ),
                |this| this.h(px(row_height(&self.rows, index))),
            )
            .child(div().w(px(self.column_width)).child(content))
            .into_any_element()
    }

    /// The list's name over it, in the middle of the column, a little gray (as a heading is),
    /// underlined in its color; the line drawn in from the left as the list opens. The Trash's
    /// and Spam's say under it how long they keep mail (`days_note`).
    fn render_title(
        &self,
        mailbox: Mailbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn = title_drawn(self.title_shown, window, cx);
        let theme = theme(cx);
        let (color, shadow) = (theme.section(mailbox), theme.section_shadow(mailbox));
        let note = days_note(mailbox).map(|note| {
            div()
                .pb(px(NOTE_BOTTOM))
                .relative()
                .flex()
                .justify_center()
                .text_size(px(NOTE_SIZE))
                .line_height(px(NOTE_LINE_HEIGHT))
                .text_color(theme.placeholder)
                .child(note)
                // For the tests: it's there.
                .child(layout::logged(format!("note of {}", mailbox.code())))
        });
        let name = title(
            mailbox.drawer_name().into(),
            mailbox.code(),
            (color, shadow),
            drawn,
            theme,
        )
        .pb(px(if note.is_some() {
            NOTE_ABOVE
        } else {
            TITLE_BOTTOM
        }));
        div()
            .relative()
            .child(name)
            .children(note)
            .into_any_element()
    }

    /// The Trash's "Permanently delete all", or Spam's "Permanently delete all spam", under its
    /// mail, in the middle. A question about it points at it (`confirm::About::Button`).
    fn render_delete_all(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let spam = self.mode == ListMode::Mailbox(Mailbox::Junk);
        let (id, label, place) = if spam {
            (
                "empty-spam",
                "Permanently delete all spam",
                "empty spam button",
            )
        } else {
            (
                "empty-trash",
                "Permanently delete all",
                "empty trash button",
            )
        };
        let theme = theme(cx);
        let button = ui::danger_button(id, label, theme)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(if spam {
                    MailListEvent::EmptySpam
                } else {
                    MailListEvent::EmptyTrash
                })
            }))
            // Where it is, for the e2e test to click.
            .child(layout::logged(place))
            .child(confirm::mark(About::Button(id)));
        div()
            .pt(px(DELETE_ALL_ABOVE))
            .flex()
            .justify_center()
            .child(button)
            .into_any_element()
    }

    /// A message's sheet, at the top of its row; selected, with the gold dot beside its first
    /// line.
    fn render_email(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let email = &self.emails[index];
        let (id, thread) = (email.id, email.thread_id);
        // Read, its corner unfolds; unread again, it folds back down.
        let folding = fold::folding(id, unread(email), window, cx);
        // A move it refuses shakes it.
        let shake = shake::offset(id, window, cx);
        let theme = theme(cx);
        let dotted = self.dotted(window) == Some(id);
        let paper = if self.marked_rows.contains(&email.thread_id) {
            theme.marked_sheet
        } else {
            theme.sheet
        };
        let (width, height) = (self.column_width, SHEET_HEIGHT);
        let sheet = div()
            .id(("email", id.0 as u64))
            .relative()
            .w(px(width))
            .h(px(height))
            .px(px(SHEET_PADDING_X))
            .py(px(SHEET_PADDING_Y))
            .flex()
            .flex_col()
            .map(|this| {
                let shadow = theme::card_shadow(theme);
                fold::paper(
                    this,
                    Some(folding),
                    &[Corner::TopRight],
                    FOLD,
                    shadow,
                    paper,
                )
            })
            .left(shake)
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                this.hover(id, event.position, cx)
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if !hovered && this.hovered == Some(id) {
                    this.hovered = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // Marking, a click marks it, or unmarks it; a ⇧click starts marking.
                let (cursor, shift) = (this.cursor_thread(), event.modifiers().shift);
                let marking = this.marks.marking();
                let marked = (this.marks).click(&thread, shift, cursor.as_ref(), &this.threads());
                if marked && !marking {
                    log(format_args!("marking from email {id}"));
                }
                this.set_selected(id);
                if marked {
                    return cx.notify();
                }
                if event.modifiers().platform {
                    cx.emit(MailListEvent::OpenInWindow(id));
                } else {
                    cx.emit(MailListEvent::Open(id));
                }
            }))
            .child(self.render_face(email, 1., Some(dotted), cx))
            .children(dotted.then(|| dot(SHEET_PADDING_Y, 1., theme)))
            .children(fold::corner(folding, Corner::TopRight, FOLD, theme))
            // The selected one, for a question about it (asked, the list hasn't the keyboard, nor
            // the row the dot).
            .when(self.selected() == Some(id), |this| {
                this.child(confirm::mark(About::Row(id)))
            })
            // Where the dotted one is, for the e2e test (its middle, as it's drawn).
            .when(dotted, |this| {
                this.child(layout::logged(format!("email {id} in the list")))
            });
        div().mb(px(SHEET_GAP)).child(sheet).into_any_element()
    }

    /// What's on a message's sheet, `scale` times its size (shrinking into its envelope: then
    /// `selected` is none): on the first line its subject, how many messages its thread has, its
    /// attachments; on the second who it's from, their picture before them (mine in Writings':
    /// whom it's to), and the start of its text. As it's listed, the mouse resting on who it's
    /// from (or to) shows their card (`hover_card.rs`; not on their own page, where their card
    /// is).
    fn render_face(
        &self,
        email: &EmailSummary,
        scale: f32,
        selected: Option<bool>,
        cx: &App,
    ) -> gpui::Div {
        let z = |size: f32| px(size * scale);
        let theme = theme(cx);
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
        // In Blocked, everyone's blocked: none of them is new. In Spam, spam goes before a
        // sender being new: their name's as anyone's, as their band is Spam's (`email_view.rs`).
        let new_sender = !email.sender_approved
            && !outgoing
            && !matches!(email.mailbox, Mailbox::Blocked | Mailbox::Junk);
        // Mine, in Writings' lists (Sent, Drafts): by whom it's to. Anywhere else, by me, as
        // anyone's is by them.
        let by_recipient = outgoing
            && matches!(self.mode, ListMode::Mailbox(mailbox) if Mailbox::WRITINGS.contains(&mailbox));
        // In search results and on a contact's page, where each thread is.
        let searching = matches!(self.mode, ListMode::Search(_) | ListMode::Contact(_));
        // Where a search result's thread is (a thread of only mine: Sent, or Drafts).
        let place = email.thread_mailbox.unwrap_or(email.mailbox);
        // Read or not, every sheet's text is in full color: easier to read. What's unread has its
        // corner folded down and its subject semibold; what's read, its subject regular.
        let (subject_color, preview_color) = (theme.text, theme.secondary_text);
        let subject_weight = if unread(email) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        };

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
                    .font_weight(subject_weight)
                    .child(subject),
            )
            // Right after the subject: in a thread, how many messages it has; its attachments.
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
                        .text_size(ui_px(12.) * scale)
                        .text_color(preview_color)
                        .child(icon("icons/paperclip.svg", 13. * scale, theme.icon))
                        .when(email.attachments > 1, |this| {
                            this.child(email.attachments.to_string())
                        }),
                )
            })
            .child(div().flex_1())
            .when(searching, |this| {
                this.child(ui::badge(
                    place.name(),
                    theme.secondary_text,
                    theme.hover,
                    scale,
                ))
            });
        // Mine, not sent yet (a database that syncs: `Unsent`): said before the start of its
        // text, a faint dot between them; refused, in the color of what warns (its sheet says
        // why), and only waiting, in its text's own.
        let unsent = email.unsent.as_ref().map(|unsent| {
            let says = div()
                .when(unsent.warns(), |this| this.text_color(theme.danger))
                .child(unsent.short());
            div()
                .flex_none()
                .flex()
                .gap(z(CHEVRON_GAP))
                .child(says)
                .when(!preview.is_empty(), |this| {
                    this.child(div().text_color(theme.placeholder).child("·"))
                })
        });
        // Who it's from (their picture before their name; a new sender's name purple, with a
        // question mark in the picture's place; mine in Writings', "To", whom it's to), a faint
        // chevron and the start of its text. Every sheet has room for the line, so they're all
        // the same size.
        let preview_line = div()
            .h(z(PREVIEW_LINE_HEIGHT))
            .flex()
            .items_center()
            .gap(z(CHEVRON_GAP))
            .min_w_0()
            .text_size(z(PREVIEW_SIZE))
            .line_height(z(PREVIEW_LINE_HEIGHT))
            .text_color(preview_color)
            .child({
                // Listed, the mouse resting on who it is shows their card, but on their own
                // page, where their card is.
                let card = selected.filter(|_| !matches!(self.mode, ListMode::Contact(_)));
                render_who(email, by_recipient, scale, card, new_sender, cx)
            })
            .when(!preview.is_empty() || unsent.is_some(), |this| {
                this.child(icon(
                    "icons/chevron-right.svg",
                    CHEVRON_SIZE * scale,
                    theme.placeholder,
                ))
            })
            .children(unsent)
            .when(!preview.is_empty(), |this| {
                this.child(div().flex_1().min_w_0().truncate().child(preview))
            });
        div()
            .flex()
            .flex_col()
            .gap(z(LINE_GAP))
            .child(subject_line)
            .child(preview_line)
    }

    /// A row that's moving (`Moving`): its sheet shrinking into its envelope where it was, or
    /// growing back out of it, in the middle of its room as that closes up (or opens), the rows
    /// under it rising into it (or making way). Smaller and smaller, its text too, until the
    /// envelope comes through on its paper and the text goes, lifting off the page; then the
    /// envelope's flying (`Root`), and only its room is left. Where the envelope is, the flight
    /// takes it from (`lift`).
    fn render_moving(
        &self,
        moving: Moving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shrunk = flight::shrunk(moving.away);
        let full = size(px(self.column_width), px(SHEET_HEIGHT));
        let sheet = flight::shrinking(full, shrunk);
        // A row's sheet is at the top of its room, the gap under it: the gap goes as it shrinks
        // (sooner if the room's tight), and it's in the middle of what's left.
        let room = flight::room(SHEET_HEIGHT, SHEET_GAP, moving.away);
        let gap = (SHEET_GAP * (1. - shrunk)).min(room - sheet.height.as_f32());
        let room = div()
            .relative()
            .size_full()
            .pb(px(gap.max(0.)))
            .flex()
            .items_center()
            .justify_center();
        let landing = matches!(moving.row, MovingRow::Landing(_));
        let lift = moving.lift.clone().map(record_lift);
        if moving.away >= flight::SHRINK_END {
            // Its envelope lands in the middle of its room, wherever that is as the rooms open.
            return room.children(lift.filter(|_| landing)).into_any_element();
        }
        let email = match moving.row {
            MovingRow::Leaving(index) => &self.leaving[index].email,
            MovingRow::Landing(index) => &self.emails[index],
        };
        let id = email.id;
        // Everything on it shrinks with its width: it ends up a little taller than what's on it.
        let scale = sheet.width.as_f32() / self.column_width;
        let folding = fold::folding(id, unread(email), window, cx);
        let theme = theme(cx);
        let mut paper = theme.clone();
        paper.sheet = flight::paper(theme, moving.spam);
        let (width, height) = (sheet.width.as_f32(), sheet.height.as_f32());
        // What's on it is in the middle of it, top to bottom.
        let face_height = (SHEET_HEIGHT - 2. * SHEET_PADDING_Y) * scale;
        let face_top = (height - face_height) / 2.;
        let shows = flight::face(shrunk);
        let face = (shows > 0.).then(|| {
            div()
                .w_full()
                .px(px(SHEET_PADDING_X * scale))
                .opacity(shows)
                .child(self.render_face(email, scale, None, cx))
        });
        let sheet = div()
            .relative()
            .flex_none()
            .w(sheet.width)
            .h(sheet.height)
            .flex()
            .items_center()
            .rounded(px(flight::radius(shrunk)))
            .map(|this| {
                let shadow = theme::lifting_shadow(theme, shrunk);
                fold::sheet(
                    this,
                    Some(folding),
                    &[Corner::TopRight],
                    FOLD * scale,
                    shadow,
                    &paper,
                )
            })
            .children(face)
            .children(
                (moving.dotted && shows > 0.).then(|| dot(face_top, scale, theme).opacity(shows)),
            )
            // Selected as it comes back (undone), for a question about it.
            .when(landing && self.selected() == Some(id), |this| {
                this.child(confirm::mark(About::Row(id)))
            })
            .children(fold::corner(
                folding,
                Corner::TopRight,
                FOLD * scale,
                &paper,
            ))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(flight::envelope(width, height, shrunk, moving.spam, theme)),
            )
            .children(lift);
        room.child(sheet).into_any_element()
    }
}

/// The gold dot beside the first line of the selected message's sheet (which is `top` down it),
/// in the middle of the padding on its left; `scale` times its size.
fn dot(top: f32, scale: f32, theme: &Theme) -> gpui::Div {
    ui::selection_dot(theme)
        .size(px(ui::SELECTION_DOT * scale))
        .absolute()
        .left(px((SHEET_PADDING_X - ui::SELECTION_DOT) / 2. * scale))
        .top(px(
            top + (SUBJECT_LINE_HEIGHT - ui::SELECTION_DOT) / 2. * scale
        ))
}

/// Unread: its corner folded down, its subject semibold. What you sent or are writing has
/// nothing to read.
fn unread(email: &EmailSummary) -> bool {
    !email.seen && !email.is_outgoing()
}

/// Who a message in a list is from, at the start of the line under its subject: the sender's
/// name, or their address when there's no name; or, sent, whom it's to: `To Jana and 2 more`.
#[derive(Debug, PartialEq)]
struct Who {
    /// Sent (or being written): "To" first.
    to: bool,
    /// The name; without one, the address (`address`); "No recipients" for a draft without any.
    label: String,
    /// Whose name it is: the sender's address, or the first recipient's (empty with none). Their
    /// card shows that one (`hover_card::Of`).
    address: String,
    /// How many more it's to.
    more: usize,
}

fn who(email: &EmailSummary, by_recipient: bool) -> Who {
    let of = |to: bool, address: &address::Address, more: usize| {
        let name = address.name.trim();
        Who {
            to,
            label: if name.is_empty() {
                address.email.clone()
            } else {
                name.to_string()
            },
            address: address.email.clone(),
            more,
        }
    };
    if !(by_recipient && email.is_outgoing()) {
        return of(false, &email.from, 0);
    }
    match address::parse_list(&email.to).split_first() {
        Some((first, rest)) => of(true, first, rest.len()),
        None => Who {
            to: false,
            label: "No recipients".into(),
            address: String::new(),
            more: 0,
        },
    }
}

/// `who` it's from, at most `WHO_WIDTH` wide (and their picture), the name cut short with an
/// ellipsis; `scale` times its size. Before it, their picture (`EmailSummary::contact`'s, as
/// beside their messages; with none, the silhouette; mine, mine: `avatars::me`), or a new
/// sender's mark in its place (`references/list-pictures.html`, Beside the name, tuned). Mine
/// `by_recipient` (in Writings' lists), "To" and then whom it's to, their picture between. Its
/// name as dark as a heading (a little darker than the text after it), a new sender's purple.
/// Listed (`card`: whether it's the selected row), the mouse resting on it shows its contact's
/// card: the sender's (mine, my own), or, by recipient, the first recipient's.
fn render_who(
    email: &EmailSummary,
    by_recipient: bool,
    scale: f32,
    card: Option<bool>,
    new_sender: bool,
    cx: &App,
) -> AnyElement {
    let theme = theme(cx);
    let Who {
        to,
        label,
        address,
        more,
    } = who(email, by_recipient);
    // Whose picture and card: `EmailSummary::contact` is mine's first recipient's.
    let contact = if email.is_outgoing() && !by_recipient {
        crate::avatars::me(cx)
    } else {
        email.contact
    };
    let fixed = |text: String| div().flex_none().child(text);
    let id = email.id;
    // Where the selected one's name and picture are is logged, for the tests to rest the mouse on.
    let picture = if new_sender {
        new_sender_mark(theme, scale).mr(px((MARK_GAP - WHO_GAP) * scale))
    } else {
        let size = PICTURE_SIZE * scale;
        match contact {
            Some(contact) => margin::picture_of(size, crate::avatars::of(contact, cx), theme),
            None => margin::picture(size, theme),
        }
        .mr(px((PICTURE_GAP - WHO_GAP) * scale))
    }
    .relative()
    .when(card == Some(true), |this| {
        this.child(layout::logged(format!("picture of email {id} in the list")))
    });
    let what = if by_recipient { "recipient" } else { "sender" };
    let name = div()
        .relative()
        .flex_shrink(1.)
        .min_w_0()
        .truncate()
        .child(label)
        .when(card == Some(true), |this| {
            this.child(layout::logged(format!("{what} of email {id} in the list")))
        });
    let who = div()
        .flex_none()
        .max_w(px((WHO_WIDTH + PICTURE_SIZE + PICTURE_GAP) * scale))
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(WHO_GAP * scale))
        .text_color(if new_sender {
            theme.new_sender
        } else {
            theme.heading
        })
        .when(to, |this| {
            this.child(
                fixed("To".into())
                    .relative()
                    .when(card == Some(true), |this| {
                        this.child(layout::logged(format!("To of email {id} in the list")))
                    }),
            )
        })
        .child(picture)
        .child(name)
        .when(more > 0, |this| {
            this.child(fixed(format!("and {more} more")))
        });
    match (card, contact) {
        (Some(_), Some(contact)) => {
            let of = crate::hover_card::Of::new(contact, address);
            who.id(SharedString::from(format!("{what} of email {id}")))
                .on_hover(move |hovered: &bool, window, cx| {
                    crate::hover_card::over(of.clone(), *hovered, window, cx)
                })
                .into_any_element()
        }
        _ => who.into_any_element(),
    }
}

/// Who a message in a list is from (or to), at the start of the line under its subject: at most
/// this wide, their picture before it this big, this far from the name (between the rest, as
/// "To" and the name, `WHO_GAP`).
const WHO_WIDTH: f32 = 300.;
const PICTURE_SIZE: f32 = 24.;
const PICTURE_GAP: f32 = 6.;
const WHO_GAP: f32 = 5.;
/// The faint chevron between who it's from and the start of its text, and the room on each side
/// of it (the icon's own blank sides, about 6 px, add to it).
const CHEVRON_SIZE: f32 = 15. * UI_SCALE;
const CHEVRON_GAP: f32 = 2.;
/// A new sender's question mark in a circle, before their name in their picture's place: the
/// circle about as tall as the name's letters from the tops of the capitals to the bottoms of
/// the descenders, the line no taller for it (the line is taller still, and its glow takes no
/// room).
const MARK_SIZE: f32 = 18. * UI_SCALE;
/// From the mark to the name.
const MARK_GAP: f32 = 6.;
/// The mark lower than the middle of the line, which is the middle of the capitals (Atkinson's
/// are there): halfway to the middle of the lowercase letters, most of a name.
const MARK_DROP: f32 = 1.;
/// How far the mark's glow spreads, in and out from its circle.
const MARK_GLOW: f32 = 3.;

/// A new sender's mark, before their name in a list: a question mark in a circle, glowing a
/// little at its edge, outside and in. The glow is the shadows of a disk the icon's circle's
/// size under it, the sheet's color (a shadow fills what it's under: the disk hides that, and
/// the inner shadow is drawn on it). `scale` times its size.
fn new_sender_mark(theme: &Theme, scale: f32) -> gpui::Div {
    let mark = MARK_SIZE * scale;
    // The icon's circle, through the middle of its stroke: 10 of its 24 across, from the middle.
    let circle = mark * 20. / 24.;
    let inset = (mark - circle) / 2.;
    let glow = |blur: f32, alpha: f32, inset: bool| BoxShadow {
        color: theme.new_sender_glow.opacity(alpha),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur * scale),
        spread_radius: px(0.),
        inset,
    };
    div()
        .flex_none()
        .relative()
        .top(px(MARK_DROP * scale))
        .size(px(mark))
        .child(
            div()
                .absolute()
                .top(px(inset))
                .left(px(inset))
                .size(px(circle))
                .rounded_full()
                .bg(theme.sheet)
                .shadow(vec![glow(MARK_GLOW, 1., false), glow(MARK_GLOW, 0.5, true)]),
        )
        .child(icon("icons/circle-help.svg", mark, theme.new_sender))
}

/// An unread message's sheet has its top right corner folded down over it, this far along each
/// edge, showing the paper's blue lining (`fold.rs`).
const FOLD: f32 = 20.;

/// A message's sheet lying flat: the subject's line and the preview's, and the room around them.
pub const SHEET_HEIGHT: f32 =
    2. * SHEET_PADDING_Y + SUBJECT_LINE_HEIGHT + LINE_GAP + PREVIEW_LINE_HEIGHT;

/// The room at the bottom of the list, below its last row (at its top it's `ui::PAGE_TOP`): room
/// for the drawers, which are over every list (`root/drawers.rs`).
pub const LIST_BOTTOM: f32 = ui::DRAWERS_HEIGHT;
/// About how tall an empty list's line is (with its drawing, or without, the search's), and
/// "Loading more…": they're alone at the start or the end, so being out by a little doesn't move
/// the messages around them.
pub const EMPTY_HEIGHT: f32 = 110.;
pub const EMPTY_DRAWN_HEIGHT: f32 = EMPTY_HEIGHT + empty::HEIGHT + EMPTY_DRAWING_GAP - 20.;
/// The room between an empty list's drawing and its line.
const EMPTY_DRAWING_GAP: f32 = 14.;
const MORE_HEIGHT: f32 = 54.;

/// What `mailbox` says under its name of how long it keeps mail: the Trash and Spam delete it for
/// good after `TRASH_DAYS` (`mail::purge_hourly`).
fn days_note(mailbox: Mailbox) -> Option<String> {
    let place = match mailbox {
        Mailbox::Trash => "the Trash",
        Mailbox::Junk => "Spam",
        _ => return None,
    };
    Some(format!(
        "Messages in {place} are deleted for good after {TRASH_DAYS} days."
    ))
}

/// How tall row `index` of a list is: a message's sheet and the gap under it; a heading, with
/// the room above it (`heading_above`) and under it; a list's name, with the room under it for
/// its line (and the Trash's or Spam's note).
fn row_height(rows: &[Row], index: usize) -> f32 {
    match &rows[index] {
        Row::Email(_) => SHEET_HEIGHT + SHEET_GAP,
        Row::Heading(_) => heading_above(rows, index) + HEADING_LINE_HEIGHT + HEADING_BOTTOM,
        Row::Title(mailbox) if days_note(*mailbox).is_some() => {
            TITLE_TOP + TITLE_LINE_HEIGHT + NOTE_ABOVE + NOTE_LINE_HEIGHT + NOTE_BOTTOM
        }
        Row::Title(_) => TITLE_TOP + TITLE_LINE_HEIGHT + TITLE_BOTTOM,
        Row::Card(height) => *height,
        Row::Empty { drawing: None, .. } => EMPTY_HEIGHT,
        Row::Empty { .. } => EMPTY_DRAWN_HEIGHT,
        Row::More => MORE_HEIGHT,
        Row::DeleteAll => DELETE_ALL_ABOVE + ui::DANGER_BUTTON_HEIGHT,
        // Its room closing up: as good as gone already, for gliding through the list.
        Row::Leaving(_) => 0.,
    }
}

/// The rows `listed` (of `emails`), with those `leaving` the list among them, each where its row
/// was: before the nearest row that was under it that's there still, or after the nearest above.
fn with_leaving(listed: &[Row], emails: &[EmailSummary], leaving: &[Leaving]) -> Vec<Row> {
    let mut rows = listed.to_vec();
    for (index, row) in leaving.iter().enumerate() {
        let at: HashMap<RowKey, usize> = rows
            .iter()
            .enumerate()
            .map(|(at, row)| (row_key(row, emails, leaving), at))
            .collect();
        let place = row
            .below
            .iter()
            .find_map(|key| at.get(key).copied())
            .or_else(|| row.above.iter().find_map(|key| Some(at.get(key)? + 1)))
            .unwrap_or(rows.len());
        rows.insert(place, Row::Leaving(index));
    }
    rows
}

/// Laid over what it's a child of, it notes where the middle of that is drawn, for the envelope
/// that lifts off from there or lands there.
fn record_lift(lift: Lift) -> impl IntoElement {
    canvas(
        move |bounds, _, _| lift.set(Some(bounds.center())),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What `row` is (`RowKey`), its messages in `emails` and `leaving`.
fn row_key(row: &Row, emails: &[EmailSummary], leaving: &[Leaving]) -> RowKey {
    match row {
        Row::Title(mailbox) => RowKey::Title(*mailbox),
        Row::Card(_) => RowKey::Card,
        Row::Heading(title) => RowKey::Heading(title.clone()),
        Row::Email(index) => RowKey::Thread(emails[*index].thread_id),
        Row::Empty { .. } => RowKey::Empty,
        Row::More => RowKey::More,
        Row::DeleteAll => RowKey::DeleteAll,
        Row::Leaving(index) => RowKey::Leaving(leaving[*index].email.id),
    }
}

/// The room above a heading: none over the first row, a little under a drawer's name (which has
/// room under it already, for its line).
fn heading_above(rows: &[Row], index: usize) -> f32 {
    match index.checked_sub(1).map(|before| &rows[before]) {
        None => 0.,
        Some(Row::Title(_) | Row::Card(_)) => HEADING_UNDER_TITLE,
        Some(_) => HEADING_GAP,
    }
}

/// Where each row starts, down from the top of the first, and where the last one ends.
fn row_tops(rows: &[Row]) -> Vec<f32> {
    list_scroll::tops((0..rows.len()).map(|index| row_height(rows, index)))
}

/// How far down a list is scrolled (`list_scroll::scroll_of`).
fn scroll_of(rows: &[Row], offset: ListOffset) -> f32 {
    list_scroll::scroll_of(&row_tops(rows), offset)
}

/// gpui's offset for a list scrolled `scroll` down (`scroll_of`).
fn list_offset(rows: &[Row], scroll: f32) -> ListOffset {
    list_scroll::list_offset(&row_tops(rows), scroll)
}

/// ⌃D (`down`) or ⌃U: how far down the list goes (`list_scroll::half_page`).
fn half_page(rows: &[Row], scroll: f32, page: f32, bottom: f32, down: bool) -> f32 {
    list_scroll::half_page(&row_tops(rows), scroll, page, bottom, down)
}

/// ⌃D (`down`) or ⌃U: the message (its index in the list's emails) selected as the list goes
/// half a page from `scroll` (`list_scroll::selected_after_half_page`), from the selected row
/// (`selected`, its place in `rows`). None in a list with no messages.
fn selected_after_half_page(
    rows: &[Row],
    selected: Option<usize>,
    scroll: f32,
    page: f32,
    down: bool,
) -> Option<usize> {
    let messages = (rows.iter().enumerate())
        .filter(|(_, row)| matches!(row, Row::Email(_)))
        .map(|(place, _)| place);
    let tops = row_tops(rows);
    let row = list_scroll::selected_after_half_page(
        &tops,
        messages,
        SHEET_HEIGHT,
        selected,
        scroll,
        page,
        down,
    )?;
    match rows[row] {
        Row::Email(index) => Some(index),
        _ => None,
    }
}

/// How many messages a thread has, on a little stack of two cards: the count on the front one,
/// another peeking out from behind it, up and to the right ("there's more").
fn thread_stack(count: usize, color: gpui::Hsla, scale: f32, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let offset = 3. * scale;
    let card = || {
        div()
            .min_w(ui_px(20.) * scale)
            .h(ui_px(17.) * scale)
            .px(px(5. * scale))
            .rounded(px(5. * scale))
            .border_1()
            .border_color(color.opacity(0.55))
    };
    div()
        .flex_none()
        .relative()
        .mt(px(-offset))
        .pt(px(offset))
        .pr(px(offset))
        .child(
            // The one behind, as wide as the front one.
            card()
                .absolute()
                .top_0()
                .right_0()
                .bottom(px(offset))
                .left(px(offset)),
        )
        .child(
            card()
                .relative()
                .bg(theme.sheet)
                .flex()
                .items_center()
                .justify_center()
                .text_size(ui_px(11.) * scale)
                .line_height(ui_px(15.) * scale)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color)
                .child(count.to_string()),
        )
        .into_any_element()
}

/// How far a list's line under its name is drawn in, the list open since `shown` (`None`: drawn
/// whole).
pub fn title_drawn(shown: Option<Instant>, window: &mut Window, cx: &App) -> f32 {
    match shown {
        Some(shown)
            if !cx.reduce_motion()
                && crate::now(cx).saturating_duration_since(shown) < underline::DRAW_IN =>
        {
            window.request_animation_frame();
            underline::drawn_in(crate::now(cx).saturating_duration_since(shown))
        }
        _ => 1.,
    }
}

/// A list's name over it, big and bold in the middle of the column, underlined in `ink` (its color
/// and the line's shadow), `drawn` of the way from the left; `code` names it in the log (`title
/// CODE at X,Y`). The room under it for its line is the caller's (`TITLE_BOTTOM`).
pub fn title(
    name: SharedString,
    code: &'static str,
    ink: (gpui::Hsla, Option<gpui::Hsla>),
    drawn: f32,
    theme: &Theme,
) -> gpui::Div {
    let (color, shadow) = ink;
    div().pt(px(TITLE_TOP)).flex().justify_center().child(
        div()
            .relative()
            .text_size(px(TITLE_SIZE))
            .line_height(px(TITLE_LINE_HEIGHT))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(theme.heading)
            .child(name)
            .child(
                canvas(
                    move |bounds, _, _| {
                        layout::log_position(format!("title {code}"), bounds.center());
                    },
                    move |bounds, _, window, _| {
                        underline::paint(bounds, drawn, color, shadow, window)
                    },
                )
                .absolute()
                .left(px(-underline::OVERHANG))
                .right(px(-underline::OVERHANG))
                .bottom(px(-underline::BELOW))
                .h(px(underline::HEIGHT)),
            ),
    )
}

/// What an empty list says, in one line, under a drawing of its mailbox's or Contacts' drawer's
/// (`empty.rs`), if it has one.
pub fn render_empty(words: SharedString, drawing: Option<empty::Drawn>, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(if drawing.is_some() { 30. } else { 50. }))
        .pb(px(30.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(EMPTY_DRAWING_GAP))
        .children(drawing.map(|drawn| empty::drawing(drawn, theme)))
        .child(
            div()
                .text_size(ui_px(22.))
                .line_height(ui_px(30.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(words),
        )
        .into_any_element()
}

/// A section's heading: a date, in capitals, small and regular, a little gray; it starts where
/// the text on the sheets does, `above` under the row before, and a faint line goes on from it
/// to the column's right edge, through its middle.
pub fn render_heading(above: f32, title: SharedString, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .pt(px(above))
        .pb(px(HEADING_BOTTOM))
        .pl(px(SHEET_PADDING_X))
        .flex()
        .items_center()
        .gap(px(HEADING_LINE_GAP))
        .text_size(px(HEADING_SIZE))
        .line_height(px(HEADING_LINE_HEIGHT))
        .text_color(theme.heading)
        .child(div().flex_none().child(title.to_uppercase()))
        .child(div().flex_1().h(px(1.)).bg(theme.separator))
        .into_any_element()
}

fn render_more(cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .py(px(16.))
        .flex()
        .justify_center()
        .text_size(ui_px(13.))
        .text_color(theme.placeholder)
        .child("Loading more…")
        .into_any_element()
}

/// Where each section starts: the first message (its index in the list's messages) under each
/// heading, and the first of all, in case it has none.
fn section_starts(rows: &[Row]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut new_section = true;
    for row in rows {
        match row {
            Row::Title(_) | Row::Card(_) | Row::Heading(_) | Row::Empty { .. } => {
                new_section = true
            }
            Row::Email(index) => {
                if new_section {
                    starts.push(*index);
                }
                new_section = false;
            }
            Row::More | Row::DeleteAll | Row::Leaving(_) => {}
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

/// Where the page goes on to once the message open is sorted (moved into another drawer or
/// mailbox) with its thread (`sorted`, every message it shows): the message that was listed under
/// it, in `before`, as it was (at `at`, the row it was opened from), still listed in `after`, as
/// it is now; with none under it, the first in the list. `None` with nothing left there (but what
/// was sorted): back to the list, which says it's empty.
pub fn next_after_sorting(
    before: &[EmailId],
    after: &[EmailId],
    sorted: &[EmailId],
    at: Option<EmailId>,
) -> Option<EmailId> {
    let left = |id: &&EmailId| !sorted.contains(id) && after.contains(id);
    // Where it was: the row opened, or the first of its thread's.
    let place = at
        .filter(|at| sorted.contains(at))
        .and_then(|at| before.iter().position(|id| *id == at))
        .or_else(|| before.iter().position(|id| sorted.contains(id)));
    let under = place.map_or(&[][..], |place| &before[place + 1..]);
    under
        .iter()
        .find(left)
        // Under the last loaded: the next page's first, read in since.
        .or_else(|| {
            place.and_then(|_| {
                after
                    .iter()
                    .find(|id| !before.contains(id) && !sorted.contains(id))
            })
        })
        .or_else(|| after.iter().find(|id| !sorted.contains(id)))
        .copied()
}

/// A page of a mailbox's messages (or a contact's), after `after` (the last one loaded).
fn load(
    store: &Store,
    mode: &ListMode,
    after: Option<&EmailSummary>,
    limit: usize,
) -> Vec<EmailSummary> {
    let loaded = match mode {
        ListMode::Mailbox(mailbox) => store
            .emails_after(*mailbox, after, limit)
            .log_err(format_args!("load {}", mailbox.code())),
        ListMode::Contact(id) => store
            .contact_emails_after(*id, after, limit)
            .log_err(format_args!("load contact {id}'s mail")),
        ListMode::Search(_) => None,
    };
    loaded.unwrap_or_default()
}

/// Sort through (the inbox, the home page) or Get back to: all of it, newest first, read or not,
/// in one list under the drawer's name, a new sender's mail (not approved yet) like anyone's. A
/// message stays listed until it's moved out (archived, or put in the other drawer). Empty, it's
/// the drawer's drawing (inbox zero), and nothing else shows (not the news).
fn whole_list(store: &Store, mailbox: Mailbox) -> (Vec<EmailSummary>, Vec<Row>) {
    let emails = load(store, &ListMode::Mailbox(mailbox), None, INBOX_LIMIT);
    let mut rows = vec![Row::Title(mailbox)];
    if emails.is_empty() {
        rows.push(empty_row(mailbox));
    }
    rows.extend((0..emails.len()).map(Row::Email));
    (emails, rows)
}

/// What an empty mailbox's list says, under its drawing (`empty.rs`).
fn empty_row(mailbox: Mailbox) -> Row {
    Row::Empty {
        words: empty::words(mailbox).into(),
        drawing: Some(mailbox),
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
    // Its name heads it.
    let mut rows = vec![Row::Title(mailbox)];
    if emails.is_empty() {
        rows.push(empty_row(mailbox));
        return rows;
    }
    rows.extend(dated_rows(emails, now));
    if has_more {
        rows.push(Row::More);
    }
    // All of it, loaded or not.
    if matches!(mailbox, Mailbox::Trash | Mailbox::Junk) {
        rows.push(Row::DeleteAll);
    }
    rows
}

/// A contact's page: their card, then their mail under headings by date, and the end of what's
/// loaded when there's more; with none (someone added by hand), what that means. Mine, my card
/// alone, my `signatures` on it.
fn contact_rows(
    contact: &Contact,
    signatures: &[(Language, String)],
    emails: &[EmailSummary],
    has_more: bool,
    now: DateTime<Local>,
) -> Vec<Row> {
    let mut rows = vec![Row::Card(contact_card::height(contact, signatures))];
    if contact.me {
        return rows;
    }
    if emails.is_empty() {
        rows.push(Row::Empty {
            words: "Nothing from them yet.".into(),
            drawing: None,
        });
        return rows;
    }
    rows.extend(dated_rows(emails, now));
    if has_more {
        rows.push(Row::More);
    }
    rows
}

/// Messages under headings by date: Today, Yesterday, Last week, October 2025.
fn dated_rows(emails: &[EmailSummary], now: DateTime<Local>) -> Vec<Row> {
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
    rows
}

fn search_rows(store: &Store, query: &str) -> (Vec<EmailSummary>, Vec<Row>) {
    if query.trim().is_empty() {
        return (
            Vec::new(),
            vec![Row::Empty {
                words: "Search all mail.".into(),
                drawing: None,
            }],
        );
    }
    let emails = store
        .search(query, SEARCH_LIMIT)
        .log_err("search the mail")
        .unwrap_or_default();
    let rows = if emails.is_empty() {
        vec![Row::Empty {
            words: format!("Nothing matches “{}”.", query.trim()).into(),
            drawing: None,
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
        self.keep_gliding(window, cx);
        self.drop_left(crate::now(cx));
        self.note_dot(window);
        self.marked_rows = match self.marks.is_empty() {
            true => HashSet::new(),
            false => (self
                .marks
                .all(self.cursor_thread().as_ref(), &self.threads()))
            .into_iter()
            .collect(),
        };
        // A contact's page: h and l go from contact to contact there (`keys::NextContact`).
        let context = match self.mode {
            ListMode::Contact(_) => "MailList ContactPage",
            _ => "MailList",
        };
        div()
            .key_context(context)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next_section))
            .on_action(cx.listener(Self::select_previous_section))
            .on_action(cx.listener(Self::select_first_action))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::half_page_down))
            .on_action(cx.listener(Self::half_page_up))
            .on_action(cx.listener(Self::toggle_marking))
            .on_action(cx.listener(Self::unmark_selected))
            .on_action(cx.listener(Self::unmark_action))
            // Scrolled by hand, it stops gliding.
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.glide = None))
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
                    cx.processor(|this, index, window, cx| this.render_row(index, window, cx)),
                )
                .size_full()
                .pt(px(ui::PAGE_TOP))
                .pb(px(LIST_BOTTOM)),
            )
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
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
    fn a_row_shows_who_its_from_by_name_the_address_only_without_one() {
        let email = |mailbox, from: address::Address, to: &str| EmailSummary {
            id: EmailId(1),
            thread_id: crate::store::ThreadId(1),
            role: match mailbox {
                Mailbox::Sent => crate::store::Role::Sent,
                Mailbox::Drafts => crate::store::Role::Draft,
                _ => crate::store::Role::Received,
            },
            mailbox,
            thread_mailbox: Some(mailbox).filter(|mailbox| !mailbox.is_outgoing()),
            seen: true,
            from,
            to: to.into(),
            subject: "Hello".into(),
            preview: String::new(),
            received_at: chrono::Utc::now(),
            attachments: 0,
            sender_approved: true,
            trashed_from: None,
            thread_size: 1,
            contact: None,
            unsent: None,
        };
        // Listed in its own mailbox: Sent and Drafts are Writings'.
        let who_of = |mailbox, from, to| {
            who(
                &email(mailbox, from, to),
                Mailbox::WRITINGS.contains(&mailbox),
            )
        };
        let jana = || address::Address::new("Jana Nováková", "jana@example.sk");
        let nameless = || address::Address::new("  ", "bob@example.com");
        let me = || address::Address::new("Me", "me@example.com");
        let shown = |to, label: &str, address: &str, more| Who {
            to,
            label: label.into(),
            address: address.into(),
            more,
        };

        assert_eq!(
            who_of(Mailbox::Inbox, jana(), "Me <me@example.com>"),
            shown(false, "Jana Nováková", "jana@example.sk", 0)
        );
        assert_eq!(
            who_of(Mailbox::Inbox, nameless(), "Me <me@example.com>"),
            shown(false, "bob@example.com", "bob@example.com", 0)
        );
        // Sent: whom it's to, the first of them.
        assert_eq!(
            who_of(
                Mailbox::Sent,
                me(),
                "Jana Nováková <jana@example.sk>, bob@example.com, c@example.com"
            ),
            shown(true, "Jana Nováková", "jana@example.sk", 2)
        );
        assert_eq!(
            who_of(Mailbox::Drafts, me(), "bob@example.com"),
            shown(true, "bob@example.com", "bob@example.com", 0)
        );
        assert_eq!(
            who_of(Mailbox::Drafts, me(), ""),
            shown(false, "No recipients", "", 0)
        );
        // Mine anywhere else (a thread's row in the archive, a search's, the Trash): me, as
        // anyone's is them.
        let reply = email(
            Mailbox::Sent,
            me(),
            "Jana Nováková <jana@example.sk>, bob@example.com",
        );
        assert_eq!(who(&reply, false), shown(false, "Me", "me@example.com", 0));
        assert_eq!(
            who(&email(Mailbox::Drafts, me(), ""), false),
            shown(false, "Me", "me@example.com", 0)
        );
    }

    #[test]
    fn sort_through_lists_the_inbox_newest_first_read_or_not_and_nothing_else_at_inbox_zero() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let (emails, rows) = whole_list(&store, Mailbox::Inbox);
        assert_eq!(emails.len(), store.count(Mailbox::Inbox).unwrap());
        // Its drawer's name, then one list: unread and read, a new sender's among them.
        assert_eq!(rows[0], Row::Title(Mailbox::Inbox));
        assert!(headings(&rows).is_empty());
        assert_eq!(
            rows[1..],
            (0..emails.len()).map(Row::Email).collect::<Vec<_>>()
        );
        assert!(emails.iter().any(|email| email.seen));
        assert!(emails.iter().any(|email| !email.seen));
        assert!(emails.iter().any(|email| !email.sender_approved));
        assert!(
            emails
                .windows(2)
                .all(|pair| pair[0].received_at >= pair[1].received_at)
        );
        // Read, a message stays where it is.
        store.set_seen(emails[0].id, true).unwrap();
        assert_eq!(whole_list(&store, Mailbox::Inbox).0[0].id, emails[0].id);

        // Moving everything out is inbox zero, and that's all: no news under it.
        for email in &emails {
            let later = crate::store::ThreadState::at(Mailbox::Later);
            store.set_thread_state(email.thread_id, later).unwrap();
        }
        assert!(store.count(Mailbox::News).unwrap() > 0);
        let (zero, zero_rows) = whole_list(&store, Mailbox::Inbox);
        assert!(zero.is_empty());
        assert_eq!(zero_rows.len(), 2);
        assert_eq!(zero_rows[0], Row::Title(Mailbox::Inbox));
        assert!(
            matches!(&zero_rows[1], Row::Empty { words, drawing: Some(Mailbox::Inbox) }
                if words.as_ref() == "All sorted.")
        );
        // All of it is in Get back to now, newest first, under its drawer's name.
        let (later_emails, later_rows) = whole_list(&store, Mailbox::Later);
        assert_eq!(later_rows[0], Row::Title(Mailbox::Later));
        assert_eq!(later_emails.len(), emails.len() + 1);
        assert!(
            later_emails
                .windows(2)
                .all(|pair| pair[0].received_at >= pair[1].received_at)
        );
    }

    #[test]
    fn get_back_to_empty_says_so_and_nothing_more() {
        let store = Store::open_in_memory().unwrap();
        let (emails, rows) = whole_list(&store, Mailbox::Later);
        assert!(emails.is_empty());
        assert_eq!(rows[0], Row::Title(Mailbox::Later));
        assert!(matches!(
            &rows[1],
            Row::Empty { words, drawing: Some(Mailbox::Later) }
                if words.as_ref() == "Nothing to get back to."
        ));
    }

    #[test]
    fn an_empty_mailbox_shows_its_drawing_a_search_none() {
        for mailbox in Mailbox::ALL {
            let rows = mailbox_rows(mailbox, &[], false, Local::now());
            assert!(
                matches!(rows.last(), Some(Row::Empty { drawing: Some(drawn), .. }) if *drawn == mailbox),
                "{mailbox:?}"
            );
        }
        let store = Store::open_in_memory().unwrap();
        for query in ["", "nothing like it"] {
            let (_, rows) = search_rows(&store, query);
            assert!(matches!(rows[..], [Row::Empty { drawing: None, .. }]));
        }
    }

    #[test]
    fn the_trash_and_spam_end_with_permanently_delete_all_after_all_of_it() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        for mailbox in [Mailbox::Trash, Mailbox::Junk] {
            let emails = load(&store, &ListMode::Mailbox(mailbox), None, PAGE);
            assert!(!emails.is_empty());
            let rows = mailbox_rows(mailbox, &emails, false, Local::now());
            assert_eq!(rows.last(), Some(&Row::DeleteAll));
            assert_eq!(rows.iter().filter(|row| **row == Row::DeleteAll).count(), 1);
            // With more to load, under "Loading more…": it's for all of it.
            let rows = mailbox_rows(mailbox, &emails, true, Local::now());
            assert!(matches!(
                rows[rows.len() - 2..],
                [Row::More, Row::DeleteAll]
            ));
            assert!(
                (row_height(&rows, rows.len() - 1) - (DELETE_ALL_ABOVE + ui::DANGER_BUTTON_HEIGHT))
                    .abs()
                    < 0.01
            );
            // Empty, there's nothing to delete.
            let rows = mailbox_rows(mailbox, &[], false, Local::now());
            assert!(!rows.contains(&Row::DeleteAll));
        }
        // Nor anywhere else.
        let others = Mailbox::ALL
            .into_iter()
            .filter(|m| !matches!(m, Mailbox::Trash | Mailbox::Junk));
        for mailbox in others {
            let emails = load(&store, &ListMode::Mailbox(mailbox), None, PAGE);
            let rows = mailbox_rows(mailbox, &emails, false, Local::now());
            assert!(!rows.contains(&Row::DeleteAll), "{mailbox:?}");
        }
    }

    #[test]
    fn sorting_the_message_open_goes_on_to_the_one_under_it_or_the_first_or_the_list() {
        let ids = |ids: &[i64]| ids.iter().copied().map(EmailId).collect::<Vec<_>>();
        let next = |before: &[i64], after: &[i64], sorted: &[i64], at: Option<i64>| {
            let next = next_after_sorting(&ids(before), &ids(after), &ids(sorted), at.map(EmailId));
            next.map(|id| id.0)
        };
        let before = [1, 2, 3, 4, 5];
        // The one under it.
        assert_eq!(next(&before, &[1, 2, 4, 5], &[3], Some(3)), Some(4));
        // Its thread went with it (5 too, further down): past what's in it.
        assert_eq!(next(&before, &[1, 2, 5], &[3, 4, 9], Some(3)), Some(5));
        // Opened from a row of its thread's that isn't the current message: from that row.
        assert_eq!(next(&before, &[1, 3, 4, 5], &[2, 9], Some(7)), Some(3));
        // Still listed (a search finds it anywhere): the one under it all the same.
        assert_eq!(next(&before, &before, &[3], Some(3)), Some(4));
        // The last: the first of the list.
        assert_eq!(next(&before, &[1, 2, 3, 4], &[5], Some(5)), Some(1));
        // The last loaded, with more to load: the next page's first, read in as it reloaded.
        assert_eq!(next(&before, &[1, 2, 3, 4, 6], &[5], Some(5)), Some(6));
        // Nothing left: the list, empty.
        assert_eq!(next(&[3], &[], &[3], Some(3)), None);
        assert_eq!(next(&[3, 4], &[], &[3, 4], Some(3)), None);
        // Not in the list (it changed meanwhile): the first.
        assert_eq!(next(&before, &[1, 2], &[8], Some(8)), Some(1));
    }

    #[test]
    fn a_row_leaving_shrinks_where_it_was_and_its_room_never_pinches_it() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let now = Instant::now();
        let (before, rows) = whole_list(&store, Mailbox::Inbox);
        // The second message's thread archived: its row's gone, and leaves where it was, before
        // the one that was under it.
        let at = rows.iter().position(|row| *row == Row::Email(1)).unwrap();
        let second = Leaving::of(at, &rows, &before, &[], now, false).unwrap();
        crate::mail::apply(&store, crate::mail::MailAction::Archive, second.email.id)
            .unwrap()
            .unwrap();
        let (after, listed) = whole_list(&store, Mailbox::Inbox);
        assert!(after.iter().all(|e| e.thread_id != second.email.thread_id));
        let shown = with_leaving(&listed, &after, std::slice::from_ref(&second));
        assert_eq!(shown.len(), listed.len() + 1);
        assert_eq!(shown[at], Row::Leaving(0));
        assert_eq!(shown[..at], listed[..at]);
        assert_eq!(shown[at + 1..], listed[at..]);

        // The one under it goes too, as it's leaving: under it, the rows closing up under both.
        let leaving = std::slice::from_ref(&second);
        let third = Leaving::of(at + 1, &shown, &after, leaving, now, false).unwrap();
        let (_, without) = whole_list(&store, Mailbox::Inbox);
        let rest: Vec<Row> = without
            .iter()
            .filter(|row| !matches!(row, Row::Email(i) if after[*i].id == third.email.id))
            .cloned()
            .collect();
        let both = [second, third];
        let shown = with_leaving(&rest, &after, &both);
        assert_eq!(shown[at..at + 2], [Row::Leaving(0), Row::Leaving(1)]);
        assert_eq!(shown[at + 2], rest[at]);

        // The last: at the end, though a row of another kind's there now (the Drafts' last
        // draft, under its title: an empty list's drawing comes in under it).
        let last = rows.len() - 1;
        let leaving = Leaving::of(last, &rows, &before, &[], now, false).unwrap();
        let shown = with_leaving(&rows[..last], &before, std::slice::from_ref(&leaving));
        assert_eq!(shown.last(), Some(&Row::Leaving(0)));
        let alone = [Row::Title(Mailbox::Drafts), Row::Email(0)];
        let leaving = Leaving::of(1, &alone, &before, &[], now, false).unwrap();
        let emptied = [Row::Title(Mailbox::Drafts), empty_row(Mailbox::Drafts)];
        let shown = with_leaving(&emptied, &[], std::slice::from_ref(&leaving));
        assert_eq!(shown[..2], [Row::Title(Mailbox::Drafts), Row::Leaving(0)]);
        assert!(matches!(shown[2], Row::Empty { .. }));

        // Its date's heading over it alone goes with it: before the next heading.
        let dated = [
            Row::Title(Mailbox::Archive),
            Row::Heading("Today".into()),
            Row::Email(0),
            Row::Heading("Yesterday".into()),
            Row::Email(1),
        ];
        let leaving = Leaving::of(2, &dated, &before, &[], now, false).unwrap();
        let left = [
            Row::Title(Mailbox::Archive),
            Row::Heading("Yesterday".into()),
            Row::Email(0),
        ];
        let shown = with_leaving(&left, &before[1..], std::slice::from_ref(&leaving));
        assert_eq!(shown[1], Row::Leaving(0));
        assert_eq!(shown[2], Row::Heading("Yesterday".into()));

        // As it shrinks, its room closes up round it, never tighter than it is.
        let full = size(px(COLUMN_WIDTH), px(SHEET_HEIGHT));
        for step in 0..=flight::SHRINK_END as usize {
            let t = step as f32;
            let sheet = flight::shrinking(full, flight::shrunk(t)).height.as_f32();
            let room = flight::room(SHEET_HEIGHT, SHEET_GAP, t);
            assert!(room >= sheet, "{room} for a sheet {sheet} tall, {t} ms in");
        }
    }

    #[test]
    fn h_and_l_go_from_section_to_section() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        // Sort through is one list: nowhere to jump.
        let (_, rows) = whole_list(&store, Mailbox::Inbox);
        let starts = section_starts(&rows);
        assert_eq!(starts, [0]);
        assert_eq!(section_neighbor(&starts, 3, true), None);
        assert_eq!(section_neighbor(&starts, 3, false), Some(0));

        // Every mailbox's dates are sections (a drawer's under its name: the archive's, Spam's); a
        // heading on the next page doesn't repeat.
        for mailbox in [
            Mailbox::Archive,
            Mailbox::Sent,
            Mailbox::News,
            Mailbox::Junk,
        ] {
            let emails = load(&store, &ListMode::Mailbox(mailbox), None, PAGE);
            let rows = mailbox_rows(mailbox, &emails, true, Local::now());
            assert_eq!(rows[0], Row::Title(mailbox));
            assert!(matches!(rows[1], Row::Heading(_)), "{mailbox:?}");
            let starts = section_starts(&rows);
            assert_eq!(starts.len(), headings(&rows).len(), "{mailbox:?}");
            assert_eq!(starts[0], 0, "{mailbox:?}");
            assert!(starts.len() > 1, "{mailbox:?}");
        }
        // Search results are one section: nowhere to jump.
        let (_, rows) = search_rows(&store, "redesign");
        assert_eq!(section_starts(&rows), [0]);
        assert_eq!(section_neighbor(&[0], 1, true), None);
    }

    #[test]
    fn gpuis_offset_and_how_far_down_a_list_is_go_both_ways() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let emails = load(&store, &ListMode::Mailbox(Mailbox::Archive), None, PAGE);
        let rows = mailbox_rows(Mailbox::Archive, &emails, true, Local::now());
        let tops = row_tops(&rows);
        assert_eq!(tops.len(), rows.len() + 1);
        // The drawer's name and the room under it for its line; a date under it with a little
        // room above it; a message's row is its sheet and the gap.
        let name = TITLE_TOP + TITLE_LINE_HEIGHT + TITLE_BOTTOM;
        assert!((tops[1] - name).abs() < 0.01);
        let date = HEADING_UNDER_TITLE + HEADING_LINE_HEIGHT + HEADING_BOTTOM;
        assert!((tops[2] - tops[1] - date).abs() < 0.01);
        assert!((tops[3] - tops[2] - (SHEET_HEIGHT + SHEET_GAP)).abs() < 0.01);
        // A date after a message has the whole gap above it.
        let next_date = rows
            .iter()
            .skip(2)
            .position(|row| matches!(row, Row::Heading(_)));
        let next_date = next_date.unwrap() + 2;
        let height = tops[next_date + 1] - tops[next_date];
        assert!((height - (HEADING_GAP + HEADING_LINE_HEIGHT + HEADING_BOTTOM)).abs() < 0.01);
        for scroll in [
            0.,
            10.,
            tops[1],
            tops[1] + 1.,
            1234.5,
            tops[rows.len() - 1] + 3.,
        ] {
            let offset = list_offset(&rows, scroll);
            assert!(tops[offset.item_ix] <= scroll && scroll < tops[offset.item_ix + 1]);
            assert!((scroll_of(&rows, offset) - scroll).abs() < 0.01, "{scroll}");
        }
        assert_eq!(list_offset(&[], 0.).item_ix, 0);
    }

    #[test]
    fn half_a_page_down_or_up_as_far_as_the_list_goes() {
        let rows: Vec<Row> = (0..40).map(Row::Email).collect();
        let row = SHEET_HEIGHT + SHEET_GAP;
        let page = 8. * row;
        let bottom = LIST_BOTTOM;
        // Down from the top: four messages on. And back up.
        assert_eq!(half_page(&rows, 0., page, bottom, true), 4. * row);
        assert_eq!(half_page(&rows, 4. * row, page, bottom, false), 0.);
        // At the top, the list can't go up.
        assert_eq!(half_page(&rows, 0., page, bottom, false), 0.);
        assert_eq!(half_page(&rows, row, page, bottom, false), 0.);
        // At the end, down: it stops at its end, the room under it on the page.
        let end = row_tops(&rows)[40] + bottom - page;
        assert_eq!(half_page(&rows, end - row, page, bottom, true), end);
        assert_eq!(half_page(&rows, end, page, bottom, true), end);
        // Under the drawers, its end goes further up the page, out from under them.
        let drawers = ui::DRAWERS_HEIGHT;
        let above_drawers = end + drawers - bottom;
        assert_eq!(half_page(&rows, end, page, drawers, true), above_drawers);
        // Shorter than the page: nowhere to go.
        assert_eq!(half_page(&rows[..3], 0., page, bottom, true), 0.);
        assert_eq!(half_page(&[], 0., page, bottom, true), 0.);
    }

    #[test]
    fn the_selection_goes_half_a_page_with_the_list() {
        // The list's name, then a heading over every ten messages.
        let mut rows = vec![Row::Title(Mailbox::Archive)];
        for index in 0..40 {
            if index % 10 == 0 {
                rows.push(Row::Heading(format!("Week {index}").into()));
            }
            rows.push(Row::Email(index));
        }
        let row_of = |index: usize| {
            rows.iter()
                .position(|row| matches!(row, Row::Email(i) if *i == index))
        };
        let tops = row_tops(&rows);
        let row = SHEET_HEIGHT + SHEET_GAP;
        let page = 8. * row;
        let half = |selected: usize, scroll: f32, down: bool| {
            selected_after_half_page(&rows, row_of(selected), scroll, page, down)
        };
        // Down from message 12, near the top of the page: four rows on, as the page goes. And
        // back up.
        let scroll = tops[row_of(12).unwrap()] - row;
        assert_eq!(half(12, scroll, true), Some(16));
        assert_eq!(half(16, scroll + page / 2., false), Some(12));
        // A heading between takes some of the way: the message nearest as far down the page.
        assert_eq!(half(8, tops[row_of(8).unwrap()], true), Some(11));
        // At the top, ⌃U: on to the first, the list going nowhere.
        assert_eq!(half(2, 0., false), Some(0));
        // At the end, ⌃D: on to the last.
        let end = tops[rows.len()] - page;
        assert_eq!(half(37, end, true), Some(39));
        // Off the page: from its nearest edge, so on the page as it'll be.
        assert_eq!(half(0, scroll, true), Some(15));
        assert_eq!(half(39, scroll, false), Some(15));
        // Nothing selected: from the top of the page.
        assert_eq!(
            selected_after_half_page(&rows, None, scroll, page, true),
            Some(15)
        );
        // No messages: nothing to select.
        assert_eq!(
            selected_after_half_page(&rows[..1], None, 0., page, true),
            None
        );
    }

    #[test]
    fn the_archive_pages_under_date_headings() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let now = Local::now();
        let first = load(&store, &ListMode::Mailbox(Mailbox::Archive), None, PAGE);
        assert_eq!(first.len(), PAGE);
        let rows = mailbox_rows(Mailbox::Archive, &first, true, now);
        assert_eq!(rows.first(), Some(&Row::Title(Mailbox::Archive)));
        assert!(matches!(rows.get(1), Some(Row::Heading(_))));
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
        all.extend(load(
            &store,
            &ListMode::Mailbox(Mailbox::Archive),
            first.last(),
            PAGE,
        ));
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
        while let page = load(
            &store,
            &ListMode::Mailbox(Mailbox::Archive),
            everything.last(),
            PAGE,
        ) && !page.is_empty()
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

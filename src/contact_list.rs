//! The Contacts tab (the toolbar's last, `⇧4`): its drawers are its groups
//! (`ContactStatus::DRAWERS`), the approved (where it opens), the new senders, the blocked and the
//! spammers (new senders whose mail was marked spam), each a list of its own, in alphabetical order
//! (`contacts::sort`), under their letters, headed by its name as a mailbox's list is; its search
//! finds anyone. Everyone who has written is one. Approved has me first, under Me (`Contact::me`),
//! and New contact (`n`) at the right end of its title's line. Each is on a card: their picture,
//! their name (or first address, without one) and all their addresses under it, by commas
//! (`card_addresses`), and on its right
//! whether their mail goes to News, and in a search's results, what they are if not simply known: a
//! new sender, blocked, a spammer. j/k (or ↓/↑) and the mouse move a selection, the gold dot beside
//! the selected card; h/l go from letter to letter, g/G to the first and the last; Return or Space
//! (or a click) opens their page (`ContactListEvent::Open`). As in a mail list (`marks.rs`), a
//! count goes as far (`3j`, `5G`), and `v` marks cards, gold, Escape unmarking them. `m` merges the
//! contacts marked (or a count's, from the selected one down: `3m`) into the first of them, once
//! asked (`ContactListEvent::Merge`, `Store::merge_contacts`). ⌃D/⌃U glide half a page down or up,
//! the selection going as far, as in a mail list (`list_scroll`).
//!
//! `q`, `s` and `e` move the contacts marked (or a count's, or the selected one) to Approved, New
//! senders or Blocked (`Root::move_contacts`): each card folds onto its picture, the selected
//! one's flying to the drawer (`send_off`, `flight::card`), and leaves the group's index, the
//! cards under it rising into its room (in a search's results, it stays, and unfolds again).
//! Undone, the picture flies back and the card unfolds out of it (`land`).

use std::time::Instant;

use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    ListAlignment, ListOffset, ListState, MouseButton, MouseMoveEvent, ScrollEvent, SharedString,
    Window, actions, canvas, div, list, prelude::*, px,
};

use crate::LogErr;
use crate::confirm::{self, About};
use crate::contacts;
use crate::debug_log as log;
use crate::empty;
use crate::flight::{self, Direction, Lift};
use crate::glide::{Glide, StillMouse};
use crate::keys::{HalfPageDown, HalfPageUp, NewContact};
use crate::layout::{self, Layout};
use crate::list_scroll;
use crate::mail_list::{
    self, HEADING_BOTTOM, HEADING_GAP, HEADING_LINE_HEIGHT, HEADING_UNDER_TITLE, OpenSelected,
    SHEET_GAP, SHEET_PADDING_X, SelectFirst, SelectLast, SelectNext, SelectNextSection,
    SelectPrevious, SelectPreviousSection, TITLE_BOTTOM, TITLE_LINE_HEIGHT, TITLE_TOP,
    ToggleMarking, Unmark, UnmarkSelected,
};
use crate::margin;
use crate::marks::{self, Marks};
use crate::store::{Contact, ContactId, ContactStatus, Store};
use crate::theme::{self, Theme, UI_SCALE, theme};
use crate::ui::{self, ButtonKind};

actions!(contact_list, [Merge]);

pub fn bind_keys(cx: &mut App) {
    let context = Some("ContactList");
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
        KeyBinding::new("v", ToggleMarking, context),
        KeyBinding::new("shift-v", UnmarkSelected, context),
        KeyBinding::new("escape", Unmark, context),
        KeyBinding::new("m", Merge, context),
        KeyBinding::new("ctrl-d", HalfPageDown, context),
        KeyBinding::new("ctrl-u", HalfPageUp, context),
    ]);
}

/// A contact's card: as tall as their picture and the room around it, the gap under it a list's.
const CARD_HEIGHT: f32 = 76.;
/// Their picture on it, in the middle of its height.
pub const PICTURE: f32 = 44.;
const PICTURE_GAP: f32 = 16.;
const NAME_SIZE: f32 = 18. * UI_SCALE;
const NAME_LINE_HEIGHT: f32 = 24. * UI_SCALE;
const ADDRESS_SIZE: f32 = 14. * UI_SCALE;
const ADDRESS_LINE_HEIGHT: f32 = 20. * UI_SCALE;
/// What an empty index (or search) says, and the room under the last card.
/// Under the last card, room for the drawers.
const LIST_BOTTOM: f32 = ui::DRAWERS_HEIGHT;

/// A card whose picture is flying to another drawer (or back to it): it folds onto it, and
/// leaves the index or stays (`flight::card`).
struct Moving {
    id: ContactId,
    started: Instant,
    direction: Direction,
    /// Still listed after it moves (a search's results): it keeps its room.
    stays: bool,
    /// Where its picture is, for the flight to take it from (the lead's alone).
    lift: Option<Lift>,
}

pub enum ContactListEvent {
    Open(ContactId),
    /// `m`: these contacts (two or more, in the index's order) to merge into the first, once
    /// asked.
    Merge(Vec<ContactId>),
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    /// The group's name (or "Contacts", searching), underlined in its color; in Approved (where
    /// one added goes), New contact (`n`) at the column's right end, on its line.
    Title,
    /// The letter over the contacts whose names start with it.
    Letter(SharedString),
    Contact(usize),
    /// What an empty index (or search) says, in one line, under its drawer's drawing (none,
    /// searching); in Approved with only me in it, under my card.
    Empty {
        words: SharedString,
        drawing: Option<ContactStatus>,
    },
}

pub struct ContactList {
    /// The drawer open: the contacts listed are its, but searching.
    group: ContactStatus,
    /// In alphabetical order.
    contacts: Vec<Contact>,
    rows: Vec<Row>,
    selected: Option<ContactId>,
    list_state: ListState,
    focus_handle: FocusHandle,
    /// When the index showed: the line under its name is drawn in from then.
    title_shown: Option<Instant>,
    /// What the search in the Contacts tab looks for (`set_query`): empty, everyone.
    query: String,
    /// Contacts marked (`v`).
    marks: Marks<ContactId>,
    /// The contacts marked as last logged (`marked contacts: …`).
    logged_marks: Vec<ContactId>,
    /// ⌃D or ⌃U: the index on its way half a page down or up, to that far down
    /// (`list_scroll::scroll_of`).
    glide: Option<(Glide, f32)>,
    /// Where the mouse was as ⌃D or ⌃U scrolled the index under it: it picks no card till it's
    /// moved.
    still_mouse: StillMouse,
    /// The search's field has the keyboard (`deselect`): no card is selected till one's picked
    /// (Return or ↓, the mouse), and reading the contacts again selects none.
    waiting: bool,
    /// The card with the gold dot as last logged (`gold dot on contact N`, `no gold dot on a
    /// contact`).
    logged_dot: Option<ContactId>,
    /// Cards whose pictures are flying, folding as they go, or unfolding as they come back.
    moving: Vec<Moving>,
}

impl EventEmitter<ContactListEvent> for ContactList {}

impl ContactList {
    /// Empty until it's shown (`show`).
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            group: ContactStatus::Known,
            contacts: Vec::new(),
            rows: Vec::new(),
            selected: None,
            list_state: ListState::new(0, ListAlignment::Top, px(1000.)),
            focus_handle: cx.focus_handle(),
            title_shown: None,
            query: String::new(),
            marks: Marks::default(),
            logged_marks: Vec::new(),
            glide: None,
            still_mouse: StillMouse::default(),
            waiting: false,
            logged_dot: None,
            moving: Vec::new(),
        }
    }

    /// The group whose drawer is open (but searching, the one before).
    pub fn group(&self) -> ContactStatus {
        self.group
    }

    /// Lists `group`'s contacts from the next reload: another's, its name's line drawn in again,
    /// from the top, its first selected.
    pub fn set_group(&mut self, group: ContactStatus, cx: &App) {
        if self.group == group {
            return;
        }
        self.group = group;
        self.selected = None;
        self.title_shown = Some(crate::now(cx));
        self.list_state.scroll_to(ListOffset::default());
    }

    /// `group`'s index opens: read again, its name's line drawn in again, from the top.
    pub fn show(&mut self, group: ContactStatus, cx: &mut Context<Self>) {
        self.set_group(group, cx);
        self.title_shown = Some(crate::now(cx));
        self.query.clear();
        self.marks.clear();
        self.waiting = false;
        self.reload(cx);
        self.list_state.scroll_to_reveal_item(0);
    }

    /// Lists only the contacts `query` finds (`contacts::matches`): the search, in the Contacts
    /// tab. Empty, everyone.
    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query.to_string();
        self.selected = None;
        self.reload(cx);
        self.list_state.scroll_to(ListOffset::default());
    }

    /// No card selected: the search shown, its field has the keyboard, and no gold dot is left on
    /// a card from before. Return or ↓ selects the first found (`select_top`), and the mouse
    /// moving over one picks it.
    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.waiting = true;
        cx.notify();
    }

    /// The search closed: the group's index again, its first selected if none is.
    pub fn end_search(&mut self, cx: &mut Context<Self>) {
        self.waiting = false;
        self.set_query("", cx);
        if self.selected().is_none() {
            self.select_top(cx);
        }
    }

    /// Reads the contacts again, the selection staying on the same one (or the one that took its
    /// place).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let index = self.selected_index();
        let scroll_top = self.list_state.logical_scroll_top();
        self.contacts = cx
            .global::<Store>()
            .contacts()
            .log_err("load the contacts")
            .unwrap_or_default();
        let (query, group) = (self.query.trim(), self.group);
        // A card leaving still has its place till its room's closed up.
        let leaving: Vec<ContactId> = (self.moving.iter())
            .filter(|moving| moving.direction == Direction::Away && !moving.stays)
            .map(|moving| moving.id)
            .collect();
        // Searching, anyone; else the group's.
        self.contacts.retain(|contact| match query {
            "" => contact.status() == group || leaving.contains(&contact.id),
            query => contacts::matches(contact, query),
        });
        self.rows = rows(&self.contacts, query, group);
        self.list_state.reset(self.rows.len());
        self.list_state.scroll_to(scroll_top);
        self.glide = None;
        match query {
            "" => log(format_args!(
                "loaded {} contacts in {}",
                self.contacts.len(),
                group.code()
            )),
            query => log(format_args!(
                "loaded {} contacts for search \"{query}\"",
                self.contacts.len()
            )),
        }
        // None while the search's field has the keyboard (`deselect`).
        if self.selected_index().is_none() && !self.contacts.is_empty() && !self.waiting {
            let index = index.unwrap_or(0).min(self.contacts.len() - 1);
            self.set_selected(self.contacts[index].id);
        }
        self.marks.keep(&self.ids());
        self.note_marks();
        cx.notify();
    }

    /// The contacts listed, in order: what `marks` go by.
    pub fn ids(&self) -> Vec<ContactId> {
        self.contacts.iter().map(|contact| contact.id).collect()
    }

    /// The contacts marked, in the list's order.
    fn marked(&self) -> Vec<ContactId> {
        match self.marks.is_empty() {
            true => Vec::new(),
            false => self.marks.all(self.selected.as_ref(), &self.ids()),
        }
    }

    /// Logs the contacts marked as they change: `marked contacts: 4, 7`, or `none`.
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
            log(format_args!("marked contacts: {ids}"));
            self.logged_marks = marked;
        }
    }

    /// How many are marked, and whether `v` is on, for the page to say.
    pub fn marks_status(&self) -> Option<(usize, bool)> {
        (!self.marks.is_empty()).then(|| (self.marked().len(), self.marks.marking()))
    }

    /// `v`: marking from the card the cursor's on, or, marking, stopped, those kept.
    fn toggle_marking(&mut self, _: &ToggleMarking, _: &mut Window, cx: &mut Context<Self>) {
        let Some(cursor) = self.selected() else {
            return;
        };
        self.marks.toggle(Some(&cursor), &self.ids());
        match self.marks.marking() {
            true => log(format_args!("marking from contact {cursor}")),
            false => log(format_args!("stopped marking")),
        }
        self.note_marks();
        cx.notify();
    }

    /// `⇧V`: the card the cursor's on unmarked (marking, it stops there, the others kept).
    fn unmark_selected(&mut self, _: &UnmarkSelected, _: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.selected();
        if !self.marks.unmark(cursor.as_ref(), &self.ids()) {
            return;
        }
        if let Some(id) = cursor {
            log(format_args!("unmarked contact {id}"));
        }
        self.note_marks();
        cx.notify();
    }

    /// Escape: none marked; with none, the page's Escape.
    fn unmark(&mut self, _: &Unmark, _: &mut Window, cx: &mut Context<Self>) {
        if !self.marks.clear() {
            return cx.propagate();
        }
        self.note_marks();
        cx.notify();
    }

    /// What a key does something to: the contacts marked, or `count` of them from the selected
    /// one down (`3m`), or the selected one; none without one selected.
    pub fn targets(&self, count: Option<usize>) -> Vec<ContactId> {
        match (self.marks.is_empty(), count, self.selected_index()) {
            (false, _, _) => self.marked(),
            (true, count, Some(index)) => (self.contacts[index..].iter())
                .take(count.unwrap_or(1))
                .map(|contact| contact.id)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Done to the contacts marked but `ids` (refused): only those are marked still, `v` off.
    pub fn keep_marked(&mut self, ids: &[ContactId], cx: &mut Context<Self>) {
        let cursor = self.selected();
        self.marks.narrow(ids, cursor.as_ref(), &self.ids());
        self.note_marks();
        cx.notify();
    }

    /// Contacts `ids` moved to another drawer, their pictures flying from `started`: each card
    /// listed folds onto its picture, `lead`'s flying off, and leaves the group's index (its room
    /// closing, the selection going on to the card under it), or stays in a search's results.
    /// Returns where `lead`'s picture is, for its flight; `None` if it isn't listed.
    pub fn send_off(
        &mut self,
        ids: &[ContactId],
        lead: ContactId,
        started: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Lift> {
        let listed = self.ids();
        let stays = !self.query.trim().is_empty();
        let lift = Lift::default();
        for &id in ids.iter().filter(|id| listed.contains(id)) {
            self.moving.retain(|moving| moving.id != id);
            self.moving.push(Moving {
                id,
                started,
                direction: Direction::Away,
                stays,
                lift: (id == lead).then(|| lift.clone()),
            });
        }
        // The selection goes on to the card under it (or the one above), past those leaving.
        if !stays && let Some(index) = self.selected_index() {
            let leaving = |contact: &&Contact| ids.contains(&contact.id);
            let next = (self.contacts[index..]
                .iter()
                .find(|contact| !leaving(contact)))
            .or_else(|| self.contacts[..index].iter().rev().find(|c| !leaving(c)));
            if let Some(next) = next.map(|contact| contact.id) {
                self.set_selected(next);
            }
        }
        self.reload(cx);
        listed.contains(&lead).then_some(lift)
    }

    /// Undone, contact `id` moved back from another drawer, their picture flying back from
    /// `started`: the index read again, their card selected and unfolding out of it as it lands,
    /// its room opening for it (or, listed still, a search's, fading out first). Returns where
    /// their picture goes, for its flight; `None` if they aren't listed.
    pub fn land(
        &mut self,
        id: ContactId,
        started: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Lift> {
        self.moving.retain(|moving| moving.id != id);
        let before = self.ids();
        self.reload(cx);
        if !self.ids().contains(&id) {
            return None;
        }
        self.select(id, cx);
        let lift = Lift::default();
        self.moving.push(Moving {
            id,
            started,
            direction: Direction::Back,
            stays: before.contains(&id),
            lift: Some(lift.clone()),
        });
        Some(lift)
    }

    /// Cards done moving are as they are again; those that left the index are gone from it.
    fn drop_moved(&mut self, cx: &mut Context<Self>) {
        let now = crate::now(cx);
        let over = |moving: &Moving| {
            let t = flight::elapsed(moving.started, now);
            flight::card(moving.direction, moving.stays, t).is_none()
        };
        if !self.moving.iter().any(over) {
            return;
        }
        let left = (self.moving.iter())
            .any(|moving| over(moving) && moving.direction == Direction::Away && !moving.stays);
        self.moving.retain(|moving| !over(moving));
        if left {
            self.reload(cx);
        }
    }

    /// `m`: the contacts marked, or a count's from the selected one down (`3m`), to merge into
    /// the one selected (the gold dot) if it's among them, else the first of them, once asked:
    /// its name, picture and addresses first are the ones kept (`Store::merge_contacts`). One
    /// alone has nothing to merge with.
    fn merge(&mut self, _: &Merge, _: &mut Window, cx: &mut Context<Self>) {
        let mut ids = self.targets(marks::take(cx));
        if let Some(dot) = self.selected()
            && let Some(at) = ids.iter().position(|&id| id == dot)
        {
            ids.remove(at);
            ids.insert(0, dot);
        }
        match ids[..] {
            [] => {}
            [id] => log(format_args!("nothing to merge contact {id} with")),
            _ => cx.emit(ContactListEvent::Merge(ids)),
        }
    }

    /// Contacts merged into `into` (`Store::merge_contacts`): none marked, the index read again,
    /// and it selected.
    pub fn merged(&mut self, into: ContactId, cx: &mut Context<Self>) {
        self.marks.clear();
        self.reload(cx);
        self.select(into, cx);
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected?;
        self.contacts.iter().position(|contact| contact.id == id)
    }

    /// Logs the gold dot (on the card selected) when it moves, or goes.
    fn note_dot(&mut self) {
        let dotted = self.selected();
        if dotted != self.logged_dot {
            self.logged_dot = dotted;
            match dotted {
                Some(id) => log(format_args!("gold dot on contact {id}")),
                None => log(format_args!("no gold dot on a contact")),
            }
        }
    }

    /// The contact selected, if any.
    pub fn selected(&self) -> Option<ContactId> {
        self.selected_index().map(|index| self.contacts[index].id)
    }

    /// Selects the first contact listed (the first found, searching).
    pub fn select_top(&mut self, cx: &mut Context<Self>) {
        self.select_index(0, cx);
    }

    /// The contact listed after `contact`, or before (`contacts::neighbor`): `h` and `l` on their
    /// page, opened from here. Moved to another drawer there, from where they were.
    pub fn neighbor(&self, contact: &Contact, forward: bool) -> Option<ContactId> {
        contacts::neighbor(&self.contacts, contact, forward)
    }

    /// Selects a contact's card, if it's listed.
    pub fn select(&mut self, id: ContactId, cx: &mut Context<Self>) {
        if let Some(index) = self.contacts.iter().position(|contact| contact.id == id) {
            self.select_index(index, cx);
        }
    }

    fn set_selected(&mut self, id: ContactId) {
        if self.selected != Some(id) {
            log(format_args!("selected contact {id}"));
        }
        self.selected = Some(id);
        // Marking, the cursor takes the cards it passes.
        self.note_marks();
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(contact) = self.contacts.get(index) else {
            return;
        };
        self.waiting = false;
        self.set_selected(contact.id);
        if let Some(row) = self.rows.iter().position(|row| *row == Row::Contact(index)) {
            self.reveal(row);
        }
        cx.notify();
    }

    /// Where each row starts, and where the last one ends (`list_scroll::tops`), by the rows'
    /// heights (all known: gpui's list knows only those it has drawn, none just after a reload).
    fn tops(&self) -> Vec<f32> {
        list_scroll::tops((0..self.rows.len()).map(|index| row_height(&self.rows, index)))
    }

    /// Scrolls row `row` into sight (stopping a glide on its way).
    fn reveal(&mut self, row: usize) {
        self.glide = None;
        let tops = self.tops();
        let (top, bottom) = (tops[row], tops[row + 1]);
        let scroll = list_scroll::scroll_of(&tops, self.list_state.logical_scroll_top());
        let viewport = self.list_state.viewport_bounds().size.height.as_f32();
        let to = if top < scroll || viewport <= 0. {
            top
        } else if bottom > scroll + viewport {
            bottom - viewport
        } else {
            return;
        };
        self.list_state
            .scroll_to(list_scroll::list_offset(&tops, to));
    }

    /// ⌃D and ⌃U: half a page down or up, the index gliding there, the selection going as far, so
    /// it keeps its place on the page (`list_scroll`). Again on the way, it goes on from where it
    /// was going. The mouse picks no card as they go by under it.
    fn scroll_half_page(&mut self, down: bool, window: &Window, cx: &mut Context<Self>) {
        let page = self.list_state.viewport_bounds().size.height.as_f32() - ui::PAGE_TOP;
        if page <= 0. {
            return;
        }
        let tops = self.tops();
        let now = list_scroll::scroll_of(&tops, self.list_state.logical_scroll_top());
        let from = self.glide.map_or(now, |(_, target)| target);
        // The room under the last card is its own.
        let to = list_scroll::half_page(&tops, from, page, 0., down);
        log(format_args!(
            "scrolled half a page {}",
            if down { "down" } else { "up" }
        ));
        let place_of = |index: usize| self.rows.iter().position(|row| *row == Row::Contact(index));
        let selected = self.selected_index().and_then(place_of);
        let cards = (self.rows.iter().enumerate())
            .filter(|(_, row)| matches!(row, Row::Contact(_)))
            .map(|(place, _)| place);
        let row = list_scroll::selected_after_half_page(
            &tops,
            cards,
            CARD_HEIGHT,
            selected,
            from,
            page,
            down,
        );
        if let Some(Row::Contact(index)) = row.map(|row| &self.rows[row])
            && let Some(contact) = self.contacts.get(*index)
        {
            self.waiting = false;
            self.set_selected(contact.id);
        }
        self.still_mouse.hold(window.mouse_position());
        if cx.reduce_motion() {
            self.glide = None;
            self.list_state
                .scroll_to(list_scroll::list_offset(&tops, to));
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

    /// On its way half a page down or up, the index goes on as far as it's got by now.
    fn keep_gliding(&mut self, window: &mut Window, cx: &App) {
        let Some((glide, target)) = self.glide else {
            return;
        };
        let now = crate::now(cx);
        let offset = list_scroll::list_offset(&self.tops(), glide.offset(target, now));
        self.list_state.scroll_to(offset);
        if glide.is_over(now) {
            self.glide = None;
        } else {
            window.request_animation_frame();
        }
    }

    /// j (`3j`: three).
    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let steps = marks::take(cx).unwrap_or(1);
        let next = self.selected_index().map_or(0, |index| index + steps);
        self.select_index(next.min(self.contacts.len().saturating_sub(1)), cx);
    }

    /// k (`3k`: three).
    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let steps = marks::take(cx).unwrap_or(1);
        let previous = self
            .selected_index()
            .map_or(0, |index| index.saturating_sub(steps));
        self.select_index(previous, cx);
    }

    /// l and h: the first contact of the next letter, or of this one (or the one before, from its
    /// first).
    fn step_letter(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(index) = self.selected_index() else {
            return;
        };
        if let Some(to) = letter_neighbor(&letter_starts(&self.rows), index, forward) {
            self.select_index(to, cx);
        }
    }

    fn select_next_letter(
        &mut self,
        _: &SelectNextSection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_letter(true, cx);
    }

    fn select_previous_letter(
        &mut self,
        _: &SelectPreviousSection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_letter(false, cx);
    }

    /// g, or with a count that one (`5g`: the fifth).
    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        let index = marks::take(cx).map_or(0, |count| count.saturating_sub(1));
        self.select_index(index.min(self.contacts.len().saturating_sub(1)), cx);
    }

    /// G, or with a count that one (`5G`: the fifth).
    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.contacts.len().saturating_sub(1);
        let index = marks::take(cx).map_or(last, |count| count.saturating_sub(1));
        self.select_index(index.min(last), cx);
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_index() {
            cx.emit(ContactListEvent::Open(self.contacts[index].id));
        }
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = Layout::for_window(window).sheet_width;
        // A letter goes with the cards under it, if they're all leaving (or comes with them).
        let letter_room = match &self.rows[index] {
            Row::Letter(_) => self.letter_room(index, crate::now(cx)),
            _ => None,
        };
        let content = match &self.rows[index] {
            Row::Title => {
                let drawn = mail_list::title_drawn(self.title_shown, window, cx);
                let theme = theme(cx);
                let (name, code, color) = match self.query.trim() {
                    "" => (
                        self.group.heading(),
                        self.group.code(),
                        theme.contacts_drawer(self.group).stroke,
                    ),
                    _ => ("Contacts", "contacts", theme.sections.contacts),
                };
                let adds = self.query.trim().is_empty() && self.group == ContactStatus::Known;
                div()
                    .relative()
                    .child(
                        mail_list::title(name.into(), code, (color, None), drawn, theme)
                            .pb(px(TITLE_BOTTOM)),
                    )
                    .when(adds, |this| this.child(new_contact_button(theme)))
                    .into_any_element()
            }
            Row::Letter(letter) => {
                let what = format!("letter {letter}");
                div()
                    .relative()
                    .child(mail_list::render_heading(
                        letter_above(&self.rows, index),
                        letter.clone(),
                        cx,
                    ))
                    // Where it is, for the tests: `letter Me`, `letter A`.
                    .child(
                        canvas(
                            move |bounds, _, _| layout::log_position(what, bounds.center()),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .into_any_element()
            }
            Row::Contact(contact) => {
                if let Some(moving) = self.render_moving(index, *contact, width, window, cx) {
                    return moving;
                }
                self.render_contact(*contact, cx)
            }
            Row::Empty { words, drawing } => {
                mail_list::render_empty(words.clone(), drawing.map(empty::Drawn::Contacts), cx)
            }
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .h(px(row_height(&self.rows, index) * letter_room.unwrap_or(1.)))
            .when_some(letter_room, |this, room| {
                this.overflow_hidden().opacity(room)
            })
            .child(div().w(px(width)).child(content))
            .into_any_element()
    }

    /// Row `row`, a letter: how much of its room it takes while every card under it is leaving
    /// the group's index, or coming back to it: as much as the most of theirs (`flight::card`).
    /// `None` otherwise: all of it.
    fn letter_room(&self, row: usize, now: Instant) -> Option<f32> {
        let mut room: Option<f32> = None;
        for under in &self.rows[row + 1..] {
            let Row::Contact(index) = under else {
                break;
            };
            let id = self.contacts[*index].id;
            let moving = (self.moving.iter()).find(|moving| moving.id == id && !moving.stays)?;
            let t = flight::elapsed(moving.started, now);
            let card = flight::card(moving.direction, false, t)?;
            room = Some(room.map_or(card.room, |room| room.max(card.room)));
        }
        room
    }

    /// Row `row`, contact `index`'s card, if its picture's flying: folding onto it, or unfolding
    /// out of it, in what's left of its room (`flight::card`), the picture in the middle of that.
    fn render_moving(
        &self,
        row: usize,
        index: usize,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let contact = &self.contacts[index];
        let moving = self.moving.iter().find(|moving| moving.id == contact.id)?;
        let t = flight::elapsed(moving.started, crate::now(cx));
        let card = flight::card(moving.direction, moving.stays, t)?;
        window.request_animation_frame();
        let theme = theme(cx);
        let full = CARD_HEIGHT + SHEET_GAP;
        let room = full * card.room;
        let bottom = if row + 1 == self.rows.len() {
            LIST_BOTTOM
        } else {
            0.
        };
        // The picture stays in the middle of what's left of the room (but its gap).
        let top = (room - SHEET_GAP) / 2. - CARD_HEIGHT / 2.;
        let picture = gpui::Bounds::new(
            gpui::point(px(SHEET_PADDING_X), px((CARD_HEIGHT - PICTURE) / 2.)),
            gpui::size(px(PICTURE), px(PICTURE)),
        );
        let image = margin::picture_of(PICTURE, crate::avatars::of(contact.id, cx), theme);
        let fold = flight::render_fold(
            self.card_face(index, false, cx).into_any_element(),
            gpui::size(px(width), px(CARD_HEIGHT)),
            0.,
            picture,
            image.into_any_element(),
            card.folded,
            card.opacity,
            moving.lift.clone(),
            theme,
        );
        Some(
            div()
                .w_full()
                .flex()
                .justify_center()
                .h(px(room + bottom))
                .child(
                    div()
                        .relative()
                        .w(px(width))
                        .child(div().absolute().left_0().top(px(top)).child(fold)),
                )
                .into_any_element(),
        )
    }

    /// A contact's card: picture, name and addresses, and what they are on the right.
    fn render_contact(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = self.contacts[index].id;
        let selected = self.selected == Some(id);
        let card = self
            .card_face(index, selected, cx)
            .id(("contact", id.0 as u64))
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                // Not if it's only been nudged since ⌃D or ⌃U.
                if this.selected != Some(id) && this.still_mouse.moved(event.position) {
                    this.set_selected(id);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_selected(id);
                cx.emit(ContactListEvent::Open(id));
            }))
            // Where it is, for a question about them (`m`, `e`).
            .child(confirm::mark(About::Contact(id)))
            .when(selected, |this| {
                // Where the selected one is, for the tests to click.
                this.child(
                    canvas(
                        move |bounds, _, _| {
                            layout::log_position(
                                format!("contact {id} in the list"),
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
        div().child(card).into_any_element()
    }

    /// What's on contact `index`'s card, on its paper (marked, gold), the gold dot beside it if
    /// it's `dotted`.
    fn card_face(&self, index: usize, dotted: bool, cx: &App) -> gpui::Div {
        let theme = theme(cx);
        let contact = &self.contacts[index];
        let id = contact.id;
        let picture = crate::avatars::of(id, cx);
        let paper = if self.marked().contains(&id) {
            theme.marked_sheet
        } else {
            theme.sheet
        };
        let name = div()
            .truncate()
            .text_size(px(NAME_SIZE))
            .line_height(px(NAME_LINE_HEIGHT))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(SharedString::from(contact.shown_name().to_string()));
        let address = card_addresses(contact).map(|addresses| {
            div()
                .truncate()
                .text_size(px(ADDRESS_SIZE))
                .line_height(px(ADDRESS_LINE_HEIGHT))
                .text_color(theme.secondary_text)
                .child(SharedString::from(addresses))
        });
        div()
            .relative()
            .h(px(CARD_HEIGHT))
            .px(px(SHEET_PADDING_X))
            .flex()
            .items_center()
            .gap(px(PICTURE_GAP))
            .bg(paper)
            .shadow(theme::card_shadow(theme))
            .child(margin::picture_of(PICTURE, picture, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(name)
                    .children(address),
            )
            .children(status_badges(contact, !self.query.trim().is_empty(), theme))
            .when(dotted, |this| {
                this.child(
                    ui::selection_dot(theme)
                        .absolute()
                        .left(px((SHEET_PADDING_X - ui::SELECTION_DOT) / 2.))
                        .top(px((CARD_HEIGHT - ui::SELECTION_DOT) / 2.)),
                )
            })
    }
}

/// The line under a contact's name on their card: all their addresses, in their order, by
/// commas. Without a name, the first is their name, so the others (none: no line).
fn card_addresses(contact: &Contact) -> Option<String> {
    let skip = usize::from(contact.name.trim().is_empty());
    let addresses = contact.addresses.get(skip..).unwrap_or_default();
    (!addresses.is_empty()).then(|| addresses.join(", "))
}

/// What a contact is, if not simply known: a new sender (not approved yet), blocked, a spammer (in
/// a search's results, which are from every drawer: `searching`; a group's are all alike); and in
/// the news (their mail goes to News).
fn status_badges(contact: &Contact, searching: bool, theme: &Theme) -> Vec<gpui::Div> {
    let mut badges = Vec::new();
    match contact.status() {
        _ if !searching => {}
        ContactStatus::New => badges.push(ui::badge(
            "New sender",
            theme.new_sender,
            theme.new_sender_background,
            1.,
        )),
        ContactStatus::Blocked => badges.push(ui::badge("Blocked", theme.heading, theme.hover, 1.)),
        ContactStatus::Spammer => badges.push(ui::badge(
            "Spammer",
            theme.danger,
            theme.danger_background,
            1.,
        )),
        ContactStatus::Known => {}
    }
    if contact.news && !contact.blocked {
        badges.push(ui::badge("News", theme.news_text, theme.news, 1.));
    }
    badges
}

/// New contact (`n`), on the index's title line at the column's right end (`Row::Title`).
fn new_contact_button(theme: &Theme) -> gpui::Div {
    div()
        .absolute()
        .top(px(TITLE_TOP))
        .right_0()
        .h(px(TITLE_LINE_HEIGHT))
        .flex()
        .items_center()
        .child(
            ui::key_button("new contact", "New contact", "N", ButtonKind::Plain, theme)
                .relative()
                .on_click(|_: &ClickEvent, window, cx| {
                    window.dispatch_action(Box::new(NewContact), cx)
                })
                .child(
                    canvas(
                        |bounds, _, _| {
                            layout::log_position("new contact button".into(), bounds.center())
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
        )
}

/// The index's rows: its name, then each letter over its contacts; or, with none, what that
/// means (searching: `query`), under the drawer's drawing (`empty.rs`). Approved, with only me
/// in it, has that under my card, allowing for me.
fn rows(contacts: &[Contact], query: &str, group: ContactStatus) -> Vec<Row> {
    let mut rows = vec![Row::Title];
    if contacts.is_empty() {
        let (words, drawing) = match (query, group) {
            ("", ContactStatus::Known) => ("No one approved yet.".into(), Some(group)),
            ("", ContactStatus::New) => ("No new senders.".into(), Some(group)),
            ("", ContactStatus::Blocked) => ("No one blocked.".into(), Some(group)),
            ("", ContactStatus::Spammer) => ("No spammers.".into(), Some(group)),
            (query, _) => (format!("No one matches “{query}”.").into(), None),
        };
        rows.push(Row::Empty { words, drawing });
        return rows;
    }
    let mut letter: Option<String> = None;
    for (index, contact) in contacts.iter().enumerate() {
        let this = contacts::letter(contact);
        if letter.as_ref() != Some(&this) {
            rows.push(Row::Letter(this.clone().into()));
            letter = Some(this);
        }
        rows.push(Row::Contact(index));
    }
    if query.is_empty() && group == ContactStatus::Known && contacts.iter().all(|c| c.me) {
        let words = "No one else yet.".into();
        rows.push(Row::Empty {
            words,
            drawing: Some(group),
        });
    }
    rows
}

/// The room above a letter: little under the index's name (which has its line's), more under
/// a card.
fn letter_above(rows: &[Row], index: usize) -> f32 {
    match index.checked_sub(1).map(|before| &rows[before]) {
        None => 0.,
        Some(Row::Title) => HEADING_UNDER_TITLE,
        Some(_) => HEADING_GAP,
    }
}

fn row_height(rows: &[Row], index: usize) -> f32 {
    let last = index + 1 == rows.len();
    match &rows[index] {
        Row::Title => TITLE_TOP + TITLE_LINE_HEIGHT + TITLE_BOTTOM,
        Row::Letter(_) => letter_above(rows, index) + HEADING_LINE_HEIGHT + HEADING_BOTTOM,
        Row::Contact(_) if last => CARD_HEIGHT + SHEET_GAP + LIST_BOTTOM,
        Row::Contact(_) => CARD_HEIGHT + SHEET_GAP,
        Row::Empty { drawing: None, .. } => mail_list::EMPTY_HEIGHT,
        Row::Empty { .. } => mail_list::EMPTY_DRAWN_HEIGHT,
    }
}

/// Where each letter starts: the first contact under it (by its place in the index).
fn letter_starts(rows: &[Row]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut new_letter = true;
    for row in rows {
        match row {
            Row::Letter(_) => new_letter = true,
            Row::Contact(index) if new_letter => {
                starts.push(*index);
                new_letter = false;
            }
            _ => {}
        }
    }
    starts
}

/// From contact `index`: the start of the next letter (`forward`), or of its own (the one
/// before, from its start).
fn letter_neighbor(starts: &[usize], index: usize, forward: bool) -> Option<usize> {
    if forward {
        starts.iter().find(|start| **start > index).copied()
    } else {
        starts.iter().rev().find(|start| **start < index).copied()
    }
}

impl Focusable for ContactList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ContactList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_gliding(window, cx);
        self.drop_moved(cx);
        self.note_dot();
        div()
            .key_context("ContactList")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next_letter))
            .on_action(cx.listener(Self::select_previous_letter))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::toggle_marking))
            .on_action(cx.listener(Self::unmark_selected))
            .on_action(cx.listener(Self::unmark))
            .on_action(cx.listener(Self::merge))
            .on_action(cx.listener(Self::half_page_down))
            .on_action(cx.listener(Self::half_page_up))
            // Scrolled by hand, it stops gliding.
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.glide = None))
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
                .pt(px(ui::PAGE_TOP)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(id: i64, name: &str) -> Contact {
        Contact {
            id: ContactId(id),
            name: name.into(),
            company: String::new(),
            addresses: vec![format!("{id}@example.com")],
            approved: true,
            news: false,
            blocked: false,
            spam: false,
            first_seen_at: None,
            has_picture: false,
            me: false,
        }
    }

    #[test]
    fn a_card_lists_all_their_addresses_by_commas_and_without_a_name_the_rest() {
        let mut jana = contact(1, "Jana");
        assert_eq!(card_addresses(&jana).as_deref(), Some("1@example.com"));
        jana.addresses.push("jana@work.example".into());
        jana.addresses.push("jana@home.example".into());
        assert_eq!(
            card_addresses(&jana).as_deref(),
            Some("1@example.com, jana@work.example, jana@home.example")
        );
        // Without a name the first is their name: the line has the others, and with none, no line.
        jana.name = " ".into();
        assert_eq!(
            card_addresses(&jana).as_deref(),
            Some("jana@work.example, jana@home.example")
        );
        jana.addresses.truncate(1);
        assert_eq!(card_addresses(&jana), None);
    }

    #[test]
    fn the_index_lists_contacts_under_their_letters_and_h_and_l_go_from_letter_to_letter() {
        let contacts = [
            contact(1, "Anna"),
            contact(2, "Adam"),
            contact(3, "Čestmír"),
            contact(4, "Cyril"),
            contact(5, "Zoe"),
        ];
        let rows = rows(&contacts, "", ContactStatus::Known);
        let letters: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Letter(letter) => Some(letter.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(letters, ["A", "C", "Z"]);
        assert_eq!(rows[0], Row::Title);
        let starts = letter_starts(&rows);
        assert_eq!(starts, [0, 2, 4]);
        assert_eq!(letter_neighbor(&starts, 1, true), Some(2));
        assert_eq!(letter_neighbor(&starts, 3, false), Some(2));
        assert_eq!(letter_neighbor(&starts, 2, false), Some(0));
        assert_eq!(letter_neighbor(&starts, 4, true), None);
        // The last card has room under it.
        let last = rows.len() - 1;
        assert!(row_height(&rows, last) > row_height(&rows, last - 1));
        // Nobody yet: the index says so, in one line, under its drawer's drawing.
        let known = ContactStatus::Known;
        let empty = |words: &str, drawing| Row::Empty {
            words: words.into(),
            drawing,
        };
        assert_eq!(
            super::rows(&[], "", known)[1],
            empty("No one approved yet.", Some(known))
        );
        // Searching: none found says so, with no drawing.
        assert_eq!(
            super::rows(&contacts, "a", known)[1],
            Row::Letter("A".into())
        );
        assert_eq!(
            super::rows(&[], "zz", known)[1],
            empty("No one matches “zz”.", None)
        );
        let new = super::rows(&contacts, "", ContactStatus::New);
        assert_eq!(new[1], Row::Letter("A".into()));
        let blocked = ContactStatus::Blocked;
        assert_eq!(
            super::rows(&[], "", blocked)[1],
            empty("No one blocked.", Some(blocked))
        );
        // Approved with only me in it: the drawing under my card, allowing for me.
        let me = Contact {
            me: true,
            ..contact(9, "Me")
        };
        let only_me = super::rows(std::slice::from_ref(&me), "", known);
        assert_eq!(
            only_me.last(),
            Some(&empty("No one else yet.", Some(known)))
        );
        assert!(!matches!(
            super::rows(&[me.clone(), contact(1, "Anna")], "", known).last(),
            Some(Row::Empty { .. })
        ));
        assert!(!matches!(
            super::rows(&[me], "m", known).last(),
            Some(Row::Empty { .. })
        ));
    }
}

//! The main window's history, as a browser's: the pages shown one after another (a mailbox's
//! list, a search's, a thread, a contact's page, the contacts' index, Settings), gone back and
//! forward through with the mouse's side buttons, as in Chrome, and with ⌘[ and ⌘]. gpui hands
//! the buttons over as `MouseButton::Navigate`: a mouse's buttons 4 and 5 (a Logitech MX Master's
//! side buttons, with nothing remapping them), or the swipe some mice's software sends instead (a
//! three-finger swipe too, where the trackpad's settings have it swipe between pages). Going
//! somewhere new from a place gone back to drops those that were ahead of it. Escape is still a
//! level up (`Root::go_back`), as the toolbar's back button is.
//!
//! The page is noted as it's drawn (`Root::note_place`): another place than the one the history
//! is at goes after it; the same one is kept as it is now (what's selected on it, the thread's
//! message read), so back lands where it was left. A message sorted from its page, or gone from
//! under it, gives its place to the page that went on (`History::replace_next`). A page over
//! another (a message being written on a page of its own, a contact being edited) isn't a place
//! of its own: back closes it, as Escape does, and forward does nothing there. A place that's
//! gone (its thread deleted, its contact merged into another) is skipped.

use gpui::{
    App, Context, Entity, Focusable, MouseButton, MouseDownEvent, NavigationDirection, Window,
};

use super::{Back, Page, Root};
use crate::compose::save_before_leaving;
use crate::email_view::EmailView;
use crate::keys::GoBack;
use crate::mail_list::ListMode;
use crate::store::{ContactId, ContactStatus, EmailId, Mailbox, StoreContext as _, ThreadId};
use crate::{LogErr, debug_log};

/// How many places the history keeps: past that, the oldest goes.
const KEPT: usize = 50;

/// Whether two of the history's places are the same place (another of the same thread's messages
/// read, another row selected), or another.
pub(super) trait SamePlace {
    fn same_place(&self, other: &Self) -> bool;
}

/// The places shown, the oldest first, and the one shown now.
pub(super) struct History<P> {
    places: Vec<P>,
    /// The place shown, by its index in `places`.
    at: usize,
    /// The next place noted takes the place of the one shown (`replace_next`).
    replacing: bool,
}

impl<P> Default for History<P> {
    fn default() -> Self {
        Self {
            places: Vec::new(),
            at: 0,
            replacing: false,
        }
    }
}

impl<P: SamePlace + Clone> History<P> {
    /// The window shows `here`: the place the history is at still, kept as it is now, or a new one
    /// after it, those that were ahead of it dropped. True for a new one.
    pub fn note(&mut self, here: P) -> bool {
        let replacing = std::mem::take(&mut self.replacing);
        if let Some(at) = self.places.get_mut(self.at)
            && at.same_place(&here)
        {
            *at = here;
            return false;
        }
        self.places.truncate(self.at + 1);
        if replacing {
            self.places.pop();
            // Gone on to the place before it (the list it was opened from): back there, rather
            // than there twice in a row.
            if (self.places.last()).is_some_and(|last| last.same_place(&here)) {
                self.places.pop();
            }
        }
        self.places.push(here);
        if self.places.len() > KEPT {
            self.places.remove(0);
        }
        self.at = self.places.len() - 1;
        true
    }

    /// The next place noted takes the place of the one shown, not after it: a message sorted
    /// from its page, the page gone on to the next; one gone from under it.
    pub fn replace_next(&mut self) {
        self.replacing = true;
    }

    /// The place before the one shown (`forward`: after it), by its index, if there's one.
    pub fn next(&self, forward: bool) -> Option<usize> {
        let index = if forward {
            self.at + 1
        } else {
            self.at.checked_sub(1)?
        };
        (index < self.places.len()).then_some(index)
    }

    pub fn place(&self, index: usize) -> P {
        self.places[index].clone()
    }

    /// The place shown, if any yet.
    pub fn shown(&self) -> Option<&P> {
        self.places.get(self.at)
    }

    /// The window went to place `index`.
    pub fn go(&mut self, index: usize) {
        self.at = index;
        self.replacing = false;
    }

    /// Place `index` is gone: it's left out from now on.
    pub fn forget(&mut self, index: usize) {
        self.places.remove(index);
        if index < self.at {
            self.at -= 1;
        }
    }

    /// Where the history is (counted from 1), and how many places it has.
    pub fn position(&self) -> (usize, usize) {
        (self.at + 1, self.places.len())
    }
}

/// What makes a place the one it is: the page, and the list it was opened from.
#[derive(Clone, Debug, PartialEq)]
enum Key {
    /// A mailbox's list, a contact's page, or the search's results (whatever it searches for).
    List(Listed),
    /// The contacts' index: a group's (`None`: searching).
    Contacts(Option<ContactStatus>),
    /// A thread, from a list (or a contact's page).
    Thread {
        thread: ThreadId,
        from: Listed,
        in_contacts: bool,
    },
    Settings,
}

/// The list a page is on, or was opened from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Listed {
    Mailbox(Mailbox),
    Contact(ContactId),
    Search,
}

impl Listed {
    fn of(mode: &ListMode) -> Self {
        match mode {
            ListMode::Mailbox(mailbox) => Self::Mailbox(*mailbox),
            ListMode::Contact(id) => Self::Contact(*id),
            ListMode::Search(_) => Self::Search,
        }
    }
}

/// A place in the main window, as it was left: enough to show it again so.
#[derive(Clone)]
pub(super) struct Place {
    key: Key,
    tab: Mailbox,
    in_contacts: bool,
    searching: bool,
    /// What the search said.
    query: String,
    /// The list (a mailbox's, a search's, a contact's page), and its row selected.
    mode: ListMode,
    selected: Option<EmailId>,
    /// The contacts' index: its group, and its card selected.
    group: ContactStatus,
    picked: Option<ContactId>,
    /// The page: the list, the index, a thread or Settings (never one over another).
    page: Page,
    /// Where Escape goes from a contact's page (`Root::back`), as it was.
    back: Vec<Back>,
    /// The thread the search was opened over (`Root::search_over`), for closing it to go back to.
    search_over: Option<Back>,
}

impl SamePlace for Place {
    fn same_place(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Place {
    /// What it is, in the log: `list inbox`, `email 7`, `contact 3`, `contacts known`, `search`,
    /// `settings`.
    fn describe(&self, cx: &App) -> String {
        match (&self.page, self.key.clone()) {
            (Page::Email(view), _) => format!("email {}", view.read(cx).id()),
            (_, Key::List(Listed::Mailbox(mailbox))) => format!("list {}", mailbox.code()),
            (_, Key::List(Listed::Contact(id))) => format!("contact {id}"),
            (_, Key::List(Listed::Search)) => "search".into(),
            (_, Key::Contacts(Some(group))) => format!("contacts {}", group.code()),
            (_, Key::Contacts(None)) => "contacts' search".into(),
            _ => "settings".into(),
        }
    }
}

impl Page {
    /// The page under one over another (a message being written on a page of its own, a contact
    /// being edited): what the history keeps of it.
    pub(super) fn settled(&self) -> Page {
        match self {
            Page::EditContact { back, .. } | Page::Compose { back, .. } => back.settled(),
            page => page.clone(),
        }
    }
}

impl Back {
    fn settled(&self) -> Back {
        Back {
            page: self.page.settled(),
            ..self.clone()
        }
    }
}

impl Root {
    /// Where the window is, as the history keeps it.
    fn place_here(&self, cx: &App) -> Place {
        let list = self.list.read(cx);
        let contacts = self.contacts.read(cx);
        let mode = list.mode().clone();
        let page = self.page.settled();
        let key = match &page {
            Page::Email(view) => Key::Thread {
                thread: view.read(cx).thread_id(),
                from: Listed::of(&mode),
                in_contacts: self.in_contacts,
            },
            Page::Settings { .. } => Key::Settings,
            Page::Contacts => Key::Contacts((!self.searching).then(|| contacts.group())),
            _ => Key::List(Listed::of(&mode)),
        };
        Place {
            key,
            tab: self.tab,
            in_contacts: self.in_contacts,
            searching: self.searching,
            query: match self.searching {
                true => self.search.read(cx).text().to_string(),
                false => String::new(),
            },
            selected: list.selected(),
            mode,
            group: contacts.group(),
            picked: contacts.selected(),
            page,
            back: self.back.iter().map(Back::settled).collect(),
            search_over: self.search_over.clone(),
        }
    }

    /// Notes the page shown in the history: a new place, or the same kept as it is now. As the
    /// window's drawn, and before going back or forward.
    pub(super) fn note_place(&mut self, cx: &App) {
        if self.history.note(self.place_here(cx))
            && let Some(here) = self.history.shown()
        {
            let (at, of) = self.history.position();
            debug_log(format_args!("history {at} of {of}: {}", here.describe(cx)));
        }
    }

    /// One of the mouse's side buttons, anywhere over the window: back or forward, as ⌘[ and ⌘].
    pub(super) fn side_button(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let MouseButton::Navigate(direction) = event.button else {
            return false;
        };
        let forward = direction == NavigationDirection::Forward;
        debug_log(format_args!(
            "mouse's {} button",
            if forward { "forward" } else { "back" }
        ));
        self.go_through_history(forward, window, cx);
        true
    }

    /// Back to the place before (`forward`: on to the one after), as a browser goes. Not under a
    /// question. A page over another closes going back, as with Escape, and stays going forward.
    pub(super) fn go_through_history(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let way = if forward { "forward" } else { "back" };
        if self.asking.is_some() {
            return;
        }
        if matches!(self.page, Page::Compose { .. } | Page::EditContact { .. }) {
            if !forward {
                self.go_back(&GoBack, window, cx);
            }
            return;
        }
        // What's being written in a reply is kept first; if it can't be, the page stays.
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.note_place(cx);
        while let Some(index) = self.history.next(forward) {
            let place = self.history.place(index);
            let described = place.describe(cx);
            if self.show_place(place, window, cx) {
                self.history.go(index);
                self.note_place(cx);
                let (at, of) = self.history.position();
                log::debug!("went {way} to {described}");
                debug_log(format_args!("history {at} of {of}: {described}"));
                return;
            }
            debug_log(format_args!("{described} is gone: passed over"));
            self.history.forget(index);
        }
        debug_log(format_args!("nothing to go {way} to"));
    }

    /// Shows `place` again, as it was left; false if it's gone.
    fn show_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let store = cx.store();
        if let ListMode::Contact(id) = place.mode
            && store
                .contact(id)
                .log_err("read a contact")
                .flatten()
                .is_none()
        {
            return false;
        }
        let view = match &place.page {
            Page::Email(view) => match thread_again(view, cx) {
                Some(view) => Some(view),
                None => return false,
            },
            _ => None,
        };
        self.open_menu = None;
        self.tab = place.tab;
        self.in_contacts = place.in_contacts;
        self.searching = place.searching;
        self.back = place.back;
        self.search_over = place.search_over;
        self.result_over = None;
        if place.searching {
            let placeholder = match place.in_contacts {
                true => "Search contacts",
                false => "Search all mail",
            };
            self.search.update(cx, |search, cx| {
                search.set_text(&place.query, place.query.len(), cx);
                search.set_placeholder(placeholder, cx);
            });
        }
        self.list.update(cx, |list, cx| {
            list.set_mode(place.mode, cx);
            if let Some(id) = place.selected {
                list.select(id, cx);
            }
            if list.selected().is_none() {
                list.select_first(cx);
            }
        });
        if place.in_contacts {
            self.contacts.update(cx, |contacts, cx| {
                contacts.show(place.group, cx);
                if place.searching && matches!(place.page, Page::Contacts) {
                    contacts.set_query(&place.query, cx);
                }
                match place.picked {
                    Some(id) => contacts.select(id, cx),
                    None => contacts.select_top(cx),
                }
            });
        }
        match (place.page, view) {
            (_, Some(view)) => self.show_email_view(view, window, cx),
            (Page::Settings { over_index, .. }, _) => self.open_settings(over_index, window, cx),
            (Page::Contacts, _) => {
                self.page = Page::Contacts;
                window.focus(&self.contacts.focus_handle(cx), cx);
            }
            _ => {
                self.page = Page::List;
                window.focus(&self.list.focus_handle(cx), cx);
            }
        }
        cx.notify();
        true
    }
}

/// A thread as it was left, read again; opened again from its message if its page went on from
/// it meanwhile (it was sorted there, and its view only fades out now). `None` if it's gone.
pub(super) fn thread_again(view: &Entity<EmailView>, cx: &mut App) -> Option<Entity<EmailView>> {
    let view = match view.read(cx).has_left() {
        true => EmailView::open(view.read(cx).id(), cx)?,
        false => view.clone(),
    };
    view.update(cx, |view, cx| view.reload(cx)).then_some(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place by its name, with what's selected on it.
    #[derive(Clone, Debug, PartialEq)]
    struct At(&'static str, u32);

    impl SamePlace for At {
        fn same_place(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }

    fn visited(places: &[At]) -> History<At> {
        let mut history = History::default();
        for place in places {
            history.note(place.clone());
        }
        history
    }

    fn shown(history: &History<At>) -> At {
        history.shown().cloned().expect("a place shown")
    }

    fn back(history: &mut History<At>) -> Option<At> {
        let index = history.next(false)?;
        history.go(index);
        Some(history.place(index))
    }

    fn forward(history: &mut History<At>) -> Option<At> {
        let index = history.next(true)?;
        history.go(index);
        Some(history.place(index))
    }

    #[test]
    fn another_place_goes_after_the_one_shown_the_same_one_is_kept_as_it_is_now() {
        let mut history = visited(&[At("inbox", 1), At("inbox", 3)]);
        assert_eq!(history.position(), (1, 1));
        assert_eq!(shown(&history), At("inbox", 3));
        assert!(history.note(At("email 3", 0)));
        assert!(!history.note(At("email 3", 4)));
        assert_eq!(history.position(), (2, 2));
        assert_eq!(back(&mut history), Some(At("inbox", 3)));
        assert_eq!(back(&mut history), None);
        assert_eq!(forward(&mut history), Some(At("email 3", 4)));
        assert_eq!(forward(&mut history), None);
    }

    #[test]
    fn somewhere_new_from_a_place_gone_back_to_drops_those_ahead_of_it() {
        let mut history = visited(&[At("inbox", 0), At("archive", 0), At("email 9", 0)]);
        back(&mut history);
        back(&mut history);
        history.note(At("news", 0));
        assert_eq!(history.position(), (2, 2));
        assert_eq!(forward(&mut history), None);
        assert_eq!(back(&mut history), Some(At("inbox", 0)));
    }

    #[test]
    fn a_page_gone_on_from_gives_its_place_to_the_next_and_the_list_isnt_there_twice() {
        let mut history = visited(&[At("inbox", 0), At("email 3", 0)]);
        history.replace_next();
        history.note(At("email 4", 0));
        assert_eq!(history.position(), (2, 2));
        assert_eq!(back(&mut history), Some(At("inbox", 0)));
        forward(&mut history);
        // Nothing left after it: on to the list it was opened from, which is there already.
        history.replace_next();
        history.note(At("inbox", 2));
        assert_eq!(history.position(), (1, 1));
        assert_eq!(shown(&history), At("inbox", 2));
        // The same place: nothing to replace, and the next one goes after it again.
        history.replace_next();
        history.note(At("inbox", 5));
        history.note(At("email 5", 0));
        assert_eq!(history.position(), (2, 2));
    }

    #[test]
    fn a_place_gone_is_left_out() {
        let mut history = visited(&[At("inbox", 0), At("email 3", 0), At("email 4", 0)]);
        let gone = history.next(false).unwrap();
        history.forget(gone);
        assert_eq!(history.position(), (2, 2));
        assert_eq!(back(&mut history), Some(At("inbox", 0)));
        let gone = history.next(true).unwrap();
        history.forget(gone);
        assert_eq!(forward(&mut history), None);
    }

    #[test]
    fn it_keeps_the_last_places_the_oldest_going_first() {
        let names: Vec<&'static str> = (0..KEPT + 5)
            .map(|n| &*Box::leak(format!("email {n}").into_boxed_str()))
            .collect();
        let mut history = History::default();
        for name in &names {
            history.note(At(name, 0));
        }
        assert_eq!(history.position(), (KEPT, KEPT));
        while back(&mut history).is_some() {}
        assert_eq!(shown(&history), At(names[5], 0));
    }
}

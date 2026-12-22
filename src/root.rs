//! The main window: a toolbar with its tabs (the Inbox, Writings, News and Contacts:
//! `navigation::Tab`), and below it a mailbox's list, a message, the settings, a message being
//! written, or the contacts' index (`contact_list.rs`). A tab's drawers are along the bottom of
//! its pages (`drawers.rs`): the Inbox's, the archive, Sort through (the inbox itself), Get back
//! to, Blocked, Spam and the Trash; Writings', Sent and Drafts. Writing happens here, under
//! Writings: a new message (or a forward, or a draft) on a page of its own; a reply at the bottom
//! of its thread (`write`). Other windows write here too (`write_in_main_window`).
//!
//! A message that leaves for another mailbox flies there (`flight.rs`): it shrinks where it is into
//! an envelope (a list's row in the list, the rows under it rising into its room; a sheet on the
//! page), which flies to the mailbox's drawer (or its tab, with its drawer out of sight).
//! Undoing that flies it back out, to where the message shows again. Sorting the message open
//! (moving it into another drawer or mailbox) goes on to the next one in the list it was opened
//! from (`go_on`), its page sliding up into the place of the one sorted, which fades as its sheet
//! shrinks (`WentOn`); undoing it goes back to it.
//!
//! Another tab open slides the open tab's pill over to it (`tab_pill.rs`). Tab and ⇧Tab go
//! from drawer to drawer of the tab's. 0 opens the ⋮ menu, which the keys move through
//! as through a list: j and k, g and G, h and l from group to group, Return.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable,
    Global, KeyContext, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Subscription, WeakEntity, Window, WindowHandle, canvas, deferred, div, point, prelude::*, px,
    size, transparent_black,
};

use crate::LogErr;
use crate::account::{self, Connecting};
use crate::compose::{ComposeEvent, ComposeKind, ComposeView, Place, save_before_leaving};
use crate::confirm::{self, About, Asking, Asks, Words};
use crate::contact_editor::{ContactEditor, ContactEditorEvent};
use crate::contact_list::{ContactList, ContactListEvent};
use crate::contacts;
use crate::debug_log;
use crate::email_view::EmailView;
use crate::email_window;
use crate::flight::{self, Arrival, Cargo, Direction, Flight, Landing, Lift};
use crate::help;
use crate::hover_card::HoverCard;
use crate::images::ImageRequest;
use crate::keys::*;
use crate::layout;
use crate::mail::{self, MailAction, MailEvent};
use crate::mail_list::{self, COLUMN_WIDTH, ListMode, MailList, MailListEvent};
use crate::marks;
use crate::navigation::{Drawer, Tab};
use crate::settings_page::{SettingsEvent, SettingsPage};
use crate::store::{
    Contact, ContactId, ContactStatus, EmailId, Mailbox, Purge, Role, SPAM_GRACE_SECONDS,
    SpamCount, Store,
};
use crate::tab_pill::{self, Slide};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, ThemeMode, theme, ui_px};
use crate::ui::{self, icon};
use crate::wheel::Wheel;

mod contact_moves;
mod drawers;
mod find;
mod history;
mod more_menu;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolbarMenu {
    More,
    Help,
}

impl ToolbarMenu {
    /// The toolbar button the menu hangs from: the shortcuts hang from ⋮ too.
    fn button(self) -> Self {
        ToolbarMenu::More
    }
}

/// What a flight can fly to: a tab, a drawer, or the ⋮ button (with nothing else to aim at). And
/// the row of tabs, which the open tab's pill slides along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Anchor {
    Tab(Tab),
    Drawer(Drawer),
    More,
    Tabs,
}

type Anchors = HashMap<Anchor, Bounds<Pixels>>;

#[derive(Clone)]
enum Page {
    List,
    /// The Contacts tab's index (`contact_list.rs`).
    Contacts,
    Email(Entity<EmailView>),
    /// The settings, and whether they're over Contacts' index: back goes to it, not the list.
    Settings {
        view: Entity<SettingsPage>,
        over_index: bool,
    },
    /// A contact being edited, or added, and the page to go back to (their page, or the index).
    EditContact {
        view: Entity<ContactEditor>,
        back: Box<Page>,
    },
    /// A message being written (not a reply: that's at the bottom of its thread), and the page
    /// to go back to once it's sent, closed or discarded.
    Compose {
        view: Entity<ComposeView>,
        back: Box<Page>,
    },
}

/// What a page shows, for the card over it to go once it's another (`HoverCard::on_page`).
#[derive(Hash)]
enum Shows {
    List(ListMode),
    Contacts,
    Email(EmailId),
    View(gpui::EntityId),
}

/// The main window, for writing from another one: ⌘N, or forwarding from a message's own
/// window. Closed (⌘W), the handle is of a window that's gone: `main_window_open` says so.
pub struct MainWindow(pub WindowHandle<Root>);

impl Global for MainWindow {}

/// The main window, unless it's closed: ⌘W and its close button close it, the app running on
/// (`crate::closing_main_window`).
pub fn main_window_open(cx: &App) -> Option<WindowHandle<Root>> {
    let main = cx.try_global::<MainWindow>()?.0;
    (cx.windows().iter())
        .any(|window| window.window_id() == main.window_id())
        .then_some(main)
}

/// Does `then` in the main window, brought to the front: opened again first if it was closed.
/// Off screen it's left where it is, not taking the keyboard (`crate::place_window`).
fn in_main_window(
    cx: &mut App,
    then: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) {
    // The database being vacuumed as the app starts, its screen comes up, and nothing else
    // happens till it's done.
    if crate::vacuuming::show(cx) {
        return;
    }
    let main = match main_window_open(cx) {
        Some(main) => main,
        None => crate::reopen_main_window(cx),
    };
    main.update(cx, |root, window, cx| {
        if !crate::off_screen() {
            window.activate_window();
        }
        then(root, window, cx);
    })
    .ok();
}

/// The main window in front, opened again if it was closed: the Dock's icon clicked with no
/// window on screen.
pub fn show_main_window(cx: &mut App) {
    in_main_window(cx, |_, _, _| {});
}

/// The menu bar's items for the main window, from another window or with it closed: they bring
/// it back to the front, opened again if need be, and do what they say there. Its own `Root`
/// takes them first while it has the keyboard. Deferred: they may come from the main window's
/// own dispatch, which can't update it again (`show_contact_in_main_window`).
pub fn bind_menu_items(cx: &mut App) {
    fn then(cx: &mut App, then: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static) {
        cx.defer(move |cx| in_main_window(cx, then));
    }
    cx.on_action(|_: &ShowSettings, cx| {
        then(cx, |root, window, cx| {
            root.show_settings(&ShowSettings, window, cx)
        })
    });
    cx.on_action(|_: &ShowInbox, cx| {
        then(cx, |root, window, cx| {
            root.set_tab(Mailbox::Inbox, window, cx)
        })
    });
    cx.on_action(|_: &ShowWritings, cx| {
        then(cx, |root, window, cx| {
            root.show_tab(Tab::Writings, window, cx)
        })
    });
    cx.on_action(|_: &ShowNews, cx| {
        then(cx, |root, window, cx| {
            root.set_tab(Mailbox::News, window, cx)
        })
    });
    cx.on_action(|_: &ShowContacts, cx| {
        then(cx, |root, window, cx| root.show_contacts(window, cx))
    });
    cx.on_action(|_: &FindHere, cx| {
        then(cx, |root, window, cx| root.find_here(&FindHere, window, cx))
    });
    cx.on_action(|_: &ToggleHelp, cx| {
        then(cx, |root, window, cx| {
            root.toggle_help(&ToggleHelp, window, cx)
        })
    });
}

/// Writes `kind` in the main window, brought to the front.
pub fn write_in_main_window(kind: ComposeKind, cx: &mut App) {
    in_main_window(cx, move |root, window, cx| root.write(kind, window, cx));
}

/// Opens message `id`'s thread in the main window, from another window or its own.
pub fn show_in_main_window(id: EmailId, cx: &mut App) {
    in_main_window(cx, move |root, window, cx| root.open_email(id, window, cx));
}

/// Contact `id`'s page in the main window, the editor over it (Edit on a card over a page:
/// `hover_card.rs`), deferred as `show_contact_in_main_window` is.
pub fn edit_contact_in_main_window(id: ContactId, cx: &mut App) {
    cx.defer(move |cx| {
        in_main_window(cx, move |root, window, cx| {
            root.show_contact(id, true, window, cx);
            root.edit_contact(window, cx);
        });
    });
}

/// Contact `id`'s page in the main window, the editor over it, an image of a message's text
/// (`request`) under the picture's circle as it's read: Use as Contact's Picture, in the image's
/// menu (`email_view/image_menu.rs`). Deferred as `edit_contact_in_main_window` is.
pub fn take_picture_in_main_window(id: ContactId, request: ImageRequest, cx: &mut App) {
    cx.defer(move |cx| {
        in_main_window(cx, move |root, window, cx| {
            root.show_contact(id, true, window, cx);
            root.edit_contact(window, cx);
            match &root.page {
                Page::EditContact { view, .. } => {
                    view.update(cx, |editor, cx| editor.take_image(request, window, cx))
                }
                _ => log::warn!("no editor for contact {id}: its picture not taken"),
            }
        });
    });
}

/// Starts the main window over, on Settings, and closes the others: the mail they showed is gone,
/// another account's in its place (`account::connect`). Closed, the main window opens again on
/// Sort through, as it would anyway.
pub fn start_over_in_main_window(cx: &mut App) {
    let main = main_window_open(cx).map(AnyWindowHandle::from);
    for window in cx.windows() {
        if Some(window.window_id()) != main.map(|main| main.window_id()) {
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
    }
    let Some(main) = main else {
        return;
    };
    cx.update_window(main, |_, window, cx| {
        let root = window.replace_root(cx, |window, cx| {
            crate::window_state::remember(window, cx);
            Root::new(window, cx)
        });
        root.update(cx, |root, cx| root.show_settings(&ShowSettings, window, cx));
    })
    .ok();
    log::info!("started the main window over");
}

/// Shows contact `id`'s page in the main window, from another window or its own (a click on a
/// name, a picture or the band's address): back (Escape) goes to where it was. Once what's being
/// done in a window now is done: the main window can't be updated from inside its own update.
pub fn show_contact_in_main_window(id: ContactId, cx: &mut App) {
    cx.defer(move |cx| {
        in_main_window(cx, move |root, window, cx| {
            root.show_contact(id, true, window, cx)
        });
    });
}

/// Where a contact's page was opened from (but the Contacts index), or the thread the search was
/// opened over, for back to go to: the tab, the list as it was, and the page.
#[derive(Clone)]
struct Back {
    tab: Mailbox,
    in_contacts: bool,
    searching: bool,
    mode: ListMode,
    selected: Option<EmailId>,
    page: Page,
}

impl Back {
    /// What the toolbar's back button says, going there.
    fn label(&self) -> SharedString {
        match &self.page {
            Page::Email(_) => "Message".into(),
            Page::Contacts if self.searching => "Search".into(),
            Page::Contacts | Page::EditContact { .. } => "Contacts".into(),
            _ if self.searching => "Search".into(),
            _ if self.in_contacts => "Contacts".into(),
            _ => self.tab.drawer_name().into(),
        }
    }
}

thread_local! {
    /// The tab open as last logged.
    static LOGGED_TAB: Cell<Option<Option<Tab>>> = const { Cell::new(None) };
}

/// `open tab: CODE`, as another tab's open (its pill drawn there).
fn log_open_tab(tab: Option<Tab>) {
    if LOGGED_TAB.replace(Some(tab)) != Some(tab) {
        debug_log(format_args!("open tab: {}", tab.map_or("none", Tab::code)));
    }
}

/// How long a flight back waits for its message to show before it lands in the middle.
const RETURN_WAIT: Duration = Duration::from_millis(250);

/// A message sorted from its page (moved into another drawer or mailbox), and where the page went
/// on to: the next message in the list it was opened from, or that list (`None`), emptied. While
/// the page is still there, ⌘Z goes back to the message as it puts it back.
struct MovedOn {
    sorted: EmailId,
    to: Option<EmailId>,
    list: ListMode,
}

/// The page went on from a message sorted (`go_on`), at `at`: the page gone on to slides up into
/// its place (`flight::rising`), as the page left fades out over it (`flight::fading`).
struct WentOn {
    /// The page left, fading out: only drawn now (`EmailView::leave`).
    left: Option<Entity<EmailView>>,
    /// The page gone on to: the next message's, or the list (`None`). Another page, and it's
    /// over.
    to: Option<Entity<EmailView>>,
    at: Instant,
}

struct Returning {
    id: EmailId,
    /// The mailbox it comes back from: the flight starts at its tab.
    from: Mailbox,
    requested: Instant,
}

/// A letter-sized place in the middle of the window, for a flight with nowhere better.
fn page_middle(window: &Window) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    Bounds::centered_at(
        point(viewport.width / 2., viewport.height / 2.),
        size(px(320.), px(200.)),
    )
}

/// The message a reply (or a draft of one) answers, if it's there to show it under.
fn answered(kind: ComposeKind, store: &Store) -> Option<EmailId> {
    let original = match kind {
        ComposeKind::Reply(id) => id,
        ComposeKind::Draft(id) => store.email(id).ok().flatten()?.in_reply_to?,
        ComposeKind::New | ComposeKind::Forward(_) => return None,
    };
    match store.email(original) {
        Ok(Some(email)) if email.role != Role::Draft => Some(original),
        _ => None,
    }
}

pub struct Root {
    /// The mailbox whose list is open (or was, before Contacts): a tab's or a drawer's.
    tab: Mailbox,
    /// The Contacts tab is open (its index, or a page of its).
    in_contacts: bool,
    list: Entity<MailList>,
    /// The Contacts tab's index.
    contacts: Entity<ContactList>,
    /// Someone's card over the page, as the mouse rests on their name (`hover_card.rs`).
    hover_card: Entity<HoverCard>,
    /// The mouse wheel's notches, scrolled smoothly (`wheel.rs`).
    wheel: Wheel,
    /// Where each contact's page open was opened from, the last last: back goes there. (Not from
    /// the index: back from there is the index.) Picking a tab forgets them.
    back: Vec<Back>,
    /// The pages shown, one after another, for the mouse's side buttons, ⌘[ and ⌘] to go back
    /// and forward through (`history.rs`).
    history: history::History<history::Place>,
    page: Page,
    search: Entity<TextField>,
    searching: bool,
    /// The thread the search was opened over (`/` on its page), as it was: closing the search
    /// goes back to it. Opened over a list, none: closing it shows the list.
    search_over: Option<Back>,
    /// One of the search's results, `/` pressed on its page: Escape from the field goes back to
    /// it, the search's words as they were then, until the results take the keyboard.
    result_over: Option<Back>,
    /// The field for finding words in the thread open (⌘F, `find.rs`), and the thread it's open
    /// on (its view's): shown in the toolbar while that's the page.
    find: Entity<TextField>,
    finding: Option<gpui::EntityId>,
    /// The counts on the drawers: what's in Sort through and Get back to, the drafts, and each of
    /// Contacts' groups. (The tabs have none.)
    counts: HashMap<Drawer, usize>,
    open_menu: Option<ToolbarMenu>,
    /// The menu last closed by a click outside it, and where (see `close_menu_from_outside`).
    closed_menu: Option<(ToolbarMenu, Point<Pixels>)>,
    title_bar: ui::TitleBar,
    /// A message on its way to another mailbox.
    flight: Option<Flight>,
    /// An undone action's message, to fly back to once it shows again (it's laid out in the
    /// next frame).
    returning: Option<Returning>,
    /// A drawer the page doesn't show, come up for a flight to it or out of it
    /// (`drawers::Visit`).
    visit: Option<drawers::Visit>,
    /// A flight begun, or one back asked for: whether its drawer comes up is up to the next
    /// frame (`keep_visit`).
    decide_visit: bool,
    /// The message `returning` or the flight back is for: hidden in the list or the open sheet
    /// until it lands.
    landing: Landing,
    /// Messages sorted from their pages, the last one last, for ⌘Z to go back to.
    moved_on: Vec<MovedOn>,
    /// The page going on from a message sorted on it, to the next.
    went_on: Option<WentOn>,
    /// Where the page (under the toolbar) was drawn last, in the window: where a message shrinks
    /// into its envelope on it.
    page_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the tabs and the ⋮ button were drawn last, for a flight to aim at.
    anchors: Rc<RefCell<Anchors>>,
    /// The open tab's pill, sliding over from the tab open before.
    slide: Option<Slide>,
    /// Where the pill was drawn last, in the row of tabs: where the next slide starts.
    pill_at: Option<Bounds<Pixels>>,
    /// The tab the pill was drawn on last: another open since, it slides over to it.
    pill_tab: Option<Tab>,
    /// The ⋮ menu has the keyboard while it's open.
    more_menu_focus: FocusHandle,
    /// What had the keyboard before it, to have it again (`leave_menu`).
    menu_from: Option<FocusHandle>,
    /// The ⋮ menu's row picked with the keyboard (or under the mouse), by its place in
    /// `MoreItem::all`.
    more_selection: Option<usize>,
    /// A question over the page (`confirm.rs`: before something that lasts), with the keyboard.
    asking: Option<Asking>,
    /// The thread's page shown in the last frame: left for another, it stops counting down to
    /// marking its message read (`pause_reading`).
    reading: Option<WeakEntity<EmailView>>,
    _subscriptions: Vec<Subscription>,
}

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| MailList::new(ListMode::Mailbox(Mailbox::Inbox), cx));
        let contacts = cx.new(ContactList::new);
        let search = cx.new(|cx| TextField::new("Search all mail", window, cx).on_toolbar());
        let find = Self::new_find(window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&list, window, |this, _, event, window, cx| match event {
                MailListEvent::Open(id) => this.open_email(*id, window, cx),
                MailListEvent::OpenInWindow(id) => this.open_in_window(*id, cx),
                MailListEvent::EmptyTrash => this.ask_empty_trash(window, cx),
                MailListEvent::EmptySpam => this.ask_empty_spam(window, cx),
            }),
            cx.subscribe_in(
                &contacts,
                window,
                |this, _, event, window, cx| match event {
                    // From the search's results, back goes back to them.
                    ContactListEvent::Open(id) => {
                        let searching = this.searching;
                        this.show_contact(*id, searching, window, cx)
                    }
                    ContactListEvent::Merge(ids) => this.ask_merge_contacts(ids, window, cx),
                },
            ),
            cx.subscribe_in(
                &search,
                window,
                |this, search, event, window, cx| match event {
                    // In Contacts, it searches the contacts.
                    TextFieldEvent::Changed if this.in_contacts => {
                        let query = search.read(cx).text().to_string();
                        this.contacts
                            .update(cx, |contacts, cx| contacts.set_query(&query, cx));
                    }
                    TextFieldEvent::Changed => {
                        let query = search.read(cx).text().to_string();
                        this.list
                            .update(cx, |list, cx| list.set_mode(ListMode::Search(query), cx));
                    }
                    // ↓ in the search moves on to the results.
                    TextFieldEvent::ExitDown => this.focus_results(window, cx),
                    TextFieldEvent::ExitUp
                    | TextFieldEvent::SpellingResolved { .. }
                    | TextFieldEvent::OpenLink(_)
                    | TextFieldEvent::OpenPicture(_)
                    | TextFieldEvent::PictureFailed(_)
                    | TextFieldEvent::ImageChosen { .. } => {}
                },
            ),
            cx.subscribe_in(&mail::mail(cx), window, |this, _, event, window, cx| {
                this.mail_changed(event, window, cx)
            }),
            window.observe_window_appearance(theme::appearance_changed),
            // Whatever had the keyboard went away: the page takes it back, so the shortcuts
            // (which need something focused in the window) keep working.
            cx.on_focus_lost(window, |this, window, cx| {
                debug_log(format_args!("main window lost focus"));
                this.focus_page(window, cx);
            }),
        ];
        window.focus(&list.focus_handle(cx), cx);
        list.update(cx, |list, cx| list.select_first(cx));
        let mut this = Self {
            tab: Mailbox::Inbox,
            in_contacts: false,
            list,
            contacts,
            hover_card: cx.new(|cx| HoverCard::new(window, cx)),
            wheel: Wheel::default(),
            back: Vec::new(),
            history: history::History::default(),
            page: Page::List,
            search,
            searching: false,
            search_over: None,
            result_over: None,
            find,
            finding: None,
            counts: HashMap::new(),
            open_menu: None,
            closed_menu: None,
            title_bar: ui::TitleBar::default(),
            flight: None,
            returning: None,
            visit: None,
            decide_visit: false,
            landing: Landing::default(),
            moved_on: Vec::new(),
            went_on: None,
            page_bounds: Rc::default(),
            anchors: Rc::default(),
            slide: None,
            pill_at: None,
            pill_tab: None,
            more_menu_focus: cx.focus_handle(),
            menu_from: None,
            more_selection: None,
            asking: None,
            reading: None,
            _subscriptions: subscriptions,
        };
        let landing = this.landing.clone();
        this.list.update(cx, |list, _| list.landing = landing);
        this.refresh_counts(cx);
        this
    }

    fn mail_changed(&mut self, event: &MailEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Who's a spammer may have changed: their pictures with it.
        crate::avatars::forget_spammers(cx);
        // Writing stopped with a draft kept (closed, or left for another page): from its sheet, an
        // envelope flies to Drafts.
        if let MailEvent::DraftKept { id, from } = event
            && let Some(from) = from.filter(|from| from.window == window.window_handle())
        {
            self.fly(*id, Some(from.bounds), Mailbox::Drafts, window, cx);
        }
        // A draft saved as it's written (every pause in the typing), or kept: only the drafts'
        // list shows it, and Drafts' drawer counts it. Search leaves drafts out, a thread shows
        // none.
        if let MailEvent::DraftChanged | MailEvent::DraftKept { .. } = event {
            if self.list.read(cx).shows_drafts() {
                self.list.update(cx, |list, cx| list.reload(cx));
            }
            self.refresh_counts(cx);
            return;
        }
        // Written on a page of its own, its sheet folds up into an envelope that flies to the Sent
        // tab. (A reply stays in its thread, which folds and unfolds it in place.)
        if let MailEvent::Sent { id, from } = event
            && let Some(from) = from.filter(|from| from.window == window.window_handle())
        {
            self.fly(*id, Some(from.bounds), Mailbox::Sent, window, cx);
        }
        self.list.update(cx, |list, cx| list.reload(cx));
        if self.in_contacts {
            self.contacts.update(cx, |contacts, cx| contacts.reload(cx));
        }
        self.refresh_counts(cx);
        if let Page::Email(view) = &self.page {
            let present = view.update(cx, |view, cx| view.reload(cx));
            if !present {
                self.history.replace_next();
                self.show_list(window, cx);
            }
        }
        confirm::mail_changed(self, cx);
    }

    /// The counts on the drawers: Sort through and Get back to count all they hold, read or not
    /// (not the archive), and News's latest news and Read later the same; Drafts its drafts, and
    /// Contacts' each of its groups. `drawer CODE holds N`, as one changes.
    fn refresh_counts(&mut self, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let counts: Vec<(Drawer, usize)> = Drawer::all()
            .filter(|drawer| drawer.counted())
            .map(|drawer| {
                let count = match drawer {
                    Drawer::Mail(mailbox) => store.count(mailbox),
                    Drawer::Contacts(group) => store.contacts_in(group),
                };
                (drawer, count.log_err("count a drawer").unwrap_or(0))
            })
            .collect();
        for &(drawer, count) in &counts {
            if self.counts.get(&drawer) != Some(&count) {
                debug_log(format_args!("drawer {} holds {count}", drawer.code()));
            }
        }
        self.counts = counts.into_iter().collect();
        cx.notify();
    }

    // MARK: Pages

    fn open_email(&mut self, id: EmailId, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        if let Ok(true) = cx.global::<Store>().in_drafts(id) {
            return self.write(ComposeKind::Draft(id), window, cx);
        }
        let Some(view) = EmailView::open(id, cx) else {
            return;
        };
        // It's marked read once it's been open a while (`EmailView::start_reading`).
        self.show_email_view(view, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
        log::debug!("opened email {id}");
    }

    fn show_email_view(
        &mut self,
        view: Entity<EmailView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&view.focus_handle(cx), cx);
        self.result_over = None;
        let landing = self.landing.clone();
        // A tab's drawers are over its message's pages here (`root/drawers.rs`).
        let under_drawers = self.drawers_over_mail(cx).is_some();
        view.update(cx, |view, _| {
            view.set_landing(landing);
            view.set_under_drawers(under_drawers);
        });
        self.page = Page::Email(view);
        self.open_menu = None;
        cx.notify();
    }

    fn show_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.page = Page::List;
        self.open_menu = None;
        window.focus(&self.list.focus_handle(cx), cx);
        log::debug!("showed list");
        cx.notify();
    }

    fn set_tab(&mut self, mailbox: Mailbox, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.tab = mailbox;
        self.in_contacts = false;
        self.searching = false;
        self.back.clear();
        self.list.update(cx, |list, cx| {
            list.set_mode(ListMode::Mailbox(mailbox), cx);
            list.select_first(cx);
        });
        log::debug!("showed tab {}", mailbox.code());
        self.show_list(window, cx);
    }

    /// The toolbar's tab open: the one the list open is under (from drawer to drawer, the
    /// same), Contacts, or Writings, for a message being written on a page of its own; for a
    /// message opened from a contact's page, the one its thread is under (`contact_message_tab`).
    fn open_tab(&self, cx: &App) -> Tab {
        if matches!(self.page, Page::Compose { .. }) {
            Tab::Writings
        } else if let Some(tab) = self.contact_message_tab(cx) {
            tab
        } else if self.in_contacts {
            Tab::Contacts
        } else {
            Tab::of(self.tab)
        }
    }

    /// A message opened from a contact's page is under the tab its thread is (the Inbox, or News
    /// for a newsletter in News's drawers), with that tab's drawers over it, its own pulled out:
    /// what the keys do to it goes there. Back (Escape) is still their page, in Contacts.
    fn contact_message_tab(&self, cx: &App) -> Option<Tab> {
        match &self.page {
            Page::Email(view) if self.in_contacts => {
                Some(view.read(cx).drawer().map_or(Tab::Inbox, Tab::of))
            }
            _ => None,
        }
    }

    /// The Contacts tab (`⇧4`): its first drawer's index, the approved, in alphabetical order.
    fn show_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_contacts(ContactStatus::Known, window, cx) {
            log::debug!("showed tab contacts");
        }
    }

    /// One of Contacts' drawers (a click, Tab and ⇧Tab): its group's index.
    pub(super) fn show_contact_group(
        &mut self,
        group: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_contacts(group, window, cx) {
            log::debug!("showed drawer {}", group.code());
        }
    }

    /// The index of `group`'s contacts, in the Contacts tab; false if what was being written
    /// couldn't be kept.
    fn open_contacts(
        &mut self,
        group: ContactStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !save_before_leaving(Some(window), cx) {
            return false;
        }
        self.in_contacts = true;
        self.searching = false;
        self.open_menu = None;
        self.back.clear();
        self.page = Page::Contacts;
        self.contacts
            .update(cx, |contacts, cx| contacts.show(group, cx));
        window.focus(&self.contacts.focus_handle(cx), cx);
        cx.notify();
        true
    }

    /// Contact `id`'s page, in the Contacts tab: their card, and their mail under it (the main
    /// list, `ListMode::Contact`). From anywhere but the index (`from_elsewhere`), back goes to
    /// where it was opened from (`Back`).
    fn show_contact(
        &mut self,
        id: ContactId,
        from_elsewhere: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        if *self.list.read(cx).mode() == ListMode::Contact(id) && matches!(self.page, Page::List) {
            return;
        }
        if from_elsewhere {
            self.back.push(self.back_here(cx));
        }
        self.in_contacts = true;
        self.searching = false;
        self.open_menu = None;
        self.page = Page::List;
        self.list.update(cx, |list, cx| {
            list.set_mode(ListMode::Contact(id), cx);
            list.select_first(cx);
        });
        window.focus(&self.list.focus_handle(cx), cx);
        log::debug!("showed contact {id}");
        cx.notify();
    }

    /// Edits the contact on the page (`i`): theirs, or the one selected on the index.
    fn edit_contact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let contact = match &self.page {
            Page::List => self.list.read(cx).contact().cloned(),
            Page::Contacts => {
                let selected = self.contacts.read(cx).selected();
                let store = cx.global::<Store>();
                selected.and_then(|id| store.contact(id).log_err("read a contact").flatten())
            }
            _ => None,
        };
        let Some(contact) = contact else {
            return;
        };
        log::debug!("editing contact {}", contact.id);
        self.open_editor(Some(contact), window, cx);
    }

    /// The editor over the page, for `contact`, or a new one: back (Escape, Cancel) goes to the
    /// page, saving to the contact's page.
    fn open_editor(
        &mut self,
        contact: Option<Contact>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        let view = cx.new(|cx| ContactEditor::new(contact, window, cx));
        cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            ContactEditorEvent::Saved(id) => this.leave_editor(Some(*id), window, cx),
            ContactEditorEvent::Cancelled => this.leave_editor(None, window, cx),
        })
        .detach();
        let back = std::mem::replace(&mut self.page, Page::List);
        self.page = Page::EditContact {
            view,
            back: Box::new(back),
        };
        cx.notify();
    }

    /// Back from the editor, to the page it was over; saved (`saved`), the contact's page (a new
    /// one's: the index under it), or the index, the contact selected there.
    fn leave_editor(
        &mut self,
        saved: Option<ContactId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Page::EditContact { view, back } = self.page.clone() else {
            return;
        };
        let editing = view.read(cx).id();
        self.page = *back;
        match (saved, editing) {
            (None, Some(id)) => log::debug!("cancelled editing contact {id}"),
            (None, None) => log::debug!("cancelled adding a contact"),
            _ => {}
        }
        match (saved, &self.page) {
            // A new one: their page.
            (Some(id), _) if editing.is_none() => {
                self.show_contact(id, false, window, cx);
                return;
            }
            (Some(id), Page::Contacts) => {
                self.contacts.update(cx, |contacts, cx| {
                    contacts.reload(cx);
                    contacts.select(id, cx);
                });
            }
            (Some(_), _) => self.list.update(cx, |list, cx| list.reload(cx)),
            (None, _) => {}
        }
        self.focus_page(window, cx);
        cx.notify();
    }

    /// Back from a contact's page: to where it was opened from, or the index of their group (as
    /// they are now: approved on their page, Approved), the contact selected there.
    fn leave_contact(&mut self, id: ContactId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.back.pop() else {
            let group = self.list.read(cx).contact().map(Contact::status);
            self.contacts.update(cx, |contacts, cx| {
                if let Some(group) = group {
                    contacts.set_group(group, cx);
                }
                contacts.reload(cx);
                contacts.select(id, cx);
            });
            self.show_index(window, cx);
            return;
        };
        self.tab = back.tab;
        self.in_contacts = back.in_contacts;
        self.searching = back.searching;
        self.list.update(cx, |list, cx| {
            list.set_mode(back.mode, cx);
            if let Some(selected) = back.selected {
                list.select(selected, cx);
            }
        });
        match back.page {
            // Blocked or let in on their page, say: the message may be in another thread now, or
            // gone.
            Page::Email(view) => {
                let message = view.read(cx).id();
                let again =
                    history::thread_again(&view, cx).or_else(|| EmailView::open(message, cx));
                match again {
                    Some(view) => self.show_email_view(view, window, cx),
                    None => self.show_list(window, cx),
                }
            }
            page => {
                self.page = page;
                self.focus_page(window, cx);
            }
        }
        debug_log(format_args!("went back from contact {id}"));
        cx.notify();
    }

    /// Each frame: the thread's page shown in the last one, left for another, is still there to
    /// go back to (`history.rs`), but nobody's reading it.
    fn pause_reading(&mut self, cx: &mut Context<Self>) {
        let reading = match &self.page {
            Page::Email(view) => Some(view.downgrade()),
            _ => None,
        };
        if self.reading != reading
            && let Some(left) = std::mem::replace(&mut self.reading, reading)
        {
            left.update(cx, |view, _| view.pause_reading()).ok();
        }
    }

    /// Contacts' index again, as it was left.
    fn show_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Contacts;
        self.open_menu = None;
        window.focus(&self.contacts.focus_handle(cx), cx);
        log::debug!("showed contacts");
        cx.notify();
    }

    /// Shows a tab of the toolbar's: its first list (Sort through, Sent, News), or the contacts.
    fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        match tab.mailbox() {
            Some(mailbox) => self.set_tab(mailbox, window, cx),
            None => self.show_contacts(window, cx),
        }
    }

    /// ⌘W: closes the window, the app running on (`crate::closing_main_window`). A message being
    /// written takes ⌘W itself, and closes (`ComposeView::close`).
    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::closing_main_window(window, cx) {
            window.remove_window();
        }
    }

    fn show_settings(&mut self, _: &ShowSettings, window: &mut Window, cx: &mut Context<Self>) {
        let over_index = match &self.page {
            Page::Compose { back, .. } | Page::EditContact { back, .. } => back.as_ref(),
            page => page,
        };
        let over_index = match over_index {
            Page::Settings { over_index, .. } => *over_index,
            page => matches!(page, Page::Contacts),
        };
        self.open_settings(over_index, window, cx);
    }

    fn open_settings(&mut self, over_index: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.open_menu = None;
        let view = cx.new(|cx| SettingsPage::new(window, cx));
        window.focus(&view.focus_handle(cx), cx);
        cx.subscribe_in(
            &view,
            window,
            |this, settings, event: &SettingsEvent, window, cx| match event {
                SettingsEvent::Replace(connecting) => {
                    if matches!(&this.page, Page::Settings { view, .. } if view == settings) {
                        this.ask_replace_mail(connecting.clone(), window, cx)
                    }
                }
            },
        )
        .detach();
        self.page = Page::Settings { view, over_index };
        log::debug!("showed settings");
        cx.notify();
    }

    /// Connecting an account in Settings, its mail replacing what's here
    /// (`account::Connecting::replaces`): it asks first, over the page; yes connects, and the
    /// window starts over (`start_over_in_main_window`).
    fn ask_replace_mail(
        &mut self,
        connecting: Connecting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(here) = connecting.replaces else {
            return;
        };
        let question = Words::replace_mail(&connecting.account, connecting.previous.as_ref(), here);
        let what = format!("replacing the mail with {}'s", connecting.account.username);
        let about = vec![About::Button("connect")];
        confirm::ask(self, question, what, about, window, cx, move |_, _, cx| {
            let connected = account::connect(connecting.clone(), cx);
            // Failing, the page is still this one (the window starts over once it's done).
            cx.spawn(async move |this, cx| {
                if let Err(error) = connected.await {
                    this.update(cx, |this, cx| {
                        if let Page::Settings { view, .. } = &this.page {
                            view.update(cx, |page, cx| page.failed(&error, cx));
                        }
                    })
                    .ok();
                }
            })
            .detach();
        });
    }

    /// The message an action is about: the one open, or the one selected in the list.
    fn target(&self, cx: &App) -> Option<EmailId> {
        match &self.page {
            Page::Email(view) => Some(view.read(cx).id()),
            Page::List => self.list.read(cx).selected(),
            Page::Settings { .. }
            | Page::Compose { .. }
            | Page::Contacts
            | Page::EditContact { .. } => None,
        }
    }

    // MARK: Actions on mail

    /// Does `action` to the message the page is about (once asked, if it asks first:
    /// `confirm::act`); on a list, to every row marked, or with a count to as many from the
    /// cursor down (`MailList::targets`), asked once for all of them. On a contact's page, `q`,
    /// `s` and `e` move the contact instead (`move_contacts`).
    fn act(&mut self, action: MailAction, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        let count = marks::take(cx);
        // On a contact's page, `q`, `s` and `e` move them, not their mail.
        if let Some(to) = contact_moves::drawer_of(action)
            && let Some(ids) = self.contacts_to_move(count, cx)
        {
            return self.move_contacts(ids, to, window, cx);
        }
        // On a list's row, `m` is the thread's: all of it read, or its newest unread.
        let action = match (&self.page, action) {
            (Page::List, MailAction::ToggleRead) => MailAction::ToggleThreadRead,
            _ => action,
        };
        if matches!(self.page, Page::List)
            && let Some(ids) = self.list.read(cx).targets(count)
        {
            return confirm::act_all(self, action, ids, window, cx);
        }
        if let Some(id) = self.target(cx) {
            confirm::act(self, action, id, window, cx);
        }
    }

    /// The Trash's Empty: it asks first, over the page; yes deletes all of it for good
    /// (`Store::destroy_trash`).
    fn ask_empty_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = cx.global::<Store>().to_destroy(Purge::All);
        let Some(count) = count.log_err("count the trash") else {
            return;
        };
        if count == 0 {
            return;
        }
        let question = Words::empty_trash(count);
        let what = "emptying the trash".to_string();
        let about = vec![About::Button("empty-trash")];
        confirm::ask(self, question, what, about, window, cx, |_, _, cx| {
            let result = mail::mail(cx).update(cx, |mail, cx| mail.empty_trash(cx));
            result.log_err("empty the trash");
        });
    }

    /// Spam's "Permanently delete all spam": it asks first, over the page, saying how many
    /// messages go and how many stay, come there in the last `SPAM_GRACE_SECONDS` (as of the
    /// click: what comes while it asks stays too); yes deletes the rest for good
    /// (`Store::destroy_spam`). With nothing there from before then, it doesn't ask: it says
    /// why nothing goes, beside the button.
    fn ask_empty_spam(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = chrono::Utc::now() - chrono::Duration::seconds(SPAM_GRACE_SECONDS);
        let count = cx.global::<Store>().spam_to_destroy(before);
        let Some(count) = count.log_err("count the spam") else {
            return;
        };
        // Emptied already (the list not read again yet): nothing to say.
        if count == SpamCount::default() {
            return;
        }
        if count.doomed == 0 {
            log::info!(
                "nothing in spam to delete yet: {} emails came in the last {SPAM_GRACE_SECONDS} \
                 seconds",
                count.kept
            );
            let words = Words::nothing_to_delete_yet(count.kept);
            confirm::tell(self, words, vec![About::Button("empty-spam")], window, cx);
            return;
        }
        let question = Words::empty_spam(count);
        let what = "emptying spam".to_string();
        let about = vec![About::Button("empty-spam")];
        confirm::ask(self, question, what, about, window, cx, move |_, _, cx| {
            let result = mail::mail(cx).update(cx, |mail, cx| mail.empty_spam(before, cx));
            result.log_err("empty spam");
        });
    }

    /// `m` on the contacts' index, contacts `ids` marked: it asks first, over the page; yes merges
    /// them into the first (`Mail::merge_contacts`), selected on the index after.
    fn ask_merge_contacts(
        &mut self,
        ids: &[ContactId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = cx.global::<Store>();
        let contact = |id: ContactId| {
            (store.contact(id)?).ok_or_else(|| anyhow::anyhow!("contact {id} is gone"))
        };
        let contacts = (ids.iter().map(|&id| contact(id))).collect::<anyhow::Result<Vec<_>>>();
        let Some(mut contacts) = contacts.log_err("read the contacts to merge") else {
            return;
        };
        // Me among them, it's me they're merged into, wherever I am (`Store::merge_contacts`):
        // the question names me.
        if let Some(at) = contacts.iter().position(|contact| contact.me) {
            let me = contacts.remove(at);
            contacts.insert(0, me);
        }
        let [into, others @ ..] = &contacts[..] else {
            return;
        };
        crate::debug_log(format_args!("asked to merge into contact {}", into.id));
        let addresses = others.iter().map(|other| other.addresses.len()).sum();
        let question = Words::merge_contacts(into, contacts.len(), addresses);
        let what = format!("merging {} contacts", contacts.len());
        let ids = ids.to_vec();
        // Beside the bar of those marked, or the one they merge into.
        let about = vec![About::Marks, About::Contact(into.id)];
        confirm::ask(
            self,
            question,
            what,
            about,
            window,
            cx,
            move |this, _, cx| {
                let result = mail::mail(cx).update(cx, |mail, cx| mail.merge_contacts(&ids, cx));
                if let Some(into) = result.log_err("merge contacts") {
                    this.contacts
                        .update(cx, |contacts, cx| contacts.merged(into, cx));
                }
            },
        );
    }

    /// The message open (its thread) was sorted, `sorted` the one undo shows again: on to the
    /// message under it in the list it was opened from (`listed` as it was, `at` the row), or
    /// that list's first, or the list itself with nothing left in it (`next_after_sorting`).
    fn go_on(
        &mut self,
        sorted: EmailId,
        thread: &[EmailId],
        listed: &[EmailId],
        at: Option<EmailId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left = match &self.page {
            Page::Email(view) => Some(view.clone()),
            _ => None,
        };
        self.list.update(cx, |list, cx| list.reload(cx));
        let now = self.list.read(cx).ids();
        let to = mail_list::next_after_sorting(listed, &now, thread, at);
        // The page gone on to takes the sorted message's place in the history.
        self.history.replace_next();
        match to {
            Some(next) => self.open_email(next, window, cx),
            None => self.show_list(window, cx),
        }
        let list = self.list.read(cx).mode().clone();
        self.moved_on.push(MovedOn { sorted, to, list });
        // The next page slides up into its place, as it fades.
        if !cx.reduce_motion() {
            if let Some(left) = &left {
                left.update(cx, |left, _| left.leave());
            }
            let to = match &self.page {
                Page::Email(view) => Some(view.clone()),
                _ => None,
            };
            self.went_on = Some(WentOn {
                left,
                to,
                at: crate::now(cx),
            });
        }
    }

    /// "Permanently delete this thread", under the thread open in the Trash: after asking, it's
    /// deleted for good, and the page goes back to the list it was opened from, the Trash's, the
    /// row that took its place selected (or the last). ⌘Z has nothing to put back.
    fn delete_thread(&mut self, _: &DeleteThread, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Email(view) = &self.page else {
            return;
        };
        let id = view.read(cx).id();
        confirm::delete_thread(self, id, window, cx, move |this, window, cx| {
            let result = mail::mail(cx).update(cx, |mail, cx| mail.delete_thread(id, cx));
            // Nothing deleted (put back from the Trash meanwhile, say): the page stays.
            if (result.log_err("delete a thread")).is_some_and(|deleted| deleted > 0) {
                this.list.update(cx, |list, cx| list.reload(cx));
                this.history.replace_next();
                this.show_list(window, cx);
            }
        });
    }

    /// The page is still where sorting a message went on to (`MovedOn`).
    fn still_moved_on(&self, moved_on: &MovedOn, cx: &App) -> bool {
        if *self.list.read(cx).mode() != moved_on.list {
            return false;
        }
        match (&self.page, moved_on.to) {
            (Page::Email(view), Some(next)) => view.read(cx).shows(next),
            (Page::List, None) => true,
            _ => false,
        }
    }

    // MARK: Flights

    /// Where a message is on screen: its sheet, or its row.
    fn bounds_of(&self, id: EmailId, cx: &App) -> Option<Bounds<Pixels>> {
        match &self.page {
            Page::Email(view) if view.read(cx).id() == id => view.read(cx).visible_sheet_bounds(),
            _ => self.list.read(cx).row_bounds(id),
        }
    }

    /// Sends the message's envelope off to `to`, from where it was (or the middle of the page),
    /// shrinking into it there. Returns when it started (`None` with Reduce Motion: nothing
    /// flies).
    fn fly(
        &mut self,
        id: EmailId,
        from: Option<Bounds<Pixels>>,
        to: Mailbox,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Instant> {
        if cx.reduce_motion() {
            return None;
        }
        let from = from.unwrap_or_else(|| page_middle(window));
        // A flight back still on lands at once.
        self.returning = None;
        self.landing.set(None);
        self.decide_visit = true;
        let started = crate::now(cx);
        self.start_flight(
            Flight {
                from,
                in_list: None,
                to: Drawer::Mail(to),
                cargo: Cargo::Envelope,
                started,
                direction: Direction::Away,
                nowhere: false,
            },
            cx,
        );
        debug_log(format_args!("flew email {id} to {}", to.code()));
        Some(started)
    }

    /// After an undo: the envelope comes back out of `from`'s tab to the message, once it
    /// shows again (where, `render` finds out in the next frames). Hidden until it lands.
    fn fly_back(&mut self, id: EmailId, from: Mailbox, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        self.flight = None;
        self.decide_visit = true;
        self.returning = Some(Returning {
            id,
            from,
            requested: crate::now(cx),
        });
        self.landing.set(Some(Arrival {
            id,
            since: None,
            spam: from == Mailbox::Junk,
        }));
        debug_log(format_args!("flew email {id} back from {}", from.code()));
        cx.notify();
    }

    fn start_flight(&mut self, flight: Flight, cx: &mut Context<Self>) {
        let duration = flight.duration();
        self.flight = Some(flight);
        // Past its end, in case nothing else draws a frame: it's cleared in `render`.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(duration + Duration::from_millis(50))
                .await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// The flight back, once the message it's for has a place on screen (or it has waited
    /// long enough: then it lands in the middle of the page).
    fn resolve_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(returning) = &self.returning else {
            return;
        };
        let found = self.bounds_of(returning.id, cx);
        let now = crate::now(cx);
        let waited = now.saturating_duration_since(returning.requested);
        let place = found.or_else(|| (waited > RETURN_WAIT).then(|| page_middle(window)));
        match place {
            Some(place) => {
                let to = returning.from;
                // Out of a drawer that's coming up for it: once it's up.
                let started = match &self.visit {
                    Some(visit) if visit.drawer == to => visit.up_at().max(now),
                    _ => now,
                };
                let nowhere = found.is_none();
                if nowhere {
                    self.landing.set(None);
                }
                // Its row in the list grows back out of the envelope there, its room opening as
                // the envelope comes: the list draws it, from when the flight back started.
                let arrival = self
                    .landing
                    .get()
                    .filter(|arrival| arrival.id == returning.id);
                let in_list = (arrival.is_some() && matches!(self.page, Page::List))
                    .then(|| Lift::new(Cell::new(Some(place.center()))));
                if let Some(arrival) = arrival {
                    self.landing.set(Some(Arrival {
                        since: Some(started),
                        ..arrival
                    }));
                }
                self.returning = None;
                self.start_flight(
                    Flight {
                        from: place,
                        in_list,
                        to: Drawer::Mail(to),
                        cargo: Cargo::Envelope,
                        started,
                        direction: Direction::Back,
                        nowhere,
                    },
                    cx,
                );
            }
            None => window.request_animation_frame(),
        }
    }

    /// What the flight to `drawer` aims at: it if it's showing, or the tab it's under; else the ⋮
    /// button.
    fn anchor_for(&self, drawer: Drawer) -> Anchor {
        let anchors = self.anchors.borrow();
        [Anchor::Drawer(drawer), Anchor::Tab(drawer.tab())]
            .into_iter()
            .find(|anchor| anchors.contains_key(anchor))
            .unwrap_or(Anchor::More)
    }

    /// Draws an anchor's place as it's laid out, for the next frame's flight.
    fn record_anchor(&self, anchor: Anchor) -> impl IntoElement + use<> {
        let anchors = self.anchors.clone();
        canvas(
            move |bounds, _, _| {
                anchors.borrow_mut().insert(anchor, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// ⌘Z (outside a text field): puts back what the last action changed, and shows that
    /// message again: on its page, if it was sorted from there and the page went on. A contact
    /// moved, back in their drawer (`undid_contact_moves`).
    fn undo(&mut self, _: &text_field::Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        let result = mail::mail(cx).update(cx, |mail, cx| mail.undo(cx));
        let group = match result.log_err("undo") {
            Some(Some(mail::Undo::Mail(group))) => group,
            Some(Some(mail::Undo::Contacts(moves))) => {
                return self.undid_contact_moves(&moves, window, cx);
            }
            _ => return,
        };
        // Done to many rows at once (marked): they're back in the list, the first selected, and
        // one envelope flies back, to it.
        let [done] = &group[..] else {
            let ids: Vec<EmailId> = group.iter().map(|done| done.email_id).collect();
            let (first, came_back) = self.list.update(cx, |list, cx| {
                list.reload(cx);
                let first = list.first_of(&ids, cx);
                if let Some(first) = first {
                    list.select(first, cx);
                }
                let came_back = (group.iter())
                    .find(|done| Some(done.email_id) == first)
                    .and_then(|done| done.to);
                (first.and_then(|first| list.row_for(first, cx)), came_back)
            });
            if let (Page::List, Some(to), Some(from)) = (&self.page, first, came_back) {
                self.fly_back(to, from, cx);
            }
            return;
        };
        let id = done.email_id;
        // It came back from another mailbox: its envelope flies back out of there.
        let came_back = done.to;
        // Sorted from its page, which went on and is still there: back to its page, the envelope
        // flying back to its sheet.
        let moved_on = self
            .moved_on
            .pop_if(|moved_on| moved_on.sorted == id)
            .is_some_and(|moved_on| self.still_moved_on(&moved_on, cx));
        // Held out of the thread on the page, it's back in it there: the page goes to it.
        let back_in_page = done.held_out
            && match &self.page {
                Page::Email(view) => {
                    let thread = cx.global::<Store>().thread_of(id).ok().flatten();
                    thread == Some(view.read(cx).thread_id())
                }
                _ => false,
            };
        if moved_on || back_in_page {
            self.list.update(cx, |list, cx| list.reload(cx));
            // Back in the place the page went on from it to, as it was before.
            if moved_on {
                self.history.replace_next();
            }
            self.open_email(id, window, cx);
            if let Some(from) = came_back {
                self.fly_back(id, from, cx);
            }
            return;
        }
        // Back in its list: select it there, its thread's row (which may show another of its
        // messages).
        let row = self.list.update(cx, |list, cx| {
            list.reload(cx);
            list.select(id, cx);
            list.row_for(id, cx)
        });
        // Only when the list shows (another message may be open meanwhile), to its row.
        if let Some(from) = came_back
            && matches!(self.page, Page::List)
        {
            self.fly_back(row.unwrap_or(id), from, cx);
        }
    }

    fn copy_sender_address(
        &mut self,
        _: &CopySenderAddress,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.target(cx) {
            mail::copy_sender_address(id, cx);
        }
    }

    fn open_in_new_window(&mut self, _: &OpenInNewWindow, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.target(cx) {
            self.open_in_window(id, cx);
        }
    }

    fn open_in_window(&mut self, id: EmailId, cx: &mut Context<Self>) {
        cx.defer(move |cx| email_window::open(id, cx));
    }

    // MARK: Writing

    /// Writing: a reply (or a draft of one) at the bottom of the thread it answers, open
    /// already or opened for it; anything else on a page of its own.
    pub fn write(&mut self, kind: ComposeKind, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        match answered(kind, cx.global::<Store>()) {
            Some(original) => self.reply_in_thread(original, kind, window, cx),
            None if matches!(kind, ComposeKind::Reply(_)) => (),
            None => self.show_compose_page(kind, window, cx),
        }
    }

    /// A reply at the bottom of the thread of `original`: the thread open, if it's there, or
    /// opened.
    fn reply_in_thread(
        &mut self,
        original: EmailId,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = match &self.page {
            Page::Email(view) if view.read(cx).shows(original) => Some(view.clone()),
            _ => None,
        };
        let view = match open {
            Some(view) => view,
            None => {
                self.open_email(original, window, cx);
                let Page::Email(view) = &self.page else {
                    return;
                };
                view.clone()
            }
        };
        let result = view.update(cx, |view, cx| view.reply(kind, window, cx));
        result.log_err("start a reply");
    }

    /// A new message, a forward or a draft, on a page of its own. Writing another one meanwhile
    /// keeps the first as a draft.
    fn show_compose_page(
        &mut self,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The one written before is done first: the new one starts from the keyboard it had.
        if let Page::Compose { view, .. } = &self.page {
            if !view.clone().update(cx, |view, cx| view.leave(window, cx)) {
                return;
            }
        } else if !save_before_leaving(Some(window), cx) {
            return;
        }
        let opened = ComposeView::open(kind, Place::Page, window, cx);
        let Some(view) = opened.log_err("start a message") else {
            return;
        };
        // As long as it's there: a contact's page opened from it goes back to it, another message
        // written meanwhile or not.
        cx.subscribe_in(
            &view,
            window,
            |this, compose, event: &ComposeEvent, window, cx| {
                if !matches!(&this.page, Page::Compose { view, .. } if view == compose) {
                    return;
                }
                match event {
                    // Closed, its draft kept (its envelope on its way to the Drafts drawer): the
                    // drafts' list, it selected.
                    ComposeEvent::Closed { kept: Some(id) } => {
                        this.show_kept_draft(*id, window, cx)
                    }
                    // Sent too (its envelope on its way to the Sent drawer), it's back to where
                    // it was written from.
                    ComposeEvent::Sent { .. }
                    | ComposeEvent::Closed { kept: None }
                    | ComposeEvent::Discarded => this.close_compose_page(window, cx),
                }
            },
        )
        .detach();
        let back = match std::mem::replace(&mut self.page, Page::List) {
            Page::Compose { back, .. } => back,
            page => Box::new(page),
        };
        self.page = Page::Compose { view, back };
        log::debug!("showed compose");
        cx.notify();
    }

    /// Closed with its draft kept: the drafts' list, under Writings, where its envelope flies.
    fn show_kept_draft(&mut self, id: EmailId, window: &mut Window, cx: &mut Context<Self>) {
        self.set_tab(Mailbox::Drafts, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
    }

    /// Sent, closed with nothing kept or discarded: back to the page there was before.
    fn close_compose_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Compose { back, .. } = self.page.clone() else {
            return;
        };
        self.page = Page::List;
        match *back {
            Page::Email(view) => {
                // It may have changed meanwhile, or gone.
                if view.update(cx, |view, cx| view.reload(cx)) {
                    self.show_email_view(view, window, cx);
                } else {
                    self.show_list(window, cx);
                }
            }
            Page::List | Page::Compose { .. } => self.show_list(window, cx),
            page => {
                self.page = page;
                self.focus_page(window, cx);
                cx.notify();
            }
        }
    }

    fn reply(&mut self, _: &Reply, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.target(cx) {
            self.write(ComposeKind::Reply(id), window, cx);
        }
    }

    fn forward(&mut self, _: &Forward, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.target(cx) {
            self.write(ComposeKind::Forward(id), window, cx);
        }
    }

    fn new_message(&mut self, _: &NewMessage, window: &mut Window, cx: &mut Context<Self>) {
        self.write(ComposeKind::New, window, cx);
    }

    /// l while reading: the next thread, the message in the list after the one opened that isn't
    /// in its thread.
    fn next_thread(&mut self, _: &NextThread, window: &mut Window, cx: &mut Context<Self>) {
        self.read_neighbor(true, window, cx);
    }

    /// h while reading: the thread before.
    fn previous_thread(&mut self, _: &PreviousThread, window: &mut Window, cx: &mut Context<Self>) {
        self.read_neighbor(false, window, cx);
    }

    /// The message after (or before) the one opened from the list, past those in the thread
    /// open.
    fn read_neighbor(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Email(view) = &self.page else {
            return;
        };
        let thread = view.read(cx).thread_ids();
        let Some(mut from) = self.list.read(cx).selected().or(thread.first().copied()) else {
            return;
        };
        let next = loop {
            let next = self
                .list
                .update(cx, |list, cx| list.neighbor_loading(from, forward, cx));
            match next {
                Some(next) if thread.contains(&next) => from = next,
                next => break next,
            }
        };
        if let Some(next) = next {
            self.open_email(next, window, cx);
        }
    }

    /// l on a contact's page: the next contact's page.
    fn next_contact(&mut self, _: &NextContact, window: &mut Window, cx: &mut Context<Self>) {
        self.step_contact(true, window, cx);
    }

    /// h on a contact's page: the one before.
    fn previous_contact(
        &mut self,
        _: &PreviousContact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_contact(false, window, cx);
    }

    /// The page of the contact after (or before) the one whose page it is, as h and l go from
    /// thread to thread while reading. Opened from the index (their drawer's, or the search's),
    /// the one after them there, selected there for back to land on; moved to another drawer on
    /// their page, the one after where they were. Opened from elsewhere (a message), the one
    /// after them in their drawer, the one pulled out. Back still goes where it went.
    fn step_contact(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(contact) = self.list.read(cx).contact().cloned() else {
            return;
        };
        let from_index = (self.back.last()).is_none_or(|back| matches!(back.page, Page::Contacts));
        let next = if from_index {
            // Read again: an edit on their page leaves it as it was.
            self.contacts.update(cx, |contacts, cx| {
                contacts.reload(cx);
                contacts.neighbor(&contact, forward)
            })
        } else {
            let mut theirs = (cx.global::<Store>().contacts())
                .log_err("load the contacts")
                .unwrap_or_default();
            theirs.retain(|other| other.status() == contact.status());
            contacts::neighbor(&theirs, &contact, forward)
        };
        let Some(next) = next else {
            return;
        };
        if from_index {
            self.contacts
                .update(cx, |contacts, cx| contacts.select(next, cx));
        }
        self.show_contact(next, false, window, cx);
    }

    // MARK: Tabs

    /// Tab, ⇧Tab: the tab's next drawer (or the one before), and around
    /// (`Mailbox::step_drawer`). In Contacts, from the group pulled out (or the index's last); on
    /// a message opened from a contact's page, from its thread's drawer.
    fn step_drawer(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open_tab(cx);
        if open == Tab::Contacts {
            let group = match self.pulled_out(Tab::Contacts, cx) {
                Some(Drawer::Contacts(group)) => group,
                _ => self.contacts.read(cx).group(),
            };
            self.show_contact_group(group.step_drawer(forward), window, cx);
            return;
        }
        // Search results have the Inbox drawers even when opened from News or Writings.
        let current = match self.pulled_out(open, cx) {
            Some(Drawer::Mail(drawer)) if self.in_contacts => drawer,
            _ if self.in_contacts => open.mailbox().unwrap_or(Mailbox::Inbox),
            _ if self.searching && Tab::of(self.tab) != Tab::Inbox => Mailbox::Inbox,
            _ => self.tab,
        };
        let next = current.step_drawer(forward);
        if next != current {
            self.set_tab(next, window, cx);
        }
    }

    /// ⌥Tab, ⇧⌥Tab: the toolbar's next tab (or the one before), and around, Contacts the last;
    /// each opens on its first list (`Tab::step`, `Tab::mailbox`).
    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(self.open_tab(cx).step(forward), window, cx);
    }

    // MARK: Search, menus, going back

    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.open_menu = None;
        // A thread's page, for Escape to go back to (`close_search`, `back_to_result`).
        let here = match &self.page {
            Page::Email(_) if !self.in_contacts => Some(self.back_here(cx)),
            _ => None,
        };
        match self.searching {
            true => self.result_over = here,
            false => (self.search_over, self.result_over) = (here, None),
        }
        self.searching = true;
        let query = self.search.read(cx).text().to_string();
        if self.in_contacts {
            // The contacts, by name and address: the index, only those found.
            self.page = Page::Contacts;
            self.back.clear();
            self.contacts
                .update(cx, |contacts, cx| contacts.set_query(&query, cx));
        } else {
            self.page = Page::List;
            self.list
                .update(cx, |list, cx| list.set_mode(ListMode::Search(query), cx));
        }
        self.deselect_results(cx);
        let placeholder = if self.in_contacts {
            "Search contacts"
        } else {
            "Search all mail"
        };
        self.search
            .update(cx, |search, cx| search.set_placeholder(placeholder, cx));
        window.focus(&self.search.focus_handle(cx), cx);
        self.search
            .update(cx, |search, cx| search.select_all_text(window, cx));
        log::debug!("showed search");
        cx.notify();
    }

    /// Nothing selected in the search's results, mail or contacts, while its field has the
    /// keyboard: no gold dot left from the list before, or on the one read last. Return or ↓
    /// selects the first (`focus_results`). As the field takes it: `/` (`find`), a click in it
    /// (`render_search`), and back to it (`focus_page`).
    fn deselect_results(&mut self, cx: &mut Context<Self>) {
        if self.in_contacts {
            self.contacts
                .update(cx, |contacts, cx| contacts.deselect(cx));
        } else {
            self.list.update(cx, |list, cx| list.deselect(cx));
        }
    }

    /// The × in the search: empties it (the list follows, as for any change), and the keyboard
    /// goes to it, for the next search.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.page = match self.in_contacts {
            true => Page::Contacts,
            false => Page::List,
        };
        window.focus(&self.search.focus_handle(cx), cx);
        self.search
            .update(cx, |search, cx| search.clear(window, cx));
        debug_log(format_args!("cleared the search"));
        cx.notify();
    }

    /// Closes the search: back to the thread it was opened over (if it's still there), or the
    /// list; in Contacts, the index.
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !save_before_leaving(Some(window), cx) {
            return;
        }
        self.searching = false;
        self.result_over = None;
        if let Some(over) = self.search_over.take()
            && !self.in_contacts
            && self.back_over_search(over, window, cx)
        {
            return;
        }
        if self.in_contacts {
            self.contacts
                .update(cx, |contacts, cx| contacts.end_search(cx));
            self.show_index(window, cx);
            return;
        }
        let tab = self.tab;
        self.list
            .update(cx, |list, cx| list.set_mode(ListMode::Mailbox(tab), cx));
        self.show_list(window, cx);
    }

    /// Where the window is, for back to go to: the tab, the list (its row selected), the page.
    fn back_here(&self, cx: &App) -> Back {
        let list = self.list.read(cx);
        Back {
            tab: self.tab,
            in_contacts: self.in_contacts,
            searching: self.searching,
            mode: list.mode().clone(),
            selected: list.selected(),
            page: self.page.clone(),
        }
    }

    /// Escape from the search's field, `/` having been pressed on one of its results: back to
    /// it, the search's words as they were then. False if it wasn't so, or the thread's gone.
    fn back_to_result(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(result) = self.result_over.take() else {
            return false;
        };
        self.search.focus_handle(cx).is_focused(window) && self.back_over_search(result, window, cx)
    }

    /// Back to the thread `over` was left on, the list under it as it was then (a mailbox's, or
    /// the search's, its words in the field again). False if the thread's gone.
    fn back_over_search(
        &mut self,
        over: Back,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Page::Email(view) = &over.page else {
            return false;
        };
        let Some(view) = history::thread_again(view, cx) else {
            return false;
        };
        self.tab = over.tab;
        self.searching = over.searching;
        if let ListMode::Search(query) = &over.mode {
            self.search
                .update(cx, |search, cx| search.set_text(query, query.len(), cx));
        }
        self.list.update(cx, |list, cx| {
            list.set_mode(over.mode, cx);
            if let Some(id) = over.selected {
                list.select(id, cx);
            }
        });
        let id = view.read(cx).id();
        self.show_email_view(view, window, cx);
        log::debug!("back to email {id}");
        true
    }

    /// Return or ↓ in the search: on to the results.
    fn focus_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.result_over = None;
        if self.in_contacts {
            window.focus(&self.contacts.focus_handle(cx), cx);
            self.contacts
                .update(cx, |contacts, cx| contacts.select_top(cx));
            cx.notify();
            return;
        }
        window.focus(&self.list.focus_handle(cx), cx);
        self.list.update(cx, |list, cx| list.select_first(cx));
        cx.notify();
    }

    /// Escape: closes a menu; else leaves a message or the settings for the list, or closes the
    /// search; from a list (Sort through's aside) or Contacts' index, up to Sort through.
    fn dismiss(
        &mut self,
        _: &text_field::DismissMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_menu.take().is_some() {
            debug_log(format_args!("closed the menu"));
            self.leave_menu(window, cx);
            cx.notify();
        } else if self.finding_view().is_some() {
            self.close_find(window, cx);
        } else {
            self.go_back(&GoBack, window, cx);
        }
    }

    fn go_back(&mut self, _: &GoBack, window: &mut Window, cx: &mut Context<Self>) {
        match &self.page {
            // Closed (the draft kept): it says so, and the page before comes back.
            Page::Compose { view, .. } => {
                view.clone().update(cx, |view, cx| view.close(window, cx));
            }
            Page::Settings {
                over_index: true, ..
            } => self.show_index(window, cx),
            Page::Email(_) | Page::Settings { .. } => self.show_list(window, cx),
            Page::EditContact { .. } => self.leave_editor(None, window, cx),
            Page::List | Page::Contacts if self.searching => {
                if !self.back_to_result(window, cx) {
                    self.close_search(window, cx);
                }
            }
            Page::List if let ListMode::Contact(id) = *self.list.read(cx).mode() => {
                self.leave_contact(id, window, cx)
            }
            // The top, Escape going no higher: Sort through, from any other list or the index.
            Page::List if self.tab == Mailbox::Inbox => {
                window.focus(&self.list.focus_handle(cx), cx)
            }
            Page::List | Page::Contacts => {
                debug_log(format_args!("went up to sort through"));
                self.set_tab(Mailbox::Inbox, window, cx)
            }
        }
    }

    /// A key no binding took: the number row, by position, as on a layout like Slovak it types
    /// letters (+ ľ š …), and with ⇧ the digits (`keys::number_row`). `⇧1`…`⇧4` are the tabs,
    /// as ⇧ and a drawer's key open the drawer. Alone, on a list, a digit is a count, for the
    /// key after it (`marks.rs`), and `0` alone (or `⌘0`) the ⋮ menu. In a text field they type.
    fn number_row(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A question over the page keeps the keys.
        if self.asking.is_some() {
            return;
        }
        let in_text_field = window
            .context_stack()
            .iter()
            .any(|context| context.contains("TextField"));
        let command = event.keystroke.modifiers.platform;
        if in_text_field && !command {
            return;
        }
        let key_equivalents = crate::keys::key_equivalents(cx);
        let Some(NumberKey { digit, shifted }) = number_row(&event.keystroke, key_equivalents)
        else {
            return;
        };
        if shifted {
            let Some(tab) = Tab::numbered(digit).filter(|_| !command) else {
                return;
            };
            cx.stop_propagation();
            return self.show_tab(tab, window, cx);
        }
        let on_list = matches!(self.page, Page::List | Page::Contacts) && self.open_menu.is_none();
        if !command && on_list && marks::type_digit(digit, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // 0 is the ⋮ menu.
        if digit == 0 {
            cx.stop_propagation();
            self.toggle_more_menu(&ToggleMoreMenu, window, cx);
        }
    }

    fn toggle_help(&mut self, _: &ToggleHelp, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_menu(ToolbarMenu::Help, window, cx);
    }

    /// Opens a toolbar menu, or closes it if it's open. The ⋮ menu takes the keyboard while it's
    /// open; closed, what had it before has it again (`leave_menu`).
    fn toggle_menu(&mut self, menu: ToolbarMenu, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = (self.open_menu != Some(menu)).then_some(menu);
        self.more_selection = None;
        if self.open_menu == Some(ToolbarMenu::More) {
            debug_log(format_args!("opened the more menu"));
            self.menu_from = window.focused(cx);
            window.focus(&self.more_menu_focus, cx);
        } else {
            self.leave_menu(window, cx);
        }
        cx.notify();
    }

    /// The ⋮ menu closed: the keyboard back to what had it before (a search's results, say, not
    /// its field), or the page. Anything else with it keeps it: the shortcuts don't take it.
    fn leave_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match window.focused(cx) {
            Some(focused) if focused != self.more_menu_focus => {}
            _ => match self.menu_from.take() {
                Some(before) => window.focus(&before, cx),
                None => self.focus_page(window, cx),
            },
        }
    }

    /// 0: the ⋮ menu, its first row picked, for the keys to go on from.
    fn toggle_more_menu(
        &mut self,
        _: &ToggleMoreMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_menu(ToolbarMenu::More, window, cx);
        if self.open_menu == Some(ToolbarMenu::More) {
            self.select_more(0, cx);
        }
    }

    /// A click outside an open menu closes it. The mouse goes down before the click, so
    /// remember where: if it was on the menu's own button, that click shouldn't reopen it.
    fn close_menu_from_outside(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.open_menu.take() {
            self.closed_menu = Some((menu, event.position));
            // What's clicked takes the keyboard after, if it does.
            self.leave_menu(window, cx);
            cx.notify();
        }
    }

    fn click_menu_button(
        &mut self,
        menu: ToolbarMenu,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closed = self.closed_menu.take();
        if let ClickEvent::Mouse(click) = event
            && let Some((closed, position)) = closed
            && closed.button() == menu.button()
            && position == click.down.position
        {
            return;
        }
        self.toggle_menu(menu, window, cx);
    }

    fn set_theme_mode(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        theme::set_mode(mode, window, cx);
        log::info!("appearance: {}", mode.code());
        cx.notify();
    }

    // MARK: Rendering

    fn render_toolbar(
        &mut self,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        drawn: &Anchors,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = theme(cx).clone();
        let contact_page = matches!(self.list.read(cx).mode(), ListMode::Contact(_));
        let back_label: Option<SharedString> = match (&self.page, self.searching) {
            // Escape keeps what's written in Drafts, and shows them.
            (Page::Compose { view, .. }, _) if view.read(cx).keeps_draft() => {
                Some(Mailbox::Drafts.name().into())
            }
            (Page::List, _) if contact_page => Some(
                self.back
                    .last()
                    .map_or("Contacts".into(), |back| back.label()),
            ),
            (Page::List | Page::Contacts, _) => None,
            (
                Page::Settings {
                    over_index: true, ..
                },
                false,
            ) => Some("Contacts".into()),
            // Back to their page (cancelled), or the index.
            (Page::EditContact { back, .. }, _) => Some(match back.as_ref() {
                Page::List => self
                    .list
                    .read(cx)
                    .contact()
                    .map_or("Contacts".into(), |contact| {
                        contact.shown_name().to_string().into()
                    }),
                _ => "Contacts".into(),
            }),
            // A message opened from a contact's page: back to them.
            (_, false) if self.in_contacts && contact_page => self
                .list
                .read(cx)
                .contact()
                .map(|contact| contact.shown_name().to_string().into()),
            (_, true) => Some("Search".into()),
            (_, false) => Some(self.tab.name().into()),
        };
        let leading = back_label.map(|label| {
            ui::back_button(label, &theme).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.go_back(&GoBack, window, cx)),
            )
        });
        let center = if let Some(view) = self.finding_view() {
            self.slide = None;
            self.pill_at = None;
            self.pill_tab = None;
            self.render_find(&view, &theme, window, cx)
        } else if self.searching {
            self.slide = None;
            self.pill_at = None;
            self.pill_tab = None;
            self.render_search(&theme, window, cx)
        } else {
            self.render_tabs(gulp, drawn, &theme, window, cx)
        };

        let more_menu =
            (self.open_menu == Some(ToolbarMenu::More)).then(|| self.render_more_menu(&theme, cx));
        let help_menu = (self.open_menu == Some(ToolbarMenu::Help)).then(|| {
            let max_height = window.viewport_size().height - px(ui::TOOLBAR_HEIGHT + 12.);
            ui::dropdown(
                div()
                    .occlude()
                    .child(help::panel(max_height, cx))
                    .on_mouse_down_out(cx.listener(Self::close_menu_from_outside)),
            )
        });
        // The ⋮ button swallows what flies where nothing else shows.
        let more_scale = gulp
            .filter(|(anchor, ..)| *anchor == Anchor::More)
            .map(|(_, scale, _)| scale);
        let more_button = ui::toolbar_button("more", &theme)
            .w(px(34. * more_scale.unwrap_or(1.)))
            .h(px(32. * more_scale.unwrap_or(1.)))
            .justify_center()
            .when(self.open_menu == Some(ToolbarMenu::More), |this| {
                this.bg(theme.toolbar_hover)
            })
            .child(icon(
                "icons/ellipsis-vertical.svg",
                ui::TOOLBAR_ICON * more_scale.unwrap_or(1.),
                theme.toolbar_text,
            ))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.click_menu_button(ToolbarMenu::More, event, window, cx)
            }));
        // While its menu is open, it has the keyboard: the keys move through the menu.
        let more_open = self.open_menu == Some(ToolbarMenu::More);
        let more = div()
            .when(more_open, |this| {
                more_menu::on_keys(
                    this.key_context("MoreMenu")
                        .track_focus(&self.more_menu_focus),
                    cx,
                )
            })
            .relative()
            .w(px(34.))
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .child(self.record_anchor(Anchor::More))
            .child(more_button)
            .children(more_menu)
            .children(help_menu);

        div()
            .id("toolbar")
            .relative()
            .flex_none()
            .h(px(ui::TOOLBAR_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(ui::TRAFFIC_LIGHTS_WIDTH + 110.))
            .font_family(theme::SANS)
            .text_size(ui_px(14.))
            .text_color(theme.toolbar_text)
            .map(|toolbar| self.title_bar.on(toolbar))
            .children(leading.map(|button| {
                div()
                    .absolute()
                    .left(px(ui::TRAFFIC_LIGHTS_WIDTH))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(button)
            }))
            .child(center)
            .child(
                div()
                    .absolute()
                    .right(px(12.))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        ui::toolbar_icon_button("search-button", "icons/search.svg", &theme)
                            .when(self.searching, |this| this.bg(theme.toolbar_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                if this.searching {
                                    this.close_search(window, cx)
                                } else {
                                    this.find(&Find, window, cx)
                                }
                            })),
                    )
                    .child(
                        ui::toolbar_icon_button("compose", "icons/square-pen.svg", &theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.new_message(&NewMessage, window, cx)
                            })),
                    )
                    .child(more),
            )
    }

    /// The tabs, the open one in a pill (the Inbox tab's open with any of its drawers), with no
    /// counts: the drawers have them. After another tab is picked, the pill slides over to it
    /// (`tab_pill`), drawn under the row from where the tabs were in the last frame (`drawn`);
    /// otherwise the open tab draws its own.
    fn render_tabs(
        &mut self,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        drawn: &Anchors,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Settings is under no tab: none has the pill.
        let open = (!matches!(self.page, Page::Settings { .. })).then(|| self.open_tab(cx));
        let now = crate::now(cx);
        log_open_tab(open);
        if open.is_none() {
            self.slide = None;
        }
        // Another tab open since the pill was drawn: it slides over from where it was.
        if self.pill_tab != open {
            if self.pill_tab.is_some()
                && open.is_some()
                && !cx.reduce_motion()
                && let Some(from) = self.pill_at
            {
                self.slide = Some(Slide::new(from, now));
            }
            self.pill_tab = open;
        }
        // Where a tab was, in the row.
        let row = drawn.get(&Anchor::Tabs).copied();
        let in_row = |tab: Tab| {
            drawn
                .get(&Anchor::Tab(tab))
                .zip(row)
                .map(|(tab, row)| Bounds::new(tab.origin - row.origin, tab.size))
        };
        let target = open.and_then(in_row);
        let sliding = match &self.slide {
            Some(slide) if slide.is_over(now) => {
                self.slide = None;
                None
            }
            Some(slide) => {
                window.request_animation_frame();
                // A tab just added at the end isn't laid out yet: the slide waits a frame.
                Some(target.map_or(slide.from, |target| slide.at(target, now)))
            }
            None => None,
        };
        if sliding.is_some() || target.is_some() {
            self.pill_at = sliding.or(target);
        }
        // How dark a tab's text is: as much as the pill is under it.
        let cover = |tab: Tab| match sliding {
            Some(pill) => in_row(tab).map_or(0., |bounds| tab_pill::coverage(pill, bounds)),
            None if Some(tab) == open => 1.,
            None => 0.,
        };
        let render_tab = |tab: Tab, cx: &mut Context<Self>| {
            let scale = gulp
                .filter(|(anchor, ..)| *anchor == Anchor::Tab(tab))
                .map(|(_, scale, bounds)| (scale, bounds));
            let own_pill = sliding.is_none() && Some(tab) == open;
            self.render_tab(tab, scale, cover(tab), own_pill, theme, cx)
        };
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.record_anchor(Anchor::Tabs))
            .children(sliding.map(|pill| {
                div()
                    .absolute()
                    .left(pill.origin.x)
                    .top(pill.origin.y)
                    .w(pill.size.width)
                    .h(pill.size.height)
                    .rounded_full()
                    .bg(theme.tab_pill)
                    .shadow(theme::pill_shadow(theme))
            }))
            .children(Tab::ALL.map(|tab| render_tab(tab, cx)))
            .into_any_element()
    }

    /// One tab: its name. Its text is dark as far as the pill is under it
    /// (`cover`); the open tab draws the pill itself (`own_pill`) unless it's sliding. While it
    /// swallows a flight it's drawn bigger (`scale`), in a box the size it was, so the tabs beside
    /// it don't move.
    fn render_tab(
        &self,
        tab: Tab,
        scale: Option<(f32, Bounds<Pixels>)>,
        cover: f32,
        own_pill: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Off the pill, on the page; on it, the pill's colors.
        let on_pill = |off: gpui::Hsla, on: gpui::Hsla| off.blend(on.opacity(cover));
        let text = on_pill(theme.toolbar_text, theme.tab_pill_text);
        let s = scale.map_or(1., |(scale, _)| scale);
        let pill = ui::nav_button(format!("tab-{}", tab.code()))
            .flex_none()
            .h(ui_px(32. * s))
            .px(px(13. * s))
            .rounded_full()
            .when(own_pill, |this| {
                this.bg(theme.tab_pill).shadow(theme::pill_shadow(theme))
            })
            .text_color(text)
            .text_size(ui_px(ui::TOOLBAR_TEXT * s))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(tab.name())
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.show_tab(tab, window, cx)),
            );
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when_some(scale, |this, (_, bounds)| {
                this.w(bounds.size.width).h(bounds.size.height)
            })
            .child(self.record_anchor(Anchor::Tab(tab)))
            // Where it is, for the e2e test.
            .child(
                canvas(
                    move |bounds, _, _| {
                        layout::log_position(format!("tab {}", tab.code()), bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(pill)
            .into_any_element()
    }

    fn render_search(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.search.focus_handle(cx).is_focused(window);
        let has_query = !self.search.read(cx).text().is_empty();
        div()
            .id("search")
            .flex_1()
            .max_w(px(COLUMN_WIDTH - 160.))
            .h(px(38.))
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(12.))
            .pr(px(6.))
            .rounded(px(10.))
            .bg(theme.toolbar_field)
            .border_1()
            .border_color(if focused {
                theme.toolbar_text.opacity(0.5)
            } else {
                transparent_black()
            })
            .cursor_text()
            // Before the field (or the ×) takes the click, and the keyboard.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.deselect_results(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.focus(&this.search.focus_handle(cx), cx);
                    this.search
                        .update(cx, |search, cx| search.move_cursor_to(true, window, cx));
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(|this, _: &text_field::Newline, window, cx| {
                this.focus_results(window, cx)
            }))
            .child(icon("icons/search.svg", 17., theme.toolbar_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(ui_px(ui::TOOLBAR_TEXT))
                    .line_height(ui_px(21.))
                    .text_color(theme.toolbar_text)
                    .child(self.search.clone()),
            )
            .children(has_query.then(|| {
                // In the right corner: × empties the search, and the keyboard stays in it.
                ui::nav_button("clear-search")
                    .flex_none()
                    .size(px(24.))
                    .justify_center()
                    .rounded_full()
                    .hover(|style| style.bg(theme.toolbar_hover))
                    .relative()
                    .child(icon("icons/x.svg", 14., theme.toolbar_text))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.clear_search(window, cx)
                        }),
                    )
                    // Where it is, for the e2e test to click.
                    .child(
                        canvas(
                            |bounds, _, _| {
                                layout::log_position("clear search button".into(), bounds.center())
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
            }))
            .into_any_element()
    }
}

impl Asks for Root {
    fn asking(&mut self) -> &mut Option<Asking> {
        &mut self.asking
    }

    /// Gives the keyboard to what the page shows.
    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.page {
            Page::List | Page::Contacts if self.searching => {
                window.focus(&self.search.focus_handle(cx), cx);
                self.deselect_results(cx);
            }
            Page::List => window.focus(&self.list.focus_handle(cx), cx),
            Page::Contacts => window.focus(&self.contacts.focus_handle(cx), cx),
            Page::Email(view) => window.focus(&view.focus_handle(cx), cx),
            Page::Settings { view, .. } => window.focus(&view.focus_handle(cx), cx),
            Page::EditContact { view, .. } => window.focus(&view.focus_handle(cx), cx),
            Page::Compose { view, .. } => {
                view.clone().update(cx, |view, cx| view.focus(window, cx))
            }
        }
    }

    fn still_shows(&self, about: About, cx: &App) -> bool {
        let list = self.list.read(cx);
        match (about, &self.page) {
            (About::Sender(id), Page::Email(view)) => view.read(cx).shows(id),
            (About::Row(id), Page::List) => list.row_for(id, cx).is_some(),
            (About::Marks, Page::List) => list.marks_status().is_some(),
            (About::Marks, Page::Contacts) => self.contacts.read(cx).marks_status().is_some(),
            (About::Contact(id), Page::List) => {
                (list.contact()).is_some_and(|contact| contact.id == id)
            }
            (About::Contact(id), Page::Contacts) => self.contacts.read(cx).ids().contains(&id),
            (About::Button(_), _) => true,
            _ => false,
        }
    }

    fn act_on_all(
        &mut self,
        action: MailAction,
        ids: &[EmailId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.act_on_all_rows(action, ids, window, cx);
    }

    /// Does `action` to message `id`: says so, flies it where it went, and goes on.
    fn act_on(
        &mut self,
        action: MailAction,
        id: EmailId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Where it is now, before it goes: where it flies from.
        let from = self.bounds_of(id, cx);
        let on_list = matches!(self.page, Page::List);
        // Sorted from its page, the page goes on from where it was in the list.
        let open = match &self.page {
            Page::Email(view) => Some(view.read(cx).thread_ids()),
            _ => None,
        };
        let (listed, at) = {
            let list = self.list.read(cx);
            (list.ids(), list.selected())
        };
        let result = mail::mail(cx).update(cx, |mail, cx| mail.perform(action, id, cx));
        let Some(Some(done)) = result.log_err(format_args!("change message {id}")) else {
            return;
        };
        // From the sheet the page shows, the envelope of what moved (a thread's: maybe not it).
        // A row that's left the list shrinks into it there, the rows under it rising into its
        // room.
        if let Some(to) = done.to
            && let Some(started) = self.fly(done.email_id, from, to, window, cx)
            && on_list
            && from.is_some()
        {
            let spam = to == Mailbox::Junk;
            let lift = self
                .list
                .update(cx, |list, cx| list.send_off(&[id], started, spam, cx));
            if let Some(flight) = &mut self.flight {
                flight.in_list = lift;
            }
        }
        // Held out of its thread, it's gone from the page, the thread still on it.
        if done.moved()
            && !done.held_out
            && let Some(thread) = open
        {
            self.go_on(done.email_id, &thread, &listed, at, window, cx);
        }
    }
}

impl Root {
    /// Does `action` to each of the rows `ids` (marked, or a count's): their rows go together,
    /// and one envelope flies, from the cursor's row (or the first that went). Those it was
    /// done to are unmarked; refused, they stay marked, and if it refused all of them the marks
    /// stay just as they were (`v` still on, if it was).
    fn act_on_all_rows(
        &mut self,
        action: MailAction,
        ids: &[EmailId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Where they are now, before they go: where the envelope flies from.
        let from: HashMap<EmailId, Bounds<Pixels>> = (ids.iter())
            .filter_map(|&id| Some((id, self.bounds_of(id, cx)?)))
            .collect();
        let cursor = self.list.read(cx).selected();
        let result = mail::mail(cx).update(cx, |mail, cx| mail.perform_all(action, ids, cx));
        let Some((done, refused)) = result.log_err(format_args!("change {} messages", ids.len()))
        else {
            return;
        };
        if done.is_empty() {
            return;
        }
        self.list
            .update(cx, |list, cx| list.keep_marked(&refused, cx));
        let lead = (done.iter().filter(|done| done.to.is_some())).min_by_key(|done| {
            (
                Some(done.email_id) != cursor,
                !from.contains_key(&done.email_id),
            )
        });
        if let Some(lead) = lead
            && let Some(to) = lead.to
            && let Some(&bounds) = from.get(&lead.email_id)
            && let Some(started) = self.fly(lead.email_id, Some(bounds), to, window, cx)
        {
            let spam = to == Mailbox::Junk;
            // The lead first, once: its envelope's the one the flight takes.
            let lead = lead.email_id;
            let others = (done.iter().map(|done| done.email_id)).filter(|&id| id != lead);
            let moved = std::iter::once(lead)
                .chain(others)
                .filter(|&id| from.contains_key(&id))
                .collect::<Vec<_>>();
            let lift = self
                .list
                .update(cx, |list, cx| list.send_off(&moved, started, spam, cx));
            if let Some(flight) = &mut self.flight {
                flight.in_list = lift;
            }
        } else {
            self.list.update(cx, |list, cx| list.reload(cx));
        }
    }

    /// What the keys are doing on a list, over its bottom edge: the count typed (`4`, waiting for
    /// its key), or the rows marked and how to stop.
    fn render_marks_status(&self, theme: &Theme, cx: &App) -> Option<AnyElement> {
        let marks = match self.page {
            Page::List => self.list.read(cx).marks_status(),
            Page::Contacts => self.contacts.read(cx).marks_status(),
            _ => return None,
        };
        // Contacts marked merge with `m`.
        let merging = matches!(self.page, Page::Contacts);
        let (text, hints): (SharedString, &[(&'static str, &'static str)]) =
            match (marks::pending(cx), marks) {
                (Some(count), _) => (format!("{count}×").into(), &[("Esc", "never mind")]),
                (None, Some((marked, true))) => {
                    (format!("Marking {marked}").into(), &[("V", "stop")])
                }
                (None, Some((marked, false))) if merging && marked > 1 => (
                    format!("{marked} marked").into(),
                    &[("M", "merge"), ("Esc", "clear")],
                ),
                (None, Some((marked, false))) => {
                    (format!("{marked} marked").into(), &[("Esc", "clear")])
                }
                (None, None) => return None,
            };
        let hints = hints.iter().map(|&(key, then)| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui::key_hint(key, theme))
                .child(div().text_color(theme.secondary_text).child(then))
        });
        // Over the drawers, where the page fades in above their row.
        let bottom = if self.shows_drawers(cx) {
            drawers::ROW_TOP + 12.
        } else {
            16.
        };
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(bottom))
                .flex()
                .justify_center()
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(theme.surface)
                        .shadow(theme::card_shadow(theme))
                        .child(confirm::mark(About::Marks))
                        .text_size(ui_px(13.))
                        .line_height(ui_px(20.))
                        .child(ui::selection_dot(theme))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(text))
                        .children(hints),
                )
                .into_any_element(),
        )
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let shows = match &self.page {
            Page::List => Shows::List(self.list.read(cx).mode().clone()),
            Page::Contacts => Shows::Contacts,
            Page::Email(view) => Shows::Email(view.read(cx).id()),
            Page::Settings { view, .. } => Shows::View(view.entity_id()),
            Page::EditContact { view, .. } => Shows::View(view.entity_id()),
            Page::Compose { view, .. } => Shows::View(view.entity_id()),
        };
        self.hover_card
            .update(cx, |card, cx| card.on_page(shows, cx));
        self.note_place(cx);
        self.pause_reading(cx);
        // A flight on: where the envelope is, and how big the tab swallowing it is, from where
        // the tabs were last drawn. Its drawer not on the page, it comes up for it first.
        self.keep_visit(window, cx);
        self.resolve_return(window, cx);
        let now = crate::now(cx);
        let mut flight_frame = None;
        let mut under = false;
        let mut gulp = None;
        if let Some(flight) = &self.flight {
            let anchor = self.anchor_for(flight.to);
            let target = self.anchors.borrow().get(&anchor).copied();
            let to = target.map_or_else(
                || {
                    point(
                        window.viewport_size().width / 2.,
                        px(ui::TOOLBAR_HEIGHT / 2.),
                    )
                },
                |bounds| bounds.center(),
            );
            // Back out of a drawer coming up for it: nothing till it's up.
            let waiting = now < flight.started;
            flight_frame = flight.frame(to, now).filter(|_| !waiting);
            // Back to a message whose sheet is hidden till it lands, its paper grows under it.
            under = flight.direction == Direction::Back && self.landing.get().is_some();
            gulp = (flight.gulp(now).filter(|_| !waiting))
                .zip(target)
                .map(|(scale, bounds)| (anchor, scale, bounds));
            if flight.is_over(now) {
                // Landed: the message it flew back to shows.
                if flight.direction == Direction::Back {
                    self.landing.set(None);
                }
                self.flight = None;
            } else {
                window.request_animation_frame();
            }
        }
        // Gone on from a message sorted: the next page sliding up into its place, the one left
        // fading out over it. Over once it's there, or once the page is another.
        let mut rising = None;
        let mut left = None;
        if let Some(went_on) = &self.went_on {
            let t = flight::elapsed(went_on.at, now);
            let still = match (&self.page, &went_on.to) {
                (Page::Email(view), Some(to)) => view == to,
                (Page::List, None) => true,
                _ => false,
            };
            rising = flight::rising(t).filter(|_| still);
            left = flight::fading(t)
                .filter(|_| still)
                .zip(went_on.left.clone());
            if rising.is_none() && left.is_none() {
                self.went_on = None;
            } else {
                window.request_animation_frame();
            }
        }
        let page_bounds = self.page_bounds.get();
        let page_height =
            page_bounds.map_or(window.viewport_size().height, |page| page.size.height);
        // The paper on the page, as it shrinks into its envelope (or grows back), in the page's
        // coordinates; flying, over everything.
        let page_origin = page_bounds.map_or(point(px(0.), px(0.)), |page| page.origin);
        // Where a contact's picture flies, for the tests.
        if let Some(frame) = flight_frame
            && let Some(id) = frame.picture
        {
            let what = format!("picture of contact {id} flying");
            layout::log_position(what, frame.bounds.center());
        }
        // A message's envelope, or a contact's picture.
        let draw = |frame: flight::Frame, origin, cx: &App| match frame.picture {
            Some(id) => flight::render_picture(frame, origin, crate::avatars::of(id, cx), &theme),
            None => flight::render(frame, origin, &theme),
        };
        let (on_page, in_air) = match flight_frame {
            Some(frame) if !frame.in_air => (Some(draw(frame, page_origin, cx)), None),
            frame => (None, frame),
        };
        let (under_page, on_page) = if under {
            (on_page, None)
        } else {
            (None, on_page)
        };
        // The mouse's side buttons, wherever it is over the window, before anything under it.
        let side_buttons = {
            let root = cx.entity().downgrade();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != gpui::DispatchPhase::Capture {
                            return;
                        }
                        let took = root.update(cx, |root, cx| root.side_button(event, window, cx));
                        if took.unwrap_or(false) {
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        };
        let record_page = {
            let page_bounds = self.page_bounds.clone();
            canvas(
                move |bounds, _, _| page_bounds.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        // The page's drawers, and how far they've sunk for one come up.
        let home_drawers = self.drawers_shown(cx);
        let home_sunk = (self.visit.as_ref()).map_or(0., |visit| visit.home_sunk(now));
        // Drawing the toolbar records where everything is again.
        let drawn = std::mem::take(&mut *self.anchors.borrow_mut());
        let content: AnyElement = match &self.page {
            Page::List => self.list.clone().into_any_element(),
            Page::Contacts => self.contacts.clone().into_any_element(),
            Page::Email(view) => view.clone().into_any_element(),
            Page::Settings { view, .. } => view.clone().into_any_element(),
            Page::EditContact { view, .. } => view.clone().into_any_element(),
            Page::Compose { view, .. } => view.clone().into_any_element(),
        };
        let can_undo = mail::mail(cx).read(cx).can_undo();
        let on_mail = !matches!(
            self.page,
            Page::Settings { .. }
                | Page::Compose { .. }
                | Page::Contacts
                | Page::EditContact { .. }
        );
        // ⌘Z on the index too: a contact moved there goes back.
        let undoes = on_mail || matches!(self.page, Page::Contacts);
        let mut context = KeyContext::default();
        context.add("Mail");
        context.add("MainWindow");
        if self.in_contacts {
            context.add("Contacts");
        }
        context.set("drawers", self.drawer_keys(cx).code());
        let root = self
            .wheel
            .on(div())
            .key_context(context)
            .on_key_down(cx.listener(Self::number_row));
        on_show_actions(root, cx, Self::set_tab)
            .on_action(cx.listener(|this, _: &ShowWritings, window, cx| {
                this.show_tab(Tab::Writings, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ShowContacts, window, cx| this.show_contacts(window, cx)),
            )
            // ⇧A, ⇧S, ⇧D, ⇧X on Contacts' pages: its drawers (`keys::drawer_bindings`).
            .on_action(cx.listener(|this, _: &ShowApproved, window, cx| {
                this.show_contact_group(ContactStatus::Known, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowNewSenders, window, cx| {
                this.show_contact_group(ContactStatus::New, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowBlockedSenders, window, cx| {
                this.show_contact_group(ContactStatus::Blocked, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowSpammers, window, cx| {
                this.show_contact_group(ContactStatus::Spammer, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &EditContact, window, cx| this.edit_contact(window, cx)),
            )
            .on_action(cx.listener(|this, _: &NewContact, window, cx| {
                let over = matches!(this.page, Page::EditContact { .. } | Page::Compose { .. });
                if this.in_contacts && !over {
                    log::debug!("adding a contact");
                    this.open_editor(None, window, cx);
                }
            }))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(|this, _: &HistoryBack, window, cx| {
                this.go_through_history(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &HistoryForward, window, cx| {
                this.go_through_history(true, window, cx)
            }))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::find_here))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::toggle_help))
            .on_action(
                cx.listener(|this, _: &CloseWindow, window, cx| this.close_window(window, cx)),
            )
            .on_action(cx.listener(Self::show_settings))
            .on_action(cx.listener(Self::new_message))
            .on_action(cx.listener(Self::toggle_more_menu))
            .on_action(
                cx.listener(|this, _: &NextDrawer, window, cx| this.step_drawer(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousDrawer, window, cx| {
                this.step_drawer(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousTab, window, cx| this.step_tab(false, window, cx)),
            )
            // On the index, `q`, `s` and `e` move the contacts (`contact_moves`).
            .when(matches!(self.page, Page::Contacts), |this| {
                this.on_action(cx.listener(|this, _: &ApproveSender, window, cx| {
                    this.contact_key(MailAction::ApproveSender, window, cx)
                }))
                .on_action(cx.listener(|this, _: &SortThrough, window, cx| {
                    this.contact_key(MailAction::SortThrough, window, cx)
                }))
                .on_action(cx.listener(|this, _: &Block, window, cx| {
                    this.contact_key(MailAction::Block, window, cx)
                }))
            })
            .when(on_mail, |this| {
                on_mail_actions(this, cx, Self::act)
                    .on_action(cx.listener(Self::copy_sender_address))
                    .on_action(cx.listener(Self::open_in_new_window))
                    .on_action(cx.listener(Self::reply))
                    .on_action(cx.listener(Self::forward))
                    .on_action(cx.listener(Self::next_thread))
                    .on_action(cx.listener(Self::previous_thread))
                    .on_action(cx.listener(Self::next_contact))
                    .on_action(cx.listener(Self::previous_contact))
                    .on_action(cx.listener(Self::delete_thread))
            })
            // Only with something to undo and no question open: Edit → Undo is greyed out
            // otherwise (macOS asks gpui whether anything on the keyboard's path takes it). Under a
            // question, ⌘Z found no binding and went to that menu item, which changed the mail
            // behind the question.
            .when(can_undo && undoes && self.asking.is_none(), |this| {
                this.on_action(cx.listener(Self::undo))
            })
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // One page from the top edge down, the toolbar on it.
            .bg(theme.background)
            .text_color(theme.text)
            .child(side_buttons)
            .child(self.render_toolbar(gulp, &drawn, window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(theme.background)
                    .child(record_page)
                    .children(under_page)
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .when_some(rising, |this, rising| this.top(page_height * rising))
                            .child(content),
                    )
                    .children(on_page)
                    // The page left fading out, over the one sliding up (it can't be clicked).
                    .children(left.map(|(fading, view)| {
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .occlude()
                            .bg(theme.background)
                            .opacity(fading)
                            .child(view)
                    }))
                    .child(ui::toolbar_fade(&theme))
                    .children(match home_drawers {
                        Some(tab) => Some(self.render_drawers(tab, home_sunk, gulp, &theme, cx)),
                        None => {
                            drawers::log_pulled_out(None);
                            None
                        }
                    })
                    .children(self.visit.as_ref().map(|visit| {
                        self.render_visitor(visit, home_drawers.is_some(), gulp, &theme, cx)
                    }))
                    .children(self.render_marks_status(&theme, cx))
                    .children(self.asking.as_ref().map(Asking::render)),
            )
            .children(in_air.map(|frame| {
                let origin = point(px(0.), px(0.));
                deferred(draw(frame, origin, cx)).priority(ui::layer::MENUS)
            }))
            .child(self.hover_card.clone())
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::sample;
    use crate::spelling::Language;
    use crate::store::Draft;

    #[test]
    fn a_reply_is_written_under_what_it_answers_anything_else_on_a_page() {
        let store = Store::open_in_memory().unwrap();
        sample::seed(&store).unwrap();
        let dinner = store
            .search("Večera v sobotu", 10)
            .unwrap()
            .into_iter()
            .find(|email| email.subject == "Večera v sobotu?")
            .unwrap()
            .id;
        let draft = |in_reply_to: Option<EmailId>| Draft {
            to: "jana.novakova@zoznam.sk".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Re: Večera v sobotu?".into(),
            body: "Prídeme.".into(),
            rich: None,
            language: Language::Slovak,
            in_reply_to,
        };
        let reply = store
            .save_draft(None, &draft(Some(dinner)), Utc::now())
            .unwrap();
        let new = store.save_draft(None, &draft(None), Utc::now()).unwrap();

        assert_eq!(answered(ComposeKind::Reply(dinner), &store), Some(dinner));
        // A draft of a reply goes on under the message it answers; another draft on a page.
        assert_eq!(answered(ComposeKind::Draft(reply), &store), Some(dinner));
        assert_eq!(answered(ComposeKind::Draft(new), &store), None);
        assert_eq!(answered(ComposeKind::New, &store), None);
        assert_eq!(answered(ComposeKind::Forward(dinner), &store), None);
        // What it answered is gone: on a page.
        store.delete_draft(reply).unwrap();
        let orphan = store
            .save_draft(None, &draft(Some(EmailId(i64::MAX))), Utc::now())
            .unwrap();
        assert_eq!(answered(ComposeKind::Draft(orphan), &store), None);
    }
}

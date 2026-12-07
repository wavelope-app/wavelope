//! The main window: a toolbar with the mailboxes as tabs (Inbox, Sent, News, Archive, Spam;
//! Drafts and Trash in the ⋮ menu), and below it a mailbox's list, a message, the settings, or
//! a message being written. Writing happens here: a new message (or a forward, or a draft) on a
//! page of its own, a reply at the bottom of its thread (`write`). Other windows write here too
//! (`write_in_main_window`).
//!
//! Powering through goes through the new mail in the inbox, oldest first, one message at a
//! time in full: marking one read, archiving it or moving it to spam goes on to the next. First
//! the approved senders' mail; then, if there's new mail from new senders, a page says that's
//! done and asks whether to go on with theirs (Return) or not (Escape), and how many there are.
//! At the end of everything, it's back to the inbox.
//!
//! A message that leaves for another mailbox flies there (`flight.rs`): it folds into an
//! envelope that flies to the mailbox's tab, or to the ⋮ menu for Drafts and Trash. Undoing
//! that flies it back out, to where the message shows again.
//!
//! Picking another tab slides the open tab's pill over to it (`tab_pill.rs`). Tab and ⇧Tab go
//! from tab to tab, Drafts and Trash included. 0 opens the ⋮ menu, which the keys move through
//! as through a list: j and k, g and G, h and l from group to group, Return.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable, Global,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Subscription, Window,
    WindowHandle, canvas, deferred, div, point, prelude::*, px, size, transparent_black,
};

use crate::address::Address;
use crate::compose::{ComposeEvent, ComposeKind, ComposeView, Place};
use crate::confirm::{Answer, Asking};
use crate::debug_log;
use crate::email_view::EmailView;
use crate::email_window;
use crate::flight::{self, Direction, Flight, Landing};
use crate::help;
use crate::keys::*;
use crate::layout;
use crate::mail::{self, MailAction, MailEvent};
use crate::mail_list::{COLUMN_WIDTH, ListMode, MailList, MailListEvent};
use crate::power::{PowerQueue, PowerStage, Step};
use crate::settings_page::SettingsPage;
use crate::store::{EmailState, Mailbox, Store};
use crate::tab_pill::{self, Slide};
use crate::text_field::{self, TextField, TextFieldEvent};
use crate::theme::{self, Theme, ThemeMode, theme};
use crate::ui::{self, icon};

mod more_menu;

const TOAST_DURATION: Duration = Duration::from_secs(5);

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

/// What a flight can fly to: a tab, or the ⋮ button (Drafts and Trash are in its menu). And
/// the row of tabs, which the open tab's pill slides along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Anchor {
    Tab(Mailbox),
    More,
    Tabs,
}

type Anchors = HashMap<Anchor, Bounds<Pixels>>;

enum Page {
    List,
    Email(Entity<EmailView>),
    Settings(Entity<SettingsPage>),
    /// Powering through got to the end of the approved senders' new mail, with this many new
    /// messages from new senders to go on with.
    PowerDone {
        new_senders: usize,
    },
    /// A message being written (not a reply: that's at the bottom of its thread), and the page
    /// to go back to once it's sent, closed or discarded.
    Compose {
        view: Entity<ComposeView>,
        back: Box<Page>,
    },
}

/// The main window, for writing from another one: ⌘N, or forwarding from a message's own
/// window.
pub struct MainWindow(pub WindowHandle<Root>);

impl Global for MainWindow {}

/// Writes `kind` in the main window, brought to the front.
pub fn write_in_main_window(kind: ComposeKind, cx: &mut App) {
    let Some(handle) = cx.try_global::<MainWindow>().map(|main| main.0) else {
        return;
    };
    handle
        .update(cx, |root, window, cx| {
            window.activate_window();
            root.write(kind, window, cx);
        })
        .ok();
}

struct Toast {
    message: SharedString,
    /// Says ⌘Z undoes it.
    undo: bool,
    epoch: usize,
}

/// How long a flight back waits for its message to show before it lands in the middle.
const RETURN_WAIT: Duration = Duration::from_millis(250);

struct Returning {
    id: i64,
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
fn answered(kind: ComposeKind, store: &Store) -> Option<i64> {
    let original = match kind {
        ComposeKind::Reply { id, .. } => id,
        ComposeKind::Draft(id) => store.email(id).ok().flatten()?.in_reply_to?,
        ComposeKind::New | ComposeKind::Forward(_) => return None,
    };
    match store.email_state(original) {
        Ok(Some(state)) if state.mailbox != Mailbox::Drafts => Some(original),
        _ => None,
    }
}

/// The power through strip along the bottom of the window (a message centered on the page is
/// centered above it).
pub const POWER_STRIP_HEIGHT: f32 = 46.;

pub struct Root {
    tab: Mailbox,
    list: Entity<MailList>,
    page: Page,
    power: Option<PowerQueue>,
    search: Entity<TextField>,
    searching: bool,
    /// The counts on the tabs: new mail in the inbox, the news and spam; drafts.
    counts: HashMap<Mailbox, usize>,
    toast: Option<Toast>,
    toast_epoch: usize,
    open_menu: Option<ToolbarMenu>,
    /// The menu last closed by a click outside it, and where (see `close_menu_from_outside`).
    closed_menu: Option<(ToolbarMenu, Point<Pixels>)>,
    title_bar: ui::TitleBar,
    /// A message on its way to another mailbox.
    flight: Option<Flight>,
    /// An undone action's message, to fly back to once it shows again (it's laid out in the
    /// next frame).
    returning: Option<Returning>,
    /// The message `returning` or the flight back is for: hidden in the list or the open sheet
    /// until it lands.
    landing: Landing,
    /// Where the tabs and the ⋮ button were drawn last, for a flight to aim at.
    anchors: Rc<RefCell<Anchors>>,
    /// The open tab's pill, sliding over from the tab open before.
    slide: Option<Slide>,
    /// Where the pill was drawn last, in the row of tabs: where the next slide starts.
    pill_at: Option<Bounds<Pixels>>,
    /// The page between the approved senders' new mail and the new senders' has the keyboard
    /// (Return goes on).
    power_done_focus: FocusHandle,
    /// The ⋮ menu has the keyboard while it's open.
    more_menu_focus: FocusHandle,
    /// The ⋮ menu's row picked with the keyboard (or under the mouse), by its place in
    /// `MoreItem::all`.
    more_selection: Option<usize>,
    /// A question over the page (moving a sender to News), with the keyboard.
    asking: Option<Asking>,
    /// The compose page's events (`Page::Compose`).
    _compose_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| MailList::new(ListMode::Mailbox(Mailbox::Inbox), cx));
        let search = cx.new(|cx| TextField::new("Search all mail", window, cx).on_toolbar());
        let subscriptions = vec![
            cx.subscribe_in(&list, window, |this, _, event, window, cx| match event {
                MailListEvent::Open(id) => this.open_email(*id, window, cx),
                MailListEvent::OpenInWindow(id) => this.open_in_window(*id, cx),
                MailListEvent::PowerThrough => this.power_through(&PowerThrough, window, cx),
            }),
            cx.subscribe_in(
                &search,
                window,
                |this, search, event, window, cx| match event {
                    TextFieldEvent::Changed => {
                        let query = search.read(cx).text().to_string();
                        this.list
                            .update(cx, |list, cx| list.set_mode(ListMode::Search(query), cx));
                    }
                    // ↓ in the search moves on to the results.
                    TextFieldEvent::ExitDown => this.focus_results(window, cx),
                    TextFieldEvent::ExitUp | TextFieldEvent::SpellingResolved { .. } => {}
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
            list,
            page: Page::List,
            power: None,
            search,
            searching: false,
            counts: HashMap::new(),
            toast: None,
            toast_epoch: 0,
            open_menu: None,
            closed_menu: None,
            title_bar: ui::TitleBar::default(),
            flight: None,
            returning: None,
            landing: Landing::default(),
            anchors: Rc::default(),
            slide: None,
            pill_at: None,
            power_done_focus: cx.focus_handle(),
            more_menu_focus: cx.focus_handle(),
            more_selection: None,
            asking: None,
            _compose_subscription: None,
            _subscriptions: subscriptions,
        };
        let landing = this.landing.clone();
        this.list.update(cx, |list, _| list.landing = landing);
        this.refresh_counts(cx);
        this
    }

    fn mail_changed(&mut self, event: &MailEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A draft saved as it's written (every pause in the typing): only the drafts' list and
        // the counts show it. Search leaves drafts out, and a thread shows none.
        if let MailEvent::DraftChanged = event {
            if self.list.read(cx).shows_drafts() {
                self.list.update(cx, |list, cx| list.reload(cx));
            }
            self.refresh_counts(cx);
            return;
        }
        if let MailEvent::Sent { id, to, from } = event {
            self.show_toast(format!("Sent to {to}"), false, cx);
            match from.filter(|from| from.window == window.window_handle()) {
                // Its sheet folds up into an envelope that flies to the Sent tab.
                Some(from) => self.fly(*id, Some(from.bounds), Mailbox::Sent, window, cx),
                // Sent from another window: the Sent tab swallows it all the same.
                None if !cx.reduce_motion() && self.flight.is_none() => self.start_flight(
                    Flight {
                        from: page_middle(window),
                        to: Mailbox::Sent,
                        started: Instant::now(),
                        direction: Direction::Arrive,
                    },
                    cx,
                ),
                None => {}
            }
        }
        self.list.update(cx, |list, cx| list.reload(cx));
        self.refresh_counts(cx);
        if let Page::Email(view) = &self.page {
            let present = view.update(cx, |view, cx| view.reload(cx));
            if !present {
                self.show_list(window, cx);
            }
        }
    }

    fn refresh_counts(&mut self, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let count = |result: anyhow::Result<usize>| result.unwrap_or(0);
        // Only the inbox counts what's new (the news and spam can wait); Drafts' count shows in
        // the ⋮ menu.
        self.counts = HashMap::from([
            (Mailbox::Inbox, count(store.unseen_count(Mailbox::Inbox))),
            (Mailbox::Drafts, count(store.count(Mailbox::Drafts))),
        ]);
        cx.notify();
    }

    // MARK: Pages

    fn open_email(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        if let Ok(Some(EmailState {
            mailbox: Mailbox::Drafts,
            ..
        })) = store.email_state(id)
        {
            return self.write(ComposeKind::Draft(id), window, cx);
        }
        let Some(view) = EmailView::open(id, false, cx) else {
            return;
        };
        self.power = None;
        // It's marked read once it's been open a while (`EmailView::start_reading`).
        self.show_email_view(view, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
        debug_log(format_args!("opened email {id}"));
    }

    fn show_email_view(
        &mut self,
        view: Entity<EmailView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&view.focus_handle(cx), cx);
        let landing = self.landing.clone();
        view.update(cx, |view, _| view.set_landing(landing));
        self.page = Page::Email(view);
        self.open_menu = None;
        cx.notify();
    }

    fn show_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::List;
        self.power = None;
        self.open_menu = None;
        window.focus(&self.list.focus_handle(cx), cx);
        debug_log(format_args!("showed list"));
        cx.notify();
    }

    fn set_tab(&mut self, mailbox: Mailbox, window: &mut Window, cx: &mut Context<Self>) {
        // The pill slides over from where it is (the tabs show unless searching).
        if mailbox != self.tab
            && !self.searching
            && !cx.reduce_motion()
            && let Some(from) = self.pill_at
        {
            self.slide = Some(Slide::new(from));
        }
        self.tab = mailbox;
        self.searching = false;
        self.list.update(cx, |list, cx| {
            list.set_mode(ListMode::Mailbox(mailbox), cx);
            list.select_first(cx);
        });
        debug_log(format_args!("showed tab {}", mailbox.code()));
        self.show_list(window, cx);
    }

    fn show_settings(&mut self, _: &ShowSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.power = None;
        self.open_menu = None;
        let page = cx.new(|cx| SettingsPage::new(window, cx));
        window.focus(&page.focus_handle(cx), cx);
        self.page = Page::Settings(page);
        debug_log(format_args!("showed settings"));
        cx.notify();
    }

    /// The message an action is about: the one open, or the one selected in the list.
    fn target(&self, cx: &App) -> Option<i64> {
        match &self.page {
            Page::Email(view) => Some(view.read(cx).id()),
            Page::List => self.list.read(cx).selected(),
            Page::Settings(_) | Page::PowerDone { .. } | Page::Compose { .. } => None,
        }
    }

    // MARK: Actions on mail

    /// Does `action` to the message the page is about (moving its sender to News, once asked).
    fn act(&mut self, action: MailAction, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        let Some(id) = self.target(cx) else {
            return;
        };
        if action == MailAction::ToggleNews
            && let Some(sender) = mail::moving_to_news(cx.global::<Store>(), id)
        {
            return self.ask_news(id, sender, window, cx);
        }
        self.act_on(action, id, window, cx);
    }

    /// Moving `sender` to News files their mail there from now on: it asks first, over the page.
    /// Yes moves them (`act_on`, the message flying to News); no leaves everything as it was.
    fn ask_news(&mut self, id: i64, sender: Address, window: &mut Window, cx: &mut Context<Self>) {
        debug_log(format_args!(
            "asked about moving sender {} to news",
            sender.email
        ));
        let address = sender.email.clone();
        let asking = Asking::news(
            &sender,
            window,
            cx,
            move |this, answer, had_keyboard, window, cx| {
                this.asking = None;
                if had_keyboard {
                    this.focus_page(window, cx);
                }
                match answer {
                    Answer::Yes => this.act_on(MailAction::ToggleNews, id, window, cx),
                    Answer::No => {
                        debug_log(format_args!("cancelled moving sender {address} to news"))
                    }
                }
                cx.notify();
            },
        );
        self.asking = Some(asking);
        cx.notify();
    }

    /// Does `action` to message `id`: says so, flies it where it went, and goes on.
    fn act_on(&mut self, action: MailAction, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        // Powering through, M marks read and goes on: the message may be read already, after
        // a while open, and shouldn't turn unread.
        let action = if self.power.is_some() && action == MailAction::ToggleRead {
            MailAction::MarkRead
        } else {
            action
        };
        // Where it is now, before it goes: where it flies from.
        let from = self.bounds_of(id, cx);
        let result = mail::mail(cx).update(cx, |mail, cx| mail.perform(action, id, cx));
        let done = match result {
            Ok(Some(done)) => done,
            Ok(None) => {
                if action == MailAction::MarkRead {
                    self.power_next(window, cx);
                }
                return;
            }
            Err(error) => {
                self.show_toast(format!("Couldn't do that: {error:#}"), false, cx);
                return;
            }
        };
        self.show_toast(done.label.clone(), true, cx);
        if let Some(to) = done.to {
            self.fly(id, from, to, window, cx);
        }
        if self.power.is_some() {
            // Approving a sender doesn't deal with the message: it stays open.
            if action != MailAction::ApproveSender {
                self.power_next(window, cx);
            }
        } else if done.moved() && matches!(self.page, Page::Email(_)) {
            // It left the list it was opened from: back there, with the next one selected.
            self.show_list(window, cx);
        }
    }

    // MARK: Flights

    /// Where a message is on screen: its sheet, or its row.
    fn bounds_of(&self, id: i64, cx: &App) -> Option<Bounds<Pixels>> {
        match &self.page {
            Page::Email(view) if view.read(cx).id() == id => view.read(cx).visible_sheet_bounds(),
            _ => self.list.read(cx).row_bounds(id),
        }
    }

    /// Sends the message's envelope off to `to`, from where it was (or the middle of the page).
    fn fly(
        &mut self,
        id: i64,
        from: Option<Bounds<Pixels>>,
        to: Mailbox,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if cx.reduce_motion() {
            return;
        }
        let from = from.unwrap_or_else(|| page_middle(window));
        // A flight back still on lands at once.
        self.returning = None;
        self.landing.set(None);
        self.start_flight(
            Flight {
                from,
                to,
                started: Instant::now(),
                direction: Direction::Away,
            },
            cx,
        );
        debug_log(format_args!("flew email {id} to {}", to.code()));
    }

    /// After an undo: the envelope comes back out of `from`'s tab to the message, once it
    /// shows again (where, `render` finds out in the next frames).
    fn fly_back(&mut self, id: i64, from: Mailbox, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        self.flight = None;
        self.returning = Some(Returning {
            id,
            from,
            requested: Instant::now(),
        });
        self.landing.set(Some(id));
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
        let place = self
            .bounds_of(returning.id, cx)
            .or_else(|| (returning.requested.elapsed() > RETURN_WAIT).then(|| page_middle(window)));
        match place {
            Some(place) => {
                let to = returning.from;
                self.returning = None;
                self.start_flight(
                    Flight {
                        from: place,
                        to,
                        started: Instant::now(),
                        direction: Direction::Back,
                    },
                    cx,
                );
            }
            None => window.request_animation_frame(),
        }
    }

    /// What the flight to `mailbox` aims at: its tab if it's showing, else the ⋮ button.
    fn anchor_for(&self, mailbox: Mailbox) -> Anchor {
        let anchors = self.anchors.borrow();
        if anchors.contains_key(&Anchor::Tab(mailbox)) {
            Anchor::Tab(mailbox)
        } else {
            Anchor::More
        }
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
    /// message again.
    fn undo(&mut self, _: &text_field::Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        let done = match mail::mail(cx).update(cx, |mail, cx| mail.undo(cx)) {
            Ok(Some(done)) => done,
            Ok(None) => return,
            Err(error) => {
                self.show_toast(format!("Couldn't undo: {error:#}"), false, cx);
                return;
            }
        };
        self.show_toast(format!("Undone: {}", done.label), false, cx);
        let id = done.email_id;
        // It came back from another mailbox: its envelope flies back out of there.
        let came_back = done.to;
        if let Some(power) = &mut self.power
            && power.go_to(id)
        {
            self.show_power_email(window, cx);
            if let Some(from) = came_back {
                self.fly_back(id, from, cx);
            }
            return;
        }
        // Back in its list: select it there.
        self.list.update(cx, |list, cx| {
            list.reload(cx);
            list.select(id, cx);
        });
        // Only when the list shows (another message may be open meanwhile).
        if let Some(from) = came_back
            && matches!(self.page, Page::List)
        {
            self.fly_back(id, from, cx);
        }
    }

    fn copy_sender_address(
        &mut self,
        _: &CopySenderAddress,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.target(cx)
            && let Some(address) = mail::copy_sender_address(id, cx)
        {
            self.show_toast(format!("Copied {address}"), false, cx);
        }
    }

    fn open_in_new_window(&mut self, _: &OpenInNewWindow, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.target(cx) {
            self.open_in_window(id, cx);
        }
    }

    fn open_in_window(&mut self, id: i64, cx: &mut Context<Self>) {
        cx.defer(move |cx| email_window::open(id, cx));
    }

    // MARK: Writing

    /// Writing: a reply (or a draft of one) at the bottom of the thread it answers, open
    /// already or opened for it; anything else on a page of its own.
    pub fn write(&mut self, kind: ComposeKind, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        match answered(kind, cx.global::<Store>()) {
            Some(original) => self.reply_in_thread(original, kind, window, cx),
            None => self.show_compose_page(kind, window, cx),
        }
    }

    /// A reply at the bottom of the thread of `original`: the thread open, if it's there, or
    /// opened.
    fn reply_in_thread(
        &mut self,
        original: i64,
        kind: ComposeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = match &self.page {
            Page::Email(view) if view.read(cx).thread_ids().contains(&original) => {
                Some(view.clone())
            }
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
        if let Err(error) = view.update(cx, |view, cx| view.reply(kind, window, cx)) {
            self.show_toast(format!("Couldn't write that: {error:#}"), false, cx);
        }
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
            view.clone().update(cx, |view, cx| view.leave(window, cx));
        }
        let view = match ComposeView::open(kind, Place::Page, window, cx) {
            Ok(view) => view,
            Err(error) => {
                return self.show_toast(format!("Couldn't write that: {error:#}"), false, cx);
            }
        };
        self._compose_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &ComposeEvent, window, cx| match event {
                ComposeEvent::Sent { id } => this.sent_from_page(*id, window, cx),
                ComposeEvent::Closed | ComposeEvent::Discarded => {
                    this.close_compose_page(window, cx)
                }
            },
        ));
        let back = match std::mem::replace(&mut self.page, Page::List) {
            Page::Compose { back, .. } => back,
            page => Box::new(page),
        };
        self.page = Page::Compose { view, back };
        debug_log(format_args!("showed compose"));
        cx.notify();
    }

    /// Sent from its page: on to Sent, where it's first, and selected. Powering through, back
    /// to the message instead, to go on.
    fn sent_from_page(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.power.is_some() {
            return self.close_compose_page(window, cx);
        }
        self.page = Page::List;
        self.set_tab(Mailbox::Sent, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
    }

    /// Closed or discarded (or sent while powering through): back to the page there was before.
    fn close_compose_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Compose { back, .. } = std::mem::replace(&mut self.page, Page::List) else {
            return;
        };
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
            self.write(ComposeKind::Reply { id, all: false }, window, cx);
        }
    }

    fn reply_all(&mut self, _: &ReplyAll, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.target(cx) {
            self.write(ComposeKind::Reply { id, all: true }, window, cx);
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

    // MARK: Powering through

    /// P: the approved senders' new mail, oldest first, or the new senders' if there's none.
    fn power_through(&mut self, _: &PowerThrough, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        let power = PowerQueue::start(cx.global::<Store>()).unwrap_or_else(|error| {
            eprintln!("failed to read the new mail: {error:#}");
            None
        });
        let Some(power) = power else {
            self.show_toast("Nothing new to power through".to_string(), false, cx);
            return;
        };
        if self.tab != Mailbox::Inbox || self.searching {
            self.set_tab(Mailbox::Inbox, window, cx);
        }
        self.start_power(power, window, cx);
    }

    fn start_power(&mut self, power: PowerQueue, window: &mut Window, cx: &mut Context<Self>) {
        debug_log(format_args!(
            "power through {} emails ({:?})",
            power.progress().total,
            power.stage()
        ));
        self.power = Some(power);
        self.show_power_email(window, cx);
    }

    fn show_power_email(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(power) = &self.power else {
            return;
        };
        let (id, progress) = (power.current(), power.progress());
        let Some(view) = EmailView::open(id, false, cx) else {
            // Gone meanwhile: on to the next one.
            return self.power_next(window, cx);
        };
        view.update(cx, |view, cx| view.set_power(Some(progress), cx));
        self.show_email_view(view, window, cx);
        self.list.update(cx, |list, cx| list.select(id, cx));
        debug_log(format_args!(
            "power through: email {id} ({} of {})",
            progress.position, progress.total
        ));
    }

    /// On to the next message that's still new in the inbox, or done.
    fn power_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(power) = &mut self.power else {
            return;
        };
        match power.advance(cx.global::<Store>()) {
            Step::Moved => self.show_power_email(window, cx),
            Step::End | Step::Start => self.power_done(window, cx),
        }
    }

    /// The end of the approved senders' new mail: with new mail from new senders, a page that
    /// says so and asks whether to go on with it (powering through isn't over yet: ⌘Z there
    /// brings back the last message). The end of everything: back to the inbox, where ⌘Z
    /// brings the last message back to its list.
    fn power_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(power) = &self.power else {
            return;
        };
        let new_senders = match power.stage() {
            PowerStage::Approved => cx
                .global::<Store>()
                .new_in_inbox(false)
                .map_or(0, |queue| queue.len()),
            PowerStage::NewSenders => 0,
        };
        if new_senders == 0 {
            debug_log(format_args!("power through: done"));
            return self.show_list(window, cx);
        }
        debug_log(format_args!(
            "power through: done with approved senders, {new_senders} from new senders"
        ));
        self.page = Page::PowerDone { new_senders };
        self.open_menu = None;
        window.focus(&self.power_done_focus, cx);
        cx.notify();
    }

    /// Return on the page between the approved senders' new mail and the new senders': on with
    /// the new senders' (or back to the inbox, if it's gone meanwhile).
    fn continue_power_through(
        &mut self,
        _: &ContinuePowerThrough,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.page, Page::PowerDone { .. }) {
            return;
        }
        let power =
            PowerQueue::of(cx.global::<Store>(), PowerStage::NewSenders).unwrap_or_else(|error| {
                eprintln!("failed to read the new mail: {error:#}");
                None
            });
        let Some(power) = power else {
            debug_log(format_args!("power through: stopped"));
            return self.show_list(window, cx);
        };
        self.start_power(power, window, cx);
    }

    /// l while reading: the next thread. Powering through, the next new message that isn't in
    /// the thread open (skipping it, unread if it hasn't been open long); else the next message
    /// in the list that isn't.
    fn next_thread(&mut self, _: &NextThread, window: &mut Window, cx: &mut Context<Self>) {
        if self.power.is_some() {
            debug_log(format_args!("power through: skipped"));
            return self.power_skip(true, window, cx);
        }
        self.read_neighbor(true, window, cx);
    }

    /// h while reading: the thread before.
    fn previous_thread(&mut self, _: &PreviousThread, window: &mut Window, cx: &mut Context<Self>) {
        if self.power.is_some() {
            return self.power_skip(false, window, cx);
        }
        self.read_neighbor(false, window, cx);
    }

    /// The messages of the thread open.
    fn open_thread(&self, cx: &App) -> Vec<i64> {
        match &self.page {
            Page::Email(view) => view.read(cx).thread_ids(),
            _ => Vec::new(),
        }
    }

    /// Powering through, on to the next (or back to the previous) message of another thread:
    /// forward, a new one (or done); back, any.
    fn power_skip(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.open_thread(cx);
        let Some(power) = &mut self.power else {
            return;
        };
        match power.skip(&thread, forward, cx.global::<Store>()) {
            Step::Moved => self.show_power_email(window, cx),
            Step::End => self.power_done(window, cx),
            Step::Start => {}
        }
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

    // MARK: Tabs

    /// Tab, ⇧Tab: the next tab (or the one before), on to Drafts and Trash, and around.
    fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = Mailbox::ALL;
        let index = tabs.iter().position(|tab| *tab == self.tab).unwrap_or(0);
        let next = if forward {
            (index + 1) % tabs.len()
        } else {
            (index + tabs.len() - 1) % tabs.len()
        };
        self.set_tab(tabs[next], window, cx);
    }

    // MARK: Search, menus, going back

    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.power = None;
        self.page = Page::List;
        self.searching = true;
        let query = self.search.read(cx).text().to_string();
        self.list
            .update(cx, |list, cx| list.set_mode(ListMode::Search(query), cx));
        window.focus(&self.search.focus_handle(cx), cx);
        self.search
            .update(cx, |search, cx| search.select_all_text(window, cx));
        debug_log(format_args!("showed search"));
        cx.notify();
    }

    /// The × in the search: empties it (the list follows, as for any change), and the keyboard
    /// goes to it, for the next search.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::List;
        self.power = None;
        window.focus(&self.search.focus_handle(cx), cx);
        self.search
            .update(cx, |search, cx| search.clear(window, cx));
        debug_log(format_args!("cleared the search"));
        cx.notify();
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = false;
        let tab = self.tab;
        self.list
            .update(cx, |list, cx| list.set_mode(ListMode::Mailbox(tab), cx));
        self.show_list(window, cx);
    }

    /// Return or ↓ in the search: on to the results.
    fn focus_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.list.focus_handle(cx), cx);
        self.list.update(cx, |list, cx| list.select_first(cx));
        cx.notify();
    }

    /// Escape: closes a menu; else stops powering through, leaves a message or the settings
    /// for the list, or closes the search.
    fn dismiss(
        &mut self,
        _: &text_field::DismissMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_menu.take().is_some() {
            debug_log(format_args!("closed the menu"));
            self.focus_page(window, cx);
            cx.notify();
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
            Page::Email(_) | Page::Settings(_) | Page::PowerDone { .. } => {
                if self.power.is_some() {
                    debug_log(format_args!("power through: stopped"));
                }
                self.show_list(window, cx);
            }
            Page::List if self.searching => self.close_search(window, cx),
            Page::List => window.focus(&self.list.focus_handle(cx), cx),
        }
    }

    /// Gives the keyboard to what the page shows.
    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.page {
            Page::List if self.searching => window.focus(&self.search.focus_handle(cx), cx),
            Page::List => window.focus(&self.list.focus_handle(cx), cx),
            Page::Email(view) => window.focus(&view.focus_handle(cx), cx),
            Page::Settings(page) => window.focus(&page.focus_handle(cx), cx),
            Page::PowerDone { .. } => window.focus(&self.power_done_focus, cx),
            Page::Compose { view, .. } => {
                view.clone().update(cx, |view, cx| view.focus(window, cx))
            }
        }
    }

    /// A key no binding took: on a layout like Slovak, the number row types letters (+ ľ š …),
    /// so `1`…`8` and `⌘1`…`⌘8` are read here by position. Plain digits type in a text field.
    fn number_row(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A question over the page keeps the keys.
        if self.asking.is_some() {
            return;
        }
        let in_text_field = window
            .context_stack()
            .iter()
            .any(|context| context.contains("TextField"));
        if in_text_field && !event.keystroke.modifiers.platform {
            return;
        }
        let key_equivalents: Vec<(char, char)> = cx
            .keyboard_mapper()
            .get_key_equivalents()
            .into_iter()
            .flatten()
            .map(|(&us, &local)| (us, local))
            .collect();
        let Some(digit) = number_row_digit(&event.keystroke, key_equivalents) else {
            return;
        };
        // 0 is the ⋮ menu.
        if digit == 0 {
            cx.stop_propagation();
            return self.toggle_more_menu(&ToggleMoreMenu, window, cx);
        }
        let Some(mailbox) = Mailbox::ALL.get(digit as usize - 1).copied() else {
            return;
        };
        cx.stop_propagation();
        self.set_tab(mailbox, window, cx);
    }

    fn toggle_help(&mut self, _: &ToggleHelp, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_menu(ToolbarMenu::Help, window, cx);
    }

    /// Opens a toolbar menu, or closes it if it's open. The ⋮ menu takes the keyboard while it's
    /// open; closed, the page has it again.
    fn toggle_menu(&mut self, menu: ToolbarMenu, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = (self.open_menu != Some(menu)).then_some(menu);
        self.more_selection = None;
        if self.open_menu == Some(ToolbarMenu::More) {
            debug_log(format_args!("opened the more menu"));
            window.focus(&self.more_menu_focus, cx);
        } else {
            self.focus_page(window, cx);
        }
        cx.notify();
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
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.open_menu.take() {
            self.closed_menu = Some((menu, event.position));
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
        debug_log(format_args!("appearance: {}", mode.code()));
        cx.notify();
    }

    fn show_toast(&mut self, message: String, undo: bool, cx: &mut Context<Self>) {
        self.toast_epoch += 1;
        let epoch = self.toast_epoch;
        self.toast = Some(Toast {
            message: message.into(),
            undo,
            epoch,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_DURATION).await;
            this.update(cx, |this, cx| {
                if this
                    .toast
                    .as_ref()
                    .is_some_and(|toast| toast.epoch == epoch)
                {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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
        let back_label: Option<SharedString> = match (&self.page, self.searching) {
            (Page::List, _) => None,
            (_, true) => Some("Search".into()),
            (_, false) => Some(self.tab.name().into()),
        };
        let leading = back_label.map(|label| {
            ui::back_button(label, &theme).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.go_back(&GoBack, window, cx)),
            )
        });
        let center = if self.searching {
            self.slide = None;
            self.pill_at = None;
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
        // The ⋮ button swallows what flies to Trash.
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
                18. * more_scale.unwrap_or(1.),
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
            .text_size(px(14.))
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

    /// The mailboxes as tabs, the open one in a pill, with their counts. Drafts and Trash have no
    /// tabs (they're in the ⋮ menu), but while one is open, a tab for it shows at the end. After
    /// another tab is picked, the pill slides over to it (`tab_pill`), drawn under the row from
    /// where the tabs were in the last frame (`drawn`); otherwise the open tab draws its own.
    fn render_tabs(
        &mut self,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        drawn: &Anchors,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let extra = (!Mailbox::TABS.contains(&self.tab)).then_some(self.tab);
        // Where a tab was, in the row.
        let row = drawn.get(&Anchor::Tabs).copied();
        let in_row = |mailbox: Mailbox| {
            drawn
                .get(&Anchor::Tab(mailbox))
                .zip(row)
                .map(|(tab, row)| Bounds::new(tab.origin - row.origin, tab.size))
        };
        let target = in_row(self.tab);
        let now = Instant::now();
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
        let open = self.tab;
        // How dark a tab's text is: as much as the pill is under it.
        let cover = |mailbox: Mailbox| match sliding {
            Some(pill) => in_row(mailbox).map_or(0., |tab| tab_pill::coverage(pill, tab)),
            None if mailbox == open => 1.,
            None => 0.,
        };
        let tab = |mailbox: Mailbox, cx: &mut Context<Self>| {
            let scale = gulp
                .filter(|(anchor, ..)| *anchor == Anchor::Tab(mailbox))
                .map(|(_, scale, bounds)| (scale, bounds));
            let own_pill = sliding.is_none() && mailbox == open;
            self.render_tab(mailbox, scale, cover(mailbox), own_pill, theme, cx)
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
            }))
            .children(Mailbox::TABS.map(|mailbox| tab(mailbox, cx)))
            .children(extra.map(|mailbox| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .mx(px(4.))
                            .w(px(1.))
                            .h(px(18.))
                            .bg(theme.toolbar_text.opacity(0.3)),
                    )
                    .child(tab(mailbox, cx))
            }))
            .into_any_element()
    }

    /// One tab: the mailbox's name and count. Its text is dark as far as the pill is under it
    /// (`cover`); the open tab draws the pill itself (`own_pill`) unless it's sliding. While it
    /// swallows a flight it's drawn bigger (`scale`), in a box the size it was, so the tabs beside
    /// it don't move.
    fn render_tab(
        &self,
        mailbox: Mailbox,
        scale: Option<(f32, Bounds<Pixels>)>,
        cover: f32,
        own_pill: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.counts.get(&mailbox).copied().unwrap_or(0);
        // Off the pill, on the frame's blue; on it, the pill's colors.
        let on_pill = |off: gpui::Hsla, on: gpui::Hsla| off.blend(on.opacity(cover));
        let text = on_pill(theme.toolbar_text, theme.tab_pill_text);
        let s = scale.map_or(1., |(scale, _)| scale);
        let pill = ui::nav_button(format!("tab-{}", mailbox.code()))
            .flex_none()
            .h(px(30. * s))
            .px(px(12. * s))
            .gap(px(6. * s))
            .rounded_full()
            .when(own_pill, |this| this.bg(theme.tab_pill))
            .text_color(text)
            .text_size(px(14. * s))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(mailbox.name())
            .when(count > 0, |this| {
                this.child(
                    div()
                        .min_w(px(18. * s))
                        .h(px(18. * s))
                        .px(px(5. * s))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11. * s))
                        .font_weight(gpui::FontWeight::BOLD)
                        .bg(on_pill(theme.toolbar_text, theme.tab_pill_text))
                        .text_color(on_pill(theme.toolbar, theme.tab_pill))
                        .child(count.to_string()),
                )
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.set_tab(mailbox, window, cx)
            }));
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when_some(scale, |this, (_, bounds)| {
                this.w(bounds.size.width).h(bounds.size.height)
            })
            .child(self.record_anchor(Anchor::Tab(mailbox)))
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
            .h(px(36.))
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
            .child(icon("icons/search.svg", 16., theme.toolbar_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .line_height(px(20.))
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

    /// The page between the approved senders' new mail and the new senders': done with the
    /// approved senders, and how many new messages there are from new senders, to go on with
    /// (Return) or not (Escape).
    fn render_power_done(
        &self,
        new_senders: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let headline = "Done with your approved senders";
        let detail = if new_senders == 1 {
            "1 new message is from a new sender. Go on with it?".to_string()
        } else {
            format!("{new_senders} new messages are from new senders. Go on with them?")
        };
        let button = |id: &'static str, label: &'static str, key: &'static str| {
            ui::side_button(id, label, key, true, theme)
        };
        let buttons = [
            button("continue", "Go on with new senders", "↩").on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    this.continue_power_through(&ContinuePowerThrough, window, cx)
                },
            )),
            button("stop", "Back to the inbox", "Esc").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.go_back(&GoBack, window, cx)),
            ),
        ];
        div()
            .id("power-done")
            .key_context("PowerDone")
            .track_focus(&self.power_done_focus)
            .on_action(cx.listener(Self::continue_power_through))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .pb(px(80.))
            .font_family(theme::SANS)
            .child(
                div()
                    .w(px(640.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_center()
                            .text_size(px(30.))
                            .line_height(px(38.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme.text)
                            .child(headline),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_size(px(18.))
                            .line_height(px(26.))
                            .text_color(theme.secondary_text)
                            .child(detail),
                    )
                    .child(
                        div()
                            .mt(px(22.))
                            .w(px(280.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(buttons),
                    ),
            )
            .into_any_element()
    }

    /// Powering through a message: a strip of yellow glass along the bottom of the window, how
    /// far through it is on it. The keys are beside the sheet, on its buttons.
    fn render_power_strip(&self, theme: &Theme) -> Option<AnyElement> {
        if !matches!(self.page, Page::Email(_)) {
            return None;
        }
        let progress = self.power.as_ref()?.progress();
        let title = if progress.new_senders {
            "Powering through new senders"
        } else {
            "Powering through"
        };
        Some(
            div()
                .id("power-strip")
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(POWER_STRIP_HEIGHT))
                // What's under it scrolls on under the glass; clicks stop at it.
                .block_mouse_except_scroll()
                .bg(theme::power_strip(theme))
                .border_t_1()
                .border_color(theme.power_strip_edge)
                .shadow(theme::power_strip_shadow(theme))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .text_size(px(15.))
                .text_color(theme.power_strip_text)
                .child(icon("icons/zap.svg", 17., theme.power_strip_icon))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(div().opacity(0.6).child("·"))
                .child(format!("{} of {}", progress.position, progress.total))
                .into_any_element(),
        )
    }

    fn render_toast(&self, theme: &Theme) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        // Above the power through strip, if it's there.
        let bottom = if self.power.is_some() && matches!(self.page, Page::Email(_)) {
            POWER_STRIP_HEIGHT + 16.
        } else {
            24.
        };
        Some(
            div()
                .absolute()
                .bottom(px(bottom))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("toast")
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(9.))
                        .rounded_full()
                        .bg(theme.text)
                        .text_color(theme.background)
                        .shadow_lg()
                        .text_size(px(13.))
                        // "Copied jana@example.sk": the address in the monospaced font.
                        .child(ui::text_with_addresses(
                            toast.message.clone(),
                            theme.background,
                            gpui::FontWeight::NORMAL,
                        ))
                        .when(toast.undo, |this| {
                            this.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .opacity(0.75)
                                    .child(icon("icons/undo-2.svg", 13., theme.background))
                                    .child("⌘Z"),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        // A flight on: where the envelope is, and how big the tab swallowing it is, from where
        // the tabs were last drawn.
        self.resolve_return(window, cx);
        let now = Instant::now();
        let mut flight_frame = None;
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
            flight_frame = flight.frame(to, now);
            gulp = flight
                .gulp(now)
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
        // Drawing the toolbar records where everything is again.
        let drawn = std::mem::take(&mut *self.anchors.borrow_mut());
        let content: AnyElement = match &self.page {
            Page::List => self.list.clone().into_any_element(),
            Page::Email(view) => view.clone().into_any_element(),
            Page::Settings(page) => page.clone().into_any_element(),
            Page::PowerDone { new_senders } => self.render_power_done(*new_senders, &theme, cx),
            Page::Compose { view, .. } => view.clone().into_any_element(),
        };
        let can_undo = mail::mail(cx).read(cx).can_undo();
        let on_mail = !matches!(self.page, Page::Settings(_) | Page::Compose { .. });
        div()
            .key_context("Mail MainWindow")
            .on_key_down(cx.listener(Self::number_row))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::toggle_help))
            .on_action(cx.listener(Self::show_settings))
            .on_action(cx.listener(Self::new_message))
            .on_action(cx.listener(Self::toggle_more_menu))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousTab, window, cx| this.step_tab(false, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ShowInbox, window, cx| {
                this.set_tab(Mailbox::Inbox, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ShowNews, window, cx| {
                    this.set_tab(Mailbox::News, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ShowSent, window, cx| {
                    this.set_tab(Mailbox::Sent, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ShowDrafts, window, cx| {
                this.set_tab(Mailbox::Drafts, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowArchive, window, cx| {
                this.set_tab(Mailbox::Archive, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ShowSpam, window, cx| {
                    this.set_tab(Mailbox::Junk, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ShowTrash, window, cx| {
                this.set_tab(Mailbox::Trash, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowBlocked, window, cx| {
                this.set_tab(Mailbox::Blocked, window, cx)
            }))
            .when(on_mail, |this| {
                on_mail_actions(this, cx, Self::act)
                    .on_action(cx.listener(Self::copy_sender_address))
                    .on_action(cx.listener(Self::open_in_new_window))
                    .on_action(cx.listener(Self::reply))
                    .on_action(cx.listener(Self::reply_all))
                    .on_action(cx.listener(Self::forward))
                    .on_action(cx.listener(Self::power_through))
                    .on_action(cx.listener(Self::next_thread))
                    .on_action(cx.listener(Self::previous_thread))
            })
            // Only with something to undo, so Edit → Undo is greyed out otherwise.
            .when(can_undo && on_mail, |this| {
                this.on_action(cx.listener(Self::undo))
            })
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // The toolbar's blue runs down the sides, and the page lies on it.
            .bg(theme::frame(&theme))
            .text_color(theme.text)
            .child(self.render_toolbar(gulp, &drawn, window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(px(ui::PAGE_INSET))
                    .rounded_t(px(ui::PAGE_RADIUS))
                    .overflow_hidden()
                    .bg(theme.background)
                    .child(content)
                    .children(self.render_power_strip(&theme))
                    // Over a list's lifted sheet's shadow (`ui::on_top`), as the envelope is.
                    .children(
                        self.render_toast(&theme)
                            .map(|toast| deferred(toast).priority(ui::layer::MENUS)),
                    )
                    .children(self.asking.as_ref().map(Asking::render)),
            )
            .children(
                flight_frame.map(|frame| {
                    deferred(flight::render(frame, &theme)).priority(ui::layer::MENUS)
                }),
            )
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
        let draft = |in_reply_to: Option<i64>| Draft {
            to: "jana.novakova@zoznam.sk".into(),
            cc: String::new(),
            subject: "Re: Večera v sobotu?".into(),
            body: "Prídeme.".into(),
            language: Language::Slovak,
            in_reply_to,
        };
        let reply = store
            .save_draft(None, &draft(Some(dinner)), Utc::now())
            .unwrap();
        let new = store.save_draft(None, &draft(None), Utc::now()).unwrap();

        let all = false;
        assert_eq!(
            answered(ComposeKind::Reply { id: dinner, all }, &store),
            Some(dinner)
        );
        // A draft of a reply goes on under the message it answers; another draft on a page.
        assert_eq!(answered(ComposeKind::Draft(reply), &store), Some(dinner));
        assert_eq!(answered(ComposeKind::Draft(new), &store), None);
        assert_eq!(answered(ComposeKind::New, &store), None);
        assert_eq!(answered(ComposeKind::Forward(dinner), &store), None);
        // What it answered is gone: on a page.
        store.delete_draft(reply).unwrap();
        let orphan = store
            .save_draft(None, &draft(Some(i64::MAX)), Utc::now())
            .unwrap();
        assert_eq!(answered(ComposeKind::Draft(orphan), &store), None);
    }
}

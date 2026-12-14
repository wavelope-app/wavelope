//! The drawers along the bottom of a tab's pages, over the mail (`references/inbox-mist.html`,
//! "Mist"). The Inbox's: the archive (white), Sort through (the inbox, yellow) and Get back to
//! (red), each with its name, as their keys are along the keyboard (`a`, `s`, `d`); then Spam,
//! Blocked and the Trash, as white as the archive, each with only an icon (a shield, a ban, a bin)
//! and its key. All of them are as far apart, the archive as wide as those three together
//! (balancing them at the other end of the row), Sort through and Get back to sharing the rest.
//! Writings': Sent and Drafts, white as the archive, sharing the row, each with the keys that
//! open it from anywhere (⌥S and ⌥D: none moves mail into them). News's, as the Inbox's first
//! three: its archive (white), the latest news (yellow) and Read later (red), sharing the row,
//! each with the keys that open it from anywhere (⇧⌥A, ⇧⌥S, ⇧⌥D; on a newsletter, `a`, `s` and
//! `d` move it into them, as into the Inbox's). They're over every page of their tab's with mail,
//! so a message goes into one from there (`references/drawers-empty.html`): the drawers' lists,
//! search results (the Inbox's), and a message's page from any of them; Writings' over a message
//! being written on a page of its own; not while a reply's being written at the bottom of a
//! thread. Contacts' are its groups, Approved, New senders and Blocked, white too, sharing the
//! row, each with the keys that open it from anywhere (⌘⇧A, ⌘⇧S, ⌘⇧D), then Spammers, as Spam's
//! is, a shield and its keys (⌘⇧X), as wide as they need: over the index and a contact's page. A message opened from a contact's page has its thread's tab's drawers instead
//! (the Inbox's, or News's for a newsletter), as a message opened from that tab would.
//!
//! They're level, in their full color, a little shadow under each ("Level"), but on a drawer's
//! list, where that drawer is pulled out: taller, a shadow under it on the page; and on a
//! message's page, where the drawer it's in is (a thread's newest message in one:
//! `EmailView::drawer`), wherever it was opened from (under Writings, Sent, where it was opened
//! from; in Contacts, the group the index shows, or the contact's on their page). The others stay
//! as they are anywhere else, nothing darkened. On each, its name, how many it holds (Sort
//! through's and Get back to's, the latest news' and Read later's, read or not, and New
//! senders', a check when they're empty; Drafts', Approved's and Blocked's, 0 too; Spammers'
//! nothing, as Spam's:
//! `Drawer::tally`, `drawer CODE holds N` as one changes), and on its right, in keycaps as wide
//! on every one: on the Inbox's, the key that moves the selected message into it; on Writings',
//! News's and Contacts', the keys that open it, ⌘, ⇧ and ⌥ each its icon (`Keys`). A click opens
//! it (Tab and ⇧Tab go from one to the next too). Empty, Sort through and Get back to (and the
//! latest news, Read later and New senders, yellow as Sort through) are white (the page's own
//! color in the dark), a hairline round them, and only their check is green
//! (`references/drawers-empty.html`, Empty); the archives, Spam, Blocked and the Trash, Sent,
//! Drafts, Approved and Blocked look like that always.
//!
//! They stand in a mist, the page's own color thickening from nothing at its top: the list fades
//! into it as it scrolls under them, and stops there for the mouse but for scrolling.
//!
//! A message moved into a drawer the page doesn't show (from News or Writings, into one of the
//! inbox's; from the inbox, into News's) has it come up for it (`Visit`): the page's drawers sink
//! out of sight first, and it rises alone, at its place in its own row, its mist with it where
//! there was none. It takes the envelope in, stays up `VISIT_STAY` after, and sinks; then the
//! page's drawers rise back. Undone, the drawer the message comes back out of comes up the same
//! way first.

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, MouseButton, Pixels, Window, canvas,
    div, linear_color_stop, linear_gradient, point, prelude::*, px,
};

use std::cell::Cell;
use std::time::{Duration, Instant};

use super::{Anchor, Page, Root};
use crate::debug_log;
use crate::flight::{self, ease_in_out, ease_out};
use crate::format;
use crate::layout;
use crate::navigation::{Drawer, Tab, Tally};
use crate::store::{Contact, ContactStatus, Mailbox};
use crate::theme::{Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// The row of drawers: as tall as the open one, this far in from the page's sides and up from its
/// bottom, this far apart.
const ROW_HEIGHT: f32 = 45.;
const SIDE: f32 = 14.;
const BOTTOM: f32 = 10.;
const GAP: f32 = 8.;
/// How much lower (and shorter) a drawer level is than one pulled out.
const LEVEL: f32 = 5.;
/// How far up from the page's bottom edge the drawers' row reaches (the one pulled out).
pub(super) const ROW_TOP: f32 = BOTTOM + ROW_HEIGHT;
/// How much a drawer swallowing an envelope comes out, at most (`flight::gulp_scale`'s growth,
/// 0.26 at most, times this): about as far as from level to pulled out.
const GULP_PULL: f32 = 20.;
/// The mist is clear at its top, and as thick as it gets from this far down it on.
const MIST_THICK_FROM: f32 = 0.6;
const MIST_THICKNESS: f32 = 0.94;
/// In a drawer: its edge, the room inside it on the left (before its name, or its icon) and on the
/// right, between what's in it, and its icon.
const EDGE: f32 = 1.;
const NAME_LEFT: f32 = 17.;
const ICON_LEFT: f32 = 13.;
const RIGHT: f32 = 8.;
const INSIDE_GAP: f32 = 9.;
const ICON: f32 = 18.;
/// A keycap, in the interface's scale: square, as wide on every drawer, with room for the widest
/// key (⌫).
const KEYCAP_WIDTH: f32 = 22.;

/// How wide a drawer with only an icon is (`Drawer::named`): its icon and its `caps` keycaps
/// (Spam's, Blocked's and the Trash's one, Contacts' Spammers' three), and the room around them.
fn icon_drawer_width(caps: usize) -> f32 {
    let caps = caps as f32;
    let keys = caps * KEYCAP_WIDTH * UI_SCALE + (caps - 1.).max(0.) * KEYCAP_GAP;
    2. * EDGE + ICON_LEFT + ICON + INSIDE_GAP + keys + RIGHT
}

/// How wide the archive's drawer is: as the ones with an icon together, from Spam's left side to
/// the Trash's right, so it balances them at the other end of the row.
fn archive_width() -> f32 {
    let icons = Mailbox::DRAWERS
        .iter()
        .filter(|mailbox| !mailbox.named_drawer())
        .count() as f32;
    icons * icon_drawer_width(1) + (icons - 1.) * GAP
}

/// The keys on a drawer, each in a keycap of its own: ⌘, ⇧ and ⌥ (each its icon), then its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keys {
    command: bool,
    shift: bool,
    option: bool,
    key: &'static str,
}

impl Keys {
    fn plain(key: &'static str) -> Self {
        Keys {
            command: false,
            shift: false,
            option: false,
            key,
        }
    }

    /// The keycaps' icons and letters, left to right: `None` a letter, `Some` an icon and its
    /// size, as tall as the letter looks (⇧'s arrow fills less of its square than ⌘ and ⌥ do).
    fn caps(self) -> impl Iterator<Item = (Option<(&'static str, f32)>, &'static str)> {
        let command = (self.command).then_some((Some(("icons/command.svg", 12.)), "⌘"));
        let shift = (self.shift).then_some((Some(("icons/arrow-big-up.svg", 15.)), "⇧"));
        let option = (self.option).then_some((Some(("icons/option.svg", 12.)), "⌥"));
        (command.into_iter().chain(shift).chain(option)).chain([(None, self.key)])
    }
}

/// The keys on a drawer (`Keys`). The Inbox's: the key that moves a message into it, left to
/// right on the keyboard as they are along the page (with ⇧, it opens the drawer: `keys.rs`).
/// Writings', News's and Contacts': the keys that open it from anywhere, ⌥ and ⇧⌥ with Writings'
/// `s` and `d`, News's `a`, `s` and `d` (which, plain, move a newsletter into them, as into the
/// Inbox's), ⌘⇧ with Contacts' `a`, `s`, `d` and `x` (Spammers, as Spam's `x`).
fn keys(drawer: Drawer) -> Keys {
    let open = |command, shift, option, key| Keys {
        command,
        shift,
        option,
        key,
    };
    let mailbox = match drawer {
        Drawer::Mail(mailbox) => mailbox,
        Drawer::Contacts(ContactStatus::Known) => return open(true, true, false, "A"),
        Drawer::Contacts(ContactStatus::New) => return open(true, true, false, "S"),
        Drawer::Contacts(ContactStatus::Blocked) => return open(true, true, false, "D"),
        Drawer::Contacts(ContactStatus::Spammer) => return open(true, true, false, "X"),
    };
    match mailbox {
        Mailbox::Archive => Keys::plain("A"),
        Mailbox::Inbox => Keys::plain("S"),
        Mailbox::Later => Keys::plain("D"),
        Mailbox::Junk => Keys::plain("X"),
        Mailbox::Blocked => Keys::plain("E"),
        Mailbox::Trash => Keys::plain("⌫"),
        Mailbox::Sent => open(false, false, true, "S"),
        Mailbox::Drafts => open(false, false, true, "D"),
        Mailbox::NewsArchive => open(false, true, true, "A"),
        Mailbox::News => open(false, true, true, "S"),
        Mailbox::ReadLater => open(false, true, true, "D"),
    }
}

/// Between one keycap and the next of a drawer's keys.
const KEYCAP_GAP: f32 = 3.;

/// A drawer's place in its row: the archive as wide as the icons' drawers together (Spam's,
/// Blocked's, the Trash's, each its own width), a drawer with only an icon as wide as it and its
/// keys (Contacts' Spammers), the others sharing what's left.
fn place<E: Styled>(this: E, drawer: Drawer) -> E {
    match drawer {
        Drawer::Mail(Mailbox::Archive) => this.flex_none().w(px(archive_width())),
        drawer if !drawer.named() => {
            let caps = keys(drawer).caps().count();
            this.flex_none().w(px(icon_drawer_width(caps)))
        }
        _ => this.flex_1().min_w_0(),
    }
}

/// What's on a drawer in place of its name (`Drawer::named`): Spam's shield (and Contacts'
/// Spammers'), Blocked's ban, the Trash's bin.
fn drawer_icon(drawer: Drawer) -> &'static str {
    match drawer {
        Drawer::Mail(Mailbox::Junk) | Drawer::Contacts(_) => "icons/shield-alert.svg",
        Drawer::Mail(Mailbox::Blocked) => "icons/ban.svg",
        Drawer::Mail(_) => "icons/trash-2.svg",
    }
}

/// A row of drawers sinking out of sight, and rising back, in ms; and a drawer come up for a
/// flight stays up this long after it.
const SINK: f32 = 200.;
const RISE: f32 = 260.;
pub(super) const VISIT_STAY: Duration = Duration::from_secs(3);
/// How far down a row of drawers goes to be out of sight, its shadows too.
const SUNK: f32 = ROW_TOP + 16.;

/// A drawer the page doesn't show, come up for a flight to it (or out of it, undone): the page's
/// drawers sink, it rises alone, and once the flight's over it stays `VISIT_STAY`, sinks, and they
/// rise back. All of it on one clock, from `started`. It's its section's: another tab, or a page
/// with other drawers, and it's gone at once, theirs in their place.
pub(super) struct Visit {
    pub(super) drawer: Mailbox,
    started: Instant,
    /// The tab open as it came up, and the drawers the page showed (`Root::drawers_shown`).
    section: (Tab, Option<Tab>),
    /// The previous drawer and its position when another move interrupted it.
    previous: Option<(Mailbox, f32)>,
    /// How far down the page's drawers already were at the start of this visit.
    home_start: f32,
    /// When the flight it came up for was over (another one, and it's on again).
    flown: Option<Instant>,
    /// It's said it's going back down (`drawer CODE went back down`).
    leaving: bool,
    /// A timer's on to draw it as it starts down, after its stay.
    woken: bool,
}

impl Visit {
    fn new(drawer: Mailbox, section: (Tab, Option<Tab>), now: Instant) -> Self {
        debug_log(format_args!("drawer {} came up", drawer.code()));
        Self {
            drawer,
            started: now,
            section,
            previous: None,
            home_start: 0.,
            flown: None,
            leaving: false,
            woken: false,
        }
    }

    fn replacing(mut self, previous: &Self) -> Self {
        let (drawer, sunk) = previous.visible(self.started);
        if sunk < 1. {
            self.previous = Some((drawer, sunk));
            debug_log(format_args!("drawer {} went back down", drawer.code()));
        }
        self.home_start = previous.home_sunk(self.started);
        self
    }

    fn lead(&self) -> f32 {
        if self.section.1.is_some() || self.previous.is_some() {
            SINK
        } else {
            0.
        }
    }

    /// The outgoing drawer finishes sinking before its replacement rises in another slot.
    fn visible(&self, now: Instant) -> (Mailbox, f32) {
        let elapsed = flight::elapsed(self.started, now);
        if let Some((drawer, sunk)) = self.previous
            && elapsed < SINK
        {
            return (drawer, sunk + (1. - sunk) * ease_in_out(elapsed / SINK));
        }
        (self.drawer, self.sunk(now))
    }

    /// When it's up, after the previous drawers have sunk and this one has risen.
    pub(super) fn up_at(&self) -> Instant {
        self.started + Duration::from_millis((self.lead() + RISE) as u64)
    }

    /// When it starts back down: `VISIT_STAY` after the flight's over.
    fn leaves_at(&self) -> Option<Instant> {
        self.flown.map(|flown| flown + VISIT_STAY)
    }

    /// How far down it is at `now`: 1 out of sight, 0 up.
    pub(super) fn sunk(&self, now: Instant) -> f32 {
        let lead = self.lead();
        let rising = 1. - ease_out((flight::elapsed(self.started, now) - lead) / RISE);
        let sinking = self
            .leaves_at()
            .map_or(0., |at| ease_in_out(flight::elapsed(at, now) / SINK));
        rising.max(sinking)
    }

    /// How far down the page's drawers are at `now`: they sink as it comes up, and rise back once
    /// it's gone.
    pub(super) fn home_sunk(&self, now: Instant) -> f32 {
        let down = ease_in_out(flight::elapsed(self.started, now) / SINK);
        let back = self
            .leaves_at()
            .map_or(0., |at| ease_out((flight::elapsed(at, now) - SINK) / RISE));
        (self.home_start + (1. - self.home_start) * down) * (1. - back)
    }

    fn is_over(&self, now: Instant) -> bool {
        self.leaves_at()
            .is_some_and(|at| flight::elapsed(at, now) >= SINK + RISE)
    }

    /// Up and waiting for its stay to end: nothing moves.
    fn still(&self, now: Instant) -> bool {
        now >= self.up_at() && self.leaves_at().is_none_or(|at| now < at)
    }
}

/// How a drawer sits: pulled out (the page is its list, or a message in it), or level (the page
/// is anything else).
#[derive(Clone, Copy, PartialEq)]
enum Sit {
    Out,
    Level,
}

thread_local! {
    /// The drawer pulled out (or none) as last logged.
    static LOGGED_OUT: Cell<Option<Option<Drawer>>> = const { Cell::new(None) };
}

/// `drawer CODE pulled out`, or `no drawer pulled out` (none showing, too), when that changes.
pub(super) fn log_pulled_out(out: Option<Drawer>) {
    if LOGGED_OUT.replace(Some(out)) == Some(out) {
        return;
    }
    match out {
        Some(drawer) => debug_log(format_args!("drawer {} pulled out", drawer.code())),
        None => debug_log(format_args!("no drawer pulled out")),
    }
}

impl Root {
    /// The tab whose drawers are over a list or a message's page here: the Inbox's over the
    /// search's; Contacts' over a contact's page, and over a message opened from it its thread's
    /// tab's (`contact_message_tab`); else the tab it's under.
    pub(super) fn drawers_over_mail(&self, cx: &App) -> Option<Tab> {
        let tab = if let Some(tab) = self.contact_message_tab(cx) {
            tab
        } else if self.in_contacts {
            Tab::Contacts
        } else if self.searching {
            Tab::Inbox
        } else {
            Tab::of(self.tab)
        };
        (!tab.drawer_row().is_empty()).then_some(tab)
    }

    /// The tab whose drawers show along the bottom of the page: over every list and every
    /// message (`drawers_over_mail`), Writings' over a message being written on a page of its
    /// own, Contacts' over its index (its search too); but not while a reply's being written at
    /// the bottom of a thread: the keys go to the reply then, not the mail.
    pub(super) fn drawers_shown(&self, cx: &App) -> Option<Tab> {
        match &self.page {
            Page::List => self.drawers_over_mail(cx),
            Page::Email(view) if view.read(cx).writing_reply() => None,
            Page::Email(_) => self.drawers_over_mail(cx),
            Page::Compose { .. } => Some(Tab::Writings),
            Page::Contacts => Some(Tab::Contacts),
            Page::Settings(_) | Page::EditContact { .. } => None,
        }
    }

    pub(super) fn shows_drawers(&self, cx: &App) -> bool {
        self.drawers_shown(cx).is_some()
    }

    /// The drawer pulled out among `tab`'s: a drawer's list open, it; a message's page, the
    /// drawer its thread is in, or else the list it was opened from (Sent; not a contact's page).
    /// In Contacts, the group the index shows (not its search), or on a contact's page, theirs.
    /// The others, and anywhere else all of them, are level.
    pub(super) fn pulled_out(&self, tab: Tab, cx: &App) -> Option<Drawer> {
        if tab == Tab::Contacts {
            let group = match &self.page {
                Page::Contacts if !self.searching => Some(self.contacts.read(cx).group()),
                Page::List => self.list.read(cx).contact().map(Contact::status),
                _ => None,
            };
            return group.map(Drawer::Contacts);
        }
        let drawers = tab.drawers();
        let opened_from = (!self.searching && !self.in_contacts).then_some(self.tab);
        let out = match &self.page {
            Page::List => opened_from,
            Page::Email(view) => (view.read(cx).drawer())
                .filter(|drawer| drawers.contains(drawer))
                .or(opened_from),
            Page::Settings(_)
            | Page::Compose { .. }
            | Page::Contacts
            | Page::EditContact { .. } => None,
        };
        out.filter(|drawer| drawers.contains(drawer))
            .map(Drawer::Mail)
    }

    /// Each frame: a flight just begun to a drawer the page doesn't show (or one about to come
    /// back out of it, undone: `decide_visit`, as the page is in its first frame, gone on from
    /// what was sorted, or back from writing) has it come up (`Visit`); another page after that
    /// brings none. Once the flight's over, it goes back down after its stay. Another section
    /// shown (a tab, or a page with other drawers), it's gone at once, theirs in their place.
    pub(super) fn keep_visit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = crate::now(cx);
        let home = self.drawers_shown(cx);
        let section = (self.open_tab(cx), home);
        if let Some(visit) = &self.visit
            && visit.section != section
        {
            debug_log(format_args!("drawer {} gone", visit.drawer.code()));
            self.visit = None;
        }
        // Contacts' drawers show wherever a contact moves.
        let mailbox_of = |drawer: Drawer| match drawer {
            Drawer::Mail(mailbox) => Some(mailbox),
            Drawer::Contacts(_) => None,
        };
        let for_drawer = (self
            .flight
            .as_ref()
            .and_then(|flight| mailbox_of(flight.to)))
        .or(self.returning.as_ref().map(|returning| returning.from))
        .filter(|mailbox| Tab::of(*mailbox).drawers().contains(mailbox));
        let at_home = |mailbox: Mailbox| home.is_some_and(|tab| tab.drawers().contains(&mailbox));
        let wanted = for_drawer.filter(|mailbox| !at_home(*mailbox));
        let up_for = |visit: &Visit, mailbox| visit.drawer == mailbox && !visit.leaving;
        if std::mem::take(&mut self.decide_visit)
            && let Some(mailbox) = wanted
            && !self
                .visit
                .as_ref()
                .is_some_and(|visit| up_for(visit, mailbox))
        {
            let mut next = Visit::new(mailbox, section, now);
            if let Some(previous) = &self.visit {
                next = next.replacing(previous);
            }
            self.visit = Some(next);
        }
        if let Some(visit) = &mut self.visit {
            if wanted.is_some_and(|mailbox| up_for(visit, mailbox)) {
                visit.flown = None;
                visit.woken = false;
            } else if visit.flown.is_none() {
                visit.flown = Some(now);
            }
        }
        let Some(visit) = &mut self.visit else {
            return;
        };
        if visit.is_over(now) {
            self.visit = None;
            return;
        }
        if !visit.leaving && visit.leaves_at().is_some_and(|at| now >= at) {
            visit.leaving = true;
            debug_log(format_args!(
                "drawer {} went back down",
                visit.drawer.code()
            ));
        }
        if !visit.still(now) {
            window.request_animation_frame();
        } else if !visit.woken
            && let Some(at) = visit.leaves_at()
        {
            // Up for its stay: nothing to draw till it starts back down.
            visit.woken = true;
            let wait = at.saturating_duration_since(now);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    /// The mist along the bottom of the page and `tab`'s drawers in it, `sunk` that far out of
    /// sight (1: all the way) while a drawer of another tab's comes up in their place. While one
    /// swallows an envelope (`gulp`), it comes out a little further.
    pub(super) fn render_drawers(
        &self,
        tab: Tab,
        sunk: f32,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let out = self.pulled_out(tab, cx);
        log_pulled_out(out);
        let row = tab.drawer_row().into_iter().map(|drawer| {
            let sit = if out == Some(drawer) {
                Sit::Out
            } else {
                Sit::Level
            };
            (drawer, Some(sit))
        });
        self.render_row("drawers", row.collect(), sunk, 1., gulp, theme, cx)
    }

    /// The drawer come up (`visit`), alone at its place in its tab's row (the others' room
    /// empty), level, in a mist of its own where the page has no drawers (`over_drawers`).
    pub(super) fn render_visitor(
        &self,
        visit: &Visit,
        over_drawers: bool,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (visible, sunk) = visit.visible(crate::now(cx));
        let row = Tab::of(visible).drawers().iter().map(|&mailbox| {
            let sit = (mailbox == visible).then_some(Sit::Level);
            (Drawer::Mail(mailbox), sit)
        });
        let mist = if over_drawers { 0. } else { 1. - sunk };
        self.render_row(
            "visiting drawer",
            row.collect(),
            sunk,
            mist,
            gulp,
            theme,
            cx,
        )
    }

    /// A row of drawers in their mist (as thick as `mist`), each as it sits (`None`: only its
    /// room), `sunk` that far out of sight. The page's (`"drawers"`) stop clicks in their mist; a
    /// drawer come up lets them through around it.
    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        id: &'static str,
        drawers: Vec<(Drawer, Option<Sit>)>,
        sunk: f32,
        mist: f32,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mist = linear_gradient(
            180.,
            linear_color_stop(theme.background.opacity(0.), 0.),
            linear_color_stop(
                theme.background.opacity(MIST_THICKNESS * mist),
                MIST_THICK_FROM,
            ),
        );
        div()
            .id(id)
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(ui::DRAWERS_HEIGHT))
            // The list scrolls on under it; clicks stop at it.
            .when(id == "drawers", |this| this.block_mouse_except_scroll())
            .bg(mist)
            .child(
                div()
                    .absolute()
                    .left(px(SIDE))
                    .right(px(SIDE))
                    .bottom(px(BOTTOM - sunk * SUNK))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_start()
                    .gap(px(GAP))
                    .children(drawers.into_iter().map(|(drawer, sit)| {
                        let Some(sit) = sit else {
                            return place(div(), drawer).into_any_element();
                        };
                        let pull = gulp
                            .filter(|(anchor, ..)| *anchor == Anchor::Drawer(drawer))
                            .map_or(0., |(_, scale, _)| ((scale - 1.) * GULP_PULL).max(0.));
                        self.render_drawer(drawer, sit, pull, theme, cx)
                    })),
            )
            .into_any_element()
    }

    /// One drawer: pulled out or level (`sit`), and `pull` further out than that.
    fn render_drawer(
        &self,
        drawer: Drawer,
        sit: Sit,
        pull: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.counts.get(&drawer).copied().unwrap_or(0);
        let colors = match drawer {
            Drawer::Mail(mailbox) => theme.drawer_holding(mailbox, count),
            Drawer::Contacts(group) => theme.contacts_drawer_holding(group, count),
        };
        let lower = if sit == Sit::Out { 0. } else { LEVEL };
        let text = colors.text;
        let inset = |alpha: f32, y: f32, blur: f32, spread: f32, light: bool| BoxShadow {
            color: if light {
                gpui::white().opacity(alpha)
            } else {
                gpui::black().opacity(alpha)
            },
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: true,
        };
        let under = |y: f32, blur: f32, spread: f32| BoxShadow {
            color: theme.drawer_shadow,
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        // Lit along its top edge, a darker line along its bottom; pulled out, a shadow under it
        // on the page; level, a little shadow under it.
        let shadows = match sit {
            Sit::Out => vec![
                inset(0.40, 1., 0., 0., true),
                inset(0.10, -2., 0., 0., false),
                under(5., 9., -4.),
            ],
            Sit::Level => vec![
                inset(0.32, 1., 0., 0., true),
                inset(0.10, -2., 0., 0., false),
                under(3., 6., -3.),
            ],
        };
        let how_many = drawer.tally(count).map(|tally| match tally {
            Tally::Check => icon("icons/check-bold.svg", 17., colors.check).into_any_element(),
            Tally::Count(count) => div()
                .flex_none()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(text.opacity(0.75))
                .child(format::count(count))
                .into_any_element(),
        });
        // Its keys, each in a keycap: the Inbox's moves a message here, the others' open it.
        let caps = keys(drawer).caps().map(|(glyph, key)| {
            let keycap = div()
                .flex_none()
                .w(ui_px(KEYCAP_WIDTH))
                .h(ui_px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .border_1()
                .border_color(text.opacity(0.40))
                .bg(text.opacity(0.10))
                .text_size(ui_px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD);
            match glyph {
                Some((path, size)) => keycap.child(icon(path, size * UI_SCALE, text)),
                None => keycap.child(key),
            }
        });
        let keycaps = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(KEYCAP_GAP))
            .children(caps);
        let named = drawer.named();
        let code = drawer.code();
        div()
            .id(format!("drawer-{code}"))
            .relative()
            .map(|this| place(this, drawer))
            .mt(px(lower - pull))
            .h(px(ROW_HEIGHT - lower + pull))
            .flex()
            .items_center()
            .gap(px(INSIDE_GAP))
            // 18 and 9 from its sides, inside its edge (an icon 14).
            .pl(px(if named { NAME_LEFT } else { ICON_LEFT }))
            .pr(px(RIGHT))
            .rounded(px(9.))
            // A click on it is its, the list under it doesn't get it (a drawer come up over a page
            // with none: the mist around it lets clicks through).
            .block_mouse_except_scroll()
            // Every drawer's edge, so they all lay out alike: seen only round an empty one.
            .border(px(EDGE))
            .border_color(colors.edge.unwrap_or(gpui::transparent_black()))
            .bg(colors.front)
            .shadow(shadows)
            .text_color(text)
            .text_size(ui_px(16.))
            .font_weight(gpui::FontWeight::BOLD)
            .cursor_pointer()
            // The keyboard stays with the list.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| match drawer {
                    Drawer::Mail(mailbox) => this.set_tab(mailbox, window, cx),
                    Drawer::Contacts(group) => this.show_contact_group(group, window, cx),
                }),
            )
            .child(self.record_anchor(Anchor::Drawer(drawer)))
            // Where it is, for the e2e test to click, and its sides, to measure.
            .child(
                canvas(
                    move |bounds, _, _| {
                        layout::log_position(format!("drawer {code}"), bounds.center());
                        let middle = bounds.center().y;
                        let left = point(bounds.left(), middle);
                        layout::log_position(format!("drawer {code}'s left"), left);
                        let right = point(bounds.right(), middle);
                        layout::log_position(format!("drawer {code}'s right"), right);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .map(|this| match drawer {
                _ if !named => this.child(icon(drawer_icon(drawer), ICON, text)),
                Drawer::Contacts(group) => this
                    .child(div().min_w_0().truncate().child(group.drawer_name()))
                    .children(how_many)
                    .child(div().flex_1()),
                Drawer::Mail(mailbox) => this
                    .child(div().min_w_0().truncate().child(mailbox.drawer_name()))
                    .children(how_many)
                    .child(div().flex_1()),
            })
            .child(keycaps)
            .into_any_element()
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_inbox_s_drawers_show_the_key_into_them_the_others_the_keys_to_open_them() {
        let caps = |drawer| -> String { keys(drawer).caps().map(|(_, key)| key).collect() };
        let icons = |drawer| {
            keys(drawer)
                .caps()
                .filter(|(icon, _)| icon.is_some())
                .count()
        };
        let mail = |mailboxes: &[Mailbox]| -> Vec<String> {
            mailboxes.iter().map(|&m| caps(Drawer::Mail(m))).collect()
        };
        assert_eq!(mail(&Mailbox::DRAWERS), ["A", "S", "D", "X", "E", "⌫"]);
        assert!(
            Mailbox::DRAWERS
                .iter()
                .all(|&m| icons(Drawer::Mail(m)) == 0)
        );
        assert_eq!(mail(&Mailbox::WRITINGS), ["⌥S", "⌥D"]);
        assert_eq!(mail(&Mailbox::NEWS), ["⇧⌥A", "⇧⌥S", "⇧⌥D"]);
        let contacts = Tab::Contacts.drawer_row().into_iter().map(caps);
        assert_eq!(contacts.collect::<Vec<_>>(), ["⌘⇧A", "⌘⇧S", "⌘⇧D", "⌘⇧X"]);
        // ⌘, ⇧ and ⌥ are icons, each in a keycap of its own.
        assert_eq!(icons(Drawer::Mail(Mailbox::Drafts)), 1);
        assert_eq!(icons(Drawer::Mail(Mailbox::ReadLater)), 2);
        assert_eq!(icons(Drawer::Contacts(ContactStatus::Blocked)), 2);
    }

    #[test]
    fn a_second_move_sinks_the_visible_drawer_before_the_next_one_rises() {
        let start = Instant::now();
        for section in [(Tab::News, None), (Tab::Writings, Some(Tab::Writings))] {
            let first = Visit::new(Mailbox::Later, section, start);
            let now = first.up_at();
            let next = Visit::new(Mailbox::Archive, section, now).replacing(&first);
            assert_eq!(next.visible(now), (Mailbox::Later, 0.));
            assert_eq!(next.home_sunk(now), first.home_sunk(now));
            let midway = at(now, 100);
            assert_eq!(next.visible(midway), (Mailbox::Later, 0.5));
            let third = Visit::new(Mailbox::Trash, section, midway).replacing(&next);
            assert_eq!(third.visible(midway), next.visible(midway));
            assert_eq!(next.visible(at(now, 200)), (Mailbox::Archive, 1.));
            assert_eq!(next.visible(next.up_at()), (Mailbox::Archive, 0.));
        }
    }

    #[test]
    fn a_drawer_comes_up_once_the_page_s_have_sunk_and_goes_back_down_3_s_after_its_flight() {
        let start = Instant::now();
        let mut visit = Visit::new(Mailbox::Trash, (Tab::Writings, Some(Tab::Writings)), start);
        // The page's drawers sink first; it rises after, and is up at `up_at`.
        assert_eq!(visit.sunk(start), 1.);
        assert_eq!(visit.home_sunk(start), 0.);
        assert_eq!(visit.sunk(at(start, SINK as u64)), 1.);
        assert_eq!(visit.home_sunk(at(start, SINK as u64)), 1.);
        assert_eq!(visit.up_at(), at(start, (SINK + RISE) as u64));
        assert_eq!(visit.sunk(visit.up_at()), 0.);
        // Its flight on, it stays up.
        assert!(visit.still(at(start, 5_000)) && !visit.is_over(at(start, 60_000)));
        // The flight over at 1.2 s: it stays 3 s more, then sinks, and the page's rise back.
        visit.flown = Some(at(start, 1_200));
        assert!(visit.still(at(start, 4_100)));
        assert_eq!(visit.sunk(at(start, 4_200)), 0.);
        assert!(!visit.still(at(start, 4_300)));
        assert_eq!(visit.sunk(at(start, 4_200 + SINK as u64)), 1.);
        assert_eq!(visit.home_sunk(at(start, 4_200 + SINK as u64)), 1.);
        let over = at(start, 4_200 + (SINK + RISE) as u64);
        assert_eq!(visit.home_sunk(over), 0.);
        assert!(visit.is_over(over));
        // With no drawers on the page, it rises at once.
        let alone = Visit::new(Mailbox::Later, (Tab::News, None), start);
        assert_eq!(alone.up_at(), at(start, RISE as u64));
        assert!(alone.sunk(at(start, 100)) < 1.);
    }
}

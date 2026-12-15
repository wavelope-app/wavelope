//! The drawers along the bottom of a tab's pages, over the mail, as the toolbar's tabs are along
//! its top (`references/drawers-tabs.html`, "A toolbar along the bottom", tuned). The Inbox's:
//! the archive, Sort through (the inbox) and Get back to, each with its name, as their keys are
//! along the keyboard (`a`, `s`, `d`), centered in the window as the tabs are; then Spam, Blocked
//! and the Trash at its right end, where the toolbar's icons are above, each only an icon (a
//! shield, a ban, a bin) and its key. Writings': Sent and Drafts, each with the keys that open it
//! from anywhere (⌥S and ⌥D: none moves mail into them). News's, as the Inbox's first three: its
//! archive, the latest news and Read later, each with the keys that open it from anywhere (⇧⌥A,
//! ⇧⌥S, ⇧⌥D; on a newsletter, `a`, `s` and `d` move it into them, as into the Inbox's). They're
//! over every page of their tab's with mail, so a message goes into one from there
//! (`references/drawers-empty.html`): the drawers' lists, search results (the Inbox's), and a
//! message's page from any of them; Writings' over a message being written on a page of its own;
//! not while a reply's being written at the bottom of a thread. Contacts' are its groups,
//! Approved, New senders and Blocked, each with the keys that open it from anywhere (⌘⇧A, ⌘⇧S,
//! ⌘⇧D), then Spammers at the right end, as Spam's is, a shield and its keys (⌘⇧X): over the
//! index and a contact's page. A message opened from a contact's page has its thread's tab's
//! drawers instead (the Inbox's, or News's for a newsletter), as a message opened from that tab
//! would.
//!
//! Each is a pill as a tab is, its name in the toolbar's type and color. The open one lies on
//! the open tab's pill (`Theme::tab_pill`, `theme::pill_shadow`; "pulled out", as the log has
//! it): on a drawer's list, and on a message's page the one the message is in (a thread's newest
//! message in one: `EmailView::drawer`), wherever it was opened from (under Writings, Sent,
//! where it was opened from; in Contacts, the group the index shows, or the contact's on their
//! page). The others are bare, the toolbar's hover under the mouse. Their own colors are only on
//! how many they hold, a circle with the number in it: Sort through's yellow and Get back to's
//! red (the latest news and New senders the yellow, Read later the red), Drafts', Approved's and
//! Blocked's gray (`Theme::drawer`); Sort through, Get back to, the latest news, Read later and
//! New senders empty, a green check (`Drawer::tally`, `drawer CODE holds N` as one changes).
//! Spammers say nothing, as Spam's, nor do the archives. On its right, in keycaps: on the Inbox's,
//! the key that moves the selected message into it; on Writings', News's and Contacts', the keys
//! that open it, ⌘, ⇧ and ⌥ each its icon (`Keys`). A click opens it (Tab and ⇧Tab go from one
//! to the next too).
//!
//! They stand on the page's own color along its bottom, the list fading into it over them where
//! it scrolls under, as it does under the toolbar; it stops there for the mouse but for
//! scrolling.
//!
//! A message moved into a drawer the page doesn't show (from News or Writings, into one of the
//! inbox's; from the inbox, into News's) has it come up for it (`Visit`): the page's drawers sink
//! out of sight first, and it rises alone, at its place in its own row, the page's color under it
//! where there was none. It takes the envelope in, stays up `VISIT_STAY` after, and sinks; then
//! the page's drawers rise back. Undone, the drawer the message comes back out of comes up the
//! same way first. A drawer taking an envelope in grows, as a tab does.

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ColorSpace, Context, MouseButton, Pixels, Window, canvas,
    div, linear_color_stop, linear_gradient, prelude::*, px,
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
use crate::theme::{self, Theme, UI_SCALE, ui_px};
use crate::ui::{self, icon};

/// The row of drawers: as tall as the toolbar, along the page's bottom, this far in from its
/// sides (the icons' drawers ending where the toolbar's icons end above), the drawers as far
/// apart as the tabs.
const ROW_HEIGHT: f32 = ui::TOOLBAR_HEIGHT;
const SIDE: f32 = 12.;
const GAP: f32 = 4.;
/// How far up from the page's bottom edge the drawers' row reaches.
pub(super) const ROW_TOP: f32 = ROW_HEIGHT;
/// Over the row, the page fades in as it does under the toolbar (`theme::toolbar_fade`).
const FADE: f32 = ui::TOOLBAR_FADE;
/// A drawer, as a tab: as tall, in the interface's scale; the room inside it on the left (before
/// its name, or its icon), on the right (after its keycaps), and between what's in it.
const HEIGHT: f32 = 32.;
const NAME_LEFT: f32 = 13.;
const ICON_LEFT: f32 = 10.;
const RIGHT: f32 = 7.;
const INSIDE_GAP: f32 = 8.;
/// How many it holds, in a circle this wide (and wider with more digits), and its check empty.
const COUNT: f32 = 22.;
const CHECK: f32 = 17.;
/// A keycap, in the interface's scale: square, wider for ⌫.
const KEYCAP: f32 = 19.;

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
const SUNK: f32 = ROW_HEIGHT + 16.;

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

    /// `tab`'s drawers along the bottom of the page, `sunk` that far out of sight (1: all the
    /// way) while a drawer of another tab's comes up in their place. While one swallows an
    /// envelope (`gulp`), it grows.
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
    /// empty), the page's color under it where the page has no drawers (`over_drawers`).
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
        let ground = if over_drawers { 0. } else { 1. - sunk };
        self.render_row(
            "visiting drawer",
            row.collect(),
            sunk,
            ground,
            gulp,
            theme,
            cx,
        )
    }

    /// A row of drawers on the page's color, fading in over them (as much as `ground`), each as
    /// it sits (`None`: only its room), `sunk` that far out of sight. The named drawers are in
    /// the middle of the window, as the tabs are, the icons' at its right end; where there's no
    /// room for both, the named ones move left. The page's (`"drawers"`) stop clicks there; a
    /// drawer come up lets them through around it.
    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        id: &'static str,
        drawers: Vec<(Drawer, Option<Sit>)>,
        sunk: f32,
        ground: f32,
        gulp: Option<(Anchor, f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fade = linear_gradient(
            180.,
            linear_color_stop(theme.background.opacity(0.), 0.),
            linear_color_stop(theme.background.opacity(ground), FADE / (FADE + ROW_HEIGHT)),
        )
        .color_space(ColorSpace::Oklab);
        let (mut named, mut icons) = (Vec::new(), Vec::new());
        for (drawer, sit) in drawers {
            let grows = gulp
                .filter(|(anchor, ..)| *anchor == Anchor::Drawer(drawer))
                .map(|(_, scale, bounds)| (scale, bounds));
            let element = self.render_drawer(drawer, sit, grows, theme, cx);
            if drawer.named() {
                named.push(element);
            } else {
                icons.push(element);
            }
        }
        let group = || div().flex().items_center().gap(px(GAP));
        div()
            .id(id)
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(FADE + ROW_HEIGHT))
            // The list scrolls on under it; clicks stop at it.
            .when(id == "drawers", |this| this.block_mouse_except_scroll())
            .bg(fade)
            .child(
                div()
                    .absolute()
                    .left(px(SIDE))
                    .right(px(SIDE))
                    .bottom(px(-sunk * SUNK))
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(18.))
                    // As much room either side of the named drawers, the icons' at the end of
                    // the right side's, which keeps room for them.
                    .child(div().flex_1())
                    .child(group().flex_none().children(named))
                    .child(group().flex_1().justify_end().children(icons)),
            )
            .into_any_element()
    }

    /// One drawer, as a tab: open (`Sit::Out`) on the open tab's pill, or not; `None`, only its
    /// room. Swallowing an envelope, it's drawn `grows`' scale times as big, in a box as big as
    /// it was (those bounds), so the others don't move.
    fn render_drawer(
        &self,
        drawer: Drawer,
        sit: Option<Sit>,
        grows: Option<(f32, Bounds<Pixels>)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.counts.get(&drawer).copied().unwrap_or(0);
        let colors = match drawer {
            Drawer::Mail(mailbox) => theme.drawer(mailbox),
            Drawer::Contacts(group) => theme.contacts_drawer(group),
        };
        let open = sit == Some(Sit::Out);
        let text = if open {
            theme.tab_pill_text
        } else {
            theme.toolbar_text
        };
        let s = grows.map_or(1., |(scale, _)| scale);
        // How many it holds, in a circle of its color; empty, a green check.
        let how_many = drawer.tally(count).map(|tally| match tally {
            Tally::Check => {
                icon("icons/check-bold.svg", CHECK * s, theme.drawer_check).into_any_element()
            }
            Tally::Count(count) => {
                let number = format::count(count);
                let wide = number.chars().count() > 2;
                div()
                    .flex_none()
                    .h(px(COUNT * s))
                    .min_w(px(COUNT * s))
                    .when(wide, |this| this.px(px(6. * s)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors.front)
                    .text_color(colors.text)
                    .text_size(ui_px(11.7 * s))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(number)
                    .into_any_element()
            }
        });
        // Its keys, each in a keycap: the Inbox's moves a message here, the others' open it.
        let caps = keys(drawer).caps().map(|(glyph, key)| {
            let keycap = div()
                .flex_none()
                .min_w(ui_px(KEYCAP * s))
                .h(ui_px(KEYCAP * s))
                .px(px(3. * s))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5. * s))
                .border_1()
                .border_color(text.opacity(0.30))
                .bg(text.opacity(0.06))
                .text_color(text.opacity(0.80))
                .text_size(ui_px(11. * s))
                .font_weight(gpui::FontWeight::SEMIBOLD);
            match glyph {
                Some((path, size)) => {
                    keycap.child(icon(path, size * 0.9 * UI_SCALE * s, text.opacity(0.80)))
                }
                None => keycap.child(key),
            }
        });
        let keycaps = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(KEYCAP_GAP * s))
            .children(caps);
        let named = drawer.named();
        let name = |name: &'static str| div().flex_none().child(name);
        let pill = div()
            .flex_none()
            .h(ui_px(HEIGHT * s))
            .flex()
            .items_center()
            .gap(px(INSIDE_GAP * s))
            .pl(px(if named { NAME_LEFT } else { ICON_LEFT } * s))
            .pr(px(RIGHT * s))
            .rounded_full()
            .when(open, |this| {
                this.bg(theme.tab_pill).shadow(theme::pill_shadow(theme))
            })
            .text_color(text)
            .text_size(ui_px(ui::TOOLBAR_TEXT * s))
            .font_weight(gpui::FontWeight::MEDIUM)
            .whitespace_nowrap()
            .map(|this| match drawer {
                _ if !named => this.child(icon(drawer_icon(drawer), ui::TOOLBAR_ICON * s, text)),
                Drawer::Contacts(group) => this.child(name(group.drawer_name())),
                Drawer::Mail(mailbox) => this.child(name(mailbox.drawer_name())),
            })
            .children(how_many)
            .child(keycaps);
        if sit.is_none() {
            return pill.invisible().into_any_element();
        }
        let code = drawer.code();
        div()
            .id(format!("drawer-{code}"))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when_some(grows, |this, (_, bounds)| {
                this.w(bounds.size.width).h(bounds.size.height)
            })
            // A click on it is its, the list under it doesn't get it (a drawer come up over a page
            // with none: around it, clicks go through).
            .block_mouse_except_scroll()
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
                        let left = gpui::point(bounds.left(), middle);
                        layout::log_position(format!("drawer {code}'s left"), left);
                        let right = gpui::point(bounds.right(), middle);
                        layout::log_position(format!("drawer {code}'s right"), right);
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

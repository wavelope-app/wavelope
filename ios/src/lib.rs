//! Waterway for iPhone: a proof of concept in Rune, built from `references/ios-poc.html`.
//!
//! Three screens: a drawer's list, a thread's page and the drawers along the bottom. The mail is
//! the Mac's sample mail in SQLite (mail.rs); a thread moves between drawers by a row dragged
//! sideways or, reading, by a tap on a drawer, and flies there as an envelope. Nothing syncs.

mod art;
mod body;
mod chrome;
mod list;
mod mail;
mod theme;
mod thread;
mod when;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rune::{Anim, App, AppSpec, Curve, Cx, Easing, El, Icon, Spring, Transition, Tx, el};

pub use mail::{Mail, Mailbox};
use theme::{DrawerColor, Theme};

// ---- The drawers ----

/// The three drawers along the bottom, in their order there. Spam, Blocked and the Trash are left
/// out of the proof of concept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawer {
    Archive,
    SortThrough,
    GetBackTo,
}

pub const DRAWERS: [Drawer; 3] = [Drawer::Archive, Drawer::SortThrough, Drawer::GetBackTo];

impl Drawer {
    pub fn mailbox(self) -> Mailbox {
        match self {
            Drawer::Archive => Mailbox::Archive,
            Drawer::SortThrough => Mailbox::Inbox,
            Drawer::GetBackTo => Mailbox::Later,
        }
    }

    pub fn of(m: Mailbox) -> Option<Drawer> {
        DRAWERS.into_iter().find(|d| d.mailbox() == m)
    }

    pub fn name(self) -> &'static str {
        match self {
            Drawer::Archive => "Archive",
            Drawer::SortThrough => "Sort through",
            Drawer::GetBackTo => "Get back to",
        }
    }

    pub fn empty(self) -> &'static str {
        match self {
            Drawer::Archive => "Nothing archived yet.",
            Drawer::SortThrough => "All sorted.",
            Drawer::GetBackTo => "Nothing to get back to.",
        }
    }

    pub fn color(self) -> DrawerColor {
        match self {
            Drawer::Archive => DrawerColor::Gray,
            Drawer::SortThrough => DrawerColor::Yellow,
            Drawer::GetBackTo => DrawerColor::Red,
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Drawer::Archive => &art::ARCHIVE,
            Drawer::SortThrough => &art::INBOX,
            Drawer::GetBackTo => &art::LATER,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Drawer::Archive => "drawer-archive",
            Drawer::SortThrough => "drawer-sort-through",
            Drawer::GetBackTo => "drawer-get-back-to",
        }
    }

    /// Where a row dragged left goes, and right: the drawers are in a row, so the leftmost of
    /// the other two, and the rightmost.
    pub fn targets(self) -> (Drawer, Drawer) {
        let mut others = DRAWERS.into_iter().filter(|&d| d != self);
        (
            others.next().expect("two others"),
            others.next().expect("two others"),
        )
    }
}

// ---- What's on the screen ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    List(Drawer),
    /// A thread, and the drawer whose list it was opened from.
    Thread {
        id: i64,
        from: Drawer,
    },
}

/// How a page came onto the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrive {
    /// In place.
    Still,
    /// From the right, over the list (a row tapped).
    Push,
    /// From under the page going back off to the right.
    Pop,
    /// Rising into the place of the thread just filed: the next one.
    Rise,
}

impl Arrive {
    fn seconds(self) -> f64 {
        match self {
            Arrive::Still => 0.0,
            Arrive::Push => 0.38,
            Arrive::Pop => 0.34,
            Arrive::Rise => 0.56,
        }
    }
}

/// The page that was there, on its way off.
#[derive(Clone, Copy, Debug)]
pub struct Leaving {
    pub page: Page,
    pub key: u64,
    pub how: Arrive,
    pub until: f64,
}

/// A row dragged sideways.
#[derive(Clone, Copy, Debug)]
pub struct Swipe {
    pub thread: i64,
    pub dx: f32,
    /// Past 38% of the row: let go, it goes.
    pub armed: bool,
    /// Let go short of it: springing back until then.
    pub back_until: Option<f64>,
}

/// A thread page dragged from the screen's left edge, back to its list.
#[derive(Clone, Copy, Debug)]
pub struct EdgeBack {
    pub dx: f32,
    /// The list's page under it, already keyed as it'll be once it's the page.
    pub under: u64,
    /// Let go short of going back: the page springs back until then.
    pub back_until: Option<f64>,
}

/// What filing a thread does with it.
#[derive(Clone, Copy, Debug)]
pub enum Filing {
    Drawer(Drawer),
    /// To Blocked, with all of this contact's.
    Blocked(i64),
}

/// What's flying to a drawer: the sheet shrinks into an envelope where it is (340 ms), flies on
/// an arc into its drawer (to 820 ms), the drawer swallowing it (flight.rs).
#[derive(Clone, Debug)]
pub struct Flight {
    pub start: f64,
    /// The sheet, in window points: where the envelope starts.
    pub from: [f32; 4],
    /// Its drawer, or none (Blocked): off the bottom of the screen.
    pub to: Option<Drawer>,
    pub thread: i64,
    /// From a list's row, which closes up behind it.
    pub row: bool,
    /// Reading: the page to go on to once it's an envelope.
    pub next: Option<(Page, Arrive)>,
    pub shrunk: bool,
}

pub const SHRUNK: f64 = 0.34;
pub const LANDED: f64 = 0.80;

#[derive(Clone, Debug)]
pub enum Undone {
    Move {
        thread: i64,
        from: Mailbox,
    },
    Block {
        contact: i64,
        thread: i64,
        was: Vec<(i64, Mailbox)>,
    },
    Approve {
        contact: i64,
    },
    Reset,
}

/// The pill over the drawers, for five seconds.
#[derive(Clone, Debug)]
pub struct Undo {
    pub text: String,
    pub what: Undone,
    /// Reading when it happened: Undo goes back to the thread.
    pub page: Option<Drawer>,
    pub until: f64,
}

pub struct State {
    pub mail: Mail,
    pub now: DateTime<Utc>,
    /// The frame clock, seconds.
    pub clock: f64,
    pub page: Page,
    pub page_key: u64,
    next_key: u64,
    pub arrive: Arrive,
    pub leaving: Option<Leaving>,
    pub swipe: Option<Swipe>,
    pub edge: Option<EdgeBack>,
    pub flight: Option<Flight>,
    /// What the drawers count until the envelope lands.
    pub counts: Option<HashMap<Drawer, usize>>,
    /// The drawer that swallowed the envelope, and when.
    pub pulse: Option<(Drawer, f64)>,
    pub undo: Option<Undo>,
    /// A row Undo brought back, growing in, until then.
    pub restored: Option<(i64, f64)>,
    /// Messages whose quote is shown.
    pub quotes: HashSet<i64>,
    /// Unread messages on the page: whether their end is on the screen.
    pub ends: HashMap<i64, bool>,
    /// Ends on the screen: since when (read at 3 s).
    pub countdowns: HashMap<i64, f64>,
    /// Read since the page opened: their ring fades out.
    pub just_read: HashMap<i64, f64>,
    /// The writer of the first unread message, to open the thread at.
    pub open_at: Option<i64>,
    /// Each message's sheet on the screen, in window points: where an envelope starts.
    pub sheets: HashMap<i64, [f32; 4]>,
    /// A new sender's band folding away, until then.
    pub band_closing: Option<(i64, f64)>,
    /// How far each drawer's list was scrolled.
    pub scrolled: HashMap<Drawer, f32>,
    /// The page's scroll, for the fade under the status bar and the bar's title.
    pub scroll_y: f32,
    /// Reduce Motion is on: pages change in place and filed threads don't fly.
    pub reduce_motion: bool,
}

impl State {
    pub fn new(mail: Mail) -> State {
        State {
            mail,
            now: Utc::now(),
            clock: 0.0,
            page: Page::List(Drawer::SortThrough),
            page_key: 1,
            next_key: 1,
            arrive: Arrive::Still,
            leaving: None,
            swipe: None,
            edge: None,
            flight: None,
            counts: None,
            pulse: None,
            undo: None,
            restored: None,
            quotes: HashSet::new(),
            ends: HashMap::new(),
            countdowns: HashMap::new(),
            just_read: HashMap::new(),
            open_at: None,
            sheets: HashMap::new(),
            band_closing: None,
            scrolled: HashMap::new(),
            scroll_y: 0.0,
            reduce_motion: false,
        }
    }

    /// The mail in the database at its place: the app's own folder on a phone, `--db` or a
    /// scratch file elsewhere.
    fn open() -> State {
        let mail = match database_path() {
            Some(path) => Mail::open(&path).unwrap_or_else(|e| {
                eprintln!("waterway: {}: {e}; the mail is in memory", path.display());
                Mail::in_memory()
            }),
            None => Mail::in_memory(),
        };
        State::new(mail)
    }

    pub(crate) fn take_key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    /// Shows `page`, arriving `how`; the page that was there goes off as the new one comes.
    pub fn go(&mut self, page: Page, how: Arrive, now: f64) {
        let how = if self.reduce_motion {
            Arrive::Still
        } else {
            how
        };
        let (old, old_key) = (self.page, self.page_key);
        self.page_key = self.take_key();
        self.page = page;
        self.arrive = how;
        self.leaving = (how != Arrive::Still).then_some(Leaving {
            page: old,
            key: old_key,
            how,
            until: now + how.seconds() + 0.02,
        });
        self.entered();
    }

    /// What a new page starts with.
    pub(crate) fn entered(&mut self) {
        self.ends.clear();
        self.countdowns.clear();
        self.just_read.clear();
        self.sheets.clear();
        self.band_closing = None;
        self.scroll_y = 0.0;
        self.open_at = None;
        if let Page::Thread { id, .. } = self.page {
            // Open at the oldest unread message, as the Mac does, unless it's the first.
            let messages: Vec<&mail::Email> = self.mail.messages(id).collect();
            if let Some(first) = messages.iter().position(|e| e.unread())
                && first > 0
            {
                self.open_at = Some(messages[first].id);
            }
        }
    }

    /// The drawer the page's thread is in, or the list's.
    pub fn open_drawer(&self) -> Option<Drawer> {
        match self.page {
            Page::List(d) => Some(d),
            Page::Thread { id, .. } => self.mail.mailbox_of(id).and_then(Drawer::of),
        }
    }

    pub fn count(&self, d: Drawer) -> usize {
        match &self.counts {
            Some(held) => held.get(&d).copied().unwrap_or(0),
            None => self.mail.count(d.mailbox()),
        }
    }

    /// Back to the list the thread came from.
    pub fn back(&mut self, now: f64) {
        if let Page::Thread { from, .. } = self.page {
            self.go(Page::List(from), Arrive::Pop, now);
        }
    }

    /// Opens a drawer's list from the drawers along the bottom.
    pub fn tap_drawer(&mut self, d: Drawer, tx: &mut Tx) {
        if self.flight.is_some() {
            return;
        }
        let now = tx.clock();
        match self.page {
            Page::List(open) => {
                if open != d {
                    self.go(Page::List(d), Arrive::Still, now);
                }
            }
            // Reading, the drawer's name says what a tap does. The one it's in goes back.
            Page::Thread { id, from } => {
                if self.mail.mailbox_of(id) == Some(d.mailbox()) {
                    self.back(now);
                } else {
                    let from_rect = self.page_sheet_rect(id);
                    self.file(id, Filing::Drawer(d), from_rect, false, Some(from), now);
                    tx.haptic(rune::Haptic::Impact(rune::ImpactStrength::Light));
                }
            }
        }
    }

    /// The last message's sheet, as much of it as is on the screen, for the envelope.
    fn page_sheet_rect(&self, thread: i64) -> [f32; 4] {
        let last = self.mail.messages(thread).last().map(|e| e.id);
        last.and_then(|id| self.sheets.get(&id).copied())
            .unwrap_or([12.0, 200.0, 369.0, 400.0])
    }

    /// Files `thread` as `to` says, the sheet at `from` flying there as an envelope. Reading
    /// (`reading` is the list it came from), the page goes on to the next thread of that list,
    /// or back to it when none is left.
    pub fn file(
        &mut self,
        thread: i64,
        to: Filing,
        from: [f32; 4],
        row: bool,
        reading: Option<Drawer>,
        now: f64,
    ) {
        let Some(was) = self.mail.mailbox_of(thread) else {
            return;
        };
        let next = reading.map(|list| {
            let ids = self.mail.threads_in(list.mailbox());
            let at = ids.iter().position(|&t| t == thread);
            let rest: Vec<i64> = ids.iter().copied().filter(|&t| t != thread).collect();
            let next = at
                .and_then(|i| ids.get(i + 1).copied())
                .or(rest.first().copied());
            match next {
                Some(id) => (Page::Thread { id, from: list }, Arrive::Rise),
                None => (Page::List(list), Arrive::Pop),
            }
        });
        // The drawers count what they held until the envelope lands.
        self.counts = Some(
            DRAWERS
                .into_iter()
                .map(|d| (d, self.mail.count(d.mailbox())))
                .collect(),
        );
        match to {
            Filing::Drawer(d) => {
                self.mail.move_thread(thread, d.mailbox());
                self.undo = Some(Undo {
                    text: format!("Moved to {}", d.name()),
                    what: Undone::Move { thread, from: was },
                    page: reading,
                    until: now + 5.0,
                });
            }
            Filing::Blocked(contact) => {
                let name = self
                    .mail
                    .contact(contact)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                let was = self.mail.block(contact);
                self.undo = Some(Undo {
                    text: format!("Blocked {name}"),
                    what: Undone::Block {
                        contact,
                        thread,
                        was,
                    },
                    page: reading,
                    until: now + 5.0,
                });
            }
        }
        self.swipe = None;
        if self.reduce_motion {
            self.counts = None;
            if let Some((page, how)) = next {
                self.go(page, how, now);
            }
            return;
        }
        self.flight = Some(Flight {
            start: now,
            from,
            to: match to {
                Filing::Drawer(d) => Some(d),
                Filing::Blocked(_) => None,
            },
            thread,
            row,
            next,
            shrunk: false,
        });
    }

    /// Undo: puts back what the pill says, and goes back to the thread if it was being read.
    pub fn undo(&mut self, now: f64) {
        let Some(undo) = self.undo.take() else { return };
        if self.flight.is_some() {
            self.undo = Some(undo);
            return;
        }
        let thread = match &undo.what {
            Undone::Move { thread, from } => {
                self.mail.move_thread(*thread, *from);
                Some(*thread)
            }
            Undone::Block {
                contact,
                thread,
                was,
            } => {
                self.mail.unblock(*contact, was);
                Some(*thread)
            }
            Undone::Approve { contact } => {
                self.mail.approve(*contact, false);
                None
            }
            Undone::Reset => None,
        };
        match (thread, undo.page) {
            (Some(id), Some(list)) => {
                if self.page != (Page::Thread { id, from: list }) {
                    self.go(Page::Thread { id, from: list }, Arrive::Still, now);
                }
            }
            (Some(id), None) => {
                if matches!(self.page, Page::List(_)) {
                    self.restored = Some((id, now + 0.3));
                }
            }
            _ => {}
        }
    }

    pub fn approve(&mut self, contact: i64, now: f64) {
        self.mail.approve(contact, true);
        let name = self
            .mail
            .contact(contact)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        if !self.reduce_motion {
            self.band_closing = Some((contact, now + 0.28));
        }
        self.undo = Some(Undo {
            text: format!("Approved {name}"),
            what: Undone::Approve { contact },
            page: None,
            until: now + 5.0,
        });
    }

    /// Puts the mail back as it was seeded: a long press on a drawer's name.
    pub fn reset(&mut self, now: f64) {
        self.mail.reset();
        self.go(Page::List(Drawer::SortThrough), Arrive::Still, now);
        self.undo = Some(Undo {
            text: "The mail is back as it came".into(),
            what: Undone::Reset,
            page: None,
            until: now + 3.0,
        });
    }
}

/// Runs every frame something's due: the timers, the envelope's flight, read-when-read.
fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    s.clock = t;
    let mut changed = false;
    let mut animating = false;
    let wake = |at: f64, tx: &mut Tx| tx.wake_after(Duration::from_secs_f64((at - t).max(0.0)));

    let now = Utc::now();
    if (now - s.now).num_seconds() >= 30 {
        s.now = now;
        changed = true;
    }

    if let Some(l) = s.leaving {
        if t >= l.until {
            s.leaving = None;
            changed = true;
        } else {
            wake(l.until, tx);
        }
    }
    if let Some(sw) = s.swipe
        && let Some(until) = sw.back_until
    {
        if t >= until {
            s.swipe = None;
            changed = true;
        } else {
            wake(until, tx);
        }
    }
    if let Some(e) = s.edge
        && let Some(until) = e.back_until
    {
        if t >= until {
            s.edge = None;
            changed = true;
        } else {
            wake(until, tx);
        }
    }
    if let Some((start, shrunk)) = s.flight.as_ref().map(|f| (f.start, f.shrunk)) {
        changed = true;
        animating = true;
        if !shrunk && t - start >= SHRUNK {
            let next = s.flight.as_mut().and_then(|f| {
                f.shrunk = true;
                f.next.take()
            });
            if let Some((page, how)) = next {
                s.go(page, how, t);
                tx.animated();
            }
        }
        if t - start >= LANDED {
            s.pulse = s.flight.take().and_then(|f| f.to).map(|d| (d, t));
            s.counts = None;
            tx.animated();
        }
    }
    if let Some((_, at)) = s.pulse {
        // Up for 0.2 s, then back.
        changed = true;
        if t >= at + 0.45 {
            s.pulse = None;
        } else {
            tx.animated();
            wake(if t < at + 0.2 { at + 0.2 } else { at + 0.45 }, tx);
        }
    }
    if let Some(u) = &s.undo {
        if t >= u.until {
            s.undo = None;
            changed = true;
            tx.animated();
        } else {
            wake(u.until, tx);
        }
    }
    if let Some((_, until)) = s.restored {
        if t >= until {
            s.restored = None;
            changed = true;
        } else {
            wake(until, tx);
        }
    }
    if let Some((_, until)) = s.band_closing {
        if t >= until {
            s.band_closing = None;
            changed = true;
        } else {
            wake(until, tx);
        }
    }

    // Read when read: a message's end on the screen for 3 seconds, once the page has settled.
    let settled = s.leaving.is_none() && s.flight.is_none() && s.edge.is_none();
    for (&id, &shown) in &s.ends {
        let counting = s.countdowns.contains_key(&id);
        if shown && settled && !counting {
            s.countdowns.insert(id, t);
            changed = true;
        } else if (!shown || !settled) && counting {
            s.countdowns.remove(&id);
            changed = true;
        }
    }
    let due: Vec<i64> = s
        .countdowns
        .iter()
        .filter(|&(_, &at)| t - at >= 3.0)
        .map(|(&id, _)| id)
        .collect();
    for id in due {
        s.countdowns.remove(&id);
        s.ends.remove(&id);
        s.mail.mark_seen(id);
        s.just_read.insert(id, t);
        changed = true;
        tx.animated();
    }
    if !s.countdowns.is_empty() {
        animating = true;
        changed = true;
    }
    s.just_read.retain(|_, at| t - *at < 0.8);
    if !s.just_read.is_empty() {
        wake(t + 0.1, tx);
    }

    if animating {
        tx.wake_after(Duration::ZERO);
    }
    changed
}

// ---- The view ----

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Theme::get(cx.system_dark());
    let (w, h) = cx.window_size();
    let mut safe = cx.safe_area();
    if !cfg!(target_os = "ios") && safe == [0.0; 4] {
        // Off the phone (a window or a snapshot), as on an iPhone with a Dynamic Island.
        safe = [62.0, 0.0, 34.0, 0.0];
    }
    let screen = Screen {
        w,
        h,
        top: safe[0],
        bottom: safe[2],
    };
    let mut pages = el().key("pages").absolute(0.0, 0.0).size(w, h);
    let ease = Easing::cubic(0.2, 0.8, 0.2, 1.0);
    // The page that's going and the one coming: whichever moves over the other is on top.
    let mut layers: Vec<El> = vec![];
    let edge = s.edge.filter(|_| matches!(s.page, Page::Thread { .. }));
    let follow = |e: &EdgeBack| -> Anim {
        if e.back_until.is_some() {
            Anim::from(Spring::new(0.3, 0.0))
        } else {
            Anim::INSTANT
        }
    };
    if let (Some(e), Page::Thread { from, .. }) = (edge, s.page) {
        let under = list::page(s, from, e.under, &screen, &t, cx)
            .offset(-0.28 * (w - e.dx), 0.0)
            .offset_motion(follow(&e))
            .transition(Transition::none());
        layers.push(under);
    }
    let current = page(s, s.page, s.page_key, &screen, &t, cx);
    match s.leaving {
        Some(l) => {
            let old = page(s, l.page, l.key, &screen, &t, cx);
            let curve = Curve::Tween {
                duration: l.how.seconds() as f32,
                easing: ease,
            };
            let old = match l.how {
                Arrive::Push => old.offset(-0.28 * w, 0.0).offset_motion(curve),
                Arrive::Pop => pushed_shadow(old.offset(w, 0.0).offset_motion(curve)),
                _ => old.opacity(0.0).opacity_motion(Curve::Tween {
                    duration: 0.14,
                    easing: Easing::EASE_OUT,
                }),
            };
            let current = entering(current, s.arrive, &screen)
                .offset(0.0, 0.0)
                .offset_motion(curve);
            if l.how == Arrive::Pop {
                layers.push(current);
                layers.push(old);
            } else {
                layers.push(old);
                layers.push(current);
            }
        }
        None => {
            let mut current = entering(current, s.arrive, &screen);
            if let Some(e) = edge {
                current = pushed_shadow(current.offset(e.dx, 0.0).offset_motion(follow(&e)));
            }
            layers.push(current);
        }
    }
    pages = pages.children(layers);
    el().key("root")
        .w_full()
        .h_full()
        .fill(t.background)
        .child(pages)
        .child(chrome::drawers(s, &screen, &t))
        .child(chrome::undo(s, &screen, &t))
        .children(chrome::flyer(s, &screen, &t, cx))
        .child(motion_preference(cx.is_reduced_motion()))
}

/// Keeps Reduce Motion in the state for what the app moves itself (pages, the envelope): mounted
/// again, under another key, whenever the setting changes.
fn motion_preference(still: bool) -> El {
    el().key(if still {
        "motion-reduced"
    } else {
        "motion-full"
    })
    .on_mount(move |s: &mut State, _: &mut Tx| s.reduce_motion = still)
    .a11y_hidden()
}

/// The screen's size and the safe area's top and bottom.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
}

fn page(s: &State, page: Page, key: u64, screen: &Screen, t: &Theme, cx: &mut Cx<State>) -> El {
    match page {
        Page::List(d) => list::page(s, d, key, screen, t, cx),
        Page::Thread { id, from } => thread::page(s, id, from, key, screen, t),
    }
}

/// The current page, as it comes on.
fn entering(page: El, how: Arrive, screen: &Screen) -> El {
    let ease = Easing::cubic(0.2, 0.8, 0.2, 1.0);
    let enter = match how {
        Arrive::Still => return page.transition(Transition::none()),
        Arrive::Push => Transition::offset(screen.w, 0.0),
        Arrive::Pop => Transition::offset(-0.28 * screen.w, 0.0),
        Arrive::Rise => Transition::offset(0.0, 0.45 * screen.h).combined(Transition::opacity()),
    };
    let page = if how == Arrive::Push {
        pushed_shadow(page)
    } else {
        page
    };
    page.transition(Transition::asymmetric(enter, Transition::none()))
        .transition_motion(
            Curve::Tween {
                duration: how.seconds() as f32,
                easing: ease,
            },
            Curve::Instant,
        )
}

/// The shadow along the left of a page sliding over another.
fn pushed_shadow(page: El) -> El {
    page.box_shadow(rune::Shadow {
        x: -10.0,
        y: 0.0,
        blur: 30.0,
        spread: 0.0,
        color: rune::oklcha(0.0, 0.0, 0.0, 0.10),
        inset: false,
    })
}

// ---- Starting ----

static FONTS: [&[u8]; 5] = [
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Italic.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
];

/// Where the database is: on a phone, the app's Library; elsewhere `--db <path>`, or a scratch
/// file, never the Mac app's.
fn database_path() -> Option<PathBuf> {
    if cfg!(target_os = "ios") {
        let home = std::env::var_os("HOME")?;
        return Some(PathBuf::from(home).join("Library/Application Support/waterway-poc.sqlite"));
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|a| a == "--db") {
        return args.get(at + 1).map(PathBuf::from);
    }
    // Headless snapshots and scripts start from the seed every time.
    if args
        .iter()
        .any(|a| a.starts_with("--snap") || a.starts_with("--script") || a.starts_with("--tree"))
    {
        return None;
    }
    Some(std::env::temp_dir().join("waterway-ios-poc.sqlite"))
}

/// A named state for headless snapshots (`--scene`).
type Scene = (&'static str, fn(&mut State));

const SCENES: &[Scene] = &[
    ("list", |_| {}),
    ("thread", |s| {
        s.page = Page::Thread {
            id: 7,
            from: Drawer::SortThrough,
        }
    }),
    ("message", |s| {
        s.page = Page::Thread {
            id: 2,
            from: Drawer::SortThrough,
        }
    }),
    ("new-sender", |s| {
        s.page = Page::Thread {
            id: 4,
            from: Drawer::SortThrough,
        }
    }),
    ("later", |s| s.page = Page::List(Drawer::GetBackTo)),
    ("archive", |s| s.page = Page::List(Drawer::Archive)),
    ("empty", |s| {
        for id in s.mail.threads_in(Mailbox::Inbox) {
            s.mail.move_thread(id, Mailbox::Archive);
        }
    }),
    ("swipe", |s| {
        s.swipe = Some(Swipe {
            thread: 1,
            dx: -158.0,
            armed: true,
            back_until: None,
        })
    }),
];

pub fn app() -> App<State> {
    App::new(AppSpec {
        fonts: &FONTS,
        families: ("Atkinson Hyperlegible Next", "ui-monospace"),
        poll: Some(poll),
        scenes: SCENES,
        ..AppSpec::new("Waterway", (393.0, 852.0), State::open, view)
    })
}

pub fn start() {
    app().run();
}

#[cfg(test)]
mod touch_tests {
    //! A finger on the screen, as on a phone: rows against the list's scroll, taps, the edge.

    use rune::{Env, Runtime, TouchPhase};

    use super::*;

    fn phone(page: Page) -> (Runtime<State>, f64) {
        let mut s = State::new(Mail::in_memory());
        s.page = page;
        let mut rt = Runtime::new(s, view, (402.0, 874.0), Env::new(false, 2.0));
        rt.frame(0.0);
        rt.frame(1.0);
        (rt, 1.0)
    }

    /// Drags one finger from `from` to `to` over 0.3 s, a frame at a time.
    fn drag(rt: &mut Runtime<State>, t: &mut f64, from: [f32; 2], to: [f32; 2]) {
        rt.touch(1, TouchPhase::Started, from[0], from[1], *t);
        for i in 1..=18 {
            let k = i as f32 / 18.0;
            *t += 1.0 / 60.0;
            rt.touch(
                1,
                TouchPhase::Moved,
                from[0] + (to[0] - from[0]) * k,
                from[1] + (to[1] - from[1]) * k,
                *t,
            );
            rt.frame(*t);
        }
        rt.touch(1, TouchPhase::Ended, to[0], to[1], *t);
        settle(rt, t, 0.2);
    }

    fn settle(rt: &mut Runtime<State>, t: &mut f64, secs: f64) {
        let end = *t + secs;
        while *t < end {
            *t += 1.0 / 60.0;
            rt.frame(*t);
        }
    }

    #[test]
    fn a_row_dragged_up_scrolls_the_list() {
        let (mut rt, mut t) = phone(Page::List(Drawer::SortThrough));
        drag(&mut rt, &mut t, [200.0, 600.0], [204.0, 300.0]);
        assert!(rt.state.swipe.is_none() && rt.state.flight.is_none());
        assert!(
            rt.state
                .scrolled
                .get(&Drawer::SortThrough)
                .copied()
                .unwrap_or(0.0)
                > 100.0
        );
    }

    #[test]
    fn a_row_dragged_left_goes_to_the_archive() {
        let (mut rt, mut t) = phone(Page::List(Drawer::SortThrough));
        drag(&mut rt, &mut t, [330.0, 180.0], [40.0, 186.0]);
        assert_eq!(rt.state.mail.mailbox_of(1), Some(Mailbox::Archive));
        assert!(rt.state.flight.is_some());
        assert_eq!(
            rt.state.undo.as_ref().map(|u| u.text.as_str()),
            Some("Moved to Archive")
        );
    }

    #[test]
    fn blocking_blocks_who_the_band_names() {
        // Emma wrote into someone else's thread: Block on her band is hers, not its first
        // writer's.
        let (mut rt, t) = phone(Page::Thread {
            id: 1,
            from: Drawer::SortThrough,
        });
        let first = rt.state.mail.messages(1).find(|e| !e.sent).map(|e| e.from);
        assert_ne!(first, Some(7));
        // With no envelope to wait for, it's done at once.
        rt.state.reduce_motion = true;
        rt.state.file(
            1,
            Filing::Blocked(7),
            [12.0, 200.0, 369.0, 400.0],
            false,
            Some(Drawer::SortThrough),
            t,
        );
        assert!(rt.state.mail.contact(7).unwrap().blocked);
        assert!(!rt.state.mail.contact(first.unwrap()).unwrap().blocked);
        assert!(rt.state.counts.is_none() && rt.state.flight.is_none());
    }

    #[test]
    fn a_row_dragged_a_little_springs_back() {
        let (mut rt, mut t) = phone(Page::List(Drawer::SortThrough));
        drag(&mut rt, &mut t, [200.0, 180.0], [290.0, 182.0]);
        assert_eq!(rt.state.mail.mailbox_of(1), Some(Mailbox::Inbox));
        assert!(rt.state.flight.is_none());
    }

    #[test]
    fn a_tapped_row_opens_and_the_edge_goes_back() {
        let (mut rt, mut t) = phone(Page::List(Drawer::SortThrough));
        rt.touch(1, TouchPhase::Started, 200.0, 180.0, t);
        rt.touch(1, TouchPhase::Ended, 200.0, 180.0, t + 0.08);
        settle(&mut rt, &mut t, 0.6);
        assert_eq!(
            rt.state.page,
            Page::Thread {
                id: 1,
                from: Drawer::SortThrough
            }
        );
        drag(&mut rt, &mut t, [4.0, 500.0], [250.0, 505.0]);
        assert_eq!(rt.state.page, Page::List(Drawer::SortThrough));
    }

    #[test]
    fn with_reduce_motion_a_row_files_without_flying() {
        let mut s = State::new(Mail::in_memory());
        s.page = Page::List(Drawer::SortThrough);
        let mut rt = Runtime::new(s, view, (402.0, 874.0), Env::new(false, 2.0));
        rt.set_system_reduced_motion(true);
        let mut t = 0.0;
        rt.frame(t);
        assert!(rt.state.reduce_motion);
        drag(&mut rt, &mut t, [330.0, 180.0], [40.0, 186.0]);
        assert_eq!(rt.state.mail.mailbox_of(1), Some(Mailbox::Archive));
        assert!(rt.state.flight.is_none());
    }

    #[test]
    fn reading_a_drawer_files_the_thread_and_goes_on() {
        let (mut rt, mut t) = phone(Page::Thread {
            id: 2,
            from: Drawer::SortThrough,
        });
        let (x, y) = rt.find(Drawer::GetBackTo.key()).expect("the drawer");
        rt.touch(1, TouchPhase::Started, x, y, t);
        rt.touch(1, TouchPhase::Ended, x, y, t + 0.08);
        settle(&mut rt, &mut t, 0.1);
        assert_eq!(rt.state.mail.mailbox_of(2), Some(Mailbox::Later));
    }
}

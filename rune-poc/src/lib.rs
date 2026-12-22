//! Waterway's message editor and its animations in Rune, to hold against the Mac app's gpui ones
//! (`doc/rune-vs-gpui.md` does). `README.md` says how to run it.
//!
//! The domain modules under `#[path]` are Waterway's own files, compiled as they are.

#[path = "../../core/src/address.rs"]
#[allow(dead_code)]
mod address;
mod compose;
mod flight;
mod fold;
#[allow(dead_code)]
mod icons;
#[path = "../../core/src/languages.rs"]
#[allow(dead_code)]
mod languages;
mod links;
mod look;
mod mail;
mod pages;
mod recipients;
mod spelling;
#[path = "../../ios/src/theme.rs"]
#[allow(dead_code)]
mod theme;
mod walk;

#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use rune::{App, AppSpec, Color, KeyEvent, LineCap, Live, Shape, Tx, Waker};

use compose::{Compose, Draft, Outgoing};
use flight::{Direction, Flight};
use fold::Folds;
pub(crate) use mail::Drawer;
use mail::Email;
use spelling::Spelling;

/// How long a message is open before it's read, and its corners unfold.
const READ_AFTER: f64 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    List(Drawer),
    Message(u32),
    Compose,
}

/// What ⌘Z takes back, out of a text field.
#[derive(Clone, Debug)]
enum Undone {
    Moved { id: u32, from: Drawer },
    Discarded(Box<Draft>),
}

pub struct State {
    page: Page,
    mail: Vec<Email>,
    selected: usize,
    compose: Option<Compose>,
    /// The page the message being written was opened from.
    back_to: Page,
    /// A draft closed and kept, to go on with.
    draft: Option<Draft>,
    sent: Vec<Outgoing>,
    spelling: Spelling,
    /// The dictionaries, being read on a thread of their own.
    loading: Option<Receiver<Spelling>>,
    /// Seconds, the frame's.
    clock: f64,
    folds: Folds,
    flight: Option<Flight>,
    undo: Vec<Undone>,
    /// When the message open is read.
    read_at: Option<f64>,
    /// Where the sheet open, or written on, is drawn in the window: Rune keeps it up to date as
    /// it's scrolled, with no view run. An envelope starts from there.
    sheet_at: Live<[f32; 4]>,
    /// Reduce Motion: nothing flies nor folds.
    still: bool,
}

impl State {
    fn new(spelling: Spelling) -> Self {
        State {
            page: Page::List(Drawer::SortThrough),
            mail: mail::sample(),
            selected: 0,
            compose: None,
            back_to: Page::List(Drawer::SortThrough),
            draft: None,
            sent: Vec::new(),
            spelling,
            loading: None,
            clock: 0.,
            folds: Folds::default(),
            flight: None,
            undo: Vec::new(),
            read_at: None,
            sheet_at: Live::new([0.; 4]),
            still: false,
        }
    }

    fn email(&self, id: u32) -> Option<&Email> {
        self.mail.iter().find(|email| email.id == id)
    }

    fn listed(&self, drawer: Drawer) -> Vec<&Email> {
        self.mail
            .iter()
            .filter(|email| email.drawer == drawer)
            .collect()
    }

    // ---- Writing ----

    fn write(&mut self, compose: Compose, tx: &mut Tx) {
        let field = if compose.to.text.is_empty() {
            "to"
        } else {
            "body"
        };
        self.compose = Some(compose);
        if self.page != Page::Compose {
            self.back_to = self.page;
        }
        self.page = Page::Compose;
        tx.focus_when_shown(field, false);
    }

    fn reply(&mut self, id: u32, tx: &mut Tx) {
        if let Some(email) = self.email(id) {
            let reply = Compose::reply(&email.from, &email.subject, &email.html);
            self.write(reply, tx);
        }
    }

    /// Escape, ⌘W: the draft is kept, if there's anything in it.
    pub(crate) fn close_compose(&mut self, tx: &mut Tx) {
        if let Some(compose) = self.compose.take() {
            self.draft = (!compose.is_blank()).then(|| compose.draft());
            self.page = self.back_to;
            tx.blur();
        }
    }

    pub(crate) fn ask_to_discard(&mut self, tx: &mut Tx) {
        if let Some(compose) = self.compose.as_mut() {
            compose.asking = true;
            if compose.is_blank() {
                self.discard(tx);
            }
        }
    }

    pub(crate) fn discard(&mut self, tx: &mut Tx) {
        if let Some(compose) = self.compose.take() {
            if !compose.is_blank() {
                self.undo.push(Undone::Discarded(Box::new(compose.draft())));
            }
            self.draft = None;
            self.page = self.back_to;
            tx.blur();
        }
    }

    /// Sent, its sheet folds up into an envelope and flies to Sent.
    pub(crate) fn send(&mut self, tx: &mut Tx) {
        let Some(compose) = self.compose.as_mut() else {
            return;
        };
        let outgoing = match compose.outgoing() {
            Ok(outgoing) => outgoing,
            Err(why) => {
                compose.error = Some(why);
                return;
            }
        };
        let id = self.mail.iter().map(|email| email.id).max().unwrap_or(0) + 1;
        self.mail.push(Email {
            id,
            from: outgoing.to[0].clone(),
            subject: outgoing.subject.clone(),
            html: outgoing.html.clone(),
            unread: false,
            drawer: Drawer::Sent,
        });
        self.sent.push(outgoing);
        self.compose = None;
        self.draft = None;
        self.page = self.back_to;
        self.fly(id, false, Drawer::Sent, Direction::Away, tx);
        tx.blur();
    }

    // ---- Moving ----

    fn fly(&mut self, id: u32, in_list: bool, to: Drawer, direction: Direction, tx: &mut Tx) {
        if self.still {
            return;
        }
        self.flight = Some(Flight {
            id,
            in_list,
            from: Cell::new((!in_list).then(|| self.sheet_at.get())),
            to,
            started: tx.clock(),
            direction,
        });
        tx.request_poll();
    }

    /// The message selected, or open, to `to`.
    fn file(&mut self, to: Drawer, tx: &mut Tx) {
        let (id, in_list) = match self.page {
            Page::List(drawer) => match self.listed(drawer).get(self.selected) {
                Some(email) => (email.id, true),
                None => return,
            },
            Page::Message(id) => (id, false),
            Page::Compose => return,
        };
        let Some(email) = self.mail.iter_mut().find(|email| email.id == id) else {
            return;
        };
        let from = email.drawer;
        if from == to {
            return;
        }
        let place = { self.mail.iter() }
            .filter(|email| email.drawer == from)
            .position(|email| email.id == id)
            .unwrap_or(0);
        self.mail
            .iter_mut()
            .filter(|email| email.id == id)
            .for_each(|email| email.drawer = to);
        self.undo.push(Undone::Moved { id, from });
        let left = self.listed(from).len();
        if !in_list {
            // On to the next message, or back to the list.
            let next = self
                .listed(from)
                .get(place.min(left.saturating_sub(1)))
                .map(|e| e.id);
            self.read_at = None;
            match next {
                Some(next) => self.open(next, tx),
                None => self.page = Page::List(from),
            }
        }
        self.selected = place.min(left.saturating_sub(1));
        self.fly(id, in_list, to, Direction::Away, tx);
    }

    fn undo(&mut self, tx: &mut Tx) {
        match self.undo.pop() {
            Some(Undone::Moved { id, from }) => {
                let Some(email) = self.mail.iter_mut().find(|email| email.id == id) else {
                    return;
                };
                let to = std::mem::replace(&mut email.drawer, from);
                self.page = Page::List(from);
                let listed = self.listed(from);
                self.selected = listed.iter().position(|email| email.id == id).unwrap_or(0);
                self.fly(id, true, to, Direction::Back, tx);
            }
            Some(Undone::Discarded(draft)) => {
                let compose = Compose::from_draft(&draft, &self.spelling);
                self.write(compose, tx);
            }
            None => {}
        }
    }

    // ---- Reading ----

    fn open(&mut self, id: u32, tx: &mut Tx) {
        self.page = Page::Message(id);
        let unread = self.email(id).is_some_and(|email| email.unread);
        self.read_at = unread.then(|| tx.clock() + READ_AFTER);
        if let Some(at) = self.read_at {
            tx.wake_at(at);
        }
    }

    /// Read, or unread again: its corners unfold, or fold.
    fn mark(&mut self, id: u32, unread: bool, tx: &mut Tx) {
        let mut mail = self.mail.iter_mut();
        if let Some(email) = mail.find(|email| email.id == id && email.unread != unread) {
            email.unread = unread;
            self.folds.turn(id, unread, tx.clock(), self.still);
            tx.request_poll();
        }
        self.read_at = None;
    }

    fn at_keys(&self) -> Option<u32> {
        match self.page {
            Page::List(drawer) => self.listed(drawer).get(self.selected).map(|email| email.id),
            Page::Message(id) => Some(id),
            Page::Compose => None,
        }
    }
}

/// The keys no field has taken.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    if s.page == Page::Compose {
        return false;
    }
    if event.is_command('z') && !event.mods.shift {
        s.undo(tx);
        return true;
    }
    if event.is_command('n') {
        write_new(s, tx);
        return true;
    }
    let step = |s: &mut State, by: isize| {
        if let Page::List(drawer) = s.page {
            let last = s.listed(drawer).len().saturating_sub(1);
            s.selected = s.selected.saturating_add_signed(by).min(last);
        }
    };
    match &event.key {
        Key::Down => step(s, 1),
        Key::Up => step(s, -1),
        Key::Enter => {
            if let (Page::List(_), Some(id)) = (s.page, s.at_keys()) {
                s.open(id, tx);
            }
        }
        Key::Escape => {
            if let Page::Message(id) = s.page {
                let drawer = s
                    .email(id)
                    .map_or(Drawer::SortThrough, |email| email.drawer);
                s.read_at = None;
                s.page = Page::List(drawer);
            }
        }
        Key::Text(letter) if !event.mods.cmd && !event.mods.ctrl => match letter.as_str() {
            "j" => step(s, 1),
            "k" => step(s, -1),
            "a" => s.file(Drawer::Archive, tx),
            "s" => s.file(Drawer::SortThrough, tx),
            "d" => s.file(Drawer::GetBackTo, tx),
            "x" => s.file(Drawer::Spam, tx),
            "w" => write_new(s, tx),
            "r" => {
                if let Some(id) = s.at_keys() {
                    s.reply(id, tx);
                }
            }
            "m" => {
                if let Some(id) = s.at_keys() {
                    let unread = s.email(id).is_some_and(|email| email.unread);
                    s.mark(id, !unread, tx);
                }
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}

/// `w`: the draft kept, or a new message.
fn write_new(s: &mut State, tx: &mut Tx) {
    let compose = match s.draft.take() {
        Some(draft) => Compose::from_draft(&draft, &s.spelling),
        None => Compose::new(),
    };
    s.write(compose, tx);
}

/// Runs every frame something's due: the dictionaries read, the draft kept, a message read, and
/// whatever's folding or flying, a step on.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    s.clock = now;
    let mut changed = false;
    if let Some(spelling) = s
        .loading
        .as_ref()
        .and_then(|loading| loading.try_recv().ok())
    {
        s.spelling = spelling;
        s.loading = None;
        if let Some(compose) = s.compose.as_mut() {
            compose.check_spelling(&s.spelling);
        }
        changed = true;
    }
    if let Some(compose) = s.compose.as_mut() {
        changed |= compose.poll(now, tx);
    }
    if let (Some(at), Page::Message(id)) = (s.read_at, s.page) {
        if now >= at {
            s.mark(id, false, tx);
            changed = true;
        } else {
            tx.wake_at(at);
        }
    }
    let flying = s.flight.is_some();
    if s.flight.as_ref().is_some_and(|flight| flight.is_over(now)) {
        s.flight = None;
    }
    if s.folds.poll(now) || flying {
        tx.wake_after(Duration::ZERO);
        changed = true;
    }
    changed
}

/// An envelope's flap, a V across its top, as its outline.
pub(crate) fn art_flap(w: f32, h: f32, color: Color) -> Shape {
    let (x, y) = (w / 54., h / 40.);
    let path = format!(
        "M {} {} L {} {} L {} {}",
        6. * x,
        8. * y,
        27. * x,
        23. * y,
        48. * x,
        8. * y
    );
    Shape::new().stroke_svg(&path, 2.4 * x.min(y).max(0.5), LineCap::Round, color)
}

// ---- Starting ----

static FONTS: [&[u8]; 8] = [
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Italic.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-MediumItalic.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-SemiBoldItalic.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
    include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-BoldItalic.ttf"),
];

type Scene = (&'static str, fn(&mut State));

/// A message half written, in Slovak, with what a snapshot should show.
fn written(s: &mut State) {
    s.spelling = Spelling::load();
    let html = "<h2>Víkend na chate</h2><p>Ahoj Jana, <b>berieme</b> <i>teplé</i> <s>čaje</s> \
        a <code>kód</code>. Pozri <a href=\"https://example.com\">plán</a>, chatee je volná.</p>\
        <ul><li>sánky</li><li>čaj<ul><li>zelený</li></ul></li></ul><ol><li>prvý</li><li>druhý</li>\
        </ol><blockquote>Prídeš aj ty?</blockquote><p>Teším sa.</p>";
    let draft = Draft {
        to: "Jana Nováková <jana.novakova@example.sk>, nobody@example.org, pet".into(),
        cc: "deals@example.net".into(),
        bcc: String::new(),
        subject: "Silvester na chatee".into(),
        html: html.into(),
        quote: None,
        language: spelling::Language::Slovak,
        language_fixed: false,
        files: vec![compose::Attachment {
            id: 1,
            name: "Plan.pdf".into(),
            size: 482_113,
        }],
    };
    s.compose = Some(Compose::from_draft(&draft, &s.spelling));
    s.page = Page::Compose;
}

const SCENES: &[Scene] = &[
    ("list", |_| {}),
    ("message", |s| s.page = Page::Message(2)),
    ("compose", |s| {
        s.compose = Some(Compose::new());
        s.page = Page::Compose;
    }),
    ("written", written),
    ("reply", |s| {
        let email = s.mail[0].clone();
        let mut reply = Compose::reply(&email.from, &email.subject, &email.html);
        reply.quote_shown = true;
        s.compose = Some(reply);
        s.page = Page::Compose;
    }),
    ("folding", |s| {
        s.mail[0].unread = false;
        s.folds.turn(1, false, -0.2, false);
        s.folds.turn(2, false, -0.3, false);
        s.mail[1].unread = false;
    }),
];

/// With no dictionaries yet (`setup` has them read); the tests share theirs, read once.
fn open() -> State {
    #[cfg(test)]
    return State::new(test_spelling());
    #[cfg(not(test))]
    State::new(Spelling::default())
}

/// The dictionaries are read off the event thread: they take longer than a frame.
fn setup(s: &mut State, waker: Waker) {
    if s.spelling.is_loaded() {
        return;
    }
    let (send, receive) = std::sync::mpsc::channel();
    s.loading = Some(receive);
    std::thread::spawn(move || {
        if send.send(Spelling::load()).is_ok() {
            waker();
        }
    });
}

pub fn app() -> App<State> {
    App::new(AppSpec {
        fonts: &FONTS,
        families: ("Atkinson Hyperlegible Next", "ui-monospace"),
        poll: Some(poll),
        on_key: Some(key),
        setup: Some(setup),
        scenes: SCENES,
        min_size: Some((640., 420.)),
        ..AppSpec::new("Waterway in Rune", (980., 820.), open, pages::view)
    })
}

pub fn start() {
    app().run();
}

#[cfg(test)]
fn test_spelling() -> Spelling {
    static LOADED: std::sync::LazyLock<Spelling> = std::sync::LazyLock::new(Spelling::load);
    LOADED.clone()
}

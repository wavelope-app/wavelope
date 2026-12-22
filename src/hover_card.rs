//! A contact's card over a page (`contact_card::Kind::Hover`), as the mouse rests on someone's
//! name, picture or address: beside their message in a thread (`margin.rs`), in its memo
//! (`memo.rs`), the band's address (`email_view.rs`), the name on a list's row, whom a sent one's
//! to (`mail_list.rs`), their pill in To, Cc and Bcc (`pills.rs`). Each of those is one of their
//! addresses (the one a message came from, went to, a pill's), and the card shows that one
//! alone (`Of`), not the others they have: their page has them all. It shows `SHOW_AFTER` the mouse
//! has come onto one, under it, and goes `HIDE_AFTER` it has left both the card and what it's
//! for (time to get onto the card), or at once with a click beside it, a key (but a ⌘ one: ⌘C
//! copies from it), the page scrolling or another page (`HoverCard::on_page`). A click before it
//! shows (on the name, which opens their page) and it doesn't. Its picture opens their page. One
//! for each window (`HoverCard`, drawn by the window's root), found by the window's id.
//!
//! Only the mouse coming onto a name shows its card, in the window in front: not a name drawn
//! under a mouse at rest (a message come into the thread, the page gliding or scrolling), which
//! waits for the mouse to move, nor in a window behind another app's. The card goes as its
//! window does behind another.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Context, DispatchPhase, Entity, Global, HoverListenerMode, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, ScrollEvent, SharedString, Subscription, Task, WeakEntity, Window, WindowId,
    anchored, canvas, deferred, div, point, prelude::*, px,
};

use crate::LogErr;
use crate::contact_card::ContactCard;
use crate::debug_log;
use crate::mail::{self, MailEvent};
use crate::store::{ContactId, Store};
use crate::ui;

/// How long the mouse rests on a name before its card shows.
pub const SHOW_AFTER: Duration = Duration::from_millis(125);
/// How long the card stays once the mouse has left it and what it's for.
pub const HIDE_AFTER: Duration = Duration::from_millis(150);
/// Where the card is from the mouse: below it, its left edge a little to the left of it.
const BELOW: f32 = 14.;
const LEFT: f32 = 28.;

/// Whose card: a contact, as one of their addresses, the one what the mouse rests on is of (the
/// address a message came from, went to, a pill's). The card shows that address alone.
#[derive(Clone, Debug)]
pub struct Of {
    pub contact: ContactId,
    pub address: SharedString,
}

impl Of {
    pub fn new(contact: ContactId, address: impl Into<SharedString>) -> Self {
        Self {
            contact,
            address: address.into(),
        }
    }

    /// The same contact and address (its case aside, as the store has it).
    fn is(&self, other: &Of) -> bool {
        self.contact == other.contact && self.address.eq_ignore_ascii_case(&other.address)
    }
}

/// Each window's card, by the window's id.
#[derive(Default)]
struct Cards(HashMap<WindowId, WeakEntity<HoverCard>>);

impl Global for Cards {}

/// A window's card over its page: none, or one contact's.
pub struct HoverCard {
    shown: Option<Shown>,
    /// Whose name (picture, address) the mouse is on, if anyone's.
    over: Option<Of>,
    /// That name came under the mouse at rest (`moved`), or in a window behind: its card waits
    /// for the mouse to move.
    held: bool,
    /// The mouse is on the card.
    over_card: bool,
    /// Showing a card, or hiding it, once it's time.
    timer: Option<Task<()>>,
    /// What's on the page under it (a hash), as the window's root last said.
    page: Option<u64>,
    /// The mouse has moved since the window was last drawn: a name the mouse comes onto then
    /// is one it moved onto, not one drawn under it.
    moved: Rc<Cell<bool>>,
    _mail: Subscription,
    _keys: Subscription,
    _activation: Subscription,
}

struct Shown {
    of: Of,
    card: Entity<ContactCard>,
    /// Where the mouse was as it came onto what it's for.
    at: Point<Pixels>,
}

impl HoverCard {
    /// `window`'s card (its root draws it).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let window_id = window.window_handle().window_id();
        let cards = cx.default_global::<Cards>();
        cards.0.retain(|_, card| card.upgrade().is_some());
        cards.0.insert(window_id, this);
        // A key in its window (but a ⌘ one: ⌘C copies from it) hides it: j and k go on to
        // another message, from under it.
        let _keys = cx.observe_keystrokes(move |card: &mut Self, event, window, cx| {
            if window.window_handle().window_id() == window_id
                && !event.keystroke.modifiers.platform
            {
                card.dismiss(cx);
            }
        });
        // A change to the contact (the switch, saved in the editor) shows on it.
        let _mail = cx.subscribe(&mail::mail(cx), |this: &mut Self, _, event, cx| {
            if matches!(event, MailEvent::Changed) {
                this.refresh(cx);
            }
        });
        // Its window behind another app's: it goes.
        let _activation = cx.observe_window_activation(window, |card, window, cx| {
            if !window.is_window_active() {
                card.dismiss(cx);
            }
        });
        Self {
            shown: None,
            over: None,
            held: false,
            over_card: false,
            timer: None,
            page: None,
            moved: Rc::default(),
            _mail,
            _keys,
            _activation,
        }
    }

    /// Whether the card shown is `of`'s.
    fn showing(&self, of: &Of) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.of.is(of))
    }

    /// Whether the mouse is on `of`'s name (picture, address).
    fn is_over(&self, of: &Of) -> bool {
        self.over.as_ref().is_some_and(|over| over.is(of))
    }

    /// The mouse came onto (`hovered`) or left `of`'s name (picture, address), at `at`. Its card
    /// shows after a moment if the mouse moved onto it (`show`), or once it moves on it.
    fn over(
        &mut self,
        of: Of,
        hovered: bool,
        at: Point<Pixels>,
        show: bool,
        cx: &mut Context<Self>,
    ) {
        if hovered {
            self.over = Some(of.clone());
            self.held = !show;
            if self.showing(&of) {
                self.timer = None;
            } else if show {
                self.show_later(of, at, cx);
            } else {
                // Another's card, shown, goes: the mouse isn't on their name any more.
                self.hide_later(cx);
            }
        } else if self.is_over(&of) {
            self.over = None;
            self.held = false;
            self.hide_later(cx);
        }
    }

    /// The mouse moved in the window, in front: the name it's been on since one was drawn under
    /// it shows its card after a moment, as if it had just come onto it.
    fn mouse_moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.held) {
            return;
        }
        if let Some(of) = self.over.clone().filter(|of| !self.showing(of)) {
            self.show_later(of, at, cx);
        }
    }

    /// Shows `of`'s card after `SHOW_AFTER`, if the mouse is still on their name by then.
    fn show_later(&mut self, of: Of, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_AFTER).await;
            this.update(cx, |this, cx| {
                if this.is_over(&of) {
                    this.show(of, at, cx);
                }
            })
            .ok();
        }));
    }

    fn over_card(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.over_card = hovered;
        if !hovered {
            self.hide_later(cx);
        }
    }

    /// Hides it after `HIDE_AFTER`, if the mouse isn't back on it or the name it's for by then.
    fn hide_later(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_none() {
            self.timer = None;
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_AFTER).await;
            this.update(cx, |this, cx| {
                let on_its_name = this.over.as_ref().is_some_and(|over| this.showing(over));
                if !on_its_name && !this.over_card {
                    this.hide(cx);
                }
            })
            .ok();
        }));
    }

    fn show(&mut self, of: Of, at: Point<Pixels>, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let Some(contact) = (store.contact(of.contact).log_err("read a contact")).flatten() else {
            return;
        };
        self.hide(cx);
        let card = cx.new(|cx| ContactCard::hover(contact, of.address.clone(), cx));
        debug_log(format_args!(
            "showed the card of contact {} for {}",
            of.contact, of.address
        ));
        self.shown = Some(Shown { of, card, at });
        cx.notify();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.over_card = false;
        if let Some(shown) = self.shown.take() {
            debug_log(format_args!("hid the card of contact {}", shown.of.contact));
            cx.notify();
        }
    }

    /// Hides it, and forgets what the mouse is on: nothing shows till it comes onto a name again
    /// (a click, a key, another page).
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.over = None;
        self.held = false;
        self.hide(cx);
    }

    /// The window's root says what's on its page as it draws it: if it's another page, the
    /// card (or one about to show) was for what was on the last one, and goes. What it's for may
    /// be gone with no word that the mouse has left it.
    pub fn on_page(&mut self, page: impl Hash, cx: &mut Context<Self>) {
        let mut hasher = DefaultHasher::new();
        page.hash(&mut hasher);
        let page = Some(hasher.finish());
        if self.page != page {
            if self.page.is_some() {
                self.dismiss(cx);
            }
            self.page = page;
        }
    }

    /// Shows the contact as they are now, or hides the card if they're gone.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let card = shown.card.clone();
        let id = shown.of.contact;
        match cx
            .global::<Store>()
            .contact(id)
            .log_err("read a contact")
            .flatten()
        {
            Some(contact) => card.update(cx, |card, cx| card.set(contact, cx)),
            None => self.hide(cx),
        }
    }
}

impl Render for HoverCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        // The mouse's moves, before the names under it hear of them (capture), from one drawing
        // of the window to the next: what comes under a mouse at rest is drawn there.
        let moves = {
            let card = this.clone();
            let moved = self.moved.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    moved.set(false);
                    let card = card.clone();
                    let moved = moved.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || !in_front(window) {
                            return;
                        }
                        moved.set(true);
                        let at = event.position;
                        card.update(cx, |card, cx| card.mouse_moved(at, cx)).ok();
                    });
                },
            )
        };
        let Some(shown) = &self.shown else {
            // A click anywhere, before it shows: no card. A click on the name opens their page,
            // and the card would show over it.
            let cancel = canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let card = this.clone();
                    window.on_mouse_event(move |_: &MouseDownEvent, _, _, cx| {
                        card.update(cx, |card, cx| card.dismiss(cx)).ok();
                    });
                },
            );
            return div().absolute().child(moves).child(cancel);
        };
        let at = point(shown.at.x - px(LEFT), shown.at.y + px(BELOW));
        // A click beside it or a scroll hides it at once (a key too: `new`).
        let dismiss = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let card = this.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, _, _, cx| {
                    if !bounds.contains(&event.position) {
                        card.update(cx, |card, cx| card.dismiss(cx)).ok();
                    }
                });
                let card = this.clone();
                window.on_mouse_event(move |event: &ScrollEvent, _, _, cx| {
                    if !bounds.contains(&event.position) {
                        card.update(cx, |card, cx| card.dismiss(cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div().absolute().child(moves).child(
            deferred(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .id("hover card")
                            .occlude()
                            .relative()
                            // A key (⌘C, copying from it) doesn't take the mouse off it, as
                            // gpui has it by default (until the mouse moves again).
                            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                this.over_card(*hovered, cx)
                            }))
                            .child(shown.card.clone())
                            .child(dismiss),
                    ),
            )
            .priority(ui::layer::MENUS),
        )
    }
}

/// Whether `window` is in front, taking the keys: off screen, where the window never does,
/// as if it were.
pub fn in_front(window: &Window) -> bool {
    window.is_window_active() || crate::off_screen()
}

fn of(window: &Window, cx: &App) -> Option<Entity<HoverCard>> {
    let cards = cx.try_global::<Cards>()?;
    cards.0.get(&window.window_handle().window_id())?.upgrade()
}

/// The mouse came onto (`hovered`) or left the name, picture or address in `window` of `whose`
/// (a contact, as one of their addresses): after a moment, their card shows there (or goes).
pub fn over(whose: Of, hovered: bool, window: &mut Window, cx: &mut App) {
    let Some(card) = of(window, cx) else {
        return;
    };
    let at = window.mouse_position();
    let active = in_front(window);
    card.update(cx, |card, cx| {
        let show = active && card.moved.get();
        card.over(whose, hovered, at, show, cx)
    });
}

/// The same, for an address: its contact's, if it has one.
pub fn over_address(address: &str, hovered: bool, window: &mut Window, cx: &mut App) {
    let store = cx.global::<Store>();
    if let Some(id) = store
        .contact_of(address)
        .log_err("find a contact")
        .flatten()
    {
        over(Of::new(id, address.to_string()), hovered, window, cx);
    }
}

/// Hides the card in every window (its Edit, or its picture, opening a page in the main window).
pub fn hide_all(cx: &mut App) {
    let cards: Vec<_> = cx
        .try_global::<Cards>()
        .map(|cards| cards.0.values().filter_map(WeakEntity::upgrade).collect())
        .unwrap_or_default();
    for card in cards {
        card.update(cx, |card, cx| card.dismiss(cx));
    }
}

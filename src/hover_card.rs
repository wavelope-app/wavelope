//! A contact's card over a page (`contact_card::Kind::Hover`), as the mouse rests on someone's
//! name, picture or address: beside their message in a thread (`margin.rs`), in its memo
//! (`memo.rs`), the band's address (`email_view.rs`), the name on a list's row, whom a sent one's
//! to (`mail_list.rs`), their pill in To, Cc and Bcc (`pills.rs`). It shows `SHOW_AFTER` the mouse
//! has come onto one, under it, and goes `HIDE_AFTER` it has left both the card and what it's
//! for (time to get onto the card), or at once with a click beside it, a key (but a ⌘ one: ⌘C
//! copies from it), the page scrolling or another page (`HoverCard::on_page`). A click before it
//! shows (on the name, which opens their page) and it doesn't. Its picture opens their page. One
//! for each window (`HoverCard`, drawn by the window's root), found by the window's id.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use gpui::{
    App, Context, Entity, Global, HoverListenerMode, MouseDownEvent, Pixels, Point, ScrollEvent,
    Subscription, Task, WeakEntity, Window, WindowId, anchored, canvas, deferred, div, point,
    prelude::*, px,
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

/// Each window's card, by the window's id.
#[derive(Default)]
struct Cards(HashMap<WindowId, WeakEntity<HoverCard>>);

impl Global for Cards {}

/// A window's card over its page: none, or one contact's.
pub struct HoverCard {
    shown: Option<Shown>,
    /// Whose name (picture, address) the mouse is on, if anyone's.
    over: Option<ContactId>,
    /// The mouse is on the card.
    over_card: bool,
    /// Showing a card, or hiding it, once it's time.
    timer: Option<Task<()>>,
    /// What's on the page under it (a hash), as the window's root last said.
    page: Option<u64>,
    _mail: Subscription,
    _keys: Subscription,
}

struct Shown {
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
        Self {
            shown: None,
            over: None,
            over_card: false,
            timer: None,
            page: None,
            _mail,
            _keys,
        }
    }

    fn shown_contact(&self, cx: &App) -> Option<ContactId> {
        self.shown.as_ref().map(|shown| shown.card.read(cx).id())
    }

    /// The mouse came onto (`hovered`) or left contact `id`'s name (picture, address), at `at`.
    fn over(&mut self, id: ContactId, hovered: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        if hovered {
            self.over = Some(id);
            if self.shown_contact(cx) == Some(id) {
                self.timer = None;
                return;
            }
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SHOW_AFTER).await;
                this.update(cx, |this, cx| {
                    if this.over == Some(id) {
                        this.show(id, at, cx);
                    }
                })
                .ok();
            }));
        } else if self.over == Some(id) {
            self.over = None;
            self.hide_later(cx);
        }
    }

    fn over_card(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.over_card = hovered;
        if !hovered {
            self.hide_later(cx);
        }
    }

    /// Hides it after `HIDE_AFTER`, if the mouse isn't back on it or what it's for by then.
    fn hide_later(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_none() {
            self.timer = None;
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_AFTER).await;
            this.update(cx, |this, cx| {
                if this.over.is_none() && !this.over_card {
                    this.hide(cx);
                }
            })
            .ok();
        }));
    }

    fn show(&mut self, id: ContactId, at: Point<Pixels>, cx: &mut Context<Self>) {
        let store = cx.global::<Store>();
        let Some(contact) = store.contact(id).log_err("read a contact").flatten() else {
            return;
        };
        self.hide(cx);
        let card = cx.new(|cx| ContactCard::hover(contact, cx));
        self.shown = Some(Shown { card, at });
        debug_log(format_args!("showed the card of contact {id}"));
        cx.notify();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.over_card = false;
        if let Some(id) = self.shown_contact(cx) {
            self.shown = None;
            debug_log(format_args!("hid the card of contact {id}"));
            cx.notify();
        }
    }

    /// Hides it, and forgets what the mouse is on: nothing shows till it comes onto a name again
    /// (a click, a key, another page).
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.over = None;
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
        let id = card.read(cx).id();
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
            return div().absolute().child(cancel);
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
        div().absolute().child(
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

fn of(window: &Window, cx: &App) -> Option<Entity<HoverCard>> {
    let cards = cx.try_global::<Cards>()?;
    cards.0.get(&window.window_handle().window_id())?.upgrade()
}

/// The mouse came onto (`hovered`) or left contact `id`'s name, picture or address in `window`:
/// after a moment, their card shows there (or goes).
pub fn over(id: ContactId, hovered: bool, window: &mut Window, cx: &mut App) {
    let Some(card) = of(window, cx) else {
        return;
    };
    let at = window.mouse_position();
    card.update(cx, |card, cx| card.over(id, hovered, at, cx));
}

/// The same, for an address: its contact's, if it has one.
pub fn over_address(address: &str, hovered: bool, window: &mut Window, cx: &mut App) {
    let store = cx.global::<Store>();
    if let Some(id) = store
        .contact_of(address)
        .log_err("find a contact")
        .flatten()
    {
        over(id, hovered, window, cx);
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

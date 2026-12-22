//! The animation of a message leaving for another mailbox (archived, spam, trash, news). It
//! shrinks where it is into an envelope: its row in a list, drawn smaller and smaller (its text
//! too), the rows under it rising into the room it leaves (`room`, `MailList`); or the sheet it's
//! open on, its text fading off as the next message's page slides up into its place (`fading`,
//! `rising`, `Root`). The envelope lifts off and flies to the mailbox's drawer (come up for it,
//! if the page doesn't show it: `root::drawers::Visit`; or its tab), which swallows it: it grows
//! and shrinks back, as if it just ate something.
//!
//! Undo plays it backwards: the drawer spits the envelope out, it flies back to where the message
//! shows again (in a list, the rows parting to make room for it), and grows back into it. Spam
//! turns the letter red as it shrinks.
//!
//! Several rows going together (marked, or a count's) each shrink into an envelope of their own,
//! and these gather into the one that flies as it lifts off (`Flight::others`, `GATHER_END`).
//! Undone, the one that comes back out of the drawer splits into them on its way, and each grows
//! back into its row.
//!
//! Sending (or keeping a draft) shrinks the sheet written on the same way, and its envelope flies
//! to the Sent (or Drafts) drawer. A reply, written at the bottom of its thread, stays there: the
//! message sent shows in its place at once (`EmailView`), with nothing flying.
//!
//! A contact moved to another of Contacts' drawers (`q`, `s`, `e`) has their picture fly there
//! instead (`Cargo::Picture`): their card folds onto it (`card`, `render_fold`), on the index or
//! their page, and it lifts off as an envelope does. A card leaving the index gives up its room as
//! a row does; one that stays (their page, a search's results) unfolds again once the picture's
//! in the drawer. Undo flies the picture back, and the card unfolds out of it. Several contacts'
//! pictures gather into the one that flies, and split from it as they come back, as envelopes do.
//!
//! All of it runs on one clock (`Flight::started`); `frame`, `room`, `gulp_scale` and the rest say
//! where things are at a moment, and the main window (and its list) draws that each frame while a
//! flight is on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyWindowHandle, Bounds, Hsla, Pixels, Point, Size, canvas, div, point, prelude::*,
    px, size,
};

use crate::margin;
use crate::navigation::Drawer;
use crate::store::{ContactId, EmailId, Mailbox};
use crate::theme::{self, Theme};
use crate::ui::icon;

/// The message has shrunk into its envelope, which lifts off.
pub const SHRINK_END: f32 = 340.;
/// The room a row took in a list has closed up (`room`).
const CLOSE_END: f32 = 640.;
/// The envelopes of rows going together are one, on its way (`Flight::gathering`).
const GATHER_END: f32 = 560.;
/// The envelope is in the drawer.
const FLY_END: f32 = 820.;
/// Back, the message's sheet shows again on the paper the envelope grew back into, its text
/// fading in.
const LAND_FADE: f32 = 100.;
/// The drawer (or tab) starts to swallow as the envelope reaches it.
const GULP_START: f32 = 760.;
const GULP_END: f32 = 1160.;
/// How much the drawer grows at most.
const GULP_GROWTH: f32 = 0.26;
/// A message's page gone on from fades out this fast, as the next one slides up into its place
/// from this far down the page (of its height).
const FADE_END: f32 = 140.;
const RISE_END: f32 = 560.;
const RISE_FROM: f32 = 0.45;

/// The envelope, when it lifts off and when it arrives.
pub const ENVELOPE: (f32, f32) = (54., 40.);
const ENVELOPE_ARRIVING: (f32, f32) = (24., 18.);
/// Its corners, rounder than a sheet's (square), and as it arrives.
const ENVELOPE_RADIUS: f32 = 7.;
const ENVELOPE_RADIUS_ARRIVING: f32 = 4.;
/// A contact's picture as it arrives in their drawer (it lifts off as big as it was drawn).
const PICTURE_ARRIVING: f32 = 24.;
/// Back, a card that stays where it is fades out this fast before its picture comes back to it.
const CARD_FADE: f32 = 120.;

/// Where a message's envelope starts from: its sheet, where it was in a window.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    pub window: AnyWindowHandle,
    pub bounds: Bounds<Pixels>,
}

/// The message an envelope is flying back to: its row or sheet stays hidden until it lands (a
/// row's room closed up until then, and opening as it comes). Shared by the main window with its
/// list and the message open in it.
pub type Landing = Rc<Cell<Option<Arrival>>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub id: EmailId,
    /// When the flight back started: `None` while it waits for the message to show.
    pub since: Option<Instant>,
    /// Back from Spam: red as it starts to grow.
    pub spam: bool,
}

impl Arrival {
    /// How far the message is from being back, `now` (as `Flight::away`, the same moves last
    /// first): before the flight back starts, all the way.
    pub fn away(&self, now: Instant) -> f32 {
        match self.since {
            Some(since) => away_back(elapsed(since, now)).unwrap_or(0.),
            None => FLY_END,
        }
    }

    /// How much of its sheet shows (on a page): none until the paper is back where it was, then
    /// its text fading in over it.
    pub fn shown(&self, now: Instant) -> f32 {
        match self.since {
            Some(since) => ((elapsed(since, now) - FLY_END) / LAND_FADE).clamp(0., 1.),
            None => 0.,
        }
    }

    /// How red it is, `now`.
    pub fn redness(&self, now: Instant) -> f32 {
        redness(self.spam, self.away(now))
    }
}

/// Where a row's envelope lifts off from a list, or lands in one, in the window, as the list
/// draws it: the list draws the row shrinking into it, or growing out of it.
pub type Lift = Rc<Cell<Option<Point<Pixels>>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From the message to the drawer.
    Away,
    /// Out of the drawer, back to the message (undo).
    Back,
}

/// What flies: a message's envelope, or a contact's picture (lifting off `size` across, as their
/// card drew it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cargo {
    Envelope,
    Picture { contact: ContactId, size: f32 },
}

impl Cargo {
    /// How big it is as it lifts off, and as it arrives, and its corners then.
    fn sizes(self) -> ((f32, f32, f32), (f32, f32, f32)) {
        match self {
            Cargo::Envelope => (
                (ENVELOPE.0, ENVELOPE.1, ENVELOPE_RADIUS),
                (
                    ENVELOPE_ARRIVING.0,
                    ENVELOPE_ARRIVING.1,
                    ENVELOPE_RADIUS_ARRIVING,
                ),
            ),
            Cargo::Picture { size, .. } => (
                (size, size, size / 2.),
                (PICTURE_ARRIVING, PICTURE_ARRIVING, PICTURE_ARRIVING / 2.),
            ),
        }
    }

    fn picture(self) -> Option<ContactId> {
        match self {
            Cargo::Envelope => None,
            Cargo::Picture { contact, .. } => Some(contact),
        }
    }
}

/// What goes with what flies: another row's envelope, or another contact's picture.
#[derive(Clone, Debug)]
pub struct Other {
    /// Where the list draws it.
    pub lift: Lift,
    /// Whose picture it is, if it isn't an envelope.
    pub picture: Option<ContactId>,
}

pub struct Flight {
    /// Where the message is (or was), in the window: its sheet, or the part of it on the page; a
    /// contact's picture.
    pub from: Bounds<Pixels>,
    /// A row in a list (or a contact's card), which draws it shrinking (or growing back) and says
    /// where the envelope (or picture) is; otherwise its paper shrinks on the page, from `from`.
    pub in_list: Option<Lift>,
    /// The envelopes (or pictures) of the other rows going, or coming back, with it: they gather
    /// into its own as it lifts off, or split from it as it comes back.
    pub others: Vec<Other>,
    /// The drawer (or its tab) it flies to (or back from).
    pub to: Drawer,
    pub cargo: Cargo,
    pub started: Instant,
    pub direction: Direction,
    /// Back to a message that isn't on the page (it's gone back to another list): the envelope
    /// opens in the middle of it, its paper fading as it grows.
    pub nowhere: bool,
}

/// The paper shrinking, or the envelope flying, at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub bounds: Bounds<Pixels>,
    /// 0 as the message is, 1 an envelope.
    pub shrunk: f32,
    pub opacity: f32,
    pub radius: f32,
    /// How red it is, going to (or back from) Spam: 0 to 1 as it shrinks.
    pub spam: f32,
    /// Off the page, flying: drawn over everything. Otherwise on the page, under the drawers.
    pub in_air: bool,
    /// A contact's picture, not an envelope (`render_picture`).
    pub picture: Option<ContactId>,
}

/// How long it's been, in ms (the unit of the moves' times).
pub fn elapsed(since: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(since).as_secs_f32() * 1000.
}

/// Back, `t` ms in: the same moves as away, last first, how far into them it is (0 home); the
/// paper stays home while the sheet's text fades in. `None` once it's landed.
fn away_back(t: f32) -> Option<f32> {
    (t < FLY_END + LAND_FADE).then(|| (FLY_END - t).max(0.))
}

/// How red a message is going to Spam (`spam`), `away` ms into its moves away: it turns red as it
/// shrinks into its envelope.
pub fn redness(spam: bool, away: f32) -> f32 {
    if spam {
        (away / SHRINK_END).clamp(0., 1.)
    } else {
        0.
    }
}

impl Flight {
    pub fn elapsed(&self, now: Instant) -> f32 {
        elapsed(self.started, now)
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.elapsed(now) >= self.length()
    }

    /// How long it takes: away, until the drawer has swallowed it; back, until the message
    /// shows.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.length() as u64)
    }

    fn length(&self) -> f32 {
        match self.direction {
            Direction::Away => GULP_END,
            Direction::Back => FLY_END + LAND_FADE,
        }
    }

    /// How far into the moves away it is at `now` (back, the same moves last first), or `None`
    /// once they're done.
    fn away(&self, now: Instant) -> Option<f32> {
        let t = self.elapsed(now);
        match self.direction {
            Direction::Away => (t < FLY_END).then_some(t),
            Direction::Back => away_back(t),
        }
    }

    /// The paper or the envelope at `now`, between the message and `anchor` (the middle of the
    /// drawer). `None` while a list draws its row shrinking (or growing back), and once it's in.
    pub fn frame(&self, anchor: Point<Pixels>, now: Instant) -> Option<Frame> {
        let t = self.away(now)?;
        let spam = redness(
            self.to == Drawer::Mail(Mailbox::Junk) && self.cargo == Cargo::Envelope,
            t,
        );
        let picture = self.cargo.picture();
        if t < SHRINK_END {
            if self.in_list.is_some() {
                return None;
            }
            // A picture with no card to fold: it sits where it is till it lifts off.
            let frame = match self.cargo {
                Cargo::Envelope => shrink_frame(self.from, t),
                Cargo::Picture { size: across, .. } => Frame {
                    bounds: Bounds::centered_at(self.from.center(), size(px(across), px(across))),
                    shrunk: 1.,
                    opacity: 1.,
                    radius: across / 2.,
                    spam: 0.,
                    in_air: false,
                    picture,
                },
            };
            return Some(Frame {
                spam,
                opacity: if self.nowhere { frame.shrunk } else { 1. },
                ..frame
            });
        }
        let lift = self
            .in_list
            .as_ref()
            .and_then(|lift| lift.get())
            .unwrap_or(self.from.center());
        fly_frame(lift, anchor, t, self.cargo).map(|frame| Frame {
            spam,
            picture,
            ..frame
        })
    }

    /// The envelopes (or pictures) of the other rows going with it at `now`, `lead` its own (`frame`): from where
    /// each is in the list into the lead's as that lifts off (back, out of it and to their
    /// places). None before, while the list draws them, nor once they're one. A row the list
    /// hasn't drawn has none.
    pub fn gathering(&self, lead: Frame, now: Instant) -> Vec<Frame> {
        let Some(t) = (self.away(now)).filter(|t| (SHRINK_END..GATHER_END).contains(t)) else {
            return Vec::new();
        };
        let gathered = ease_in_out((t - SHRINK_END) / (GATHER_END - SHRINK_END));
        let to = lead.bounds.center();
        (self.others.iter())
            .filter_map(|other| Some((other.lift.get()?, other.picture)))
            .map(|(from, picture)| {
                let middle = point(
                    px(lerp(from.x.as_f32(), to.x.as_f32(), gathered)),
                    px(lerp(from.y.as_f32(), to.y.as_f32(), gathered)),
                );
                Frame {
                    bounds: Bounds::centered_at(middle, lead.bounds.size),
                    picture,
                    ..lead
                }
            })
            .collect()
    }

    /// How big the drawer is at `now`: it swallows the envelope as it arrives, or spits it out
    /// as the flight back starts.
    pub fn gulp(&self, now: Instant) -> Option<f32> {
        let t = self.elapsed(now);
        match self.direction {
            Direction::Away => gulp_scale(t),
            Direction::Back => gulp_scale(GULP_START + t),
        }
    }
}

/// How far a message has shrunk into its envelope `t` ms in: 0 as it is, 1 an envelope.
pub fn shrunk(t: f32) -> f32 {
    ease_in_out(t / SHRINK_END)
}

/// A sheet `size` big, `shrunk` of the way into its envelope: it gets narrower faster than it
/// gets shorter, ending as wide as it's tall, near enough.
pub fn shrinking(sheet: Size<Pixels>, shrunk: f32) -> Size<Pixels> {
    size(
        px(lerp(sheet.width.as_f32(), ENVELOPE.0, shrunk)),
        px(lerp(sheet.height.as_f32(), ENVELOPE.1, shrunk)),
    )
}

/// How tall the room a row takes in a list is, `t` ms into the moves away (its sheet `sheet` tall,
/// `gap` under it): closing up in one glide as it shrinks and lifts off, the rows under it rising
/// into it. Never tighter than the sheet shrinking in it (`shrinking`), while that's there.
pub fn room(sheet: f32, gap: f32, t: f32) -> f32 {
    (sheet + gap) * (1. - smoothstep(t / CLOSE_END))
}

/// A sheet's corners as it shrinks: square, then round as an envelope's.
pub fn radius(shrunk: f32) -> f32 {
    lerp(0., ENVELOPE_RADIUS, shrunk)
}

/// The paper shrinking where the message was, `t` ms in (before `SHRINK_END`), its middle where
/// the message's was.
fn shrink_frame(from: Bounds<Pixels>, t: f32) -> Frame {
    let p = shrunk(t);
    Frame {
        bounds: Bounds::centered_at(from.center(), shrinking(from.size, p)),
        shrunk: p,
        opacity: 1.,
        radius: radius(p),
        spam: 0.,
        in_air: false,
        picture: None,
    }
}

/// The envelope (or picture: `cargo`) flying from `lift` (where it lifted off) to `to` (the middle
/// of the drawer), `t` ms in, or `None` once it's in.
fn fly_frame(lift: Point<Pixels>, to: Point<Pixels>, t: f32, cargo: Cargo) -> Option<Frame> {
    if t >= FLY_END {
        return None;
    }
    // Up and over to the drawer, on a curve, getting smaller as it goes away.
    let p = ease_in_out((t - SHRINK_END) / (FLY_END - SHRINK_END));
    let (cx, cy) = (lift.x.as_f32(), lift.y.as_f32());
    let (tx, ty) = (to.x.as_f32(), to.y.as_f32());
    let control = (lerp(cx, tx, 0.35), cy.min(ty) - 90.);
    let (fx, fy) = quadratic_bezier((cx, cy), control, (tx, ty), p);
    let fade = ((p - 0.82) / 0.18).clamp(0., 1.);
    let ((width, height, corner), (arriving_width, arriving_height, arriving_corner)) =
        cargo.sizes();
    Some(Frame {
        bounds: Bounds::centered_at(
            point(px(fx), px(fy)),
            size(
                px(lerp(width, arriving_width, p)),
                px(lerp(height, arriving_height, p)),
            ),
        ),
        shrunk: 1.,
        opacity: 1. - fade,
        radius: lerp(corner, arriving_corner, p),
        spam: 1.,
        in_air: true,
        picture: None,
    })
}

/// A contact's card as their picture flies from it, or back to it (`direction`), `t` ms in
/// (`Flight::started`). `None` once it's over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    /// How much of its room in the list it takes, 1 all of it.
    pub room: f32,
    /// How far into its moves away it is, folding onto its picture (`shrunk`): `None` while it
    /// isn't drawn, its picture away.
    pub folded: Option<f32>,
    /// How much of it shows.
    pub opacity: f32,
}

/// The card at `t` ms. One that `stays` where it is (on their page, in a search's results) keeps
/// its room: it folds onto its picture, which lifts off, and unfolds again (fading in) once the
/// picture's in the drawer; back, it fades out, and unfolds out of the picture as it lands. One
/// that leaves a group's index gives up its room as it folds (as a row does, `room`); back, the
/// room opens again as the picture comes, and it unfolds out of it.
pub fn card(direction: Direction, stays: bool, t: f32) -> Option<Card> {
    let card = |room: f32, folded: Option<f32>, opacity: f32| {
        Some(Card {
            room,
            folded,
            opacity,
        })
    };
    let room_at = |away: f32| 1. - smoothstep(away / CLOSE_END);
    match (direction, stays) {
        (Direction::Away, false) => {
            (t < CLOSE_END).then_some(())?;
            card(room_at(t), (t < SHRINK_END).then_some(t), 1.)
        }
        (Direction::Away, true) => {
            let unfolded = FLY_END + SHRINK_END;
            if t < SHRINK_END {
                card(1., Some(t), 1.)
            } else if t < FLY_END {
                card(1., None, 0.)
            } else if t < unfolded {
                let away = unfolded - t;
                card(1., Some(away), 1. - shrunk(away))
            } else {
                None
            }
        }
        (Direction::Back, false) => {
            let away = away_back(t)?;
            card(room_at(away), (away < SHRINK_END).then_some(away), 1.)
        }
        (Direction::Back, true) => {
            let away = away_back(t)?;
            if t < CARD_FADE {
                card(1., Some(0.), 1. - t / CARD_FADE)
            } else if away >= SHRINK_END {
                card(1., None, 0.)
            } else {
                card(1., Some(away), 1.)
            }
        }
    }
}

/// A message's page gone on from (sorted), `t` ms after: how much of it shows still, as it
/// fades out. `None` once it's gone.
pub fn fading(t: f32) -> Option<f32> {
    (t < FADE_END).then(|| 1. - smoothstep(t / FADE_END))
}

/// The page gone on to, `t` ms after: how far down it is still, of the page's height, as it
/// slides up into place. `None` once it's there.
pub fn rising(t: f32) -> Option<f32> {
    (t < RISE_END).then(|| RISE_FROM * (1. - ease_in_out(t / RISE_END)))
}

/// How big the drawer is `t` ms in, while it swallows the envelope: it grows quickly, shrinks a
/// little past its size, and settles. `None` before and after.
pub fn gulp_scale(t: f32) -> Option<f32> {
    if !(GULP_START..GULP_END).contains(&t) {
        return None;
    }
    let p = (t - GULP_START) / (GULP_END - GULP_START);
    let low = 1. - GULP_GROWTH * 0.18;
    Some(if p < 0.35 {
        1. + GULP_GROWTH * ease_out(p / 0.35)
    } else if p < 0.7 {
        lerp(1. + GULP_GROWTH, low, ease_in_out((p - 0.35) / 0.35))
    } else {
        lerp(low, 1., ease_out((p - 0.7) / 0.3))
    })
}

fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

pub(crate) fn ease_in_out(p: f32) -> f32 {
    let p = p.clamp(0., 1.);
    if p < 0.5 {
        4. * p * p * p
    } else {
        1. - (-2. * p + 2.).powi(3) / 2.
    }
}

pub(crate) fn ease_out(p: f32) -> f32 {
    1. - (1. - p.clamp(0., 1.)).powi(3)
}

/// Gentler at both ends than `ease_in_out`, and quicker off the mark.
fn smoothstep(p: f32) -> f32 {
    let p = p.clamp(0., 1.);
    p * p * (3. - 2. * p)
}

fn quadratic_bezier(a: (f32, f32), c: (f32, f32), b: (f32, f32), p: f32) -> (f32, f32) {
    let q = 1. - p;
    (
        q * q * a.0 + 2. * q * p * c.0 + p * p * b.0,
        q * q * a.1 + 2. * q * p * c.1 + p * p * b.1,
    )
}

/// The paper's color, `spam` of the way to Spam's red.
pub fn paper(theme: &Theme, spam: f32) -> Hsla {
    theme.sheet.blend(theme.danger_background.opacity(spam))
}

/// The envelope drawn on the paper, `width` by `height` now, coming through as the message
/// shrinks into it (`shrunk`): `None` while it's still the message.
pub fn envelope(
    width: f32,
    height: f32,
    shrunk: f32,
    spam: f32,
    theme: &Theme,
) -> Option<AnyElement> {
    let shown = smoothstep((shrunk - 0.55) / 0.45);
    (shown > 0.).then(|| {
        let color = theme.accent.blend(theme.danger.opacity(spam));
        icon(
            "icons/mail.svg",
            width.min(height * 1.35) * 0.78,
            color.opacity(shown),
        )
        .into_any_element()
    })
}

/// How much of what's on a message still shows as it shrinks into its envelope (`shrunk`): it's
/// gone before the envelope is all there.
pub fn face(shrunk: f32) -> f32 {
    1. - smoothstep((shrunk - 0.45) / 0.4)
}

/// The paper shrinking or the envelope flying, in its parent's coordinates (the window's, or the
/// page's less `origin`, where it is in the window).
pub fn render(frame: Frame, origin: Point<Pixels>, theme: &Theme) -> AnyElement {
    let bounds = frame.bounds;
    let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    div()
        .absolute()
        .left(bounds.origin.x - origin.x)
        .top(bounds.origin.y - origin.y)
        .w(bounds.size.width)
        .h(bounds.size.height)
        .opacity(frame.opacity)
        .rounded(px(frame.radius))
        .bg(paper(theme, frame.spam))
        .shadow(theme::sheet_shadow(theme))
        .flex()
        .items_center()
        .justify_center()
        .children(envelope(width, height, frame.shrunk, frame.spam, theme))
        .into_any_element()
}

/// A contact's picture flying, `image` theirs (`avatars::of`), in its parent's coordinates (as
/// `render`).
pub fn render_picture(
    frame: Frame,
    origin: Point<Pixels>,
    image: Option<std::sync::Arc<gpui::Image>>,
    theme: &Theme,
) -> AnyElement {
    let bounds = frame.bounds;
    let across = bounds.size.width.as_f32().min(bounds.size.height.as_f32());
    div()
        .absolute()
        .left(bounds.origin.x - origin.x)
        .top(bounds.origin.y - origin.y)
        .size(px(across))
        .opacity(frame.opacity)
        .rounded_full()
        .shadow(theme::sheet_shadow(theme))
        // Made once, as big as it ever lifts off (from their page's card).
        .child(margin::picture_made(
            across,
            crate::contact_card::PICTURE,
            image,
            theme,
        ))
        .into_any_element()
}

/// A contact's card folding onto their picture, `card` big (its corners `radius`), the picture at
/// `picture` on it: its paper shrinks from the card to the picture's circle (`folded` ms into the
/// moves away), clipping what's on it (`on_it`), which fades; the picture (`image`) stays over it
/// where it is. Not `folded`, only the room it takes. Either way the picture's middle goes to
/// `lift`, in the window, for its flight. `opacity`: how much of all of it shows.
#[allow(clippy::too_many_arguments)]
pub fn render_fold(
    on_it: AnyElement,
    card: Size<Pixels>,
    radius: f32,
    picture: Bounds<Pixels>,
    image: AnyElement,
    folded: Option<f32>,
    opacity: f32,
    lift: Option<Lift>,
    theme: &Theme,
) -> AnyElement {
    let record = lift.map(|lift| {
        canvas(
            move |bounds, _, _| lift.set(Some(bounds.center())),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    });
    let place = div()
        .absolute()
        .left(picture.origin.x)
        .top(picture.origin.y)
        .w(picture.size.width)
        .h(picture.size.height)
        .children(record);
    let room = div()
        .relative()
        .w(card.width)
        .h(card.height)
        .opacity(opacity);
    let Some(away) = folded else {
        return room.child(place).into_any_element();
    };
    let shrunk = shrunk(away);
    let edge = |from: Pixels, to: Pixels| px(lerp(from.as_f32(), to.as_f32(), shrunk));
    let left = edge(px(0.), picture.left());
    let top = edge(px(0.), picture.top());
    let right = edge(card.width, picture.right());
    let bottom = edge(card.height, picture.bottom());
    let corner = lerp(radius, picture.size.width.as_f32() / 2., shrunk);
    let paper = div()
        .absolute()
        .left(left)
        .top(top)
        .w(right - left)
        .h(bottom - top)
        .rounded(px(corner))
        .bg(theme.sheet)
        .shadow(theme::lifting_shadow(theme, shrunk))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(-left)
                .top(-top)
                .w(card.width)
                .h(card.height)
                .opacity(face(shrunk))
                .child(on_it),
        );
    room.child(paper)
        .child(place.child(image))
        .into_any_element()
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;
    use crate::store::ContactStatus;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn close(a: Pixels, b: f32) -> bool {
        (a.as_f32() - b).abs() < 0.5
    }

    fn flight(from: Bounds<Pixels>, in_list: Option<Lift>, direction: Direction) -> Flight {
        Flight {
            from,
            in_list,
            others: Vec::new(),
            to: Drawer::Mail(Mailbox::Archive),
            cargo: Cargo::Envelope,
            started: Instant::now(),
            direction,
            nowhere: false,
        }
    }

    fn at(flight: &Flight, ms: f32) -> Instant {
        flight.started + Duration::from_secs_f32(ms / 1000.)
    }

    #[test]
    fn a_sheet_shrinks_where_it_is_into_an_envelope_that_flies_to_the_drawer() {
        let sheet = bounds(100., 200., 700., 600.);
        let drawer = point(px(500.), px(900.));
        let away = flight(sheet, None, Direction::Away);
        let start = away.frame(drawer, at(&away, 0.)).unwrap();
        assert_eq!(start.bounds, sheet);
        assert_eq!((start.shrunk, start.radius), (0., 0.));
        assert!(!start.in_air);

        // Halfway, smaller where it was: on the page still.
        let halfway = away.frame(drawer, at(&away, SHRINK_END / 2.)).unwrap();
        assert!(close(halfway.bounds.center().x, 450.) && close(halfway.bounds.center().y, 500.));
        assert!(halfway.bounds.size.width < sheet.size.width && !halfway.in_air);

        // Shrunk: an envelope where the sheet was, lifting off.
        let shrunk = away.frame(drawer, at(&away, SHRINK_END - 0.01)).unwrap();
        assert!(close(shrunk.bounds.size.width, ENVELOPE.0));
        assert!(close(shrunk.bounds.center().y, 500.));
        let lifted = away.frame(drawer, at(&away, SHRINK_END)).unwrap();
        assert!(lifted.in_air && close(lifted.bounds.size.height, ENVELOPE.1));
        assert!(close(lifted.bounds.center().y, 500.));

        // Midway, it's above the straight way there: it arcs.
        let midway = away
            .frame(drawer, at(&away, (SHRINK_END + FLY_END) / 2.))
            .unwrap();
        assert!(midway.bounds.center().y.as_f32() < (500. + 900.) / 2. - 50.);

        // It arrives, small and fading, then it's in.
        let arriving = away.frame(drawer, at(&away, FLY_END - 0.01)).unwrap();
        assert!(close(arriving.bounds.center().x, 500.) && close(arriving.bounds.center().y, 900.));
        assert!(arriving.opacity < 0.01);
        assert!(away.frame(drawer, at(&away, FLY_END)).is_none());
        assert!(!away.is_over(at(&away, FLY_END)));
        assert!(away.is_over(at(&away, GULP_END)));
    }

    #[test]
    fn a_list_draws_its_row_shrinking_and_says_where_the_envelope_lifts_off() {
        let row = bounds(100., 200., 700., 90.);
        let drawer = point(px(500.), px(900.));
        let lift: Lift = Rc::default();
        let away = flight(row, Some(lift.clone()), Direction::Away);
        // The list draws it shrinking: nothing else does.
        assert!(away.frame(drawer, at(&away, 0.)).is_none());
        assert!(away.frame(drawer, at(&away, SHRINK_END - 1.)).is_none());
        // It lifts off where the list drew it last, higher than the row's middle (the room
        // closing up under it): not where the row was.
        lift.set(Some(point(px(450.), px(222.))));
        let lifted = away.frame(drawer, at(&away, SHRINK_END)).unwrap();
        assert!(lifted.in_air);
        assert!(close(lifted.bounds.center().y, 222.));
    }

    #[test]
    fn rows_going_together_gather_into_one_envelope_and_split_from_it_as_they_come_back() {
        let drawer = point(px(500.), px(900.));
        let lift = |y: f32| Lift::new(Cell::new(Some(point(px(450.), px(y)))));
        let other = |lift| Other {
            lift,
            picture: None,
        };
        let several = |direction| Flight {
            // The last one's row was never drawn: it has no envelope.
            others: [lift(300.), lift(400.), Lift::default()].map(other).into(),
            ..flight(bounds(100., 170., 700., 60.), Some(lift(200.)), direction)
        };
        // Where the lead's envelope and the others' are, `ms` in: their middles, down the window.
        let middles = |flight: &Flight, ms: f32| -> Option<(f32, Vec<f32>)> {
            let now = at(flight, ms);
            let lead = flight.frame(drawer, now)?;
            let others = flight.gathering(lead, now);
            assert!(
                others
                    .iter()
                    .all(|other| other.in_air && other.shrunk == 1.)
            );
            let y = |frame: &Frame| frame.bounds.center().y.as_f32();
            Some((y(&lead), others.iter().map(y).collect()))
        };

        let away = several(Direction::Away);
        // The list draws them shrinking; then each lifts off from its row.
        assert_eq!(middles(&away, SHRINK_END - 1.), None);
        let (lead, others) = middles(&away, SHRINK_END).unwrap();
        assert!((lead - 200.).abs() < 0.5, "{lead}");
        assert_eq!(others, [300., 400.]);
        // Closer and closer to the lead's, then only that one.
        let mut apart = f32::MAX;
        for ms in (SHRINK_END as usize..GATHER_END as usize).step_by(10) {
            let (lead, others) = middles(&away, ms as f32).unwrap();
            let farthest = (others.iter()).fold(0_f32, |far, y| far.max((y - lead).abs()));
            assert!(farthest <= apart, "{farthest} after {apart}, {ms} ms in");
            apart = farthest;
        }
        assert!(apart < 1., "{apart}");
        assert!(middles(&away, GATHER_END).unwrap().1.is_empty());

        // Back: the same, last first.
        let back = several(Direction::Back);
        assert!(
            middles(&back, FLY_END - GATHER_END - 1.)
                .unwrap()
                .1
                .is_empty()
        );
        for ms in [350., 450., 550.] {
            let (there, back) = (middles(&away, ms), middles(&back, FLY_END - ms));
            let ((a, others), (b, returning)) = (there.unwrap(), back.unwrap());
            assert!((a - b).abs() < 0.5, "{a} and {b}, {ms} ms in");
            assert_eq!(others.len(), returning.len());
            for (a, b) in others.iter().zip(&returning) {
                assert!((a - b).abs() < 0.5, "{a} and {b}, {ms} ms in");
            }
        }
        assert_eq!(middles(&back, FLY_END - SHRINK_END + 1.), None);

        // Contacts': each its own picture, as big as the lead's.
        let (lead, with) = (ContactId(1), ContactId(2));
        let pictures = Flight {
            cargo: Cargo::Picture {
                contact: lead,
                size: 40.,
            },
            others: vec![Other {
                lift: lift(300.),
                picture: Some(with),
            }],
            ..several(Direction::Away)
        };
        let now = at(&pictures, 400.);
        let first = pictures.frame(drawer, now).unwrap();
        let others = pictures.gathering(first, now);
        assert_eq!(first.picture, Some(lead));
        assert_eq!(others[0].picture, Some(with));
        assert_eq!(others[0].bounds.size, first.bounds.size);
    }

    #[test]
    fn a_rows_room_closes_up_in_one_glide() {
        let (sheet, gap) = (90., 8.);
        assert_eq!(room(sheet, gap, 0.), sheet + gap);
        let rooms: Vec<f32> = (0..=70)
            .map(|step| room(sheet, gap, step as f32 * 10.))
            .collect();
        assert!(rooms.windows(2).all(|pair| pair[1] <= pair[0]));
        // Closing up as soon as it starts shrinking, not after.
        assert!(room(sheet, gap, SHRINK_END / 4.) < sheet + gap - 2.);
        assert_eq!(room(sheet, gap, CLOSE_END), 0.);
    }

    #[test]
    fn undo_flies_it_back_and_grows_it_back_into_the_message() {
        let sheet = bounds(100., 200., 700., 600.);
        let drawer = point(px(500.), px(900.));
        let back = flight(sheet, None, Direction::Back);
        // It starts at the drawer, small and faint, and the drawer gives it a push.
        let leaving = back.frame(drawer, at(&back, 10.)).unwrap();
        assert!(leaving.opacity < 0.2 && leaving.in_air);
        assert!((leaving.bounds.center().y.as_f32() - 900.).abs() < 5.);
        assert!(back.gulp(at(&back, 80.)).unwrap() > 1.);
        // It grows back on the page into the sheet, and stays there while the sheet's text
        // fades in over it; then it's over.
        let growing = back.frame(drawer, at(&back, FLY_END - 100.)).unwrap();
        assert!(!growing.in_air);
        let home = back.frame(drawer, at(&back, FLY_END + 1.)).unwrap();
        assert_eq!(home.bounds, sheet);
        assert!(!back.is_over(at(&back, FLY_END + 1.)));
        assert!(back.is_over(at(&back, FLY_END + LAND_FADE)));
        assert!(back.frame(drawer, at(&back, FLY_END + LAND_FADE)).is_none());
        // Its sheet shows as the paper's home.
        let arrival = Arrival {
            id: EmailId(1),
            since: Some(back.started),
            spam: false,
        };
        assert_eq!(arrival.shown(at(&back, FLY_END - 1.)), 0.);
        assert!(arrival.shown(at(&back, FLY_END + LAND_FADE / 2.)) > 0.3);
        assert_eq!(arrival.shown(at(&back, FLY_END + LAND_FADE)), 1.);
        let waiting = Arrival {
            since: None,
            ..arrival
        };
        assert_eq!(waiting.away(Instant::now()), FLY_END);

        // Back to a message that isn't on the page: it opens in the middle, its paper fading as
        // it grows, gone by the time it's a sheet.
        let nowhere = Flight {
            nowhere: true,
            ..flight(sheet, None, Direction::Back)
        };
        let opening = |ms: f32| nowhere.frame(drawer, at(&nowhere, ms)).unwrap().opacity;
        assert_eq!(opening(FLY_END - SHRINK_END), 1.);
        assert!(opening(FLY_END - SHRINK_END / 2.) < 0.7);
        assert_eq!(opening(FLY_END + 1.), 0.);
    }

    #[test]
    fn spam_turns_the_letter_red() {
        let row = bounds(100., 200., 700., 90.);
        let tab = point(px(500.), px(28.));
        let spam = Flight {
            to: Drawer::Mail(Mailbox::Junk),
            ..flight(row, None, Direction::Away)
        };
        assert_eq!(spam.frame(tab, at(&spam, 0.)).unwrap().spam, 0.);
        assert!(spam.frame(tab, at(&spam, SHRINK_END / 2.)).unwrap().spam > 0.3);
        assert_eq!(spam.frame(tab, at(&spam, 500.)).unwrap().spam, 1.);
        let archive = flight(row, None, Direction::Away);
        assert_eq!(archive.frame(tab, at(&archive, 500.)).unwrap().spam, 0.);
    }

    #[test]
    fn a_contact_s_picture_flies_as_big_as_it_was_and_arrives_a_little_circle() {
        let picture = bounds(100., 200., 44., 44.);
        let drawer = point(px(500.), px(900.));
        let lift: Lift = Rc::default();
        let contact = ContactId(7);
        let away = Flight {
            cargo: Cargo::Picture { contact, size: 44. },
            to: Drawer::Contacts(ContactStatus::Blocked),
            ..flight(picture, Some(lift.clone()), Direction::Away)
        };
        // Their card folds onto it: nothing flies yet.
        assert!(away.frame(drawer, at(&away, 0.)).is_none());
        lift.set(Some(picture.center()));
        let lifted = away.frame(drawer, at(&away, SHRINK_END)).unwrap();
        assert!(lifted.in_air && lifted.picture == Some(contact));
        assert!(close(lifted.bounds.size.width, 44.) && close(lifted.bounds.size.height, 44.));
        assert_eq!((lifted.radius, lifted.spam), (22., 0.));
        let arriving = away.frame(drawer, at(&away, FLY_END - 0.01)).unwrap();
        assert!(close(arriving.bounds.size.width, PICTURE_ARRIVING));
        assert!(close(arriving.bounds.center().y, 900.));
        assert_eq!(arriving.radius, PICTURE_ARRIVING / 2.);
    }

    #[test]
    fn a_card_leaving_the_index_folds_and_gives_up_its_room_one_staying_unfolds_again() {
        // Leaving: folding as its room closes, gone once it's closed.
        let start = card(Direction::Away, false, 0.).unwrap();
        assert_eq!(
            (start.room, start.folded, start.opacity),
            (1., Some(0.), 1.)
        );
        let lifting = card(Direction::Away, false, SHRINK_END).unwrap();
        assert!(lifting.folded.is_none() && lifting.room < 0.6);
        assert!(card(Direction::Away, false, CLOSE_END).is_none());
        // Staying: its room kept, hidden while the picture's away; unfolding once it's in,
        // fading in.
        let away = card(Direction::Away, true, (SHRINK_END + FLY_END) / 2.).unwrap();
        assert_eq!((away.room, away.folded), (1., None));
        let unfolding = card(Direction::Away, true, FLY_END + 10.).unwrap();
        assert!(unfolding.folded.is_some() && unfolding.opacity < 0.1);
        let unfolded = card(Direction::Away, true, FLY_END + SHRINK_END - 1.).unwrap();
        assert!(unfolded.opacity > 0.99);
        assert!(card(Direction::Away, true, FLY_END + SHRINK_END).is_none());
    }

    #[test]
    fn back_a_card_unfolds_out_of_its_picture_as_it_lands() {
        // Back on the index: no room till the picture's near, then it opens.
        let leaving = card(Direction::Back, false, 0.).unwrap();
        assert_eq!((leaving.room, leaving.folded), (0., None));
        let near = card(Direction::Back, false, FLY_END - SHRINK_END + 1.).unwrap();
        assert!(near.room > 0. && near.folded.is_some());
        let home = card(Direction::Back, false, FLY_END + 1.).unwrap();
        assert_eq!((home.room, home.folded), (1., Some(0.)));
        assert!(card(Direction::Back, false, FLY_END + LAND_FADE).is_none());
        // Staying: it fades out first, keeping its room, and unfolds as the picture lands.
        let fading = card(Direction::Back, true, CARD_FADE / 2.).unwrap();
        assert_eq!((fading.room, fading.folded), (1., Some(0.)));
        assert!(fading.opacity < 0.6);
        let away = card(Direction::Back, true, CARD_FADE + 1.).unwrap();
        assert_eq!(away.folded, None);
        let landing = card(Direction::Back, true, FLY_END - SHRINK_END / 2.).unwrap();
        assert!(landing.folded.is_some() && landing.opacity == 1.);
    }

    #[test]
    fn the_page_gone_on_from_fades_as_the_next_one_rises_into_its_place() {
        assert_eq!(fading(0.), Some(1.));
        assert!(fading(FADE_END / 2.).unwrap() < 1.);
        assert_eq!(fading(FADE_END), None);
        assert_eq!(rising(0.), Some(RISE_FROM));
        // Still on its way once the old page is gone, so it's seen sliding up.
        assert!(rising(FADE_END).unwrap() > RISE_FROM / 2.);
        assert_eq!(rising(RISE_END), None);
    }

    #[test]
    fn the_drawer_grows_and_shrinks_back() {
        assert_eq!(gulp_scale(GULP_START - 1.), None);
        assert_eq!(gulp_scale(GULP_START), Some(1.));
        let scales: Vec<f32> = (0..100)
            .map(|step| gulp_scale(GULP_START + (GULP_END - GULP_START) * step as f32 / 100.))
            .map(Option::unwrap)
            .collect();
        let max = scales.iter().copied().fold(0., f32::max);
        assert!((max - (1. + GULP_GROWTH)).abs() < 0.01);
        assert!(scales.iter().any(|scale| *scale < 1.));
        assert!((scales.last().unwrap() - 1.).abs() < 0.01);
        assert_eq!(gulp_scale(GULP_END), None);
    }
}

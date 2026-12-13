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
//! Sending (or keeping a draft) shrinks the sheet written on the same way, and its envelope flies
//! to the Sent (or Drafts) drawer. A reply, written at the bottom of its thread, stays there: the
//! message sent shows in its place at once (`EmailView`), with nothing flying.
//!
//! All of it runs on one clock (`Flight::started`); `frame`, `room`, `gulp_scale` and the rest say
//! where things are at a moment, and the main window (and its list) draws that each frame while a
//! flight is on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyWindowHandle, Bounds, Hsla, Pixels, Point, Size, div, point, prelude::*, px,
    size,
};

use crate::store::{EmailId, Mailbox};
use crate::theme::{self, Theme};
use crate::ui::icon;

/// The message has shrunk into its envelope, which lifts off.
pub const SHRINK_END: f32 = 340.;
/// The room a row took in a list has closed up (`room`).
const CLOSE_END: f32 = 640.;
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

pub struct Flight {
    /// Where the message is (or was), in the window: its sheet, or the part of it on the page.
    pub from: Bounds<Pixels>,
    /// A row in a list, which draws it shrinking (or growing back) and says where the envelope
    /// is; otherwise its paper shrinks on the page, from `from`.
    pub in_list: Option<Lift>,
    /// The mailbox whose drawer (or tab) it flies to (or back from).
    pub to: Mailbox,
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
        let spam = redness(self.to == Mailbox::Junk, t);
        if t < SHRINK_END {
            if self.in_list.is_some() {
                return None;
            }
            let frame = shrink_frame(self.from, t);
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
        fly_frame(lift, anchor, t).map(|frame| Frame { spam, ..frame })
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
    }
}

/// The envelope flying from `lift` (where it lifted off) to `to` (the middle of the drawer), `t`
/// ms in, or `None` once it's in.
fn fly_frame(lift: Point<Pixels>, to: Point<Pixels>, t: f32) -> Option<Frame> {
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
    Some(Frame {
        bounds: Bounds::centered_at(
            point(px(fx), px(fy)),
            size(
                px(lerp(ENVELOPE.0, ENVELOPE_ARRIVING.0, p)),
                px(lerp(ENVELOPE.1, ENVELOPE_ARRIVING.1, p)),
            ),
        ),
        shrunk: 1.,
        opacity: 1. - fade,
        radius: lerp(ENVELOPE_RADIUS, ENVELOPE_RADIUS_ARRIVING, p),
        spam: 1.,
        in_air: true,
    })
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

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;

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
            to: Mailbox::Archive,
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
            to: Mailbox::Junk,
            ..flight(row, None, Direction::Away)
        };
        assert_eq!(spam.frame(tab, at(&spam, 0.)).unwrap().spam, 0.);
        assert!(spam.frame(tab, at(&spam, SHRINK_END / 2.)).unwrap().spam > 0.3);
        assert_eq!(spam.frame(tab, at(&spam, 500.)).unwrap().spam, 1.);
        let archive = flight(row, None, Direction::Away);
        assert_eq!(archive.frame(tab, at(&archive, 500.)).unwrap().spam, 0.);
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

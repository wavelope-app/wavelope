//! A column scrolling smoothly to where it's going: a thread's to its current message, as j, k,
//! g and G pick another. What's left of the way shrinks, easing out, over a time that grows with
//! the distance (`duration_for`). Where it's going may move meanwhile (what's above it laid out
//! anew), and the glide follows it: it's the distance still to go that eases out, not a fixed
//! end. With Reduce Motion the view jumps instead.
//!
//! While the keyboard scrolls a page under the mouse (⌃D, ⌃U), the mouse stays out of it: it
//! picks the message under it only once it's moved (`StillMouse`).

use std::time::{Duration, Instant};

use gpui::{Pixels, Point};

use crate::flight::ease_out;

/// The shortest glide, and the longest: a near message is a quick hop, a far one not a blur.
const SHORTEST: Duration = Duration::from_millis(200);
const LONGEST: Duration = Duration::from_millis(400);
/// How much longer each pixel of the way makes it, between the two.
const PER_PIXEL: Duration = Duration::from_micros(100);

/// On the way: how far from where it's going it started, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    /// The offset when it started less the offset it's going to (in the scroll's terms: the
    /// offset is 0 at the top and goes negative further down).
    from: f32,
    started: Instant,
    duration: Duration,
}

impl Glide {
    /// From the offset `offset` to `target`.
    pub fn new(offset: f32, target: f32, now: Instant) -> Self {
        let from = offset - target;
        Self {
            from,
            started: now,
            duration: duration_for(from.abs()),
        }
    }

    /// The offset now, going to `target`: where it's going as of now.
    pub fn offset(&self, target: f32, now: Instant) -> f32 {
        let t =
            now.saturating_duration_since(self.started).as_secs_f32() / self.duration.as_secs_f32();
        target + self.from * (1. - ease_out(t))
    }

    pub fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) >= self.duration
    }
}

/// How far the mouse goes before it counts as moved: further than a nudge, or a hand resting
/// on the trackpad.
const STILL: f32 = 8.;

/// Where the mouse was when the keyboard scrolled the page under it (⌃D, ⌃U). Until it's moved
/// from there, the page going by under it picks nothing: a message is made the current one, or
/// selected, by the mouse moving over it, not by it moving under the mouse.
#[derive(Clone, Copy, Debug, Default)]
pub struct StillMouse(Option<Point<Pixels>>);

impl StillMouse {
    /// The keyboard scrolled the page, the mouse at `position`.
    pub fn hold(&mut self, position: Point<Pixels>) {
        self.0 = Some(position);
    }

    /// Whether the mouse, at `position` now, has moved since (and from then on, it has).
    pub fn moved(&mut self, position: Point<Pixels>) -> bool {
        if let Some(still) = self.0 {
            let (x, y) = (
                (position.x - still.x).as_f32(),
                (position.y - still.y).as_f32(),
            );
            if x.hypot(y) < STILL {
                return false;
            }
            self.0 = None;
        }
        true
    }
}

/// How long a glide over `distance` pixels takes.
fn duration_for(distance: f32) -> Duration {
    (SHORTEST + PER_PIXEL.mul_f32(distance)).min(LONGEST)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;

    #[test]
    fn it_eases_out_to_where_it_goes() {
        let start = Instant::now();
        // From the top, 1000 down.
        let glide = Glide::new(0., -1000., start);
        assert_eq!(glide.offset(-1000., start), 0.);
        let halfway = start + glide.duration / 2;
        let there = glide.offset(-1000., halfway);
        // Easing out: more than half way at half the time.
        assert!(-1000. < there && there < -500.);
        assert!(!glide.is_over(halfway));
        let end = start + glide.duration;
        assert!(glide.is_over(end));
        assert_eq!(glide.offset(-1000., end), -1000.);
        // Past the end it stays there.
        assert_eq!(glide.offset(-1000., end + LONGEST), -1000.);
    }

    #[test]
    fn it_follows_where_it_goes_as_that_moves() {
        let start = Instant::now();
        let glide = Glide::new(-200., -800., start);
        let halfway = start + glide.duration / 2;
        // The sheets above grew by 30 meanwhile: it's as far from the new place as it would
        // have been from the old one.
        let still = glide.offset(-800., halfway);
        let moved = glide.offset(-830., halfway);
        assert_eq!(moved, still - 30.);
        assert_eq!(glide.offset(-830., start + glide.duration), -830.);
        // Up as well as down.
        let up = Glide::new(-800., -200., start);
        assert!(up.offset(-200., halfway) > -500.);
    }

    #[test]
    fn farther_takes_longer_within_bounds() {
        assert_eq!(duration_for(0.), SHORTEST);
        assert!(duration_for(300.) < duration_for(1000.));
        assert_eq!(duration_for(1000.), Duration::from_millis(300));
        assert_eq!(duration_for(10_000.), LONGEST);
    }

    #[test]
    fn a_still_mouse_picks_nothing_until_it_moves() {
        let at = |x: f32, y: f32| gpui::point(gpui::px(x), gpui::px(y));
        let mut mouse = StillMouse::default();
        // Nothing held: every move counts.
        assert!(mouse.moved(at(10., 10.)));
        mouse.hold(at(100., 200.));
        // Where it was, or nudged: still.
        assert!(!mouse.moved(at(100., 200.)));
        assert!(!mouse.moved(at(103., 196.)));
        // Moved: it counts, and from then on every move does, back where it was too.
        assert!(mouse.moved(at(100., 212.)));
        assert!(mouse.moved(at(100., 200.)));
    }
}

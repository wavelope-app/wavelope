//! The open tab's pill slides over to the tab picked next. Its leading edge goes first and the
//! trailing one follows, so it stretches on the way and gathers itself up as it arrives. The
//! tabs' text darkens as the pill passes under it.
//!
//! Places are relative to the row of tabs, which stays put as a tab is added at its end (the
//! row as a whole is centered in the toolbar, so it moves).

use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, point, px, size};

use crate::flight::ease_in_out;

const DURATION: Duration = Duration::from_millis(360);
/// How far behind the leading edge the trailing edge starts, as a share of the slide.
const LAG: f32 = 0.22;

pub struct Slide {
    /// Where the pill was when another tab was picked.
    pub from: Bounds<Pixels>,
    pub started: Instant,
}

impl Slide {
    /// From `from`, starting `now`.
    pub fn new(from: Bounds<Pixels>, now: Instant) -> Self {
        Self { from, started: now }
    }

    pub fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) >= DURATION
    }

    /// The pill at `now`, on its way to the tab at `to`.
    pub fn at(&self, to: Bounds<Pixels>, now: Instant) -> Bounds<Pixels> {
        let t = now.saturating_duration_since(self.started).as_secs_f32() / DURATION.as_secs_f32();
        between(self.from, to, t)
    }
}

/// The pill a share `t` (0 to 1) of the way from `from` to `to`: the edge in front leads.
pub fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    let lead = ease_in_out(t / (1. - LAG));
    let trail = ease_in_out((t - LAG) / (1. - LAG));
    let rightwards = to.origin.x > from.origin.x;
    let (left_p, right_p) = if rightwards {
        (trail, lead)
    } else {
        (lead, trail)
    };
    let lerp = |a: Pixels, b: Pixels, p: f32| a + (b - a) * p;
    let left = lerp(from.left(), to.left(), left_p);
    let right = lerp(from.right(), to.right(), right_p);
    let top = lerp(from.top(), to.top(), lead);
    let height = lerp(from.size.height, to.size.height, lead);
    Bounds::new(point(left, top), size((right - left).max(px(0.)), height))
}

/// How much of the tab the pill covers, across: 0 to 1.
pub fn coverage(pill: Bounds<Pixels>, tab: Bounds<Pixels>) -> f32 {
    let overlap = pill.right().min(tab.right()) - pill.left().max(tab.left());
    if tab.size.width <= px(0.) {
        return 0.;
    }
    (overlap / tab.size.width).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(x: f32, w: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(0.)), size(px(w), px(30.)))
    }

    #[test]
    fn the_pill_stretches_on_its_way_and_lands_on_the_tab() {
        let inbox = tab(0., 80.);
        let archive = tab(260., 90.);
        assert_eq!(between(inbox, archive, 0.), inbox);
        assert_eq!(between(inbox, archive, 1.), archive);
        // Going right, the right edge leads: halfway it's wider than either tab.
        let middle = between(inbox, archive, 0.5);
        assert!(middle.size.width > px(90.), "{middle:?}");
        assert!(middle.left() > px(0.) && middle.right() < px(350.));
        // Going left, the left edge leads.
        let back = between(archive, inbox, 0.3);
        assert!(archive.left() - back.left() > archive.right() - back.right());
    }

    #[test]
    fn a_tab_is_as_covered_as_the_pill_is_over_it() {
        let sent = tab(100., 60.);
        assert_eq!(coverage(tab(100., 60.), sent), 1.);
        assert_eq!(coverage(tab(0., 80.), sent), 0.);
        assert_eq!(coverage(tab(130., 200.), sent), 0.5);
        assert_eq!(coverage(tab(0., 400.), sent), 1.);
    }
}

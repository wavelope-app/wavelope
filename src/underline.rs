//! The line under the open drawer's name over its list (`mail_list`), as "Your data comes along"
//! is underlined on the OK10 page (`references/inbox-mist.html`): the top edge of a flattened
//! ellipse, thickest in the middle and thinning out to nothing at its ends, turned a degree, in the
//! drawer's color. It's drawn in from the left as the drawer opens (`drawn_in`).
//!
//! Its outline is plain geometry (`outline`), unit tested; `paint` fills it.

use std::f32::consts::PI;
use std::time::Duration;

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, point, px};

/// How far past the name the line goes, each side.
pub const OVERHANG: f32 = 3.;
/// How thick it is in the middle.
const THICKNESS: f32 = 3.5;
/// The box it's drawn in, under the name: as tall as the ellipse whose top edge it is, reaching
/// `BELOW` under the name's line, so its top is `THICKNESS` above that line's bottom.
pub const HEIGHT: f32 = BELOW + THICKNESS;
pub const BELOW: f32 = 8.;
/// It's turned this much: a degree, counterclockwise.
const TURN: f32 = -PI / 180.;
/// How long drawing it in takes.
pub const DRAW_IN: Duration = Duration::from_millis(550);
/// How many points each of its edges has.
const STEPS: usize = 48;

/// The line's outline in a box `width` wide and `HEIGHT` tall (from its top left corner), drawn
/// as far as `drawn` (0 to 1) of its width from the left: along its top edge, the outer one, from
/// its left end to where it's drawn to, and back along its bottom edge, the inner one; turned
/// about the middle of the box. Where it's cut off, the cut is square to it.
pub fn outline(width: f32, drawn: f32) -> Vec<(f32, f32)> {
    let (rx, outer, inner) = (width / 2., HEIGHT / 2., HEIGHT / 2. - THICKNESS);
    let (cx, cy) = (width / 2., HEIGHT / 2.);
    // A point of the ellipse by its angle, from 0 at its left end to π at its right, on its top
    // half (an edge's vertical radius).
    let at = |angle: f32, ry: f32| (cx - rx * angle.cos(), cy - ry * angle.sin());
    // How far round it's drawn, from where it's cut off.
    let cut = drawn.clamp(0., 1.) * width;
    let end = ((cx - cut) / rx).clamp(-1., 1.).acos();
    let angle = |step: usize| end * step as f32 / STEPS as f32;
    let top = (0..=STEPS).map(|step| at(angle(step), outer));
    // Back along the bottom edge, which meets the top one at the left end: not that point twice.
    let bottom = (1..=STEPS).rev().map(|step| at(angle(step), inner));
    let (sin, cos) = TURN.sin_cos();
    top.chain(bottom)
        .map(|(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

/// How far it's drawn in (0 to 1), `elapsed` after the drawer opened: quickly at first, then
/// settling, as CSS's `cubic-bezier(.3, .7, .3, 1)` over `DRAW_IN`.
pub fn drawn_in(elapsed: Duration) -> f32 {
    let x = (elapsed.as_secs_f32() / DRAW_IN.as_secs_f32()).clamp(0., 1.);
    cubic_bezier((0.3, 0.7), (0.3, 1.), x)
}

/// CSS's `cubic-bezier(x1, y1, x2, y2)` at `x` (how much of the time is gone): how far along.
fn cubic_bezier(p1: (f32, f32), p2: (f32, f32), x: f32) -> f32 {
    let bezier = |a: f32, b: f32, t: f32| {
        3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t.powi(3)
    };
    // With x1 and x2 between 0 and 1, x grows with t: halving finds the t for x.
    let (mut low, mut high) = (0_f32, 1_f32);
    for _ in 0..32 {
        let middle = (low + high) / 2.;
        if bezier(p1.0, p2.0, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier(p1.1, p2.1, (low + high) / 2.)
}

/// Fills the line in `bounds` (`OVERHANG` wider than the name each side, `HEIGHT` tall, its
/// bottom `BELOW` under the name's line), drawn as far as `drawn`.
pub fn paint(bounds: Bounds<Pixels>, drawn: f32, color: Hsla, window: &mut Window) {
    if drawn <= 0. {
        return;
    }
    let mut points = outline(bounds.size.width.as_f32(), drawn)
        .into_iter()
        .map(|(x, y)| bounds.origin + point(px(x), px(y)));
    let Some(first) = points.next() else {
        return;
    };
    let mut path = PathBuilder::fill();
    path.move_to(first);
    for next in points {
        path.line_to(next);
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How thick the line is at `x`: between its edges there (top: the first half of the points).
    fn thickness_at(points: &[(f32, f32)], x: f32) -> f32 {
        let (top, bottom) = points.split_at(STEPS + 1);
        let nearest = |edge: &[(f32, f32)]| {
            edge.iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
                .unwrap()
                .1
        };
        nearest(bottom) - nearest(top)
    }

    #[test]
    fn the_line_is_thickest_in_the_middle_and_thins_out_to_its_ends() {
        let width = 200.;
        let line = outline(width, 1.);
        assert_eq!(line.len(), 2 * STEPS + 1);
        let middle = thickness_at(&line, width / 2.);
        assert!((middle - THICKNESS).abs() < 0.1, "{middle}");
        assert!(thickness_at(&line, width / 8.) < middle);
        // Its ends are points, at either side of the box.
        let (left, right) = (line[0], line[STEPS]);
        assert!(left.0.abs() < 0.1 && (right.0 - width).abs() < 0.1);
        // Turned counterclockwise: its right end is higher than its left.
        assert!(right.1 < left.1 - 2.);
        // It stays in its box (but for the turn's little more at the ends).
        assert!(line.iter().all(|&(_, y)| (-2. ..=HEIGHT + 2.).contains(&y)));
    }

    #[test]
    fn drawn_in_part_way_it_stops_where_it_is_drawn_to() {
        let width = 200.;
        let half = outline(width, 0.5);
        let furthest = half.iter().map(|point| point.0).fold(0., f32::max);
        assert!((furthest - width / 2.).abs() < 1., "{furthest}");
        // Not drawn at all, it's a point.
        let none = outline(width, 0.);
        assert!(none.iter().all(|point| point.0.abs() < 0.1));
    }

    #[test]
    fn it_draws_in_quickly_then_settles() {
        assert!(drawn_in(Duration::ZERO) < 1e-4);
        assert!((drawn_in(DRAW_IN) - 1.).abs() < 1e-4);
        assert!((drawn_in(DRAW_IN * 2) - 1.).abs() < 1e-4);
        // Most of the way by half the time, and never back.
        assert!(drawn_in(DRAW_IN / 2) > 0.8);
        let steps: Vec<f32> = (0..=20).map(|i| drawn_in(DRAW_IN * i / 20)).collect();
        assert!(steps.windows(2).all(|pair| pair[1] >= pair[0]));
    }
}

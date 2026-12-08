//! The line under the open drawer's name over its list (`mail_list`), as "Your data comes along"
//! is underlined on the OK10 page (`references/inbox-mist.html`): the top edge of a flattened
//! ellipse, thickest in the middle, thinning out to a point at its left end and to a soft, round
//! tip at its right, turned a degree, in the drawer's color. It's drawn in from the left as the
//! drawer opens (`drawn_in`), its end round as it goes, as a pen's tip.
//!
//! Its outline is plain geometry (`outline`), unit tested; `paint` fills it.

use std::f32::consts::PI;
use std::time::Duration;

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, point, px};

/// How far past the name the line goes, each side.
pub const OVERHANG: f32 = 3.;
/// How thick it is in the middle, and at its right end, which is round.
const THICKNESS: f32 = 3.5;
const TIP: f32 = 1.8;
/// The box it's drawn in, under the name: as tall as the ellipse whose top edge it is, reaching
/// `BELOW` under the name's line, so its top is `THICKNESS` above that line's bottom.
pub const HEIGHT: f32 = BELOW + THICKNESS;
pub const BELOW: f32 = 8.;
/// It's turned this much: a degree, counterclockwise.
const TURN: f32 = -PI / 180.;
/// How long drawing it in takes.
pub const DRAW_IN: Duration = Duration::from_millis(550);
/// How many points each of its edges has, and its round end between them.
const STEPS: usize = 48;
const CAP: usize = 8;

/// The line's outline in a box `width` wide and `HEIGHT` tall (from its top left corner), drawn
/// as far as `drawn` (0 to 1) of its width from the left: along its top edge, the outer one, from
/// its left end to where it's drawn to, round its end there, and back along its bottom edge, the
/// inner one; turned about the middle of the box. Its end, where it's drawn to, is half a circle
/// as wide as the line is there, past it (by `TIP / 2` once it's drawn in).
pub fn outline(width: f32, drawn: f32) -> Vec<(f32, f32)> {
    let (rx, ry) = (width / 2., HEIGHT / 2. - THICKNESS / 2.);
    let (cx, cy) = (width / 2., HEIGHT / 2.);
    // A point of its middle, halfway between the ellipse's top edge and its inner one, by its
    // angle, from 0 at its left end to π at its right.
    let middle = |angle: f32| (cx - rx * angle.cos(), cy - ry * angle.sin());
    // How thick it is there: as thick as the ellipse's edges make it on the left, to nothing at
    // its end; on the right, thinning out only to `TIP`.
    let thickness = |angle: f32| {
        if angle <= PI / 2. {
            THICKNESS * angle.sin()
        } else {
            TIP + (THICKNESS - TIP) * angle.sin()
        }
    };
    let edge = |angle: f32, side: f32| {
        let (x, y) = middle(angle);
        (x, y + side * thickness(angle) / 2.)
    };
    // How far round it's drawn, from where it's cut off.
    let cut = drawn.clamp(0., 1.) * width;
    let end = ((cx - cut) / rx).clamp(-1., 1.).acos();
    let angle = |step: usize| end * step as f32 / STEPS as f32;
    let top = (0..=STEPS).map(|step| edge(angle(step), -1.));
    // Round its end, from the top edge's last point to the bottom one's first.
    let (x, y) = middle(end);
    let radius = thickness(end) / 2.;
    let round = (1..CAP).map(|step| {
        let turn = PI * step as f32 / CAP as f32 - PI / 2.;
        (x + radius * turn.cos(), y + radius * turn.sin())
    });
    // Back along the bottom edge, which meets the top one at the left end: not that point twice.
    let bottom = (1..=STEPS).rev().map(|step| edge(angle(step), 1.));
    let (sin, cos) = TURN.sin_cos();
    top.chain(round)
        .chain(bottom)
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

/// How far under the line its shadow is, where it has one.
const SHADOW_DROP: f32 = 1.;

/// Fills the line in `bounds` (`OVERHANG` wider than the name each side, `HEIGHT` tall, its
/// bottom `BELOW` under the name's line), drawn as far as `drawn`; over a `shadow` a little under
/// it, for a line as light as the page (the Trash's white).
pub fn paint(
    bounds: Bounds<Pixels>,
    drawn: f32,
    color: Hsla,
    shadow: Option<Hsla>,
    window: &mut Window,
) {
    if drawn <= 0. {
        return;
    }
    let outline = outline(bounds.size.width.as_f32(), drawn);
    let fill = |drop: f32, color: Hsla, window: &mut Window| {
        let mut points = outline
            .iter()
            .map(|&(x, y)| bounds.origin + point(px(x), px(y + drop)));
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
    };
    if let Some(shadow) = shadow {
        fill(SHADOW_DROP, shadow, window);
    }
    fill(0., color, window);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How thick the line is at `x`: between its edges there (the top one first, then its round
    /// end and the bottom one).
    fn thickness_at(points: &[(f32, f32)], x: f32) -> f32 {
        let (top, rest) = points.split_at(STEPS + 1);
        let bottom = &rest[CAP - 1..];
        let nearest = |edge: &[(f32, f32)]| {
            edge.iter()
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
                .unwrap()
                .1
        };
        nearest(bottom) - nearest(top)
    }

    #[test]
    fn the_line_is_thickest_in_the_middle_and_thins_out_to_a_point_and_a_soft_tip() {
        let width = 200.;
        let line = outline(width, 1.);
        assert_eq!(line.len(), 2 * STEPS + CAP);
        let middle = thickness_at(&line, width / 2.);
        assert!((middle - THICKNESS).abs() < 0.1, "{middle}");
        assert!(thickness_at(&line, width / 8.) < middle);
        // It thins out more softly on the right.
        assert!(thickness_at(&line, width * 7. / 8.) > thickness_at(&line, width / 8.) + 0.5);
        // Its left end is a point at the box's side; its right end is round, `TIP` thick, and
        // goes past the box by half that.
        let (left, right) = (line[0], line[STEPS]);
        assert!(left.0.abs() < 0.1 && (right.0 - width).abs() < 0.1);
        let bottom_right = line[STEPS + CAP];
        let tip = (right.0 - bottom_right.0).hypot(right.1 - bottom_right.1);
        assert!((tip - TIP).abs() < 0.05, "{tip}");
        let furthest = line.iter().map(|point| point.0).fold(0., f32::max);
        assert!((furthest - (width + TIP / 2.)).abs() < 0.1, "{furthest}");
        // Turned counterclockwise: its right end is higher than its left.
        assert!(right.1 < left.1 - 2.);
        // It stays in its box (but for the turn's little more at the ends).
        assert!(line.iter().all(|&(_, y)| (-2. ..=HEIGHT + 2.).contains(&y)));
    }

    #[test]
    fn drawn_in_part_way_it_stops_where_it_is_drawn_to_its_end_round() {
        let width = 200.;
        let half = outline(width, 0.5);
        // Round, its end goes past where it's drawn to by half its thickness there.
        let furthest = half.iter().map(|point| point.0).fold(0., f32::max);
        assert!(
            (furthest - (width + THICKNESS) / 2.).abs() < 0.1,
            "{furthest}"
        );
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

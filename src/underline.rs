//! The line under the open drawer's name over its list (`mail_list`): a shallow arc, round at both
//! ends, thickest in the middle, its last fifth fading out each side, so it has no ends to see
//! (`references/heading-underline.html`, Fading ends); turned a little, in the drawer's color.
//! It's drawn in from the left as the drawer opens (`drawn_in`), its end round as it goes, as a
//! pen's tip.
//!
//! Its outline and where its fades are, are plain geometry (`outline`, `fades`), unit tested;
//! `paint` fills it.

use std::f32::consts::PI;
use std::time::Duration;

use gpui::{
    Background, Bounds, ContentMask, Hsla, PathBuilder, Pixels, Window, linear_color_stop,
    linear_gradient, point, px, size,
};

/// How far past the name the line goes, each side (its round ends half their thickness more,
/// faded out by then).
pub const OVERHANG: f32 = 8.;
/// How thick it is in the middle, and at its ends, which are round.
const THICKNESS: f32 = 4.5;
const END: f32 = 3.;
/// How long it stays nearly as thick as in the middle: across it, from -1 at its left end to 1
/// at its right (`u`), it's `END` and `(1 - |u|^FULLNESS)^½` of the way from there to
/// `THICKNESS` (2 would be an ellipse's).
const FULLNESS: f32 = 3.;
/// How much its middle rises over its ends: a shallow arc.
const BOW: f32 = 2.;
/// How much of it fades out at each end, to nothing at the end itself.
const FADE: f32 = 0.22;
/// The box it's drawn in, under the name: as tall as its arc and its thickness, reaching `BELOW`
/// under the name's line, so its middle is 1 above that line's bottom and its ends 1 under it.
pub const HEIGHT: f32 = BOW + THICKNESS;
pub const BELOW: f32 = 1. + THICKNESS / 2.;
/// It's turned this much: 0.6°, counterclockwise.
const TURN: f32 = -0.6 * PI / 180.;
/// How long drawing it in takes.
pub const DRAW_IN: Duration = Duration::from_millis(550);
/// How many points each of its edges has, and each of its round ends between them.
const STEPS: usize = 48;
const CAP: usize = 8;

/// The line's outline in a box `width` wide and `HEIGHT` tall (from its top left corner), drawn
/// as far as `drawn` (0 to 1) of its width from the left: along its top edge from its left end to
/// where it's drawn to, round its end there, back along its bottom edge and round its left end;
/// turned about the middle of the box. Its middle is a parabola through its ends, `BOW` higher in
/// the middle, its edges either side of it (along its normal) as far apart as it's thick there;
/// each end is half a circle as wide as the line is there, past it.
pub fn outline(width: f32, drawn: f32) -> Vec<(f32, f32)> {
    let (rx, cx, cy) = (width / 2., width / 2., HEIGHT / 2.);
    // Where its ends' middles are, `BOW` under its own.
    let ends = HEIGHT - THICKNESS / 2.;
    let middle = |u: f32| (cx + rx * u, ends - BOW * (1. - u * u));
    let thickness = |u: f32| END + (THICKNESS - END) * (1. - u.abs().powf(FULLNESS)).max(0.).sqrt();
    // A point `along` it and `down` across it from its middle at `u`, in halves of its thickness
    // there: the parabola's tangent and its normal (downwards).
    let at = |u: f32, along: f32, down: f32| {
        let (x, y) = middle(u);
        let (dx, dy) = (rx, 2. * BOW * u);
        let length = dx.hypot(dy);
        let (tx, ty, nx, ny) = (dx / length, dy / length, -dy / length, dx / length);
        let radius = thickness(u) / 2.;
        (
            x + radius * (along * tx + down * nx),
            y + radius * (along * ty + down * ny),
        )
    };
    // Where it's drawn to.
    let cut = -1. + 2. * drawn.clamp(0., 1.);
    let u = |step: usize| -1. + (cut + 1.) * step as f32 / STEPS as f32;
    let turn = |step: usize| PI * step as f32 / CAP as f32 - PI / 2.;
    let top = (0..=STEPS).map(|step| at(u(step), 0., -1.));
    // Round its end where it's drawn to, from the top edge to the bottom one.
    let tip = (1..CAP).map(|step| at(cut, turn(step).cos(), turn(step).sin()));
    let bottom = (0..=STEPS).rev().map(|step| at(u(step), 0., 1.));
    // And round its left end, from the bottom edge back to the top one.
    let start = (1..CAP).map(|step| at(-1., -turn(step).cos(), -turn(step).sin()));
    let (sin, cos) = TURN.sin_cos();
    top.chain(tip)
        .chain(bottom)
        .chain(start)
        .map(|(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

/// Where the line fades in on the left and out on the right, in a box `width` wide, over what's
/// drawn of it, from `left` to `right` (gpui lays a gradient over a path's own bounds): for each,
/// where it's clear and where it's whole, its first and last `FADE` of `width`. Drawn in part of
/// the way, it's whole to its end until it gets to the fade there (that end's past 1).
pub fn fades(width: f32, left: f32, right: f32) -> [(f32, f32); 2] {
    let across = (right - left).max(f32::EPSILON);
    let at = |x: f32| (x - left) / across;
    [
        (at(0.), at(FADE * width)),
        (at(width), at((1. - FADE) * width)),
    ]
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
/// it, for a line as light as the page (the Trash's white). Its halves are filled apart, each
/// under a mask: a gradient of gpui's has two colors, and each half fades towards its own end.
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
    let width = bounds.size.width.as_f32();
    let outline = outline(width, drawn);
    let (left, right) = outline
        .iter()
        .fold((f32::MAX, f32::MIN), |(left, right), &(x, _)| {
            (left.min(x), right.max(x))
        });
    let [(clear_left, whole_left), (clear_right, whole_right)] = fades(width, left, right);
    let fill = |drop: f32, background: Background, window: &mut Window| {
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
            window.paint_path(path, background);
        }
    };
    // Each half's mask: from the middle of the box, well past its end and above and under it.
    let middle = bounds.origin.x + px(width / 2.);
    let (reach, top, tall) = (
        px(width / 2. + 4. * HEIGHT),
        bounds.origin.y - px(2. * HEIGHT),
        px(5. * HEIGHT),
    );
    let halves = [(middle - reach, true), (middle, false)];
    for (from, is_left) in halves {
        let gradient = |ink: Hsla| {
            let clear = ink.opacity(0.);
            if is_left {
                linear_gradient(
                    90.,
                    linear_color_stop(clear, clear_left),
                    linear_color_stop(ink, whole_left),
                )
            } else {
                linear_gradient(
                    90.,
                    linear_color_stop(ink, whole_right),
                    linear_color_stop(clear, clear_right),
                )
            }
        };
        let mask = Bounds {
            origin: point(from, top),
            size: size(reach, tall),
        };
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            if let Some(shadow) = shadow {
                fill(SHADOW_DROP, gradient(shadow), window);
            }
            fill(0., gradient(color), window);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How thick the line is at `step` along it: between its top edge and its bottom one there.
    fn thickness_at(points: &[(f32, f32)], step: usize) -> f32 {
        let top = points[step];
        let bottom = points[(STEPS + 1) + (CAP - 1) + (STEPS - step)];
        (bottom.0 - top.0).hypot(bottom.1 - top.1)
    }

    /// Its middle at `step`: halfway between its edges.
    fn middle_at(points: &[(f32, f32)], step: usize) -> (f32, f32) {
        let top = points[step];
        let bottom = points[(STEPS + 1) + (CAP - 1) + (STEPS - step)];
        ((top.0 + bottom.0) / 2., (top.1 + bottom.1) / 2.)
    }

    #[test]
    fn the_line_is_a_shallow_arc_thickest_in_the_middle_and_round_at_both_ends() {
        let width = 200.;
        let line = outline(width, 1.);
        assert_eq!(line.len(), 2 * STEPS + 2 * CAP);
        let middle = thickness_at(&line, STEPS / 2);
        assert!((middle - THICKNESS).abs() < 0.05, "{middle}");
        for end in [0, STEPS] {
            let thickness = thickness_at(&line, end);
            assert!((thickness - END).abs() < 0.05, "{thickness}");
        }
        // Nearly as thick most of the way.
        let quarter = thickness_at(&line, STEPS / 4);
        assert!(quarter > END + 0.8 * (THICKNESS - END) && quarter < middle);
        // Its middle `BOW` higher than its ends (the turn evens out between them).
        let (left, right) = (middle_at(&line, 0), middle_at(&line, STEPS));
        let rise = (left.1 + right.1) / 2. - middle_at(&line, STEPS / 2).1;
        assert!((rise - BOW).abs() < 0.05, "{rise}");
        // Turned counterclockwise: its right end higher than its left.
        assert!(right.1 < left.1 - 1.5);
        // Round at both ends: past the box by half their thickness.
        let (least, most) = line
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, r), &(x, _)| (l.min(x), r.max(x)));
        assert!((least + END / 2.).abs() < 0.1, "{least}");
        assert!((most - (width + END / 2.)).abs() < 0.1, "{most}");
        // It stays in its box (but for the turn's little more at the ends).
        assert!(
            line.iter()
                .all(|&(_, y)| (-1.5..=HEIGHT + 1.5).contains(&y))
        );
    }

    #[test]
    fn drawn_in_part_way_it_stops_where_it_is_drawn_to_its_end_round() {
        let width = 200.;
        let half = outline(width, 0.5);
        // Round, its end goes past where it's drawn to by half its thickness there.
        let furthest = half.iter().map(|point| point.0).fold(f32::MIN, f32::max);
        assert!(
            (furthest - (width + THICKNESS) / 2.).abs() < 0.1,
            "{furthest}"
        );
        // Not drawn at all, it's a dot at its left end.
        let none = outline(width, 0.);
        assert!(none.iter().all(|point| point.0.abs() <= END / 2. + 0.1));
    }

    #[test]
    fn its_ends_fade_out_over_a_fifth_of_it_and_a_line_being_drawn_isnt_faded_ahead() {
        let width = 200.;
        let (left, right) = (-END / 2., width + END / 2.);
        let [(clear, whole), (clear_end, whole_end)] = fades(width, left, right);
        // Clear at its very ends (its round ends past them clear too), whole a fifth or so in.
        assert!(clear > 0. && clear < 0.01, "{clear}");
        assert!(clear_end > 0.99 && clear_end < 1., "{clear_end}");
        assert!((whole - clear - FADE * width / (right - left)).abs() < 1e-4);
        assert!((clear_end - whole_end - FADE * width / (right - left)).abs() < 1e-4);
        assert!(whole < whole_end);
        // Halfway drawn in: its left end fades as it will, its right end is whole to its tip.
        let [(_, whole_half), (_, whole_end_half)] = fades(width, left, width / 2. + 2.25);
        assert!(whole_half > whole && whole_half < 0.5);
        assert!(whole_end_half > 1.);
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

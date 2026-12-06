//! An unread message's sheet has its top right corner folded down over it, showing the paper's
//! blue lining: in a list, and on the sheet of a message open. Read, the corner unfolds: it turns
//! over on the fold, as a piece of paper does, standing up and then lying flat, the paper's front
//! showing as it comes over; marked unread again, it folds back down the same way. The paper
//! curls a little as it goes, its tip leading and what's near the fold lagging behind, and it
//! darkens as it stands up, its shadow on the sheet drawing away and fading.
//!
//! Every view drawing a message shares how far its corner has got (`Folds`, a global), so a
//! change plays once, wherever it's drawn first: read in a message's sheet, its corner is flat
//! when the list shows it again. First drawn, a corner is as the message is, without turning.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

use gpui::{
    App, Background, Bounds, ColorSpace, Global, PathBuilder, Pixels, Point, Window, canvas,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};

use crate::debug_log;
use crate::flight::ease_in_out;
use crate::theme::Theme;

/// How long the corner takes to turn over all the way (less from part of the way).
pub const DURATION: Duration = Duration::from_millis(520);
/// The shadow the turned-down corner casts on the sheet, down and to the left: two layers of
/// `Theme::fold_shadow`, how far (`scale` times) and how dark. Standing up, it's cast further,
/// and fainter.
const SHADOW: [(f32, f32, f32); 2] = [(-0.5, 1., 0.6), (-1., 2., 0.3)];
/// How much further the shadow is cast with the corner standing up.
const SHADOW_REACH: f32 = 2.;
/// How much further the tip has turned than the paper at the fold, at most (standing up), in
/// radians: the curl.
const CURL: f32 = 0.5;
/// Points along each of the corner's free edges, from the fold to the tip, where it's curled.
const SAMPLES: usize = 8;
/// How dark the corner gets standing up, edge on to the light (of `Theme::fold_shadow`).
const SHADE: f32 = 1.;

/// How a message's corner is now: how far folded (1 down on the sheet, 0 flat), and which way
/// it's turning, or last turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folding {
    pub folded: f32,
    pub unfolding: bool,
}

impl Folding {
    /// Lying flat: nothing to draw.
    pub fn is_flat(self) -> bool {
        self.folded <= 0.
    }
}

/// Every message's corner as drawn last, by its id.
#[derive(Debug, Default)]
pub struct Folds(HashMap<i64, Corner>);

impl Global for Folds {}

#[derive(Clone, Copy, Debug)]
struct Corner {
    /// Down (unread), or flat.
    folded: bool,
    /// On its way there.
    turn: Option<Turn>,
}

#[derive(Clone, Copy, Debug)]
struct Turn {
    /// How far folded it was when it started.
    from: f32,
    started: Instant,
}

impl Corner {
    fn target(&self) -> f32 {
        if self.folded { 1. } else { 0. }
    }

    fn duration(&self, turn: &Turn) -> Duration {
        DURATION.mul_f32((self.target() - turn.from).abs())
    }

    fn at(&self, now: Instant) -> f32 {
        let to = self.target();
        match &self.turn {
            Some(turn) => {
                let elapsed = now.saturating_duration_since(turn.started).as_secs_f32();
                let duration = self.duration(turn).as_secs_f32();
                let t = if duration > 0. {
                    elapsed / duration
                } else {
                    1.
                };
                turn.from + (to - turn.from) * ease_in_out(t)
            }
            None => to,
        }
    }
}

impl Folds {
    /// The corner of `id`'s sheet now, as the message is unread (`folded`) or not: first drawn,
    /// as it is; changed since it was drawn last, turning over from where it got to. With Reduce
    /// Motion, at once. Returns whether it's still on its way (for another frame).
    pub fn update(
        &mut self,
        id: i64,
        folded: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (Folding, bool) {
        let corner = self.0.entry(id).or_insert(Corner { folded, turn: None });
        if corner.folded != folded {
            let from = corner.at(now);
            corner.folded = folded;
            corner.turn = Some(Turn { from, started: now });
            if folded {
                debug_log(format_args!("folded the corner of email {id}"));
            } else {
                debug_log(format_args!("unfolded the corner of email {id}"));
            }
        }
        if let Some(turn) = corner.turn
            && (reduce_motion
                || now.saturating_duration_since(turn.started) >= corner.duration(&turn))
        {
            corner.turn = None;
        }
        let folding = Folding {
            folded: corner.at(now),
            unfolding: !corner.folded,
        };
        (folding, corner.turn.is_some())
    }
}

/// How far the corner of the sheet of `id` is folded now, as the message is unread (`folded`) or
/// not (`Folds::update`), asking for another frame while it turns.
pub fn folding(id: i64, folded: bool, window: &mut Window, cx: &mut App) -> Folding {
    let reduce_motion = cx.reduce_motion();
    let (folding, turning) =
        cx.default_global::<Folds>()
            .update(id, folded, Instant::now(), reduce_motion);
    if turning {
        window.request_animation_frame();
    }
    folding
}

/// The corner, over the sheet's top right corner, `size` along each edge (scaled with the
/// sheet: `scale`): the corner cut away (painted in the page's color), its shadow, and the
/// corner turned over, its lining from light at the fold to deep at the tip, or its front as it
/// comes over. `None` when it lies flat. The sheet is positioned relatively.
pub fn corner(folding: Folding, size: f32, scale: f32, theme: &Theme) -> Option<impl IntoElement> {
    if folding.is_flat() {
        return None;
    }
    let (page, front, shadow) = (theme.background, theme.sheet, theme.fold_shadow);
    let lining = linear_gradient(
        225.,
        linear_color_stop(theme.fold_lining_light, 0.),
        linear_color_stop(theme.fold_lining, 1.),
    )
    .color_space(ColorSpace::Oklab);
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let fold = Fold::new(bounds, folding.folded, folding.unfolding);
                let (standing, lying) = (fold.angle.sin(), fold.angle.cos());
                paint_triangle(fold.cut, page, window);
                // Down on the sheet, it casts a shadow there; past standing up, it's over the
                // page.
                if lying > 0. {
                    let reach = scale * (1. + SHADOW_REACH * standing);
                    for (x, y, alpha) in SHADOW {
                        let offset = point(px(x * reach), px(y * reach));
                        paint_flap(&fold, offset, shadow.opacity(alpha * lying), window);
                    }
                }
                let origin = point(px(0.), px(0.));
                if fold.shows_front() {
                    paint_flap(&fold, origin, front, window);
                } else {
                    paint_flap(&fold, origin, lining, window);
                }
                if standing > 0.01 {
                    paint_flap(&fold, origin, shadow.opacity(SHADE * standing), window);
                }
            },
        )
        .absolute()
        .top_0()
        .right_0()
        .size(px(size * scale)),
    )
}

/// A folded corner's shapes, in its square (`bounds`), on either side of the fold, which goes
/// from the square's top left to its bottom right.
#[derive(Debug, PartialEq)]
struct Fold {
    /// What's folded away, above the fold: a pixel past the sheet's top and right edges, over
    /// the hairline of its shadow there.
    cut: [Point<Pixels>; 3],
    /// The corner turned over on the fold, as it's seen from above: from one end of the fold
    /// along its free edge to the tip (`Fold::tip`), and back along the other to the fold's other
    /// end (the edges curve as the paper curls). Down on the sheet, it's the cut mirrored in the
    /// fold; flat, the cut.
    flap: Vec<Point<Pixels>>,
    /// How far it's turned over, on the whole: 0 down on the sheet, π flat.
    angle: f32,
}

impl Fold {
    /// Folded `folded` of the way down (1 down on the sheet, 0 flat), turning up and over
    /// (`unfolding`) or back down.
    ///
    /// The tip has turned by `angle` about the fold (0 down, π flat), the paper at the fold a
    /// little less far, lagging behind it (`CURL`, most standing up), and in between, in
    /// proportion. Seen from above, a point that far from the fold, lying folded down, is as far
    /// across it as the paper between turns it (the integral of the cosine of its angle).
    fn new(bounds: Bounds<Pixels>, folded: f32, unfolding: bool) -> Self {
        let (left, top) = (bounds.left(), bounds.top());
        let (right, bottom) = (bounds.right(), bounds.bottom());
        let edge = px(1.);
        let tip_angle = PI * (1. - folded.clamp(0., 1.));
        let curl = CURL * tip_angle.sin() * if unfolding { 1. } else { -1. };
        let at_fold = tip_angle - curl;
        let middle = bounds.center();
        // Down on the sheet, the tip is the corner mirrored in the fold: its bottom left, as far
        // across the fold as `reach`, along `across`.
        let to_tip = point(left, bottom) - middle;
        let reach = to_tip.x.as_f32().hypot(to_tip.y.as_f32());
        let across = to_tip / reach;
        // How far across the fold the paper `distance` from it is seen.
        let seen = |distance: f32| -> f32 {
            if curl.abs() < 1e-4 {
                distance * tip_angle.cos()
            } else {
                reach / curl * ((at_fold + curl * distance / reach).sin() - at_fold.sin())
            }
        };
        // Along an edge, from a point on the fold to the tip: the point on the fold below it, and
        // how far from the fold it is, lying down.
        let along = |from: Point<Pixels>, t: f32| {
            let on_fold = from + (middle - from) * t;
            on_fold + across * seen(reach * t)
        };
        let ends = [point(left, top), point(right, bottom)];
        let mut flap: Vec<Point<Pixels>> = (0..=SAMPLES)
            .map(|step| along(ends[0], step as f32 / SAMPLES as f32))
            .collect();
        flap.extend(
            (0..SAMPLES)
                .rev()
                .map(|step| along(ends[1], step as f32 / SAMPLES as f32)),
        );
        Self {
            cut: [
                point(left - edge, top - edge),
                point(right + edge, top - edge),
                point(right + edge, bottom + edge),
            ],
            flap,
            angle: tip_angle - curl / 2.,
        }
    }

    /// The tip of the corner, as it's seen.
    #[cfg(test)]
    fn tip(&self) -> Point<Pixels> {
        self.flap[SAMPLES]
    }

    /// Past standing up, it's the paper's front that shows.
    fn shows_front(&self) -> bool {
        self.angle > PI / 2.
    }
}

/// The corner turned over (`Fold::flap`), `offset` from where it is.
fn paint_flap(
    fold: &Fold,
    offset: Point<Pixels>,
    color: impl Into<Background>,
    window: &mut Window,
) {
    let mut path = PathBuilder::fill();
    path.move_to(fold.flap[0] + offset);
    for &corner in &fold.flap[1..] {
        path.line_to(corner + offset);
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_triangle(corners: [Point<Pixels>; 3], color: impl Into<Background>, window: &mut Window) {
    let mut path = PathBuilder::fill();
    path.move_to(corners[0]);
    path.line_to(corners[1]);
    path.line_to(corners[2]);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    const SIZE: f32 = 20.;

    fn bounds() -> Bounds<Pixels> {
        Bounds::new(point(px(860.), px(40.)), size(px(SIZE), px(SIZE)))
    }

    fn near(a: Point<Pixels>, b: Point<Pixels>) -> bool {
        (a.x - b.x).abs() < px(0.01) && (a.y - b.y).abs() < px(0.01)
    }

    #[test]
    fn a_folded_corner_turns_the_corner_down_over_the_sheet() {
        let bounds = bounds();
        let fold = Fold::new(bounds, 1., false);
        // Which side of the fold (top left to bottom right) a point is on: above it, negative.
        let side = |p: Point<Pixels>| (p.y - bounds.top()) - (p.x - bounds.left());
        assert!(fold.cut.iter().all(|&p| side(p) <= px(0.)));
        assert!(fold.flap.iter().all(|&p| side(p) >= px(0.)));
        // The flap is the sheet's corner mirrored in the fold: its tip is at the bottom left.
        let mirrored = |p: Point<Pixels>| {
            point(
                bounds.left() + (p.y - bounds.top()),
                bounds.top() + (p.x - bounds.left()),
            )
        };
        assert!(near(fold.tip(), mirrored(bounds.top_right())));
        assert!(near(fold.tip(), bounds.bottom_left()));
        // Lying down, its edges are straight, from each end of the fold to the tip.
        let (start, end) = (fold.flap[0], fold.flap[fold.flap.len() - 1]);
        assert_eq!((start, end), (bounds.origin, bounds.bottom_right()));
        for (index, &p) in fold.flap.iter().enumerate() {
            let (from, t) = if index <= SAMPLES {
                (start, index as f32 / SAMPLES as f32)
            } else {
                (end, (2 * SAMPLES - index) as f32 / SAMPLES as f32)
            };
            assert!(near(p, from + (fold.tip() - from) * t), "{index}: {p:?}");
        }
        assert!(!fold.shows_front());
        // The cut reaches past the sheet's top and right edges.
        assert!(
            fold.cut
                .iter()
                .all(|p| p.y < bounds.top() || p.x > bounds.right())
        );
        assert!(
            fold.cut
                .iter()
                .any(|p| p.y < bounds.top() && p.x > bounds.right())
        );
    }

    #[test]
    fn unfolding_turns_the_corner_over_on_the_fold() {
        let bounds = bounds();
        // How far across the fold a point is seen: on the side it lies folded down (the bottom
        // left), positive.
        let side = |p: Point<Pixels>| ((p.y - bounds.top()) - (p.x - bounds.left())).as_f32();
        // Halfway, its tip stands up over the fold; the paper at the fold lags behind, so it's
        // seen a little short of it, on the side it's coming from, and its edges curve that way,
        // the middle of each further over than halfway to the tip. Folding back down, the other
        // way round.
        let standing = Fold::new(bounds, 0.5, true);
        let tip = side(standing.tip());
        assert!(tip > 0. && tip < SIZE / 4., "{tip}");
        let middle = side(standing.flap[SAMPLES / 2]);
        assert!(middle > tip / 2., "{middle} {tip}");
        let folding = Fold::new(bounds, 0.5, false);
        let tip = side(folding.tip());
        assert!(tip < 0. && tip > -SIZE / 4., "{tip}");
        assert!(side(folding.flap[SAMPLES / 2]) < tip / 2.);
        // Past standing up, its front shows; flat, it's the corner where it was, its tip at the
        // top right, its edges straight again.
        assert!(!standing.shows_front() || !folding.shows_front());
        assert!(Fold::new(bounds, 0.3, true).shows_front());
        let flat = Fold::new(bounds, 0., true);
        assert!(near(flat.tip(), bounds.top_right()));
        assert!(near(
            flat.flap[SAMPLES / 2],
            bounds.top_right() - point(px(SIZE / 2.), px(0.))
        ));
        // A quarter of the way, its tip has come up a little from the bottom left.
        let lifting = Fold::new(bounds, 0.75, true);
        assert!(lifting.tip().x > bounds.left() && lifting.tip().x < bounds.center().x);
    }

    #[test]
    fn a_corner_turns_when_its_message_is_read_or_unread() {
        let start = Instant::now();
        let mut folds = Folds::default();
        // First drawn, as it is.
        assert_eq!(
            folds.update(1, true, start, false),
            (
                Folding {
                    folded: 1.,
                    unfolding: false
                },
                false
            )
        );
        assert_eq!(folds.update(2, false, start, false).0.folded, 0.);
        // Read: it unfolds, slowly at first and last.
        let (now, turning) = folds.update(1, false, start, false);
        assert_eq!((now.folded, now.unfolding, turning), (1., true, true));
        let early = folds
            .update(1, false, start + DURATION / 10, false)
            .0
            .folded;
        let halfway = folds.update(1, false, start + DURATION / 2, false).0.folded;
        assert!(
            early > 0.95 && (halfway - 0.5).abs() < 0.01,
            "{early} {halfway}"
        );
        // Unread again halfway: it folds back down from there, in half the time.
        let back = start + DURATION / 2;
        let (now, turning) = folds.update(1, true, back, false);
        assert!(turning && !now.unfolding && (now.folded - 0.5).abs() < 0.01);
        let (end, turning) = folds.update(1, true, back + DURATION / 2, false);
        assert_eq!((end.folded, turning), (1., false));
        // With Reduce Motion, at once.
        let (flat, turning) = folds.update(1, false, back + DURATION, true);
        assert_eq!((flat.folded, turning), (0., false));
        assert!(flat.is_flat());
    }
}

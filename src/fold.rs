//! An unread message's sheet has its top right corner folded down over it, showing the paper's
//! blue lining: in a list, and on the sheet of a message open, where its bottom left corner is
//! folded up too (read to the end of a long message, the top one's out of sight, the bottom one
//! where the eye ends up). Read, the corner unfolds: it turns
//! over on the fold, as a piece of paper does, standing up and then lying flat, the paper's front
//! showing as it comes over; marked unread again, it folds back down the same way. The paper
//! curls a little as it goes, its tip leading and what's near the fold lagging behind, and it
//! darkens as it stands up, its shadow on the sheet drawing away and fading.
//!
//! Where the corner's turned over, the sheet is cut away: the page shows there, and the sheet's
//! shadow follows its edge along the fold (`sheet`, `paper.rs`), the corner's too while it's over
//! the page, until it lies flat and the sheet is whole again.
//!
//! Every view drawing a message shares how far its corner has got (`Folds`, a global), so a
//! change plays once, wherever it's drawn first: read in a message's sheet, its corner is flat
//! when the list shows it again. First drawn, a corner is as the message is, without turning.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

use gpui::{
    App, Background, Bounds, BoxShadow, ColorSpace, ContentMask, Corners, Global, Hsla,
    PathBuilder, Pixels, Point, Window, canvas, linear_color_stop, linear_gradient, point,
    prelude::*, px, size,
};

use crate::debug_log;
use crate::flight::ease_in_out;
use crate::store::EmailId;
use crate::theme::Theme;

mod paper;

/// How long the corner takes to turn over all the way (less from part of the way).
pub const DURATION: Duration = Duration::from_millis(520);
/// The shadow the turned-down corner casts on the sheet, down and to the left: two layers of
/// `Theme::fold_shadow`, how far and how dark. Standing up, it's cast further, and fainter.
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
pub struct Folds(HashMap<EmailId, State>);

impl Global for Folds {}

/// A message's corner (corners) as drawn last.
#[derive(Clone, Copy, Debug)]
struct State {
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

impl State {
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
        id: EmailId,
        folded: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (Folding, bool) {
        let corner = self.0.entry(id).or_insert(State { folded, turn: None });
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

/// A sheet's corner that folds: its top right (on every unread sheet), or its bottom left (as
/// well, on a message's page). The bottom left one is the top right turned half round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    TopRight,
    BottomLeft,
}

impl Corner {
    /// A message's page's: both.
    pub const BOTH: &[Corner] = &[Corner::TopRight, Corner::BottomLeft];
}

/// How far the corner of the sheet of `id` is folded now, as the message is unread (`folded`) or
/// not (`Folds::update`), asking for another frame while it turns.
pub fn folding(id: EmailId, folded: bool, window: &mut Window, cx: &mut App) -> Folding {
    let reduce_motion = cx.reduce_motion();
    let now = crate::now(cx);
    let (folding, turning) = cx
        .default_global::<Folds>()
        .update(id, folded, now, reduce_motion);
    if turning {
        window.request_animation_frame();
    }
    folding
}

/// A sheet of paper (`sheet`, positioned relatively, before its children) with `shadow`: its
/// `corners` flat (or without any), as its own background and shadow; turned down or turning,
/// its paper and shadow drawn under what's on it, each corner cut away where it's turned over,
/// and the shadow following the paper's edge there.
pub fn sheet<E: Styled + ParentElement>(
    sheet: E,
    folding: Option<Folding>,
    corners: &'static [Corner],
    size: f32,
    shadow: Vec<BoxShadow>,
    theme: &Theme,
) -> E {
    paper(sheet, folding, corners, size, shadow, theme.sheet)
}

/// As `sheet`, the paper `color` (a row marked: `Theme::marked_sheet`).
pub fn paper<E: Styled + ParentElement>(
    sheet: E,
    folding: Option<Folding>,
    corners: &'static [Corner],
    size: f32,
    shadow: Vec<BoxShadow>,
    color: Hsla,
) -> E {
    let Some(folding) = folding.filter(|folding| !folding.is_flat()) else {
        return sheet.bg(color).shadow(shadow);
    };
    sheet.child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let flaps = Flaps::of(bounds, corners, size, folding);
                let paints = paper::paints(
                    bounds,
                    &flaps.outline(bounds),
                    flaps.paper(bounds),
                    &shadow,
                    color,
                    window.scale_factor(),
                );
                for paint in paints {
                    match paint {
                        paper::Paint::Shadow { shadow, mask } => {
                            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                                window.paint_drop_shadows(
                                    bounds,
                                    Corners::default(),
                                    std::slice::from_ref(&shadow),
                                )
                            })
                        }
                        paper::Paint::Fill {
                            polygon,
                            hole,
                            color,
                            mask,
                        } => window.with_content_mask(
                            mask.map(|bounds| ContentMask { bounds }),
                            |window| {
                                let contours = [Some(&polygon), hole.as_ref()];
                                paint_polygon(contours.into_iter().flatten(), color, window)
                            },
                        ),
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// The square of a sheet's (`sheet`) corner, `size` along each edge.
fn corner_bounds(sheet: Bounds<Pixels>, corner: Corner, side: f32) -> Bounds<Pixels> {
    let origin = match corner {
        Corner::TopRight => point(sheet.right() - px(side), sheet.top()),
        Corner::BottomLeft => point(sheet.left(), sheet.bottom() - px(side)),
    };
    Bounds::new(origin, size(px(side), px(side)))
}

/// A sheet's corners turned over, each on its fold.
struct Flaps(Vec<(Corner, Fold)>);

impl Flaps {
    /// The `corners` of `sheet`, `size` along each edge, folded as `folding` has them.
    fn of(sheet: Bounds<Pixels>, corners: &[Corner], size: f32, folding: Folding) -> Self {
        Self(
            corners
                .iter()
                .map(|&corner| {
                    let square = corner_bounds(sheet, corner, size);
                    let fold = Fold::new(square, folding.folded, folding.unfolding);
                    (corner, fold.at(square, corner))
                })
                .collect(),
        )
    }

    fn get(&self, corner: Corner) -> Option<&Fold> {
        self.0
            .iter()
            .find(|(each, _)| *each == corner)
            .map(|(_, fold)| fold)
    }

    /// The sheet (`sheet`) as it's seen from above: its corners cut away along their folds, and
    /// each corner turned over where it's beyond its fold, over the page. Convex (where the paper
    /// curls, the line across it).
    fn outline(&self, sheet: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let mut points = vec![sheet.origin, sheet.bottom_right()];
        if self.get(Corner::TopRight).is_none() {
            points.push(sheet.top_right());
        }
        if self.get(Corner::BottomLeft).is_none() {
            points.push(sheet.bottom_left());
        }
        for (_, fold) in &self.0 {
            points.extend_from_slice(&fold.flap);
        }
        paper::hull(&points)
    }

    /// The sheet's paper under what's on it: all but its corners, cut away along their folds.
    fn paper(&self, sheet: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let mut corners = vec![sheet.origin];
        match self.get(Corner::TopRight) {
            Some(fold) => corners.extend(fold.cut()),
            None => corners.push(sheet.top_right()),
        }
        corners.push(sheet.bottom_right());
        match self.get(Corner::BottomLeft) {
            Some(fold) => corners.extend(fold.cut()),
            None => corners.push(sheet.bottom_left()),
        }
        corners
    }
}

/// A corner of the sheet, `size` along each edge, over the sheet's top right corner or its bottom
/// left: its shadow on the sheet, and the corner turned over, its lining from light at the fold
/// to deep at the tip, or its front as it comes over. `None` when it lies flat. The sheet is
/// positioned relatively, and drawn with `sheet`, which cuts the corner away.
pub fn corner(
    folding: Folding,
    corner: Corner,
    size: f32,
    theme: &Theme,
) -> Option<impl IntoElement> {
    if folding.is_flat() {
        return None;
    }
    let (front, shadow) = (theme.sheet, theme.fold_shadow);
    // Toward the tip: the bottom left, or (turned half round) the top right.
    let toward = match corner {
        Corner::TopRight => 225.,
        Corner::BottomLeft => 45.,
    };
    let lining = linear_gradient(
        toward,
        linear_color_stop(theme.fold_lining_light, 0.),
        linear_color_stop(theme.fold_lining, 1.),
    )
    .color_space(ColorSpace::Oklab);
    // The light's from above: a corner's shadow falls down, and away from the sheet's edge it's
    // on (the bottom left's to the right).
    let away = match corner {
        Corner::TopRight => 1.,
        Corner::BottomLeft => -1.,
    };
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let fold = Fold::new(bounds, folding.folded, folding.unfolding).at(bounds, corner);
                let (standing, lying) = (fold.angle.sin(), fold.angle.cos());
                // Down on the sheet, it casts a shadow there; past standing up, it's over the
                // page.
                if lying > 0. {
                    let reach = 1. + SHADOW_REACH * standing;
                    for (x, y, alpha) in SHADOW {
                        let offset = point(px(away * x * reach), px(y * reach));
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
        .map(|this| match corner {
            Corner::TopRight => this.top_0().right_0(),
            Corner::BottomLeft => this.bottom_0().left_0(),
        })
        .size(px(size)),
    )
}

/// A folded corner's shapes, in its square (`bounds`), on either side of the fold, which goes
/// from the square's top left to its bottom right.
#[derive(Debug, PartialEq)]
struct Fold {
    /// The corner turned over on the fold, as it's seen from above: from one end of the fold
    /// along its free edge to the tip (`Fold::tip`), and back along the other to the fold's other
    /// end (the edges curve as the paper curls). Down on the sheet, it's the square's top right
    /// half mirrored in the fold; flat, that half.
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

    /// As the top right corner of its square (`square`), or turned half round about the
    /// square's middle, the bottom left.
    fn at(mut self, square: Bounds<Pixels>, corner: Corner) -> Self {
        if corner == Corner::BottomLeft {
            let twice = square.origin + square.bottom_right();
            for point in &mut self.flap {
                *point = twice - *point;
            }
        }
        self
    }

    /// Where the sheet's paper goes round the corner, going round the sheet clockwise: cut
    /// along the fold. Down on the sheet, the corner turned over lies over the rest of the
    /// corner's square, so the paper leaves that out too and only the corner's edge along the
    /// fold is drawn there (the paper's would show a light line along it, where it isn't all
    /// covered).
    fn cut(&self) -> Vec<Point<Pixels>> {
        let (start, end) = (self.flap[0], self.flap[self.flap.len() - 1]);
        let mut cut = vec![start];
        if self.angle <= 0. {
            // The square's corner under the corner turned over: its bottom left (the bottom left
            // corner's, its top right).
            cut.push(point(start.x, end.y));
        }
        cut.push(end);
        cut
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

/// Polygons filled with `color` where they don't overlap (one inside another, the ring
/// between).
fn paint_polygon<'a>(
    contours: impl IntoIterator<Item = &'a Vec<Point<Pixels>>>,
    color: impl Into<Background>,
    window: &mut Window,
) {
    let mut path = PathBuilder::fill();
    for corners in contours {
        let Some((&first, rest)) = corners.split_first() else {
            continue;
        };
        path.move_to(first);
        for &corner in rest {
            path.line_to(corner);
        }
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;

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
    }

    /// A sheet with its corner's square at its top right.
    fn sheet() -> (Bounds<Pixels>, Bounds<Pixels>) {
        let sheet = Bounds::new(point(px(300.), px(40.)), size(px(580.), px(76.)));
        (sheet, corner_bounds(sheet, Corner::TopRight, SIZE))
    }

    /// The corners of `sheet` folded `folded` of the way down.
    fn flaps(sheet: Bounds<Pixels>, corners: &[Corner], folded: f32) -> Flaps {
        let folding = Folding {
            folded,
            unfolding: true,
        };
        Flaps::of(sheet, corners, SIZE, folding)
    }

    fn ordered(mut points: Vec<Point<Pixels>>) -> Vec<Point<Pixels>> {
        points.sort_by(|a, b| {
            (a.x.as_f32().total_cmp(&b.x.as_f32())).then(a.y.as_f32().total_cmp(&b.y.as_f32()))
        });
        points
    }

    #[test]
    fn a_sheet_is_cut_away_where_its_corner_is_turned_over() {
        let (sheet, corner) = sheet();
        let top_right = &[Corner::TopRight];
        assert_eq!(corner.top_right(), sheet.top_right());
        // Down: seen from above, the sheet's corner is cut away along the fold.
        let down = flaps(sheet, top_right, 1.);
        let pentagon = vec![
            sheet.origin,
            corner.origin,
            corner.bottom_right(),
            sheet.bottom_right(),
            sheet.bottom_left(),
        ];
        assert_eq!(ordered(down.outline(sheet)), ordered(pentagon));
        // Its paper leaves out the corner's whole square, the corner turned over lying on it.
        assert_eq!(
            down.paper(sheet),
            vec![
                sheet.origin,
                corner.origin,
                corner.bottom_left(),
                corner.bottom_right(),
                sheet.bottom_right(),
                sheet.bottom_left(),
            ]
        );
        // Turning, the paper is cut along the fold, the corner turned over drawn over it.
        assert_eq!(flaps(sheet, top_right, 0.5).paper(sheet).len(), 5);
        // Past standing up, the corner turned over is over the page: the outline takes it in, to
        // its tip.
        let over = flaps(sheet, top_right, 0.25);
        let fold = over.get(Corner::TopRight).unwrap();
        assert!(fold.shows_front());
        let outline = over.outline(sheet);
        assert!(outline.iter().any(|&p| near(p, fold.tip())));
        assert!(outline.len() > 5);
        // Flat, it's the whole sheet.
        let outline = ordered(flaps(sheet, top_right, 0.).outline(sheet));
        let whole = ordered(vec![
            sheet.origin,
            sheet.top_right(),
            sheet.bottom_right(),
            sheet.bottom_left(),
        ]);
        assert_eq!(outline.len(), 4, "{outline:?}");
        for (a, b) in outline.iter().zip(&whole) {
            assert!(near(*a, *b), "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_message_pages_sheet_folds_its_bottom_left_corner_too() {
        let (sheet, top) = sheet();
        let bottom = corner_bounds(sheet, Corner::BottomLeft, SIZE);
        assert_eq!(bottom.bottom_left(), sheet.bottom_left());
        // Down: the bottom left corner is folded up over the sheet, its tip at its square's top
        // right, the sheet cut away along both folds.
        let down = flaps(sheet, Corner::BOTH, 1.);
        let fold = down.get(Corner::BottomLeft).unwrap();
        assert!(near(fold.tip(), bottom.top_right()));
        let hexagon = vec![
            sheet.origin,
            top.origin,
            top.bottom_right(),
            sheet.bottom_right(),
            bottom.bottom_right(),
            bottom.origin,
        ];
        assert_eq!(ordered(down.outline(sheet)), ordered(hexagon));
        // Its paper leaves out both corners' squares, going round the sheet.
        assert_eq!(
            down.paper(sheet),
            vec![
                sheet.origin,
                top.origin,
                top.bottom_left(),
                top.bottom_right(),
                sheet.bottom_right(),
                bottom.bottom_right(),
                bottom.top_right(),
                bottom.origin,
            ]
        );
        // As it turns, it's the top right corner turned half round about the sheet's middle.
        let twice = sheet.origin + sheet.bottom_right();
        for folded in [1., 0.75, 0.5, 0.25, 0.] {
            let both = flaps(sheet, Corner::BOTH, folded);
            let (top, bottom) = (
                both.get(Corner::TopRight).unwrap(),
                both.get(Corner::BottomLeft).unwrap(),
            );
            assert_eq!(top.flap.len(), bottom.flap.len());
            for (&a, &b) in top.flap.iter().zip(&bottom.flap) {
                assert!(near(b, twice - a), "{folded}: {a:?} {b:?}");
            }
            assert_eq!(top.angle, bottom.angle);
        }
        // Flat, the sheet's whole again.
        assert_eq!(flaps(sheet, Corner::BOTH, 0.).paper(sheet).len(), 6);
        assert_eq!(flaps(sheet, Corner::BOTH, 0.).outline(sheet).len(), 4);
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
            folds.update(EmailId(1), true, start, false),
            (
                Folding {
                    folded: 1.,
                    unfolding: false
                },
                false
            )
        );
        assert_eq!(folds.update(EmailId(2), false, start, false).0.folded, 0.);
        // Read: it unfolds, slowly at first and last.
        let (now, turning) = folds.update(EmailId(1), false, start, false);
        assert_eq!((now.folded, now.unfolding, turning), (1., true, true));
        let early = folds
            .update(EmailId(1), false, start + DURATION / 10, false)
            .0
            .folded;
        let halfway = folds
            .update(EmailId(1), false, start + DURATION / 2, false)
            .0
            .folded;
        assert!(
            early > 0.95 && (halfway - 0.5).abs() < 0.01,
            "{early} {halfway}"
        );
        // Unread again halfway: it folds back down from there, in half the time.
        let back = start + DURATION / 2;
        let (now, turning) = folds.update(EmailId(1), true, back, false);
        assert!(turning && !now.unfolding && (now.folded - 0.5).abs() < 0.01);
        let (end, turning) = folds.update(EmailId(1), true, back + DURATION / 2, false);
        assert_eq!((end.folded, turning), (1., false));
        // With Reduce Motion, at once.
        let (flat, turning) = folds.update(EmailId(1), false, back + DURATION, true);
        assert_eq!((flat.folded, turning), (0., false));
        assert!(flat.is_flat());
    }
}

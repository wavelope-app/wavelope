//! A sheet with its corner folded (its top right, its bottom left, or both): its paper, the
//! shape of it seen from above (the corner cut away, and the corner turned over where it's over
//! the page), and the shadow it casts on the page following that shape, the way gpui casts a
//! box's. The bottom left corner is worked out as the top right, turned half round.
//!
//! gpui only blurs boxes. Away from the corner the shape is the sheet's box, so there each layer
//! of its shadow is gpui's own, masked off around the corner. Around the corner it's drawn here:
//! how dark a blurred shadow is near a straight edge depends only on how far it is, so the layer
//! is bands around the shape, each between the shape grown by some and by a little more (its
//! corners round), as dark as gpui's shadow that far out. Its corners are rounded a little first
//! (by `ROUNDING` of the blur), as gpui does a box's, so a corner's shadow is as light as a
//! blurred one is. Far enough from the corner, the bands and gpui's shadow are the same, so they
//! meet unseen. A band is a ring, not laid over the ones inside it: the window's colors are 8-bit,
//! and a faint shadow laid over another, a fraction of a step darker, would round back to it.

use std::f32::consts::{PI, SQRT_2};
use std::ops::{Add, Mul, Sub};

use gpui::{Bounds, BoxShadow, Hsla, Pixels, Point, point, px};

use super::Corner;

/// How much a layer's shape is rounded at its corners, of its blur (sigma times √2): gpui's
/// for a box (`r0` in its shader), the radius that makes a blurred square corner as light as
/// it is.
const ROUNDING: f32 = 1.15;
/// How much gpui rounds a box's corners for its shadow, of the blur, before it blurs it (`r1`):
/// nearer its corner than that, a box's shadow isn't the same as its edge's.
const GPUI_ROUNDING: f32 = 2.;
/// How much darker each band is than the one around it, at most: less than a step of 8-bit
/// color on the page.
const STEP: f32 = 0.003;
/// How many bands a layer has, at most (on a dark page, where its steps don't show).
const MAX_BANDS: usize = 16;
/// How close a band's rounded corners are to round, in pixels.
const TOLERANCE: f32 = 0.05;
/// Further than anything is drawn: a mask's side that doesn't end.
const FAR: f32 = 1e5;

/// What a sheet's paper is drawn as, in order.
#[derive(Debug)]
pub enum Paint {
    /// One of the sheet's box shadows, as gpui draws it, within `mask`.
    Shadow {
        shadow: BoxShadow,
        mask: Bounds<Pixels>,
    },
    /// A polygon, filled with `color` within `mask` (or all of it), but for what's inside `hole`.
    Fill {
        polygon: Vec<Point<Pixels>>,
        hole: Option<Vec<Point<Pixels>>>,
        color: Hsla,
        mask: Option<Bounds<Pixels>>,
    },
}

/// The paper of a sheet (`sheet`, its bounds) and its shadows: `outline` is its shape seen from
/// above, convex, inside the sheet's bounds and on its edges but for its top right corner and
/// its bottom left; `body` is the paper under what's on it (`color`). `scale` is the display's.
pub fn paints(
    sheet: Bounds<Pixels>,
    outline: &[Point<Pixels>],
    body: Vec<Point<Pixels>>,
    shadows: &[BoxShadow],
    color: Hsla,
    scale: f32,
) -> Vec<Paint> {
    let snap = Snap(scale);
    let sheet = Rect::from(sheet);
    let outline: Vec<V> = outline.iter().map(|&p| V::from(p)).collect();
    // The outline's edges other than the sheet's: the corners.
    let cuts: Vec<Plane> = planes(&outline)
        .into_iter()
        .filter(|plane| !sheet.has_edge(plane))
        .collect();
    let mut paints = Vec::new();
    for shadow in shadows.iter().filter(|shadow| !shadow.inset) {
        layer(sheet, &cuts, shadow, snap, &mut paints);
    }
    paints.push(Paint::Fill {
        polygon: body,
        hole: None,
        color,
        mask: None,
    });
    paints
}

/// One layer of the shadow: gpui's where the cut corners don't change it, bands around them.
fn layer(sheet: Rect, cuts: &[Plane], shadow: &BoxShadow, snap: Snap, paints: &mut Vec<Paint>) {
    let spread = shadow.spread_radius.as_f32();
    let offset = V::from(shadow.offset);
    // As gpui draws it: the sheet moved, grown by the spread, out to whole device pixels.
    let rect = snap.cover(sheet.moved(offset).grown(spread));
    // The corners' edges, moved alike.
    let cuts: Vec<Plane> = cuts
        .iter()
        .map(|plane| plane.moved(spread + plane.n.dot(offset)))
        .collect();
    // Each corner as the top right: the bottom left turned half round about the box's middle,
    // and what's drawn for it turned back.
    let mut zones = Zones::default();
    let mut bands = Vec::new();
    for corner in [Corner::TopRight, Corner::BottomLeft] {
        let turn = corner.turn(rect);
        let cuts: Vec<Plane> = cuts
            .iter()
            .filter(|plane| corner.is_cut_by(plane))
            .map(|&plane| turn.plane(plane))
            .collect();
        let mut drawn = Vec::new();
        let Some(zone) = corner_bands(rect, &cuts, shadow, snap, &mut drawn) else {
            continue;
        };
        // On a sheet too small for the two to be apart, the bottom left's left to gpui.
        if zones.add(corner, zone, turn) {
            bands.extend(drawn.into_iter().map(|paint| turn.paint(paint)));
        }
    }
    zones.push_shadow(shadow, paints);
    paints.extend(bands);
}

/// A corner's bands, worked out as the top right's: `rect` is the layer's box, `cuts` the
/// corner's edges. Returns where they're drawn (gpui's shadow drawn elsewhere), and `None` where
/// gpui's shadow is right as it is.
fn corner_bands(
    rect: Rect,
    cuts: &[Plane],
    shadow: &BoxShadow,
    snap: Snap,
    paints: &mut Vec<Paint>,
) -> Option<Zone> {
    let sigma = shadow.blur_radius.as_f32();
    let spread = shadow.spread_radius.as_f32();
    let offset = V::from(shadow.offset);
    if cuts.is_empty() {
        return None;
    }
    if sigma <= 0. {
        // Not blurred: the shape itself, its edge hard.
        let shape = rect.cut(cuts);
        if !rect.is_cut_by(cuts) || shape.len() < 3 {
            return None;
        }
        let (top_end, right_end) = edge_ends(&shape, rect);
        let zone = Zone::new(
            snap.floor(top_end - 1.),
            snap.ceil(right_end + 1.),
            rect,
            0.,
        );
        paints.push(Paint::Fill {
            polygon: zone.clip(&shape),
            hole: None,
            color: shadow.color,
            mask: Some(zone.mask()),
        });
        return Some(zone);
    }
    let blur = sigma * SQRT_2;
    let (min_edge, max_edge) = (
        rect.width().min(rect.height()),
        rect.width().max(rect.height()),
    );
    let rounding = (ROUNDING * blur).min(min_edge / 2.);
    // The shape shrunk by its rounding: grown back by as much, it's the shape with its corners
    // rounded, and grown by more, how far out a band reaches.
    let inner_rect = rect.grown(-rounding);
    let inner_cuts: Vec<Plane> = cuts.iter().map(|plane| plane.moved(-rounding)).collect();
    if inner_rect.is_empty() || !inner_rect.is_cut_by(&inner_cuts) {
        return None;
    }
    let core = inner_rect.cut(&inner_cuts);
    if core.len() < 3 {
        return None;
    }
    // Where the bands differ from the edges' shadows (beside the corner, not along the edges)
    // and where gpui's box shadow does (nearer its corner than its own rounding).
    let gpui_rounding = (GPUI_ROUNDING * blur).min(min_edge / 2.);
    let (top_end, right_end) = edge_ends(&core, inner_rect);
    let zone = Zone::new(
        snap.floor(top_end.min(rect.right - gpui_rounding) - 1.),
        snap.ceil(right_end.max(rect.top + gpui_rounding) + 1.),
        rect,
        gpui_rounding,
    );
    // How dark the shadow is at each band's edge, `t` from the core.
    let darkness = |t: f32| blurred(t - rounding, blur, min_edge, max_edge);
    // Nothing that shows (off the paper) is nearer the core than this.
    let nearest = (rounding - spread - offset.x.abs() - offset.y.abs() - 1.).max(0.);
    // gpui draws nothing further out than three sigmas.
    let furthest = rounding + 3. * sigma;
    let (darkest, lightest) = (darkness(nearest), darkness(furthest));
    let alpha = shadow.color.a;
    let count = ((alpha * (darkest - lightest) / STEP).ceil() as usize).clamp(1, MAX_BANDS);
    // Each band's outer edge, and how dark the shadow is there, evenly darker inward.
    let edges: Vec<(f32, f32)> = (0..=count)
        .map(|index| {
            let value = darkest - (darkest - lightest) * index as f32 / count as f32;
            let t = match index {
                0 => nearest,
                _ if index == count => furthest,
                _ => reach(&darkness, value, nearest, furthest),
            };
            (t, value)
        })
        .collect();
    // Between two edges, as dark as halfway between theirs; inside the first, as the first.
    let mut inside = None;
    for (index, &(t, value)) in edges.iter().enumerate() {
        let value = match index {
            0 => value,
            _ => (edges[index - 1].1 + value) / 2.,
        };
        let polygon = zone.clip(&grown(&core, t));
        paints.push(Paint::Fill {
            polygon: polygon.clone(),
            hole: inside.replace(polygon),
            color: Hsla {
                a: alpha * value,
                ..shadow.color
            },
            mask: Some(zone.mask()),
        });
    }
    Some(zone)
}

/// Where a shape's top edge ends on the right, and its right edge at the top: beyond them, it's
/// the corner.
fn edge_ends(shape: &[V], rect: Rect) -> (f32, f32) {
    let top_end = shape
        .iter()
        .filter(|p| (p.y - rect.top).abs() < 1e-3)
        .map(|p| p.x)
        .fold(rect.left, f32::max);
    let right_end = shape
        .iter()
        .filter(|p| (p.x - rect.right).abs() < 1e-3)
        .map(|p| p.y)
        .fold(rect.bottom, f32::min);
    (top_end, right_end)
}

/// How dark a blurred box's shadow is `d` outside its edge (negative inside), of its color, away
/// from its corners, as gpui's shader has it: `blur` is sigma times √2, and the box `min_edge`
/// across (its shorter side) and `max_edge` (its longer).
fn blurred(d: f32, blur: f32, min_edge: f32, max_edge: f32) -> f32 {
    let scale = 0.5 * erf7(0.5 * max_edge / blur);
    scale * (erf7((min_edge + d) / blur) - erf7(d / blur))
}

/// gpui's approximation of the error function (`erf7` in its shaders).
fn erf7(x: f32) -> f32 {
    let x = x.clamp(-10., 10.) * (2. / PI.sqrt());
    let xx = x * x;
    let x = x + (0.24295 + (0.03395 + 0.0104 * xx) * xx) * (x * xx);
    x / (1. + x * x).sqrt()
}

/// How far out (between `near` and `far`) `darkness`, falling outward, comes down to `value`.
fn reach(darkness: &impl Fn(f32) -> f32, value: f32, near: f32, far: f32) -> f32 {
    let (mut near, mut far) = (near, far);
    for _ in 0..32 {
        let middle = (near + far) / 2.;
        if darkness(middle) > value {
            near = middle;
        } else {
            far = middle;
        }
    }
    (near + far) / 2.
}

/// The part of a layer drawn as bands: right of `left` and above `bottom` (either may go on
/// for ever). gpui draws the rest.
struct Zone {
    left: f32,
    bottom: f32,
}

impl Zone {
    /// Right of `left` and above `bottom`, where those are clear of the box's (`rect`) other
    /// corners, by its shadow's rounding: if not, all the way.
    fn new(left: f32, bottom: f32, rect: Rect, rounding: f32) -> Self {
        Self {
            left: if left > rect.left + rounding {
                left
            } else {
                -FAR
            },
            bottom: if bottom < rect.bottom - rounding {
                bottom
            } else {
                FAR
            },
        }
    }

    fn mask(&self) -> Bounds<Pixels> {
        Rect {
            left: self.left,
            top: -FAR,
            right: FAR,
            bottom: self.bottom,
        }
        .into()
    }

    /// A polygon cut down to (a little more than) the zone, so as not to draw more than it shows.
    fn clip(&self, polygon: &[V]) -> Vec<Point<Pixels>> {
        let left = Plane {
            n: V::new(-1., 0.),
            c: -(self.left - 2.),
        };
        let bottom = Plane {
            n: V::new(0., 1.),
            c: self.bottom + 2.,
        };
        clip(&clip(polygon, left), bottom)
            .into_iter()
            .map(Point::from)
            .collect()
    }
}

/// Where a layer's corners are drawn as bands, the rest left to gpui: right of `right_of` and
/// above `above` (the top right's zone), and left of `left_of` and below `below` (the bottom
/// left's, turned back). Without a zone, those are where nothing is.
struct Zones {
    right_of: f32,
    above: f32,
    left_of: f32,
    below: f32,
}

impl Default for Zones {
    fn default() -> Self {
        Self {
            right_of: FAR,
            above: -FAR,
            left_of: -FAR,
            below: FAR,
        }
    }
}

impl Zones {
    /// `corner`'s zone, worked out as the top right's (`zone`, turned by `turn`), unless it would
    /// overlap the other's. Returns whether it's added.
    fn add(&mut self, corner: Corner, zone: Zone, turn: Turn) -> bool {
        let mask = turn.rect(Rect::from(zone.mask()));
        match corner {
            Corner::TopRight => (self.right_of, self.above) = (mask.left, mask.bottom),
            Corner::BottomLeft => {
                if self.right_of < FAR && mask.right >= self.right_of {
                    return false;
                }
                (self.left_of, self.below) = (mask.right, mask.top);
            }
        }
        true
    }

    /// The layer as gpui draws it, outside the zones: left of the top right's and below it, and
    /// right of the bottom left's and above it.
    fn push_shadow(&self, shadow: &BoxShadow, paints: &mut Vec<Paint>) {
        let masks = [
            Rect {
                right: self.left_of,
                bottom: self.below,
                ..Rect::FAR
            },
            Rect {
                left: self.left_of,
                right: self.right_of,
                ..Rect::FAR
            },
            Rect {
                left: self.right_of,
                top: self.above,
                ..Rect::FAR
            },
        ];
        for mask in masks.into_iter().filter(|mask| !mask.is_empty()) {
            paints.push(Paint::Shadow {
                shadow: shadow.clone(),
                mask: mask.into(),
            });
        }
    }
}

impl Corner {
    /// Whether an edge of the outline (not the sheet's) is this corner's: facing up or right,
    /// the top right's; down or left, the bottom left's.
    fn is_cut_by(self, plane: &Plane) -> bool {
        let up_or_right = plane.n.x - plane.n.y > 0.;
        up_or_right == (self == Corner::TopRight)
    }

    /// What turns it to the top right of `rect` (and back): half a turn about its middle, for
    /// the bottom left.
    fn turn(self, rect: Rect) -> Turn {
        match self {
            Corner::TopRight => Turn(None),
            Corner::BottomLeft => {
                Turn(Some(V::new(rect.left + rect.right, rect.top + rect.bottom)))
            }
        }
    }
}

/// Half a turn about a point (twice it), or none. Turned twice, a thing's back where it was.
#[derive(Clone, Copy, Debug)]
struct Turn(Option<V>);

impl Turn {
    fn point(self, p: V) -> V {
        match self.0 {
            Some(twice) => twice - p,
            None => p,
        }
    }

    fn plane(self, plane: Plane) -> Plane {
        match self.0 {
            Some(twice) => Plane {
                n: plane.n * -1.,
                c: plane.c - plane.n.dot(twice),
            },
            None => plane,
        }
    }

    fn rect(self, rect: Rect) -> Rect {
        let (a, b) = (
            self.point(V::new(rect.left, rect.top)),
            self.point(V::new(rect.right, rect.bottom)),
        );
        Rect {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        }
    }

    /// A band drawn (`Paint::Fill`), turned.
    fn paint(self, paint: Paint) -> Paint {
        let points = |polygon: Vec<Point<Pixels>>| -> Vec<Point<Pixels>> {
            polygon
                .into_iter()
                .map(|p| self.point(V::from(p)).into())
                .collect()
        };
        match paint {
            Paint::Fill {
                polygon,
                hole,
                color,
                mask,
            } => Paint::Fill {
                polygon: points(polygon),
                hole: hole.map(points),
                color,
                mask: mask.map(|mask| self.rect(Rect::from(mask)).into()),
            },
            shadow => shadow,
        }
    }
}

/// The convex hull of `points`, in order.
pub fn hull(points: &[Point<Pixels>]) -> Vec<Point<Pixels>> {
    let mut points: Vec<V> = points.iter().map(|&p| V::from(p)).collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| (*a - *b).length() < 1e-3);
    if points.len() < 3 {
        return points.into_iter().map(Point::from).collect();
    }
    // Andrew's monotone chain: the lower chain, then the upper, each turning one way only.
    let mut hull: Vec<V> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let ordered: Box<dyn Iterator<Item = &V>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in ordered {
            while hull.len() >= start + 2
                && (hull[hull.len() - 1] - hull[hull.len() - 2]).cross(p - hull[hull.len() - 2])
                    <= 1e-4
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull.into_iter().map(Point::from).collect()
}

/// A convex polygon grown by `by` all round, its corners round.
fn grown(polygon: &[V], by: f32) -> Vec<V> {
    if by <= 1e-3 {
        return polygon.to_vec();
    }
    let planes = planes(polygon);
    // Going round the polygon its normals turn the same way, less than half a turn at a time.
    let way = orientation(polygon);
    let count = polygon.len();
    let mut grown = Vec::with_capacity(count * 4);
    for index in 0..count {
        let (before, after) = (planes[(index + count - 1) % count].n, planes[index].n);
        let from = before.y.atan2(before.x);
        let mut turn = after.y.atan2(after.x) - from;
        if way * turn < 0. {
            turn += way * 2. * PI;
        }
        if turn.abs() > PI {
            turn = 0.;
        }
        let step = 2. * (1. - TOLERANCE / by).max(-1.).acos();
        let steps = (turn.abs() / step).ceil().max(1.) as usize;
        for step in 0..=steps {
            let angle = from + turn * step as f32 / steps as f32;
            grown.push(polygon[index] + V::new(angle.cos(), angle.sin()) * by);
        }
    }
    grown
}

/// The edges of a convex polygon as half-planes, from each corner to the next.
fn planes(polygon: &[V]) -> Vec<Plane> {
    let way = orientation(polygon);
    (0..polygon.len())
        .map(|index| {
            let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
            let along = b - a;
            let length = along.length().max(1e-6);
            let n = V::new(along.y, -along.x) * (way / length);
            Plane { n, c: n.dot(a) }
        })
        .collect()
}

/// Which way round a polygon goes: 1 or -1.
fn orientation(polygon: &[V]) -> f32 {
    let area: f32 = (0..polygon.len())
        .map(|index| polygon[index].cross(polygon[(index + 1) % polygon.len()]))
        .sum();
    if area >= 0. { 1. } else { -1. }
}

/// What of a convex polygon is inside a half-plane (Sutherland and Hodgman).
fn clip(polygon: &[V], plane: Plane) -> Vec<V> {
    let mut clipped = Vec::with_capacity(polygon.len() + 1);
    for index in 0..polygon.len() {
        let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
        let (inside_a, inside_b) = (plane.outside(a) <= 0., plane.outside(b) <= 0.);
        if inside_a {
            clipped.push(a);
        }
        if inside_a != inside_b {
            let t = plane.outside(a) / (plane.outside(a) - plane.outside(b));
            clipped.push(a + (b - a) * t);
        }
    }
    clipped
}

/// The points `n·p <= c`: `n` is the edge's outward normal, of length 1.
#[derive(Clone, Copy, Debug)]
struct Plane {
    n: V,
    c: f32,
}

impl Plane {
    /// How far outside `p` is (negative inside).
    fn outside(&self, p: V) -> f32 {
        self.n.dot(p) - self.c
    }

    /// Moved out by `by` (in, negative).
    fn moved(&self, by: f32) -> Self {
        Self {
            c: self.c + by,
            ..*self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    const FAR: Self = Self {
        left: -FAR,
        top: -FAR,
        right: FAR,
        bottom: FAR,
    };

    fn width(&self) -> f32 {
        self.right - self.left
    }

    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn is_empty(&self) -> bool {
        self.width() <= 0. || self.height() <= 0.
    }

    fn moved(&self, by: V) -> Self {
        Self {
            left: self.left + by.x,
            top: self.top + by.y,
            right: self.right + by.x,
            bottom: self.bottom + by.y,
        }
    }

    fn grown(&self, by: f32) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }

    fn corners(&self) -> [V; 4] {
        [
            V::new(self.left, self.top),
            V::new(self.right, self.top),
            V::new(self.right, self.bottom),
            V::new(self.left, self.bottom),
        ]
    }

    /// Whether `plane` lies along one of its edges.
    fn has_edge(&self, plane: &Plane) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let (n, c) = (plane.n, plane.c);
        (near(n.x, 0.) && near(n.y, -1.) && near(-c, self.top))
            || (near(n.x, 0.) && near(n.y, 1.) && near(c, self.bottom))
            || (near(n.x, -1.) && near(n.y, 0.) && near(-c, self.left))
            || (near(n.x, 1.) && near(n.y, 0.) && near(c, self.right))
    }

    /// Whether any of `cuts` takes something off it.
    fn is_cut_by(&self, cuts: &[Plane]) -> bool {
        cuts.iter()
            .any(|plane| self.corners().iter().any(|&p| plane.outside(p) > 1e-3))
    }

    /// What's left of it with `cuts` taken off.
    fn cut(&self, cuts: &[Plane]) -> Vec<V> {
        cuts.iter()
            .fold(self.corners().to_vec(), |polygon, &plane| {
                clip(&polygon, plane)
            })
    }
}

impl From<Bounds<Pixels>> for Rect {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Self {
            left: bounds.left().as_f32(),
            top: bounds.top().as_f32(),
            right: bounds.right().as_f32(),
            bottom: bounds.bottom().as_f32(),
        }
    }
}

impl From<Rect> for Bounds<Pixels> {
    fn from(rect: Rect) -> Self {
        Bounds::from_corners(
            point(px(rect.left), px(rect.top)),
            point(px(rect.right), px(rect.bottom)),
        )
    }
}

/// Rounding to the display's pixels (`scale` to a point).
#[derive(Clone, Copy)]
struct Snap(f32);

impl Snap {
    fn floor(&self, x: f32) -> f32 {
        (x * self.0).floor() / self.0
    }

    fn ceil(&self, x: f32) -> f32 {
        (x * self.0).ceil() / self.0
    }

    /// Out to whole pixels, as gpui puts a shadow's box.
    fn cover(&self, rect: Rect) -> Rect {
        Rect {
            left: self.floor(rect.left),
            top: self.floor(rect.top),
            right: self.ceil(rect.right),
            bottom: self.ceil(rect.bottom),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct V {
    x: f32,
    y: f32,
}

impl V {
    fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
}

impl Add for V {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for V {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for V {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by)
    }
}

impl From<Point<Pixels>> for V {
    fn from(p: Point<Pixels>) -> Self {
        Self::new(p.x.as_f32(), p.y.as_f32())
    }
}

impl From<V> for Point<Pixels> {
    fn from(v: V) -> Self {
        point(px(v.x), px(v.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    const SCALE: f32 = 2.;
    const FOLD: f32 = 20.;

    fn sheet() -> Bounds<Pixels> {
        Bounds::new(point(px(300.), px(40.)), size(px(580.), px(76.)))
    }

    fn rect() -> Rect {
        Rect::from(sheet())
    }

    /// The sheet with its corner cut away along the fold.
    fn pentagon() -> Vec<Point<Pixels>> {
        let r = rect();
        [
            (r.left, r.top),
            (r.right - FOLD, r.top),
            (r.right, r.top + FOLD),
            (r.right, r.bottom),
            (r.left, r.bottom),
        ]
        .map(|(x, y)| point(px(x), px(y)))
        .to_vec()
    }

    /// A list's sheet's shadow (`theme::card_shadow`, in the light): the hairline, a close
    /// shadow and a softer one.
    fn card_shadow() -> Vec<BoxShadow> {
        let color = Hsla {
            h: 0.6,
            s: 0.3,
            l: 0.2,
            a: 0.1,
        };
        [(0.55, 0., 0., 0.5), (0.6, 1., 3., 0.), (0.4, 3., 8., -2.)]
            .map(|(alpha, y, blur, spread)| BoxShadow {
                color: color.opacity(alpha),
                offset: point(px(0.), px(y)),
                blur_radius: px(blur),
                spread_radius: px(spread),
                inset: false,
            })
            .to_vec()
    }

    fn inside(polygon: &[Point<Pixels>], p: V) -> bool {
        let polygon: Vec<V> = polygon.iter().map(|&p| V::from(p)).collect();
        planes(&polygon).iter().all(|plane| plane.outside(p) <= 0.)
    }

    fn masked(mask: &Bounds<Pixels>, p: V) -> bool {
        let r = Rect::from(*mask);
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }

    /// How dark the bands drawn for a layer are at `p`, put over each other.
    fn bands(paints: &[Paint], p: V) -> f32 {
        paints.iter().fold(0., |dark, paint| match paint {
            Paint::Fill {
                polygon,
                hole,
                color,
                mask: Some(mask),
            } if masked(mask, p)
                && inside(polygon, p)
                && !hole.as_ref().is_some_and(|hole| inside(hole, p)) =>
            {
                1. - (1. - dark) * (1. - color.a)
            }
            _ => dark,
        })
    }

    /// How many of the bands drawn for a layer are at `p`.
    fn bands_at(paints: &[Paint], p: V) -> usize {
        paints
            .iter()
            .filter(|paint| match paint {
                Paint::Fill {
                    polygon,
                    hole,
                    mask: Some(mask),
                    ..
                } => {
                    masked(mask, p)
                        && inside(polygon, p)
                        && !hole.as_ref().is_some_and(|hole| inside(hole, p))
                }
                _ => false,
            })
            .count()
    }

    /// Where gpui draws a layer's box shadow at `p`.
    fn gpui_draws(paints: &[Paint], p: V) -> bool {
        paints.iter().any(|paint| match paint {
            Paint::Shadow { mask, .. } => masked(mask, p),
            _ => false,
        })
    }

    #[test]
    fn the_hull_of_points_is_the_convex_polygon_around_them() {
        let square = [
            (0., 0.),
            (10., 0.),
            (10., 10.),
            (0., 10.),
            (5., 5.),
            (5., 0.),
        ]
        .map(|(x, y)| point(px(x), px(y)));
        let hull = hull(&square);
        assert_eq!(hull.len(), 4, "{hull:?}");
        for corner in &square[..4] {
            assert!(hull.contains(corner));
        }
    }

    #[test]
    fn growing_a_polygon_rounds_its_corners() {
        let square: Vec<V> = [(0., 0.), (10., 0.), (10., 10.), (0., 10.)]
            .map(|(x, y)| V::new(x, y))
            .to_vec();
        let grown = grown(&square, 4.);
        // Every point of it is 4 from the square.
        let distance = |p: V| {
            let dx = (-p.x).max(p.x - 10.).max(0.);
            let dy = (-p.y).max(p.y - 10.).max(0.);
            dx.hypot(dy)
        };
        assert!(grown.iter().all(|&p| (distance(p) - 4.).abs() < 1e-3));
        // Round its corners, close to round between the points.
        assert!(grown.len() > 4 * 4);
        let corner = grown
            .iter()
            .filter(|p| p.x > 10. && p.y > 10.)
            .collect::<Vec<_>>();
        for pair in corner.windows(2) {
            let middle = (*pair[0] + *pair[1]) * 0.5;
            assert!(distance(middle) > 4. - TOLERANCE - 1e-3);
        }
    }

    #[test]
    fn a_sheet_with_a_corner_cut_away_has_its_shadow_follow_the_cut() {
        let shadows = card_shadow();
        for (index, shadow) in shadows.iter().enumerate() {
            let paints = paints(
                sheet(),
                &pentagon(),
                pentagon(),
                &shadows[index..=index],
                gpui::white(),
                SCALE,
            );
            let r = rect();
            let alpha = shadow.color.a;
            let sigma = shadow.blur_radius.as_f32();
            let spread = shadow.spread_radius.as_f32();
            let dy = shadow.offset.y.as_f32();
            // Every point is drawn once: by gpui or by the bands, never both.
            let zone = paints.iter().find_map(|paint| match paint {
                Paint::Fill {
                    mask: Some(mask), ..
                } => Some(*mask),
                _ => None,
            });
            let zone = zone.expect("bands around the corner");
            for x in (0..80).map(|step| r.right - 60. + step as f32 * 0.75) {
                for y in (0..80).map(|step| r.top - 30. + step as f32 * 0.75) {
                    let p = V::new(x, y);
                    assert!(
                        gpui_draws(&paints, p) != masked(&zone, p),
                        "layer {index} at {p:?}"
                    );
                    // Each band is a ring around the ones inside it: drawn over each other, a
                    // faint one would round back to the color under it (8-bit).
                    assert!(bands_at(&paints, p) <= 1, "layer {index} at {p:?}");
                }
            }
            // Over the cut, the shadow is that of the edge along the fold.
            let along = V::new(r.right - FOLD / 2., r.top + FOLD / 2.);
            let out = V::new(1., -1.) * (1. / SQRT_2);
            for distance in [0.25, 1., 2., 4., 6.] {
                let p = along + out * distance;
                // How far out from the shape (moved, grown) the point is.
                let d = distance + dy / SQRT_2 - spread;
                let expected = if sigma > 0. {
                    alpha * blurred(d, sigma * SQRT_2, 76. + 2. * spread, 580. + 2. * spread)
                } else if d < 0. {
                    alpha
                } else {
                    0.
                };
                let drawn = bands(&paints, p);
                assert!(
                    (drawn - expected).abs() < 0.003,
                    "layer {index}, {distance} out: {drawn} (expected {expected})"
                );
            }
            // Where the sheet's corner was, there's no more of its shadow than the cut's edge
            // casts.
            let corner = V::new(r.right - 1., r.top + 1.);
            let d = (FOLD / SQRT_2 - SQRT_2) + dy / SQRT_2 - spread;
            if sigma > 0. {
                let expected = alpha * blurred(d, sigma * SQRT_2, 76., 580.);
                assert!(bands(&paints, corner) <= expected + 0.003, "layer {index}");
            } else {
                assert_eq!(bands(&paints, corner), 0.);
            }
        }
        // The paper's drawn last, over its shadow.
        let paints = paints(
            sheet(),
            &pentagon(),
            pentagon(),
            &shadows,
            gpui::white(),
            SCALE,
        );
        assert!(matches!(
            paints.last(),
            Some(Paint::Fill { mask: None, polygon, .. }) if *polygon == pentagon()
        ));
    }

    /// The sheet with both its top right and bottom left corners cut away along their folds.
    fn hexagon() -> Vec<Point<Pixels>> {
        let r = rect();
        [
            (r.left, r.top),
            (r.right - FOLD, r.top),
            (r.right, r.top + FOLD),
            (r.right, r.bottom),
            (r.left + FOLD, r.bottom),
            (r.left, r.bottom - FOLD),
        ]
        .map(|(x, y)| point(px(x), px(y)))
        .to_vec()
    }

    #[test]
    fn a_sheet_with_its_bottom_left_corner_cut_too_has_its_shadow_follow_both() {
        let shadows = card_shadow();
        let r = rect();
        for (index, shadow) in shadows.iter().enumerate() {
            let paints = paints(
                sheet(),
                &hexagon(),
                hexagon(),
                &shadows[index..=index],
                gpui::white(),
                SCALE,
            );
            let alpha = shadow.color.a;
            let sigma = shadow.blur_radius.as_f32();
            let spread = shadow.spread_radius.as_f32();
            let dy = shadow.offset.y.as_f32();
            // Bands around each corner: every point's drawn once, by gpui or by the bands.
            let mut zones: Vec<Bounds<Pixels>> = Vec::new();
            for paint in &paints {
                if let Paint::Fill {
                    mask: Some(mask), ..
                } = paint
                    && !zones.contains(mask)
                {
                    zones.push(*mask);
                }
            }
            assert_eq!(zones.len(), 2, "layer {index}");
            let corners = [(r.right - 60., r.top - 30.), (r.left - 30., r.bottom - 30.)];
            for (left, top) in corners {
                for x in (0..120).map(|step| left + step as f32 * 0.75) {
                    for y in (0..80).map(|step| top + step as f32 * 0.75) {
                        let p = V::new(x, y);
                        let banded = zones.iter().filter(|zone| masked(zone, p)).count();
                        assert!(banded <= 1, "layer {index} at {p:?}");
                        assert!(
                            gpui_draws(&paints, p) != (banded == 1),
                            "layer {index} at {p:?}"
                        );
                        assert!(bands_at(&paints, p) <= 1, "layer {index} at {p:?}");
                    }
                }
            }
            // Over each cut, the shadow is that of the edge along its fold: the top right's
            // facing up and right, the bottom left's down and left, the shadow moved down.
            let cuts = [
                (
                    V::new(r.right - FOLD / 2., r.top + FOLD / 2.),
                    V::new(1., -1.),
                ),
                (
                    V::new(r.left + FOLD / 2., r.bottom - FOLD / 2.),
                    V::new(-1., 1.),
                ),
            ];
            for (along, out) in cuts {
                let out = out * (1. / SQRT_2);
                for distance in [0.25, 1., 2., 4., 6.] {
                    let p = along + out * distance;
                    let d = distance - V::new(0., dy).dot(out) - spread;
                    let expected = if sigma > 0. {
                        alpha * blurred(d, sigma * SQRT_2, 76. + 2. * spread, 580. + 2. * spread)
                    } else if d < 0. {
                        alpha
                    } else {
                        0.
                    };
                    let drawn = bands(&paints, p);
                    assert!(
                        (drawn - expected).abs() < 0.003,
                        "layer {index}, {out:?} {distance} out: {drawn} (expected {expected})"
                    );
                }
            }
        }
    }

    #[test]
    fn along_the_sheets_edges_the_bands_are_as_dark_as_gpuis_shadow() {
        let shadows = card_shadow();
        let r = rect();
        for (index, shadow) in shadows.iter().enumerate().skip(1) {
            let paints = paints(
                sheet(),
                &pentagon(),
                pentagon(),
                &shadows[index..=index],
                gpui::white(),
                SCALE,
            );
            let zone = paints
                .iter()
                .find_map(|paint| match paint {
                    Paint::Fill {
                        mask: Some(mask), ..
                    } => Some(Rect::from(*mask)),
                    _ => None,
                })
                .unwrap();
            let blur = shadow.blur_radius.as_f32() * SQRT_2;
            let spread = shadow.spread_radius.as_f32();
            let dy = shadow.offset.y.as_f32();
            let (min_edge, max_edge) = (76. + 2. * spread, 580. + 2. * spread);
            let darkness = |d: f32| shadow.color.a * blurred(d, blur, min_edge, max_edge);
            // Just inside the zone, above the top edge, and right of the right edge below the
            // corner: where gpui's shadow takes over, the bands match it.
            for distance in [0.5, 1., 3., 6., 10.] {
                let above = V::new(zone.left + 0.25, r.top - distance);
                let d = distance + dy - spread;
                assert!(
                    (bands(&paints, above) - darkness(d)).abs() < 0.003,
                    "{index} {distance}"
                );
                let beside = V::new(r.right + distance, zone.bottom - 0.25);
                let d = distance - spread;
                assert!(
                    (bands(&paints, beside) - darkness(d)).abs() < 0.003,
                    "{index} {distance}"
                );
            }
        }
    }

    #[test]
    fn a_shadow_far_softer_than_the_corner_is_gpuis_alone() {
        // A message open's sheet's widest shadow, far softer than the corner's size, and the
        // sheet whole.
        let sheet = Bounds::new(point(px(300.), px(40.)), size(px(700.), px(900.)));
        let wide = BoxShadow {
            color: gpui::black().opacity(0.035),
            offset: point(px(0.), px(24.)),
            blur_radius: px(48.),
            spread_radius: px(-12.),
            inset: false,
        };
        let r = Rect::from(sheet);
        let cut = [
            (r.left, r.top),
            (r.right - 24., r.top),
            (r.right, r.top + 24.),
            (r.right, r.bottom),
            (r.left, r.bottom),
        ]
        .map(|(x, y)| point(px(x), px(y)));
        let whole = [
            sheet.origin,
            sheet.top_right(),
            sheet.bottom_right(),
            sheet.bottom_left(),
        ];
        for outline in [&cut[..], &whole[..]] {
            let paints = paints(
                sheet,
                outline,
                outline.to_vec(),
                std::slice::from_ref(&wide),
                gpui::white(),
                SCALE,
            );
            assert_eq!(paints.len(), 2);
            assert!(
                matches!(&paints[0], Paint::Shadow { mask, .. } if Rect::from(*mask) == Rect::FAR)
            );
        }
    }
}

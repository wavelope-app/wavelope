//! An unread message's folded corners, turning over: the Mac app's `src/fold.rs` and
//! `src/fold/paper.rs`, their geometry and times unchanged. The paper is a shape cut along the
//! fold, and Rune's drop shadow follows what's drawn, so no shadow has to be worked out by hand.

use std::collections::HashMap;
use std::f32::consts::PI;

use rune::{Color, Easing, El, Shape, el};

use crate::look::alpha;
use crate::theme::{Theme, mix};

/// How long a corner takes to turn over, from flat to folded.
const DURATION: f32 = 0.52;
/// How far the paper at the fold lags behind the tip, standing up, in radians.
const CURL: f32 = 0.5;
/// Points along each of the corner's free edges.
const SAMPLES: usize = 8;
/// How dark the corner is, standing up.
const SHADE: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopRight,
    BottomLeft,
}

/// A corner turning over.
#[derive(Clone, Copy, Debug)]
struct Turn {
    from: f32,
    to: f32,
    since: f64,
}

impl Turn {
    /// As much of the time as there's way to go: turned back midway, it's back as fast.
    fn length(&self) -> f32 {
        DURATION * (self.to - self.from).abs()
    }

    fn at(&self, now: f64) -> f32 {
        let length = self.length();
        if length <= 0. {
            return self.to;
        }
        let along = ((now - self.since) as f32 / length).clamp(0., 1.);
        self.from + (self.to - self.from) * Easing::EASE_IN_OUT.eval(along)
    }
}

/// How the corners are now: 1 folded down on the sheet, 0 flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folding {
    pub folded: f32,
    pub unfolding: bool,
}

/// The corners turning, by message, so a change plays once wherever the message shows.
#[derive(Clone, Default)]
pub struct Folds {
    turns: HashMap<u32, Turn>,
}

impl Folds {
    /// `id` is unread now, or read: its corners turn over from how they are.
    pub fn turn(&mut self, id: u32, unread: bool, now: f64, still: bool) {
        let from = match self.turns.get(&id) {
            Some(turn) => turn.at(now),
            None => f32::from(!unread),
        };
        let to = f32::from(unread);
        if still {
            self.turns.remove(&id);
        } else {
            self.turns.insert(
                id,
                Turn {
                    from,
                    to,
                    since: now,
                },
            );
        }
    }

    /// Forgets the corners that have turned. Whether any's still turning.
    pub fn poll(&mut self, now: f64) -> bool {
        (self.turns).retain(|_, turn| now - turn.since < f64::from(turn.length()));
        !self.turns.is_empty()
    }

    pub fn of(&self, id: u32, unread: bool, now: f64) -> Option<Folding> {
        let (folded, unfolding) = match self.turns.get(&id) {
            Some(turn) => (turn.at(now), turn.to < turn.from),
            None => (f32::from(unread), false),
        };
        (folded > 0.).then_some(Folding { folded, unfolding })
    }
}

/// A folded corner's shapes, in a square `side` across, as the sheet's top right corner: the
/// fold goes from the square's top left to its bottom right.
#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    /// The corner turned over, as it's seen from above: from one end of the fold along its free
    /// edge to the tip, and back along the other.
    pub flap: Vec<[f32; 2]>,
    /// How far it's turned over, on the whole: 0 down on the sheet, π flat.
    pub angle: f32,
}

impl Fold {
    /// The tip has turned by π × (1 − `folded`) about the fold, the paper at the fold a little
    /// less far (`CURL`), and in between, in proportion. Seen from above, a point is as far
    /// across the fold as the paper between turns it (the integral of its angle's cosine).
    pub fn new(side: f32, folding: Folding) -> Self {
        let tip_angle = PI * (1. - folding.folded.clamp(0., 1.));
        let curl = CURL * tip_angle.sin() * if folding.unfolding { 1. } else { -1. };
        let at_fold = tip_angle - curl;
        let middle = side / 2.;
        let reach = middle * std::f32::consts::SQRT_2;
        // From the fold's middle to where the tip lies folded down: the bottom left.
        let across = [
            -std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        let seen = |distance: f32| {
            if curl.abs() < 1e-4 {
                distance * tip_angle.cos()
            } else {
                reach / curl * ((at_fold + curl * distance / reach).sin() - at_fold.sin())
            }
        };
        let along = |from: f32, step: usize| {
            let t = step as f32 / SAMPLES as f32;
            let on_fold = from + (middle - from) * t;
            let far = seen(reach * t);
            [on_fold + across[0] * far, on_fold + across[1] * far]
        };
        let mut flap: Vec<_> = (0..=SAMPLES).map(|step| along(0., step)).collect();
        flap.extend((0..SAMPLES).rev().map(|step| along(side, step)));
        Fold {
            flap,
            angle: tip_angle - curl / 2.,
        }
    }

    #[cfg(test)]
    fn tip(&self) -> [f32; 2] {
        self.flap[SAMPLES]
    }

    /// Past standing up, it's the paper's front that shows.
    pub fn shows_front(&self) -> bool {
        self.angle > PI / 2.
    }
}

/// The sheet's outline, `w` by `h`, with `corners` cut along their folds.
pub fn outline(w: f32, h: f32, corners: &[Corner], side: f32) -> Vec<[f32; 2]> {
    let mut points = vec![[0., 0.]];
    match corners.contains(&Corner::TopRight) {
        true => points.extend([[w - side, 0.], [w, side]]),
        false => points.push([w, 0.]),
    }
    points.push([w, h]);
    match corners.contains(&Corner::BottomLeft) {
        true => points.extend([[side, h], [0., h - side]]),
        false => points.push([0., h]),
    }
    points
}

/// `content` on a sheet with `corners` folded as `folding` says, `side` across each; a plain
/// sheet with none folded.
pub fn sheet(
    content: El,
    corners: &'static [Corner],
    side: f32,
    folding: Option<Folding>,
    t: &Theme,
) -> El {
    let Some(folding) = folding else {
        return t.card_shadow(el().child(content.w_full()).fill(t.sheet));
    };
    let paper = t.sheet;
    let cut = el()
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .shape_with(move |[w, h], _| Shape::new().fill(outline(w, h, corners, side), paper))
        .drop_shadow(0., 1., 3., alpha(t.shadow, 1.6))
        .a11y_hidden();
    let flaps = corners.iter().map(|&corner| {
        let place = el().size(side, side).a11y_hidden();
        match corner {
            Corner::TopRight => place
                .pin(None, Some(0.), Some(0.), None)
                .child(flap(side, folding, t)),
            Corner::BottomLeft => {
                (place.pin(Some(0.), None, None, Some(0.))).child(flap(side, folding, t).rotate(PI))
            }
        }
    });
    el().child(cut).child(content.w_full()).children(flaps)
}

/// The corner turned over: its lining in bands from the fold to the tip, or past standing up,
/// the sheet's front; darker as it stands up, its shadow under it.
fn flap(side: f32, folding: Folding, t: &Theme) -> El {
    let fold = Fold::new(side, folding);
    let (standing, lying) = (fold.angle.sin(), fold.angle.cos());
    let shade = |color: Color| {
        mix(
            color,
            alpha(t.fold_shadow, 1. / t.fold_shadow.a),
            SHADE * standing * t.fold_shadow.a,
        )
    };
    let (mut points, mut colors) = (Vec::new(), Vec::new());
    // Between the two free edges, step by step from the fold's ends to the tip.
    for step in 0..SAMPLES {
        let (a0, a1) = (fold.flap[step], fold.flap[step + 1]);
        let (b0, b1) = (
            fold.flap[2 * SAMPLES - step],
            fold.flap[2 * SAMPLES - step - 1],
        );
        let along = (step as f32 + 0.5) / SAMPLES as f32;
        let color = shade(match fold.shows_front() {
            true => t.sheet,
            false => mix(t.fold_light, t.fold, along),
        });
        points.extend([a0, b0, b1, a0, b1, a1]);
        colors.extend([color, color]);
    }
    let shape = Shape::new().triangles(points, colors);
    let flap = el().size(side, side).shape_with(move |_, _| shape.clone());
    if lying > 0. {
        flap.drop_shadow(
            -1.,
            1.5 + standing,
            1.5 + standing,
            alpha(t.fold_shadow, lying),
        )
    } else {
        flap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: f32 = 20.;

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    fn fold(folded: f32, unfolding: bool) -> Fold {
        Fold::new(SIDE, Folding { folded, unfolding })
    }

    #[test]
    fn folded_down_the_tip_is_the_corner_mirrored_in_the_fold() {
        let down = fold(1., false);
        assert!(near(down.tip(), [0., SIDE]), "{:?}", down.tip());
        assert!(near(down.flap[0], [0., 0.]) && near(down.flap[2 * SAMPLES], [SIDE, SIDE]));
        assert!(!down.shows_front());
    }

    #[test]
    fn flat_the_tip_is_the_sheets_corner() {
        let flat = fold(0., true);
        assert!(near(flat.tip(), [SIDE, 0.]), "{:?}", flat.tip());
        assert!(flat.shows_front());
    }

    #[test]
    fn halfway_the_tip_leads_the_way_its_going() {
        // Unfolding, the tip's still over the sheet as the paper at the fold lags; folding, over
        // the page.
        let over = |fold: Fold| fold.tip()[1] - fold.tip()[0];
        assert!(over(fold(0.5, true)) > 0. && over(fold(0.5, false)) < 0.);
    }

    #[test]
    fn a_corner_turned_back_midway_goes_on_from_where_it_is() {
        let mut folds = Folds::default();
        folds.turn(1, false, 0., false);
        assert_eq!(folds.of(1, false, 0.).map(|f| f.folded), Some(1.));
        let midway = folds.of(1, false, 0.2).unwrap();
        assert!(midway.unfolding && midway.folded < 1. && midway.folded > 0.);
        folds.turn(1, true, 0.2, false);
        let back = folds.of(1, true, 0.2).unwrap();
        assert!((back.folded - midway.folded).abs() < 1e-4 && !back.unfolding);
        // Sooner there than from flat.
        assert!(!folds.poll(0.2 + f64::from(DURATION * (1. - midway.folded)) + 0.001));
        assert_eq!(folds.of(1, true, 9.).map(|f| f.folded), Some(1.));
        // Reduce Motion: at once.
        folds.turn(1, false, 9., true);
        assert_eq!(folds.of(1, false, 9.), None);
    }
}

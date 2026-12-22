//! A message leaving for a drawer: it shrinks into an envelope where it is, flies over and is
//! swallowed; undo plays it backwards. The Mac app's `src/flight.rs`, its times and curves
//! unchanged, on Rune's frame clock.

use std::cell::Cell;

use rune::{Easing, El, Transition, canvas, el};

use crate::Drawer;
use crate::theme::{Theme, mix};

/// In ms: shrunk into its envelope, which lifts off; the room its row took closed up; in the
/// drawer, which swallows it.
pub const SHRINK_END: f32 = 340.;
pub const CLOSE_END: f32 = 640.;
pub const FLY_END: f32 = 820.;
const LAND_FADE: f32 = 100.;
const GULP_START: f32 = 760.;
pub const GULP_END: f32 = 1160.;
const GULP_GROWTH: f32 = 0.26;
const RISE_END: f32 = 560.;
const RISE_FROM: f32 = 0.45;

const ENVELOPE: (f32, f32) = (54., 40.);
const ENVELOPE_ARRIVING: (f32, f32) = (24., 18.);
const RADIUS: f32 = 7.;
const RADIUS_ARRIVING: f32 = 4.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Away,
    /// Undone: out of the drawer, back to its row.
    Back,
}

/// What flies, in a list by its row, or the sheet it's open (or written) on.
#[derive(Clone, Debug)]
pub struct Flight {
    pub id: u32,
    pub in_list: bool,
    /// Its sheet in the window, as it was last drawn; a row's, once the list has said.
    pub from: Cell<Option<[f32; 4]>>,
    pub to: Drawer,
    pub started: f64,
    pub direction: Direction,
}

/// The paper shrinking, or the envelope flying, at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub rect: [f32; 4],
    /// 0 as the message is, 1 an envelope.
    pub shrunk: f32,
    pub opacity: f32,
    pub radius: f32,
    /// How red it is, going to Spam.
    pub spam: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_in_out(t: f32) -> f32 {
    Easing::EASE_IN_OUT.eval(t.clamp(0., 1.))
}

fn ease_out(t: f32) -> f32 {
    Easing::EASE_OUT.eval(t.clamp(0., 1.))
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn centered(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [x - w / 2., y - h / 2., w, h]
}

impl Flight {
    fn elapsed(&self, now: f64) -> f32 {
        ((now - self.started) * 1000.).max(0.) as f32
    }

    pub fn is_over(&self, now: f64) -> bool {
        self.elapsed(now)
            >= match self.direction {
                Direction::Away => GULP_END,
                Direction::Back => FLY_END + LAND_FADE,
            }
    }

    /// How far into the moves away it is (back, the same moves last first), or `None` once
    /// they're done.
    pub fn away(&self, now: f64) -> Option<f32> {
        let t = self.elapsed(now);
        match self.direction {
            Direction::Away => (t < FLY_END).then_some(t),
            Direction::Back => (t < FLY_END).then_some(FLY_END - t),
        }
    }

    /// How much of its room in the list its row takes, 1 all of it.
    pub fn room(&self, now: f64) -> f32 {
        match self.direction {
            Direction::Away => room(self.elapsed(now)),
            Direction::Back => room((FLY_END - self.elapsed(now)).max(0.)),
        }
    }

    /// The paper or the envelope at `now`, on its way to `drawer` (its middle).
    pub fn frame(&self, drawer: [f32; 2], now: f64) -> Option<Frame> {
        let t = self.away(now)?;
        let [x, y, w, h] = self.from.get()?;
        let lift = [x + w / 2., y + h / 2.];
        let spam = match self.to {
            Drawer::Spam => (t / SHRINK_END).clamp(0., 1.),
            _ => 0.,
        };
        let frame = if t < SHRINK_END {
            let shrunk = ease_in_out(t / SHRINK_END);
            Frame {
                rect: centered(
                    lift[0],
                    lift[1],
                    lerp(w, ENVELOPE.0, shrunk),
                    lerp(h, ENVELOPE.1, shrunk),
                ),
                shrunk,
                opacity: 1.,
                radius: RADIUS * shrunk,
                spam,
            }
        } else {
            // Up and over to the drawer, on a curve, getting smaller as it goes away.
            let p = ease_in_out((t - SHRINK_END) / (FLY_END - SHRINK_END));
            let control = [lerp(lift[0], drawer[0], 0.35), lift[1].min(drawer[1]) - 90.];
            let on = |i: usize| {
                let u = 1. - p;
                u * u * lift[i] + 2. * u * p * control[i] + p * p * drawer[i]
            };
            Frame {
                rect: centered(
                    on(0),
                    on(1),
                    lerp(ENVELOPE.0, ENVELOPE_ARRIVING.0, p),
                    lerp(ENVELOPE.1, ENVELOPE_ARRIVING.1, p),
                ),
                shrunk: 1.,
                opacity: 1. - ((p - 0.82) / 0.18).clamp(0., 1.),
                radius: lerp(RADIUS, RADIUS_ARRIVING, p),
                spam,
            }
        };
        Some(frame)
    }

    /// How big the drawer is: it swallows the envelope as it arrives, or spits it out as the
    /// flight back starts.
    pub fn gulp(&self, now: f64) -> f32 {
        let t = self.elapsed(now);
        gulp_scale(match self.direction {
            Direction::Away => t,
            Direction::Back => GULP_START + t,
        })
    }

    /// How far down the page gone on to is still, of the page's height, sliding up.
    pub fn rising(&self, now: f64) -> f32 {
        if self.in_list || self.direction == Direction::Back {
            return 0.;
        }
        RISE_FROM * (1. - ease_in_out(self.elapsed(now) / RISE_END))
    }
}

fn room(t: f32) -> f32 {
    1. - smoothstep(t / CLOSE_END)
}

/// The drawer grows quickly, shrinks a little past its size, and settles.
fn gulp_scale(t: f32) -> f32 {
    if !(GULP_START..GULP_END).contains(&t) {
        return 1.;
    }
    let p = (t - GULP_START) / (GULP_END - GULP_START);
    let low = 1. - GULP_GROWTH * 0.18;
    if p < 0.35 {
        1. + GULP_GROWTH * ease_out(p / 0.35)
    } else if p < 0.7 {
        lerp(1. + GULP_GROWTH, low, ease_in_out((p - 0.35) / 0.35))
    } else {
        lerp(low, 1., ease_out((p - 0.7) / 0.3))
    }
}

/// The paper or the envelope, over everything: what was on it (`content`, `size` big) drawn
/// smaller as it shrinks, its flap showing.
pub fn draw(frame: Frame, content: Option<El>, size: [f32; 2], t: &Theme) -> El {
    let [x, y, w, h] = frame.rect;
    let paper = mix(t.sheet, t.danger, 0.55 * frame.spam);
    // Drawn as it was laid out and scaled down, so its text shrinks and never wraps again.
    let face = (1. - frame.shrunk * 1.6).max(0.);
    let content = content.filter(|_| face > 0.).map(|content| {
        content
            .absolute(0., 0.)
            .w(size[0])
            .origin(0., 0.)
            .scale(w / size[0])
            .opacity(face)
    });
    let flap = canvas(crate::art_flap(
        w,
        h,
        mix(t.border, t.danger, 0.7 * frame.spam),
    ))
    .absolute(0., 0.)
    .size(w, h)
    .opacity(((frame.shrunk - 0.45) / 0.55).clamp(0., 1.));
    let envelope = el()
        .key("envelope")
        .absolute(x, y)
        .size(w, h)
        .radius(frame.radius)
        .fill(paper)
        .opacity(frame.opacity)
        .child(
            el().absolute(0., 0.)
                .size(w, h)
                .clip_rounded(frame.radius)
                .children(content)
                .child(flap),
        )
        .transition(Transition::none())
        .instant_changes()
        .inert()
        .a11y_hidden();
    t.sheet_shadow(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: [f32; 4] = [200., 100., 600., 70.];
    const DRAWER: [f32; 2] = [500., 700.];

    fn flight(direction: Direction) -> Flight {
        Flight {
            id: 1,
            in_list: true,
            from: Cell::new(Some(ROW)),
            to: Drawer::Spam,
            started: 10.,
            direction,
        }
    }

    fn at(direction: Direction, ms: f64) -> Option<Frame> {
        flight(direction).frame(DRAWER, 10. + ms / 1000.)
    }

    #[test]
    fn it_shrinks_where_it_is_then_flies_into_the_drawer() {
        let start = at(Direction::Away, 0.).unwrap();
        assert_eq!((start.rect, start.shrunk, start.spam), (ROW, 0., 0.));
        let lifting = at(Direction::Away, 341.).unwrap();
        assert!((lifting.rect[2] - 54.).abs() < 0.1 && (lifting.rect[3] - 40.).abs() < 0.1);
        assert!((lifting.rect[0] + 27. - 500.).abs() < 0.5 && lifting.spam == 1.);
        // Over the straight line between the two.
        let flying = at(Direction::Away, 580.).unwrap();
        assert!(flying.rect[1] < 380.);
        let arriving = at(Direction::Away, 819.).unwrap();
        assert!((arriving.rect[1] + 9. - 700.).abs() < 1. && arriving.opacity < 0.05);
        assert_eq!(at(Direction::Away, 820.), None);
    }

    #[test]
    fn undone_the_same_moves_play_backwards() {
        for ms in [100., 300., 500., 700.] {
            let (away, back) = (at(Direction::Away, 820. - ms), at(Direction::Back, ms));
            let (away, back) = (away.unwrap(), back.unwrap());
            for i in 0..4 {
                assert!((away.rect[i] - back.rect[i]).abs() < 0.1, "{ms}");
            }
        }
        let back = flight(Direction::Back);
        assert!(back.room(10.) < 0.01 && back.room(10.82) > 0.99);
    }

    #[test]
    fn the_drawer_swallows_it_and_settles() {
        let away = flight(Direction::Away);
        assert_eq!(away.gulp(10.7), 1.);
        assert!(away.gulp(10.9) > 1.2 && away.gulp(11.04) < 1.);
        assert_eq!(away.gulp(11.2), 1.);
        assert!(!away.is_over(11.1) && away.is_over(11.17));
    }
}

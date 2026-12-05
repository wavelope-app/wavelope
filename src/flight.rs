//! The animation of a message leaving for another mailbox (archived, spam, trash, news): the
//! message (its row, or the sheet it's open on) folds up like a letter into an envelope, flies
//! to the mailbox's tab, and the tab swallows it: it grows and shrinks back, as if it just ate
//! something.
//!
//! All of it runs on one clock (`Flight::started`); `frame` and `gulp_scale` say where things
//! are at a moment, and the main window draws that each frame while a flight is on.

use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, Point, point, px, size};

use crate::store::Mailbox;

/// The letter folds in half its height first (the first crease), then into the envelope.
const CREASE_END: f32 = 170.;
const FOLD_END: f32 = 340.;
const FLY_END: f32 = 820.;
/// The tab starts to swallow as the envelope reaches it.
const GULP_START: f32 = 760.;
const GULP_END: f32 = 1160.;
/// How much the tab grows at most.
const GULP_GROWTH: f32 = 0.26;

/// The envelope, when it leaves and when it arrives.
const ENVELOPE: (f32, f32) = (54., 40.);
const ENVELOPE_ARRIVING: (f32, f32) = (24., 18.);

pub struct Flight {
    /// Where the message was, in the window.
    pub from: Bounds<Pixels>,
    pub to: Mailbox,
    pub started: Instant,
}

/// The envelope at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub bounds: Bounds<Pixels>,
    /// 1 while it's still a letter (lines of text show), 0 once it's an envelope.
    pub letter: f32,
    pub opacity: f32,
    pub radius: f32,
}

impl Flight {
    pub fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started).as_secs_f32() * 1000.
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.elapsed(now) >= GULP_END
    }

    pub fn duration() -> Duration {
        Duration::from_millis(GULP_END as u64)
    }
}

/// Where the envelope is `t` ms in, flying from `from` to `to` (the middle of the tab), or
/// `None` once it's in.
pub fn frame(from: Bounds<Pixels>, to: Point<Pixels>, t: f32) -> Option<Frame> {
    let (x, y, w, h) = (
        from.origin.x.as_f32(),
        from.origin.y.as_f32(),
        from.size.width.as_f32(),
        from.size.height.as_f32(),
    );
    let (cx, cy) = (x + w / 2., y + h / 2.);
    let centered = |cx: f32, cy: f32, w: f32, h: f32| {
        Bounds::new(point(px(cx - w / 2.), px(cy - h / 2.)), size(px(w), px(h)))
    };
    if t < CREASE_END {
        // The first crease: it folds to half its height (not taller than wide, like a letter).
        let p = ease_in_out(t / CREASE_END);
        let folded_h = (h / 2.).min(w * 0.7).max(ENVELOPE.1);
        return Some(Frame {
            bounds: centered(cx, cy, w, lerp(h, folded_h, p)),
            letter: 1.,
            opacity: 1.,
            radius: lerp(10., 8., p),
        });
    }
    if t < FOLD_END {
        // Into the envelope.
        let p = ease_in_out((t - CREASE_END) / (FOLD_END - CREASE_END));
        let folded_h = (h / 2.).min(w * 0.7).max(ENVELOPE.1);
        return Some(Frame {
            bounds: centered(
                cx,
                cy,
                lerp(w, ENVELOPE.0, p),
                lerp(folded_h, ENVELOPE.1, p),
            ),
            letter: 1. - p,
            opacity: 1.,
            radius: lerp(8., 7., p),
        });
    }
    if t < FLY_END {
        // Up and over to the tab, on a curve, getting smaller as it goes away.
        let p = ease_in_out((t - FOLD_END) / (FLY_END - FOLD_END));
        let (tx, ty) = (to.x.as_f32(), to.y.as_f32());
        let control = (lerp(cx, tx, 0.35), cy.min(ty) - 90.);
        let (fx, fy) = quadratic_bezier((cx, cy), control, (tx, ty), p);
        let fade = ((p - 0.82) / 0.18).clamp(0., 1.);
        return Some(Frame {
            bounds: centered(
                fx,
                fy,
                lerp(ENVELOPE.0, ENVELOPE_ARRIVING.0, p),
                lerp(ENVELOPE.1, ENVELOPE_ARRIVING.1, p),
            ),
            letter: 0.,
            opacity: 1. - fade,
            radius: lerp(7., 4., p),
        });
    }
    None
}

/// How big the tab is `t` ms in, while it swallows the envelope: it grows quickly, shrinks a
/// little past its size, and settles. `None` before and after.
pub fn gulp_scale(t: f32) -> Option<f32> {
    if !(GULP_START..GULP_END).contains(&t) {
        return None;
    }
    let p = (t - GULP_START) / (GULP_END - GULP_START);
    let low = 1. - GULP_GROWTH * 0.18;
    Some(if p < 0.35 {
        1. + GULP_GROWTH * ease_out(p / 0.35)
    } else if p < 0.7 {
        lerp(1. + GULP_GROWTH, low, ease_in_out((p - 0.35) / 0.35))
    } else {
        lerp(low, 1., ease_out((p - 0.7) / 0.3))
    })
}

fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

fn ease_in_out(p: f32) -> f32 {
    let p = p.clamp(0., 1.);
    if p < 0.5 {
        4. * p * p * p
    } else {
        1. - (-2. * p + 2.).powi(3) / 2.
    }
}

fn ease_out(p: f32) -> f32 {
    1. - (1. - p.clamp(0., 1.)).powi(3)
}

fn quadratic_bezier(a: (f32, f32), c: (f32, f32), b: (f32, f32), p: f32) -> (f32, f32) {
    let q = 1. - p;
    (
        q * q * a.0 + 2. * q * p * c.0 + p * p * b.0,
        q * q * a.1 + 2. * q * p * c.1 + p * p * b.1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn close(a: Pixels, b: f32) -> bool {
        (a.as_f32() - b).abs() < 0.5
    }

    #[test]
    fn folds_into_an_envelope_and_flies_to_the_tab() {
        let sheet = bounds(100., 200., 700., 600.);
        let tab = point(px(500.), px(28.));
        let start = frame(sheet, tab, 0.).unwrap();
        assert_eq!(start.bounds, sheet);
        assert_eq!(start.letter, 1.);

        // Folded: an envelope where the letter was.
        let folded = frame(sheet, tab, FOLD_END - 0.01).unwrap();
        assert!(close(folded.bounds.size.width, ENVELOPE.0));
        assert!(close(folded.bounds.center().x, 450.) && close(folded.bounds.center().y, 500.));
        assert!(folded.letter < 0.01);

        // Midway, it's above both ends: it arcs.
        let midway = frame(sheet, tab, (FOLD_END + FLY_END) / 2.).unwrap();
        assert!(midway.bounds.center().y.as_f32() < 500.);

        // It arrives, small and fading, then it's in.
        let arriving = frame(sheet, tab, FLY_END - 0.01).unwrap();
        assert!(close(arriving.bounds.center().x, 500.) && close(arriving.bounds.center().y, 28.));
        assert!(arriving.opacity < 0.01);
        assert!(frame(sheet, tab, FLY_END).is_none());
    }

    #[test]
    fn the_tab_grows_and_shrinks_back() {
        assert_eq!(gulp_scale(GULP_START - 1.), None);
        assert_eq!(gulp_scale(GULP_START), Some(1.));
        let scales: Vec<f32> = (0..100)
            .map(|step| gulp_scale(GULP_START + (GULP_END - GULP_START) * step as f32 / 100.))
            .map(Option::unwrap)
            .collect();
        let max = scales.iter().copied().fold(0., f32::max);
        assert!((max - (1. + GULP_GROWTH)).abs() < 0.01);
        assert!(scales.iter().any(|scale| *scale < 1.));
        assert!((scales.last().unwrap() - 1.).abs() < 0.01);
        assert_eq!(gulp_scale(GULP_END), None);
    }
}

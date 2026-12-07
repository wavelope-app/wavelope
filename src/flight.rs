//! The animation of a message leaving for another mailbox (archived, spam, trash, news): the
//! message (its row, or the sheet it's open on) folds up like a letter into an envelope, flies
//! to the mailbox's tab, and the tab swallows it: it grows and shrinks back, as if it just ate
//! something.
//!
//! Undo plays it backwards: the tab spits the envelope out, it flies back to where the message
//! shows again, and unfolds into it. Spam turns the letter red as it folds.
//!
//! Sending folds the message being written the same way, from its sheet, and the envelope flies
//! to the Sent tab. A reply, written at the bottom of its thread, stays there: its sheet folds up
//! into the envelope and unfolds again in the same place as the message sent (`refold`, which
//! the thread draws, in either window).
//!
//! All of it runs on one clock (`Flight::started`); `frame` and `gulp_scale` say where things
//! are at a moment, and the main window draws that each frame while a flight is on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, AnyWindowHandle, Bounds, Pixels, Point, div, point, prelude::*, px, size};

use crate::store::Mailbox;
use crate::theme::{self, Theme};
use crate::ui::icon;

/// The letter folds in half its height first (the first crease), then into the envelope.
const CREASE_END: f32 = 170.;
const FOLD_END: f32 = 340.;
/// A reply sent: folded, it's an envelope for a moment before it unfolds as the message sent.
const REFOLD_HOLD: f32 = 120.;
pub const REFOLD_END: f32 = 2. * FOLD_END + REFOLD_HOLD;
const FLY_END: f32 = 820.;
/// The tab starts to swallow as the envelope reaches it.
const GULP_START: f32 = 760.;
const GULP_END: f32 = 1160.;
/// How much the tab grows at most.
const GULP_GROWTH: f32 = 0.26;

/// The envelope, when it leaves and when it arrives.
const ENVELOPE: (f32, f32) = (54., 40.);
const ENVELOPE_ARRIVING: (f32, f32) = (24., 18.);

/// Where a message's envelope starts from: its sheet, where it was in a window.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    pub window: AnyWindowHandle,
    pub bounds: Bounds<Pixels>,
}

/// The message an envelope is flying back to: its row or sheet stays hidden until it lands.
/// Shared by the main window with its list and the message open in it.
pub type Landing = Rc<Cell<Option<i64>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From the message to the tab.
    Away,
    /// Out of the tab, back to the message (undo).
    Back,
}

pub struct Flight {
    /// Where the message is (or was), in the window.
    pub from: Bounds<Pixels>,
    /// The mailbox whose tab it flies to (or back from).
    pub to: Mailbox,
    pub started: Instant,
    pub direction: Direction,
}

/// The envelope at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub bounds: Bounds<Pixels>,
    /// 1 while it's still a letter (lines of text show), 0 once it's an envelope.
    pub letter: f32,
    pub opacity: f32,
    pub radius: f32,
    /// How red it is, going to (or back from) Spam: 0 to 1 as it folds.
    pub spam: f32,
}

impl Flight {
    pub fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started).as_secs_f32() * 1000.
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.elapsed(now) >= self.length()
    }

    /// How long it takes: away, until the tab has swallowed it; back, until it has unfolded.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.length() as u64)
    }

    fn length(&self) -> f32 {
        match self.direction {
            Direction::Away => GULP_END,
            Direction::Back => FLY_END,
        }
    }

    /// The envelope at `now`, between the message and `anchor` (the middle of the tab).
    pub fn frame(&self, anchor: Point<Pixels>, now: Instant) -> Option<Frame> {
        let t = self.elapsed(now);
        let t = match self.direction {
            Direction::Away => t,
            // The same moves, last first.
            Direction::Back if t < FLY_END => FLY_END - t,
            Direction::Back => return None,
        };
        let mut frame = frame(self.from, anchor, t)?;
        if self.to == Mailbox::Junk {
            frame.spam = (t / CREASE_END).clamp(0., 1.);
        }
        Some(frame)
    }

    /// How big the tab is at `now`: it swallows the envelope as it arrives, or spits it out
    /// as the flight back starts.
    pub fn gulp(&self, now: Instant) -> Option<f32> {
        let t = self.elapsed(now);
        match self.direction {
            Direction::Away => gulp_scale(t),
            Direction::Back => gulp_scale(GULP_START + t),
        }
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
            // From a sheet's square corners to the envelope's rounded ones.
            radius: lerp(0., 8., p),
            spam: 0.,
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
            spam: 0.,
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
            spam: 0.,
        });
    }
    None
}

/// A reply sent, `t` ms in: its sheet (`from`, as it was) folds up into the envelope, which moves
/// to the middle of the message sent (`into`, where the sheet was) and unfolds into it. `None`
/// once it's open.
pub fn refold(from: Bounds<Pixels>, into: Bounds<Pixels>, t: f32) -> Option<Frame> {
    let anywhere = into.center();
    if t < FOLD_END {
        return frame(from, anywhere, t);
    }
    if t < FOLD_END + REFOLD_HOLD {
        let p = ease_in_out((t - FOLD_END) / REFOLD_HOLD);
        let (a, b) = (from.center(), into.center());
        let center = point(
            px(lerp(a.x.as_f32(), b.x.as_f32(), p)),
            px(lerp(a.y.as_f32(), b.y.as_f32(), p)),
        );
        return Some(Frame {
            bounds: Bounds::centered_at(center, size(px(ENVELOPE.0), px(ENVELOPE.1))),
            letter: 0.,
            opacity: 1.,
            radius: 7.,
            spam: 0.,
        });
    }
    if t < REFOLD_END {
        // The fold, backwards.
        return frame(into, anywhere, REFOLD_END - t);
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

pub(crate) fn ease_in_out(p: f32) -> f32 {
    let p = p.clamp(0., 1.);
    if p < 0.5 {
        4. * p * p * p
    } else {
        1. - (-2. * p + 2.).powi(3) / 2.
    }
}

pub(crate) fn ease_out(p: f32) -> f32 {
    1. - (1. - p.clamp(0., 1.)).powi(3)
}

fn quadratic_bezier(a: (f32, f32), c: (f32, f32), b: (f32, f32), p: f32) -> (f32, f32) {
    let q = 1. - p;
    (
        q * q * a.0 + 2. * q * p * c.0 + p * p * b.0,
        q * q * a.1 + 2. * q * p * c.1 + p * p * b.1,
    )
}

/// The envelope in flight, drawn over everything (in the window's coordinates).
pub fn render(frame: Frame, theme: &Theme) -> AnyElement {
    let bounds = frame.bounds;
    // On its way to Spam, the letter turns red, and so does the envelope.
    let paper = theme
        .sheet
        .blend(theme.danger_background.opacity(frame.spam));
    let ink = theme
        .separator
        .blend(theme.danger.opacity(0.45 * frame.spam));
    let envelope_color = theme.accent.blend(theme.danger.opacity(frame.spam));
    let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    // Lines of text on the letter, fading as it becomes an envelope.
    let lines = (frame.letter > 0.).then(|| {
        let line = |width: f32| {
            div()
                .h(px((height * 0.03).clamp(1.5, 5.)))
                .w(gpui::relative(width))
                .rounded_full()
                .bg(ink.opacity(frame.letter))
        };
        div()
            .absolute()
            .top(px(height * 0.14))
            .bottom(px(height * 0.14))
            .left(px(width * 0.1))
            .right(px(width * 0.1))
            .flex()
            .flex_col()
            .justify_between()
            .child(line(0.55).h(px((height * 0.05).clamp(2., 9.))))
            .children([0.95, 0.9, 0.97, 0.7, 0.92, 0.5].map(line))
    });
    let envelope = 1. - frame.letter;
    div()
        .absolute()
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .w(bounds.size.width)
        .h(bounds.size.height)
        .opacity(frame.opacity)
        .rounded(px(frame.radius))
        .bg(paper)
        .shadow(theme::sheet_shadow(theme))
        .flex()
        .items_center()
        .justify_center()
        .children(lines)
        .when(envelope > 0., |this| {
            this.child(icon(
                "icons/mail.svg",
                width.min(height * 1.35) * 0.78,
                envelope_color.opacity(envelope),
            ))
        })
        .into_any_element()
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
    fn undo_flies_it_back_and_unfolds_it() {
        let sheet = bounds(100., 200., 700., 600.);
        let tab = point(px(500.), px(28.));
        let started = Instant::now();
        let at = |ms: u64| started + Duration::from_millis(ms);
        let back = Flight {
            from: sheet,
            to: Mailbox::Archive,
            started,
            direction: Direction::Back,
        };
        // It starts at the tab, small and faint, and the tab gives it a push.
        let leaving = back.frame(tab, at(10)).unwrap();
        assert!(leaving.opacity < 0.2 && leaving.letter == 0.);
        assert!((leaving.bounds.center().y.as_f32() - 28.).abs() < 5.);
        assert!(back.gulp(at(80)).unwrap() > 1.);
        // It ends unfolded where the message is, and then it's over.
        let landing = back.frame(tab, at(FLY_END as u64 - 1)).unwrap();
        assert!((landing.bounds.size.height.as_f32() - 600.).abs() < 5.);
        assert!(back.is_over(at(FLY_END as u64)));
        assert!(back.frame(tab, at(FLY_END as u64)).is_none());
    }

    #[test]
    fn a_reply_sent_folds_up_and_unfolds_in_its_place() {
        // The reply's sheet, and the shorter message sent where it was (the same top).
        let reply = bounds(0., 0., 880., 700.);
        let sent = bounds(0., 0., 880., 400.);
        let start = refold(reply, sent, 0.).unwrap();
        assert_eq!(start.bounds, reply);
        assert_eq!(start.letter, 1.);
        // An envelope in the middle of the reply, then of the message sent.
        let folded = refold(reply, sent, FOLD_END + 1.).unwrap();
        assert!(close(folded.bounds.size.width, ENVELOPE.0));
        assert!(close(folded.bounds.center().y, 350.));
        assert_eq!(folded.letter, 0.);
        let moved = refold(reply, sent, FOLD_END + REFOLD_HOLD - 0.01).unwrap();
        assert!(close(moved.bounds.center().y, 200.));
        // It never leaves: not above the reply's top, nor off to a side.
        for step in 0..100 {
            let frame = refold(reply, sent, REFOLD_END * step as f32 / 100.).unwrap();
            assert!(frame.bounds.top().as_f32() >= -0.5);
            assert!(close(frame.bounds.center().x, 440.));
        }
        // Open, as the message sent: then it's gone, the sheet shows.
        let open = refold(reply, sent, REFOLD_END - 0.01).unwrap();
        assert!((open.bounds.size.height.as_f32() - 400.).abs() < 1.);
        assert_eq!(open.letter, 1.);
        assert!(refold(reply, sent, REFOLD_END).is_none());
    }

    #[test]
    fn spam_turns_the_letter_red() {
        let row = bounds(100., 200., 700., 90.);
        let tab = point(px(500.), px(28.));
        let started = Instant::now();
        let at = |ms: u64| started + Duration::from_millis(ms);
        let spam = Flight {
            from: row,
            to: Mailbox::Junk,
            started,
            direction: Direction::Away,
        };
        assert_eq!(spam.frame(tab, at(0)).unwrap().spam, 0.);
        assert!(spam.frame(tab, at(CREASE_END as u64 / 2)).unwrap().spam > 0.3);
        assert_eq!(spam.frame(tab, at(500)).unwrap().spam, 1.);
        let archive = Flight {
            to: Mailbox::Archive,
            ..spam
        };
        assert_eq!(archive.frame(tab, at(500)).unwrap().spam, 0.);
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

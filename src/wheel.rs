//! A mouse wheel's notches, scrolled smoothly. macOS hands on a notch in lines (`ScrollDelta::Lines`)
//! and gpui scrolls what's under the mouse by all of them at once: a jump. Here each window's root
//! holds a notch back (`Wheel::on`) and gives it out to the same scrolls frame by frame, in
//! fractions of a line, easing out over `DURATION`. Each still goes as far for a notch as gpui
//! takes it (a list 20 points a line, a thread its line height), only not at once. Notches in a
//! row add up, on from where the page is; one the other way drops what's left of the ones before.
//!
//! The trackpad's scrolls (and a mouse's that come in pixels) are smooth already, macOS's momentum
//! and all: they go by as they come, and stop a notch on its way, as a key or a click does. With
//! Reduce Motion a notch jumps, as it did.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, DispatchPhase, InteractiveElement, Modifiers, MouseDownEvent, ParentElement,
    PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource, Styled, TouchPhase, Window,
    canvas, point,
};

use crate::flight::ease_out;

/// How long a notch takes to scroll: a quick slide, not a drift.
const DURATION: Duration = Duration::from_millis(150);

/// A window's wheel: the notches on their way.
#[derive(Clone, Default)]
pub struct Wheel(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    run: Option<Run>,
    /// The modifiers the latest notch came with, which its steps go with.
    modifiers: Modifiers,
    /// A step asked of the next frame.
    asked: bool,
    /// A step going out, which the window's listener lets by.
    stepping: bool,
}

impl Wheel {
    /// `root`, a window's, its wheel's notches scrolled smoothly. A key stops them where they are.
    pub fn on<E: InteractiveElement + ParentElement>(&self, root: E) -> E {
        let (keys, scrolls) = (self.clone(), self.clone());
        root.capture_key_down(move |_, _, _| keys.stop()).child(
            canvas(|_, _, _| {}, move |_, _, window, _| scrolls.listen(window))
                .absolute()
                .size_0(),
        )
    }

    /// For the frame being painted: the window's scrolls and clicks, before anything under the
    /// mouse has them.
    fn listen(&self, window: &mut Window) {
        let wheel = self.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                wheel.take(event, window, cx);
            }
        });
        let wheel = self.clone();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                wheel.stop();
            }
        });
    }

    /// A scroll: a notch held back, to go frame by frame; the trackpad's let by.
    fn take(&self, event: &ScrollEvent, window: &Window, cx: &mut App) {
        let mut state = self.0.borrow_mut();
        if state.stepping {
            return;
        }
        let ScrollDelta::Lines(lines) = event.delta else {
            state.run = None;
            return;
        };
        if cx.reduce_motion() {
            state.run = None;
            return;
        }
        cx.stop_propagation();
        let now = crate::now(cx);
        state.modifiers = event.modifiers;
        match &mut state.run {
            Some(run) => run.notch(lines, now),
            None => state.run = Some(Run::new(lines, now)),
        }
        if !state.asked {
            state.asked = true;
            self.ask_next_frame(window);
        }
    }

    fn ask_next_frame(&self, window: &Window) {
        let wheel = self.clone();
        window.on_next_frame(move |window, cx| wheel.tick(window, cx));
    }

    /// A frame: the notches' step in it, handed to what's under the mouse as a scroll of that many
    /// lines (a fraction of one), as gpui hands on the wheel's.
    fn tick(&self, window: &mut Window, cx: &mut App) {
        let now = crate::now(cx);
        let (step, modifiers) = {
            let mut state = self.0.borrow_mut();
            state.asked = false;
            let Some(run) = &mut state.run else {
                return;
            };
            let step = run.step(now);
            if run.is_over(now) {
                state.run = None;
            } else {
                state.asked = true;
            }
            (step, state.modifiers)
        };
        if self.0.borrow().asked {
            self.ask_next_frame(window);
        }
        if step == point(0., 0.) {
            return;
        }
        self.0.borrow_mut().stepping = true;
        let scroll = ScrollEvent {
            position: window.mouse_position(),
            delta: ScrollDelta::Lines(step),
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        };
        window.dispatch_event(PlatformInput::Scroll(scroll), cx);
        self.0.borrow_mut().stepping = false;
    }

    /// Stops the notches on their way, where they are.
    fn stop(&self) {
        self.0.borrow_mut().run = None;
    }
}

/// Notches in a row: where they add up to, and how far they've gone.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    /// Where the notches so far go, in lines, from where the first came.
    to: Point<f32>,
    /// Where it was when the latest came, and when.
    from: Point<f32>,
    since: Instant,
    /// How far it's gone, as of the last step.
    at: Point<f32>,
}

impl Run {
    fn new(lines: Point<f32>, now: Instant) -> Self {
        let start = point(0., 0.);
        Self {
            to: lines,
            from: start,
            since: now,
            at: start,
        }
    }

    /// Another notch, `lines` more, on from where it is. One the other way drops what was left of
    /// the ones before: the hand turned the wheel back.
    fn notch(&mut self, lines: Point<f32>, now: Instant) {
        let left = point(self.to.x - self.at.x, self.to.y - self.at.y);
        if left.x * lines.x + left.y * lines.y < 0. {
            self.to = self.at;
        }
        self.to = point(self.to.x + lines.x, self.to.y + lines.y);
        self.from = self.at;
        self.since = now;
    }

    /// The step at `now`, in lines: from where the last one left it.
    fn step(&mut self, now: Instant) -> Point<f32> {
        let at = if self.is_over(now) {
            self.to
        } else {
            let t =
                now.saturating_duration_since(self.since).as_secs_f32() / DURATION.as_secs_f32();
            let eased = ease_out(t);
            point(
                self.from.x + (self.to.x - self.from.x) * eased,
                self.from.y + (self.to.y - self.from.y) * eased,
            )
        };
        let step = point(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        step
    }

    fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= DURATION
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Instant::now: a time to start the tests' clocks from.
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// Steps a frame apart from `start` until it's over: each step's y.
    fn steps(run: &mut Run, start: Instant) -> Vec<f32> {
        let mut steps = Vec::new();
        let mut now = start;
        loop {
            now += FRAME;
            steps.push(run.step(now).y);
            if run.is_over(now) {
                return steps;
            }
        }
    }

    #[test]
    fn a_notch_goes_as_far_over_frames_easing_out() {
        let start = Instant::now();
        let mut run = Run::new(point(0., -3.), start);
        let steps = steps(&mut run, start);
        assert!(steps.len() >= 8, "{steps:?}");
        let total: f32 = steps.iter().sum();
        assert!((total + 3.).abs() < 1e-5, "{total}");
        assert!(steps.iter().all(|step| *step <= 0.));
        // Easing out: quickest first.
        assert!(steps[0] < steps[steps.len() / 2]);
        assert_eq!(run.at, run.to);
    }

    #[test]
    fn notches_in_a_row_add_up() {
        let start = Instant::now();
        let mut run = Run::new(point(0., 1.), start);
        let halfway = start + DURATION / 2;
        let first = run.step(halfway).y;
        assert!(0. < first && first < 1.);
        run.notch(point(0., 1.), halfway);
        let rest: f32 = steps(&mut run, halfway).iter().sum();
        assert!((first + rest - 2.).abs() < 1e-5);
    }

    #[test]
    fn a_notch_the_other_way_drops_whats_left() {
        let start = Instant::now();
        let mut run = Run::new(point(0., -3.), start);
        let halfway = start + DURATION / 2;
        let gone = run.step(halfway).y;
        assert!(-3. < gone && gone < 0.);
        run.notch(point(0., 1.), halfway);
        let back: f32 = steps(&mut run, halfway).iter().sum();
        // Back by the notch, from where it was: none of the rest of the first.
        assert!((back - 1.).abs() < 1e-5, "{back}");
    }
}

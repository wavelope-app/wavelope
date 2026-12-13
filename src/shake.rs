//! A message shakes its head: a move it refuses (to where it is already, or one it can't make:
//! `mail::Mail::perform` doing nothing) shakes its sheet or its row from side to side, as a
//! password field does at a wrong password. A global (`Shakes`) keeps when each started, so the
//! view that draws the message shakes it, in whichever window. With Reduce Motion on, nothing
//! shakes.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use gpui::{App, Global, Pixels, Window, px};

use crate::debug_log;
use crate::store::EmailId;

/// How long a shake takes (a row of compose's shakes as long: `at`), how far to the side it goes
/// first, and how many times it goes there and back, less far each time.
pub const DURATION: Duration = Duration::from_millis(450);
const AMPLITUDE: f32 = 10.;
const SHAKES: f32 = 3.;

#[derive(Default)]
struct Shakes(HashMap<EmailId, Shake>);

impl Global for Shakes {}

struct Shake {
    started: Instant,
    /// Drawn shaking (and logged) already.
    drawn: bool,
}

/// Starts shaking message `id`, wherever it's drawn.
pub fn start(id: EmailId, cx: &mut App) {
    if cx.reduce_motion() {
        return;
    }
    let shake = Shake {
        started: crate::now(cx),
        drawn: false,
    };
    cx.default_global::<Shakes>().0.insert(id, shake);
    // Its row or sheet is in a view of its own, maybe in another window.
    cx.refresh_windows();
}

/// How far to the side the sheet or row of message `id` is now (none, not shaking), asking for
/// another frame while it shakes. Logs `shook email N` as it's first drawn shaking.
pub fn offset(id: EmailId, window: &mut Window, cx: &mut App) -> Pixels {
    let Some(shakes) = cx.try_global::<Shakes>() else {
        return px(0.);
    };
    if !shakes.0.contains_key(&id) {
        return px(0.);
    }
    let now = crate::now(cx);
    let shakes = &mut cx.global_mut::<Shakes>().0;
    let shake = shakes.get_mut(&id).expect("looked up");
    let elapsed = now.saturating_duration_since(shake.started);
    if elapsed >= DURATION {
        shakes.remove(&id);
        return px(0.);
    }
    if !shake.drawn {
        shake.drawn = true;
        debug_log(format_args!("shook email {id}"));
    }
    window.request_animation_frame();
    px(at(elapsed))
}

/// How far to the side a shake is `elapsed` into it: `SHAKES` times there and back, less far each
/// time, still at the start and at the end.
pub fn at(elapsed: Duration) -> f32 {
    let t = elapsed.as_secs_f32() / DURATION.as_secs_f32();
    if t >= 1. {
        return 0.;
    }
    AMPLITUDE * (1. - t) * (TAU * SHAKES * t).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shake_goes_to_both_sides_less_far_each_time_and_ends_where_it_started() {
        let samples: Vec<f32> = (0..=90)
            .map(|step| at(DURATION.mul_f32(step as f32 / 90.)))
            .collect();
        assert_eq!(samples[0], 0.);
        assert_eq!(*samples.last().unwrap(), 0.);
        assert_eq!(at(DURATION * 2), 0.);
        // Its farthest on each side: right first, then left, each less far (the last left one
        // hardly any: it's settling).
        let thirds = || samples.chunks(30).take(3);
        let right: Vec<f32> = thirds()
            .map(|third| third.iter().copied().fold(0., f32::max))
            .collect();
        let left: Vec<f32> = thirds()
            .map(|third| third.iter().copied().fold(0., f32::min))
            .collect();
        assert!(right[0] > 7. && right[0] <= AMPLITUDE, "{right:?}");
        assert!(right.windows(2).all(|pair| pair[1] < pair[0]), "{right:?}");
        assert!(left[0] < -5. && left[2] < 0., "{left:?}");
        assert!(left.windows(2).all(|pair| pair[1] > pair[0]), "{left:?}");
    }
}

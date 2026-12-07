//! A sheet lifted out of the ones around it: the selected message in a list, the current one in
//! a thread. It rises (to 1) when it's picked and settles back (to 0) when another is, easing
//! out over `DURATION`; with Reduce Motion, at once. What being lifted looks like is up to the
//! view: bigger in a list, as big as a message on its own in a thread.

use std::time::{Duration, Instant};

use crate::flight::ease_out;

/// How long a sheet takes to rise, or to settle back.
pub const DURATION: Duration = Duration::from_millis(180);

/// The sheet lifted (by its message's id), and the ones on their way up or down.
#[derive(Debug, Default)]
pub struct Lifts {
    lifted: Option<i64>,
    moving: Vec<Lift>,
}

/// A sheet rising (`to` 1) or settling back (`to` 0), from as high as it was.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lift {
    id: i64,
    from: f32,
    to: f32,
    started: Instant,
}

impl Lift {
    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.started).as_secs_f32() / DURATION.as_secs_f32();
        self.from + (self.to - self.from) * ease_out(t)
    }

    fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) >= DURATION
    }
}

impl Lifts {
    /// `lifted` up already, without rising: as a view opens.
    pub fn at_rest(lifted: Option<i64>) -> Self {
        Self {
            lifted,
            moving: Vec::new(),
        }
    }

    /// How high the sheet of `id` is now: 0 lying with the others, 1 lifted.
    pub fn of(&self, id: i64, now: Instant) -> f32 {
        match self.moving.iter().find(|lift| lift.id == id) {
            Some(lift) => lift.at(now),
            None if self.lifted == Some(id) => 1.,
            None => 0.,
        }
    }

    /// `lifted` rises and the one lifted before settles back, each from as high as it is.
    /// Returns whether any is still on its way (for another frame).
    pub fn update(&mut self, lifted: Option<i64>, now: Instant, reduce_motion: bool) -> bool {
        if lifted != self.lifted {
            let moves: Vec<Lift> = [(self.lifted, 0.), (lifted, 1.)]
                .into_iter()
                .filter_map(|(id, to)| {
                    let id = id?;
                    Some(Lift {
                        id,
                        from: self.of(id, now),
                        to,
                        started: now,
                    })
                })
                .collect();
            self.moving
                .retain(|lift| moves.iter().all(|moving| moving.id != lift.id));
            self.moving.extend(moves);
            self.lifted = lifted;
        }
        if reduce_motion {
            self.moving.clear();
        }
        self.moving.retain(|lift| !lift.is_over(now));
        !self.moving.is_empty()
    }

    /// The sheets off the page: the one lifted, and the ones on their way up or down.
    pub fn raised(&self) -> impl Iterator<Item = i64> + '_ {
        let moving = self.moving.iter().map(|lift| lift.id);
        self.lifted
            .into_iter()
            .chain(moving.filter(|id| Some(*id) != self.lifted))
    }
}

/// Which of `layers` (each drawn over the ones below it) the raised sheet at `index` in its list
/// is drawn on, of the raised ones at `raised`: the higher in the list over the lower, so a
/// sheet's shadow falls on the one below it however high each is, as one rises and the other
/// settles. With `layers` of them above it already, the lowest.
pub fn layer(index: usize, raised: impl IntoIterator<Item = usize>, layers: usize) -> usize {
    let above = raised.into_iter().filter(|&other| other < index).count();
    (layers - 1).saturating_sub(above)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_rises_as_the_other_settles() {
        let start = Instant::now();
        let mut lifts = Lifts::at_rest(Some(1));
        assert_eq!(lifts.of(1, start), 1.);
        assert_eq!(lifts.of(2, start), 0.);
        assert!(lifts.update(Some(2), start, false));
        let halfway = start + DURATION / 2;
        let (one, two) = (lifts.of(1, halfway), lifts.of(2, halfway));
        assert!(0. < one && one < 1. && 0. < two && two < 1.);
        // Easing out: more than half way there at half the time.
        assert!(two > 0.5 && one < 0.5);
        // Picked back halfway: it goes back up from where it got to.
        assert!(lifts.update(Some(1), halfway, false));
        assert_eq!(lifts.of(1, halfway), one);
        let end = halfway + DURATION;
        assert!(!lifts.update(Some(1), end, false));
        assert_eq!((lifts.of(1, end), lifts.of(2, end)), (1., 0.));
    }

    #[test]
    fn none_lifted_and_reduce_motion() {
        let start = Instant::now();
        let mut lifts = Lifts::at_rest(Some(1));
        // Nothing lifted: it settles.
        assert!(lifts.update(None, start, false));
        assert!(!lifts.update(None, start + DURATION, false));
        assert_eq!(lifts.of(1, start + DURATION), 0.);
        // With Reduce Motion, at once.
        assert!(!lifts.update(Some(3), start, true));
        assert_eq!(lifts.of(3, start), 1.);
    }

    #[test]
    fn raised_are_the_lifted_and_the_moving() {
        let start = Instant::now();
        let mut lifts = Lifts::at_rest(Some(1));
        assert_eq!(lifts.raised().collect::<Vec<_>>(), [1]);
        lifts.update(Some(2), start, false);
        // 2 rising is lifted already: it's there once.
        assert_eq!(lifts.raised().collect::<Vec<_>>(), [2, 1]);
        lifts.update(Some(2), start + DURATION, false);
        assert_eq!(lifts.raised().collect::<Vec<_>>(), [2]);
        lifts.update(None, start + DURATION, false);
        lifts.update(None, start + DURATION * 2, false);
        assert_eq!(lifts.raised().count(), 0);
    }

    #[test]
    fn the_higher_in_the_list_over_the_lower() {
        // The mouse went up from the sheet at 5 to the one at 4: 4 rises over 5 settling, and
        // the other way down too.
        assert!(layer(4, [5, 4], 8) > layer(5, [5, 4], 8));
        assert!(layer(4, [4, 5], 8) > layer(5, [4, 5], 8));
        // On its own, the top layer.
        assert_eq!(layer(9, [9], 8), 7);
        // Past as many as there are layers, the lowest.
        assert_eq!(layer(3, [0, 1, 2, 3], 3), 0);
    }
}

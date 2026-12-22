//! The column in the middle of a page that lists and messages share, and the margins beside it,
//! where who wrote a message is (`margin.rs`). And where things were drawn, for the e2e test to
//! click.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{Pixels, Window, canvas, prelude::*};

use crate::debug_log;

/// The sheet's width, at most.
pub const SHEET_WIDTH: f32 = 880.;
/// Narrower than this, the sheet doesn't get: the margins beside it lose the names first.
const SHEET_MIN_WIDTH: f32 = 760.;
/// What's in a margin beside a message's sheet, at least: a picture, a name and a date; or only
/// the picture, where there's no room for them (the name and date on a line above the sheet).
const MARGIN_WIDTH: f32 = 140.;
pub const MARGIN_COMPACT_WIDTH: f32 = 36.;
/// Between the sheet and what's in the margin beside it, and between that and the window's edge.
pub const MARGIN_GAP: f32 = 20.;
pub const MARGIN_COMPACT_GAP: f32 = 14.;
const EDGE: f32 = 10.;

/// How the sheet and the margins beside it fit in the width there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub sheet_width: f32,
    /// The margins have room for a name and a date (otherwise only a picture).
    pub names: bool,
    /// How wide what's in a margin can be.
    pub margin: f32,
}

impl Layout {
    /// For a window: its page is as wide as it is.
    pub fn for_window(window: &Window) -> Self {
        Self::for_width(window.viewport_size().width.as_f32())
    }

    pub fn for_width(available: f32) -> Self {
        let sides = |margin: f32, gap: f32| 2. * (margin + gap + EDGE);
        let roomy = available - sides(MARGIN_WIDTH, MARGIN_GAP);
        if roomy >= SHEET_MIN_WIDTH {
            let sheet_width = roomy.min(SHEET_WIDTH);
            Layout {
                sheet_width,
                names: true,
                margin: (available - sheet_width) / 2. - MARGIN_GAP - EDGE,
            }
        } else {
            Layout {
                sheet_width: (available - sides(MARGIN_COMPACT_WIDTH, MARGIN_COMPACT_GAP))
                    .clamp(320., SHEET_WIDTH),
                names: false,
                margin: MARGIN_COMPACT_WIDTH,
            }
        }
    }
}

thread_local! {
    static LOGGED_POSITIONS: RefCell<HashMap<String, (i32, i32)>> = RefCell::default();
}

/// `WHAT at X,Y`, in the window's points, for the e2e test to click: `attachment N` (the
/// middle of its row), `text of email N` (in the first word of the body), `date of email N`
/// (the date beside the sheet), `email N in its thread` (the top margin of a sheet in a thread),
/// and more. See the callers for the labels. Logged once per position, and only where the log's
/// read (`debugging`, the off-screen tests).
pub fn log_position(what: String, at: gpui::Point<Pixels>) {
    if !cfg!(feature = "ui-tests") && !crate::debugging() {
        return;
    }
    let position = (at.x.as_f32() as i32, at.y.as_f32() as i32);
    let changed = LOGGED_POSITIONS
        .with(|logged| logged.borrow_mut().insert(what.clone(), position) != Some(position));
    if changed {
        debug_log(format_args!("{what} at {},{}", position.0, position.1));
    }
}

/// Laid over what it's a child of (which is `relative`, or drawn at a place of its own), it logs
/// where that's drawn, its middle, as `what` (`log_position`): for the tests to click.
pub fn logged(what: impl Into<String>) -> impl IntoElement {
    let what = what.into();
    canvas(
        move |bounds, _, _| log_position(what, bounds.center()),
        |_, _, _, _| {},
    )
    .absolute()
    // From its top left: a button's padding would push it over.
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{email_window, window_state};

    #[test]
    fn the_sheet_makes_room_for_who_wrote_it() {
        // Wide: the sheet at its widest, names in the margins, wider than they need.
        let wide = Layout::for_width(1400.);
        assert_eq!(wide.sheet_width, SHEET_WIDTH);
        assert!(wide.names);
        assert!(wide.margin > MARGIN_WIDTH);
        // The default window: the widest sheet, with names.
        let default = Layout::for_width(window_state::DEFAULT_SIZE.0);
        assert_eq!(default.sheet_width, SHEET_WIDTH);
        assert!(default.names && default.margin >= MARGIN_WIDTH);
        // A little narrower: a narrower sheet, names still, as wide as they get at least.
        let smaller = Layout::for_width(1200.);
        assert!(smaller.names);
        assert!(smaller.sheet_width >= SHEET_MIN_WIDTH && smaller.sheet_width < SHEET_WIDTH);
        assert_eq!(smaller.margin, MARGIN_WIDTH);
        // Narrower still: the names go before the sheet gets narrower than that.
        let pictures_only = Layout::for_width(1080.);
        assert_eq!(
            pictures_only,
            Layout {
                sheet_width: SHEET_WIDTH,
                names: false,
                margin: MARGIN_COMPACT_WIDTH,
            }
        );
        // Narrow (a message's own window): pictures only, and the sheet keeps its room.
        let narrow = Layout::for_width(email_window::SIZE.0);
        assert!(!narrow.names);
        assert!(narrow.sheet_width > SHEET_MIN_WIDTH);
    }
}

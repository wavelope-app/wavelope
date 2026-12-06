//! The column in the middle of a page that lists and messages share, and the buttons beside it
//! on its right: a message's, and the inbox's Power through. And where things were drawn, for
//! the e2e test to click.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{AnyElement, Pixels, Window, div, prelude::*, px};

use crate::debug_log;
use crate::ui;

/// The sheet's width, at most.
pub const SHEET_WIDTH: f32 = 880.;
/// Narrower than this, the sheet doesn't get: the buttons beside it lose their labels first.
const SHEET_MIN_WIDTH: f32 = 760.;
/// The buttons beside the sheet, with their labels (room for "Power through"), or only their
/// keys.
const ACTIONS_WIDTH: f32 = 164.;
const ACTIONS_COMPACT_WIDTH: f32 = 38.;
/// Between the sheet and the buttons, and between the buttons and the window's edge.
const ACTIONS_GAP: f32 = 18.;
const EDGE: f32 = 10.;

/// How the sheet and the buttons beside it fit in the width there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub sheet_width: f32,
    /// The buttons show their labels (otherwise only their keys, with tooltips).
    pub labels: bool,
}

impl Layout {
    /// For a window: its page is the window less the frame's blue down its sides.
    pub fn for_window(window: &Window) -> Self {
        Self::for_width(window.viewport_size().width.as_f32() - 2. * ui::PAGE_INSET)
    }

    pub fn for_width(available: f32) -> Self {
        let side = |actions: f32| 2. * (actions + ACTIONS_GAP + EDGE);
        if available - side(ACTIONS_WIDTH) >= SHEET_MIN_WIDTH {
            Layout {
                sheet_width: (available - side(ACTIONS_WIDTH)).min(SHEET_WIDTH),
                labels: true,
            }
        } else {
            Layout {
                sheet_width: (available - side(ACTIONS_COMPACT_WIDTH)).clamp(320., SHEET_WIDTH),
                labels: false,
            }
        }
    }
}

/// Buttons beside a column of `layout.sheet_width` in the middle of the page, on its right,
/// `top` down from the top. They stay where they are as the column scrolls. (A message's, and
/// the inbox's Power through.)
pub fn beside_column(layout: Layout, top: f32, buttons: AnyElement) -> AnyElement {
    let width = if layout.labels {
        ACTIONS_WIDTH
    } else {
        ACTIONS_COMPACT_WIDTH
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .justify_center()
        .child(div().w(px(layout.sheet_width)))
        .child(
            div().w(px(0.)).child(
                div()
                    .w(px(width))
                    .ml(px(ACTIONS_GAP))
                    .pt(px(top))
                    .child(buttons),
            ),
        )
        .into_any_element()
}

thread_local! {
    static LOGGED_POSITIONS: RefCell<HashMap<String, (i32, i32)>> = RefCell::default();
}

/// `WHAT at X,Y`, in the window's points, for the e2e test to click: `attachment N` (the
/// middle of its row), `text of email N` (in the first word of the body), `date of email N`
/// (the date above the sheet), `email N in its thread` (the top margin of a sheet in a thread),
/// and the inbox's `power through button` (beside its "New" heading). Logged once per position.
pub fn log_position(what: String, at: gpui::Point<Pixels>) {
    let position = (at.x.as_f32() as i32, at.y.as_f32() as i32);
    let changed = LOGGED_POSITIONS
        .with(|logged| logged.borrow_mut().insert(what.clone(), position) != Some(position));
    if changed {
        debug_log(format_args!("{what} at {},{}", position.0, position.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{email_window, window_state};

    #[test]
    fn the_sheet_makes_room_for_the_buttons() {
        // Wide: the sheet at its widest, the buttons with their labels.
        let wide = Layout::for_width(1400.);
        assert_eq!(
            wide,
            Layout {
                sheet_width: SHEET_WIDTH,
                labels: true
            }
        );
        // The default window: the widest sheet, with labels.
        let default = Layout::for_width(window_state::DEFAULT_SIZE.0 - 2. * ui::PAGE_INSET);
        assert_eq!(default, wide);
        // A little narrower: a narrower sheet, labels still.
        let smaller = Layout::for_width(1200. - 2. * ui::PAGE_INSET);
        assert!(smaller.labels);
        assert!(smaller.sheet_width >= SHEET_MIN_WIDTH && smaller.sheet_width < SHEET_WIDTH);
        // Narrower still: the labels go before the sheet gets narrower than that.
        let keys_only = Layout::for_width(1100. - 2. * ui::PAGE_INSET);
        assert_eq!(
            keys_only,
            Layout {
                sheet_width: SHEET_WIDTH,
                labels: false
            }
        );
        // Narrow (a message's own window): icons only, and the sheet keeps its room.
        let narrow = Layout::for_width(email_window::SIZE.0 - 2. * ui::PAGE_INSET);
        assert!(!narrow.labels);
        assert!(narrow.sheet_width > SHEET_MIN_WIDTH);
    }
}

//! The round button that shows a reply's quote and hides it again (⌃Q), on a message being read
//! (`email_view.rs`) and on a reply being written (`compose.rs`). It points right (») where the
//! quote is folded away and turns down (⌄) over it once it's shown, a quarter turn (`TURN`; none
//! with Reduce Motion), staying where it is: a second click is where the first was. Reading, it's
//! in the room the message's text leaves where its quote folds (`TextField::set_gap`, `InGap`);
//! writing, between the signature and the quote's own field. What it does and its key are its
//! tooltip. `references/quote-toggle.html` is the mockup.

use std::cell::Cell;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Div, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, Point, Stateful, Transformation, Window, div, prelude::*, px, radians, svg,
};

use crate::theme::Theme;
use crate::ui;

/// How big it is across.
pub const SIZE: f32 = 32.;
/// From the line above it to it.
pub const ABOVE: f32 = 14.;
/// From it to what's under it: the quote shown, or what follows it.
pub const BELOW: f32 = 16.;
/// Its ring, in `pill_line`.
const RING: f32 = 2.;
/// Its chevrons' icon (Lucide's chevrons-right, its stroke 2.05): a glyph 14 across, its lines
/// 2.4 wide.
const CHEVRONS: f32 = 28.;
/// How long its chevrons take to turn.
pub const TURN: Duration = Duration::from_millis(140);

/// How far its chevrons are turned from pointing right (a quarter turn: down), with the quote
/// `shown` or not, `turned` when it was last shown or hidden; and whether they're still turning.
pub fn turn(shown: bool, turned: Option<Instant>, cx: &App) -> (f32, bool) {
    let progress = match turned {
        Some(at) if !cx.reduce_motion() => {
            let elapsed = crate::now(cx).saturating_duration_since(at);
            (elapsed.as_secs_f32() / TURN.as_secs_f32()).min(1.)
        }
        _ => 1.,
    };
    let eased = crate::flight::ease_in_out(progress);
    let toward = if shown { eased } else { 1. - eased };
    (toward * FRAC_PI_2, progress < 1.)
}

/// The button, its quote `shown` or not, its chevrons turned `turn` (`turn`). It keeps the mouse
/// from what's under it (the text it's on): a click on it is its own.
pub fn button(id: impl Into<ElementId>, shown: bool, turn: f32, theme: &Theme) -> Stateful<Div> {
    let label = if shown {
        "Hide quoted text"
    } else {
        "Show quoted text"
    };
    let (pill, hover_line) = (theme.pill, theme.quote_button_hover_line);
    div()
        .id(id)
        .flex_none()
        .size(px(SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.quote_button)
        .border(px(RING))
        .border_color(theme.pill_line)
        .cursor_pointer()
        .block_mouse_except_scroll()
        .hover(move |style| style.bg(pill).border_color(hover_line))
        .tooltip(ui::tooltip_with_key(label, "⌃Q"))
        .child(
            svg()
                .path("icons/chevrons-right.svg")
                .size(px(CHEVRONS))
                .flex_none()
                .text_color(theme.accent)
                .with_transformation(Transformation::rotate(radians(turn))),
        )
}

/// The room a text leaves for the button (`TextField::set_gap`): above it, the button, and
/// under it, room to what follows (`next`: a blank line, which brings its own; none at the end).
pub fn gap(next: Next) -> f32 {
    let below = match next {
        Next::Text => BELOW,
        Next::Blank => BELOW - 14.,
        Next::Nothing => 0.,
    };
    ABOVE + SIZE + below
}

/// What follows the button in a text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    Text,
    /// A blank line, half a line high in a message (`text_field::layout_lines`).
    Blank,
    Nothing,
}

/// What's drawn in the room a text field leaves between its lines (`TextField::set_gap`), `at`
/// its top left corner: laid out at the top left of what holds the field (the field's own corner),
/// and moved to the room as it's prepainted, the field having been laid out first in the same
/// frame. With no room (`at` none), it isn't drawn.
pub struct InGap {
    child: AnyElement,
    at: Rc<Cell<Option<Point<Pixels>>>>,
}

/// `child`, `ABOVE` under the top of the room at `at` (`TextField::gap_at`).
pub fn in_gap(at: Rc<Cell<Option<Point<Pixels>>>>, child: impl IntoElement) -> InGap {
    InGap {
        child: div()
            .absolute()
            .top_0()
            .left_0()
            .pt(px(ABOVE))
            .child(child)
            .into_any_element(),
        at,
    }
}

impl Element for InGap {
    type RequestLayoutState = ();
    /// Whether it's drawn: there's room for it.
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let Some(at) = self.at.get() else {
            return false;
        };
        window.with_element_offset(at - bounds.origin, |window| {
            self.child.prepaint(window, cx);
        });
        true
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        drawn: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *drawn {
            self.child.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_room_is_the_button_and_what_parts_it_from_the_lines_around_it() {
        assert_eq!(gap(Next::Nothing), ABOVE + SIZE);
        assert_eq!(gap(Next::Text), ABOVE + SIZE + BELOW);
        // A blank line after it is 15.5 high in a message: about `BELOW` with what it adds.
        assert!(gap(Next::Blank) < gap(Next::Text));
    }
}

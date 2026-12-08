//! The window opens where it was last: on the same display, at the same position and size, and
//! in full screen if it was. Saved in the `window` setting each time it moves or resizes.

use gpui::{App, Bounds, Context, DisplayId, Pixels, Window, WindowBounds, point, px, size};

use crate::LogErr;
use crate::store::Store;
use crate::ui::TOOLBAR_HEIGHT;

const SETTING: &str = "window";

/// The first time, the window opens at this size (smaller on a display without room for it),
/// centered on the main display: room for the widest column and the buttons beside it
/// (`layout::Layout`), and tall (the operator's pick, from the preview).
pub const DEFAULT_SIZE: (f32, f32) = (1280., 1050.);

/// Where to open the window: where it was, if its display is still connected and the toolbar
/// would still be on it; otherwise at the default size on the main display (`Bounds::centered`
/// keeps it within the display's visible area).
pub fn restore(cx: &App) -> (Option<DisplayId>, WindowBounds) {
    saved(cx).unwrap_or_else(|| {
        let (width, height) = DEFAULT_SIZE;
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        (None, WindowBounds::Windowed(bounds))
    })
}

fn saved(cx: &App) -> Option<(Option<DisplayId>, WindowBounds)> {
    let saved = Saved::parse(&cx.global::<Store>().setting(SETTING).ok()??)?;
    let display = cx.displays().into_iter().find(|display| {
        display
            .uuid()
            .is_ok_and(|uuid| uuid.to_string() == saved.display)
    })?;
    reachable(saved.bounds, display.visible_bounds()).then(|| {
        let bounds = if saved.fullscreen {
            WindowBounds::Fullscreen(saved.bounds)
        } else {
            WindowBounds::Windowed(saved.bounds)
        };
        (Some(display.id()), bounds)
    })
}

/// Saves the window's display, bounds and full screen state whenever they change.
pub fn remember<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    cx.observe_window_bounds(window, |_, window, cx| {
        let Some(display) = window.display(cx).and_then(|display| display.uuid().ok()) else {
            return;
        };
        let (bounds, fullscreen) = match window.window_bounds() {
            WindowBounds::Fullscreen(bounds) => (bounds, true),
            WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds) => (bounds, false),
        };
        let saved = Saved {
            display: display.to_string(),
            bounds,
            fullscreen,
        };
        let result = cx.global::<Store>().set_setting(SETTING, &saved.format());
        result.log_err("save the window's place");
    })
    .detach();
}

/// Bounds are relative to the display's top left corner, in points.
#[derive(Debug, PartialEq)]
struct Saved {
    display: String,
    bounds: Bounds<Pixels>,
    fullscreen: bool,
}

impl Saved {
    /// `<display uuid> <x> <y> <width> <height>`, then ` fullscreen` when it was.
    fn format(&self) -> String {
        let Bounds { origin, size } = self.bounds;
        let mut value = format!(
            "{} {} {} {} {}",
            self.display,
            origin.x.as_f32(),
            origin.y.as_f32(),
            size.width.as_f32(),
            size.height.as_f32()
        );
        if self.fullscreen {
            value.push_str(" fullscreen");
        }
        value
    }

    fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split_whitespace();
        let display = parts.next()?.to_string();
        let mut number = || parts.next()?.parse::<f32>().ok().filter(|n| n.is_finite());
        let (x, y, width, height) = (number()?, number()?, number()?, number()?);
        let fullscreen = match parts.next() {
            None => false,
            Some("fullscreen") => true,
            Some(_) => return None,
        };
        (width > 0. && height > 0.).then(|| Self {
            display,
            bounds: Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
            fullscreen,
        })
    }
}

/// Whether enough of the toolbar, which moves the window, is on the display's visible area
/// (without the menu bar and the Dock) to grab it.
fn reachable(window: Bounds<Pixels>, visible: Bounds<Pixels>) -> bool {
    let toolbar = Bounds::new(window.origin, size(window.size.width, px(TOOLBAR_HEIGHT)));
    let on_screen = toolbar.intersect(&visible).size;
    on_screen.width >= px(100.) && on_screen.height >= px(20.)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: &str = "37D8832A-2D66-02CA-B9F7-8F30A301B230";

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn round_trips_through_the_setting() {
        for fullscreen in [false, true] {
            let saved = Saved {
                display: DISPLAY.into(),
                bounds: bounds(170., 61.5, 1100., 820.),
                fullscreen,
            };
            assert_eq!(Saved::parse(&saved.format()), Some(saved));
        }
        assert_eq!(
            Saved::parse(&format!("{DISPLAY} -1440 25 900 700")).map(|saved| saved.bounds),
            Some(bounds(-1440., 25., 900., 700.))
        );
    }

    #[test]
    fn ignores_a_damaged_setting() {
        for value in [
            "",
            DISPLAY,
            &format!("{DISPLAY} 10 20 900"),
            &format!("{DISPLAY} 10 20 900 x"),
            &format!("{DISPLAY} 10 20 0 700"),
            &format!("{DISPLAY} 10 20 900 NaN"),
            &format!("{DISPLAY} 10 20 900 700 zoomed"),
        ] {
            assert_eq!(Saved::parse(value), None, "{value:?}");
        }
    }

    #[test]
    fn the_toolbar_must_be_on_the_display() {
        let visible = bounds(0., 25., 1512., 900.);
        assert!(reachable(bounds(200., 60., 1100., 820.), visible));
        // Hanging off the left or bottom edge, with part of the toolbar still showing.
        assert!(reachable(bounds(-900., 60., 1100., 820.), visible));
        assert!(reachable(bounds(200., 880., 1100., 820.), visible));
        // Under the menu bar, off to the side, or below the bottom edge.
        assert!(!reachable(bounds(200., -60., 1100., 820.), visible));
        assert!(!reachable(bounds(-1060., 60., 1100., 820.), visible));
        assert!(!reachable(bounds(1450., 60., 1100., 820.), visible));
        assert!(!reachable(bounds(200., 930., 1100., 820.), visible));
    }
}

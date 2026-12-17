//! The window opens where it was last on a display that's connected: each display keeps the place
//! the window had on it (its position and size, and full screen if it was), the one it was on last
//! first. With that display gone (a laptop's lid closed, an external one unplugged or asleep), it
//! opens where it was on another, and with none of them, at the default size on the main display.
//!
//! Saved in the `window` setting once the window has stayed put for a moment after a move or a
//! resize (`SETTLE`): by then gpui knows which display it's on. It hears of a move to another
//! display after the move itself (`windowDidChangeScreen`, then a task of its own), and the bounds
//! it gives meanwhile are on the new display: saved at once, they'd be the old one's place.
//!
//! A move as displays come, go or change size (`DISPLAYS_GRACE` either side) is macOS's, not
//! where the window was put, and isn't saved: macOS moves it off a display that's gone, onto
//! another (a Studio Display dropping off at night, the lid closed, wakes the built-in one), and
//! shrinks it to fit a smaller one.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Context, DisplayChanges, DisplayEvent, DisplayId, Pixels, Subscription, Window,
    WindowBounds, point, px, size,
};

use crate::LogErr;
use crate::store::Store;
use crate::ui::TOOLBAR_HEIGHT;

const SETTING: &str = "window";

/// The first time, the window opens at this size (smaller on a display without room for it),
/// centered on the main display: room for the widest column and the buttons beside it
/// (`layout::Layout`), and tall (the operator's pick, from the preview).
pub const DEFAULT_SIZE: (f32, f32) = (1280., 1050.);

/// How many displays' places are kept: the ones used last.
const PLACES: usize = 8;
/// How long the window stays put after a move or a resize before its place is saved.
const SETTLE: Duration = Duration::from_millis(600);
/// A move this near a display coming, going or changing size, before it or after, is macOS's.
const DISPLAYS_GRACE: Duration = Duration::from_secs(3);

/// Where to open the window: where it was last on a display that's connected, if the toolbar
/// would be on it (made to fit, if the display has less room now); otherwise at the default size
/// on the main display (`Bounds::centered` keeps it within the display's visible area).
pub fn restore(cx: &App) -> (Option<DisplayId>, WindowBounds) {
    let places = saved(cx);
    let displays: Vec<_> = (cx.displays().into_iter())
        .filter_map(|display| {
            let uuid = display.uuid().ok()?.to_string();
            Some((uuid, display.id(), display.visible_bounds()))
        })
        .collect();
    let visible: Vec<_> = (displays.iter())
        .map(|(uuid, _, visible)| (uuid.as_str(), *visible))
        .collect();
    if let Some((index, bounds)) = pick(&places, &visible) {
        let (uuid, id, _) = &displays[index];
        log::info!(
            "window: opened where it was on display {uuid}: {}",
            describe(bounds)
        );
        return (Some(*id), bounds);
    }
    if places.is_empty() {
        log::info!("window: opened at the default size, the first time");
    } else {
        log::info!(
            "window: opened at the default size: none of the {} displays it was on is connected",
            places.len()
        );
    }
    let (width, height) = DEFAULT_SIZE;
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    (None, WindowBounds::Windowed(bounds))
}

/// The places saved, the one used last first.
fn saved(cx: &App) -> Vec<Place> {
    let value = cx.global::<Store>().setting(SETTING);
    let value = value.log_err("read the window's places").flatten();
    value.as_deref().map(Place::parse_all).unwrap_or_default()
}

/// Saves the window's place on its display once it has settled after a move or a resize, unless
/// macOS moved it as the displays changed.
pub fn remember<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    let keeper = Rc::new(RefCell::new(Keeper::default()));
    let changed = Rc::downgrade(&keeper);
    keeper.borrow_mut()._displays = Some(cx.observe_displays(move |event, cx| {
        if rearranges(&event)
            && let Some(keeper) = changed.upgrade()
        {
            keeper.borrow_mut().displays_changed_at = Some(crate::now(cx));
        }
    }));
    cx.observe_window_bounds(window, move |_, window, cx| {
        let generation = {
            let mut keeper = keeper.borrow_mut();
            keeper.moved_since.get_or_insert(crate::now(cx));
            keeper.generation += 1;
            keeper.generation
        };
        let keeper = keeper.clone();
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(SETTLE).await;
            cx.update(|window, cx| save(&keeper, generation, window, cx))
                .ok();
        })
        .detach();
    })
    .detach();
}

/// What `remember` knows between a move and its saving.
#[derive(Default)]
struct Keeper {
    /// Counts the moves and resizes: a save waiting for one that isn't the last does nothing.
    generation: u64,
    /// When the first move not saved yet was.
    moved_since: Option<Instant>,
    /// When a display last came, went or changed size.
    displays_changed_at: Option<Instant>,
    /// The displays watched, for as long as this is.
    _displays: Option<Subscription>,
}

/// A display connected, disconnected or of another size: macOS may move windows for it. (A kind
/// of change gpui doesn't say yet, too: at worst, a place isn't saved.)
fn rearranges(event: &DisplayEvent) -> bool {
    match event {
        DisplayEvent::Changed { changes, .. } => changes.contains(DisplayChanges::BOUNDS),
        _ => true,
    }
}

/// Whether moves since `moved_since` were macOS's, the displays having changed at
/// `displays_changed_at`: after them began, or just before.
fn by_macos(moved_since: Instant, displays_changed_at: Option<Instant>) -> bool {
    displays_changed_at.is_some_and(|changed| changed + DISPLAYS_GRACE >= moved_since)
}

/// Saves where the window is, on the display it's on, if it has settled (`generation` is the last
/// move's) and it wasn't macOS that moved it.
fn save(keeper: &RefCell<Keeper>, generation: u64, window: &Window, cx: &mut App) {
    let mut keeper = keeper.borrow_mut();
    if keeper.generation != generation {
        return;
    }
    let Some(moved_since) = keeper.moved_since.take() else {
        return;
    };
    if by_macos(moved_since, keeper.displays_changed_at) {
        log::info!("window: moved as the displays changed, macOS's doing: not remembered");
        return;
    }
    drop(keeper);
    // On no display (none connected, for a moment): nowhere to remember it on.
    let Some(display) = window.display(cx).and_then(|display| display.uuid().ok()) else {
        return;
    };
    let (bounds, fullscreen) = match window.window_bounds() {
        WindowBounds::Fullscreen(bounds) => (bounds, true),
        WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds) => (bounds, false),
    };
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return;
    }
    let place = Place {
        display: display.to_string(),
        bounds,
        fullscreen,
    };
    let said = describe(place.window_bounds());
    let mut places = saved(cx);
    keep(&mut places, place);
    let result = cx
        .global::<Store>()
        .set_setting(SETTING, &Place::format_all(&places));
    if result.log_err("save the window's place").is_some() {
        log::debug!("window: remembered on display {display}: {said}");
    }
}

/// `2560×1350 at 120,64`, and ` in full screen` when it is.
fn describe(bounds: WindowBounds) -> String {
    let (Bounds { origin, size }, fullscreen) = match bounds {
        WindowBounds::Fullscreen(bounds) => (bounds, " in full screen"),
        WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds) => (bounds, ""),
    };
    format!(
        "{}×{} at {},{}{fullscreen}",
        size.width.as_f32(),
        size.height.as_f32(),
        origin.x.as_f32(),
        origin.y.as_f32()
    )
}

/// `place` first in `places`, in its display's old one's stead; the `PLACES` used last kept.
fn keep(places: &mut Vec<Place>, place: Place) {
    places.retain(|old| old.display != place.display);
    places.insert(0, place);
    places.truncate(PLACES);
}

/// The first of `places` on a display that's connected (`displays`, each with its visible area:
/// without the menu bar and the Dock) where the toolbar can be reached, made to fit there: which
/// display, and the window's bounds on it.
fn pick(places: &[Place], displays: &[(&str, Bounds<Pixels>)]) -> Option<(usize, WindowBounds)> {
    places.iter().find_map(|place| {
        let index = (displays.iter()).position(|(uuid, _)| *uuid == place.display)?;
        let visible = displays[index].1;
        let bounds = fit(place.bounds, visible);
        reachable(bounds, visible).then(|| {
            let bounds = Place {
                bounds,
                ..place.clone()
            };
            (index, bounds.window_bounds())
        })
    })
}

/// `window` no larger than the display's visible area, moved onto it where it was too large.
fn fit(window: Bounds<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let mut fitted = window;
    if fitted.size.width > visible.size.width {
        fitted.size.width = visible.size.width;
        fitted.origin.x = visible.origin.x;
    }
    if fitted.size.height > visible.size.height {
        fitted.size.height = visible.size.height;
        fitted.origin.y = visible.origin.y;
    }
    fitted
}

/// Where the window was on a display. Bounds are relative to the display's top left corner, in
/// points.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    display: String,
    bounds: Bounds<Pixels>,
    fullscreen: bool,
}

impl Place {
    fn window_bounds(&self) -> WindowBounds {
        if self.fullscreen {
            WindowBounds::Fullscreen(self.bounds)
        } else {
            WindowBounds::Windowed(self.bounds)
        }
    }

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

    /// A place a line, the one used last first.
    fn format_all(places: &[Place]) -> String {
        let lines: Vec<String> = places.iter().map(Place::format).collect();
        lines.join("\n")
    }

    /// `format_all`'s places (one line, as a single place was saved before, is one of them): a
    /// line that isn't one left out, and each display's first alone.
    fn parse_all(value: &str) -> Vec<Place> {
        let mut places: Vec<Place> = Vec::new();
        for place in value.lines().filter_map(Place::parse) {
            if !places.iter().any(|kept| kept.display == place.display) {
                places.push(place);
            }
        }
        places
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
    const BUILT_IN: &str = "9E1C3B5A-7F11-4C3A-8E2B-5D6A1F0C9B44";

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn place(display: &str, bounds: Bounds<Pixels>) -> Place {
        Place {
            display: display.into(),
            bounds,
            fullscreen: false,
        }
    }

    #[test]
    fn round_trips_through_the_setting() {
        for fullscreen in [false, true] {
            let saved = Place {
                display: DISPLAY.into(),
                bounds: bounds(170., 61.5, 1100., 820.),
                fullscreen,
            };
            assert_eq!(Place::parse(&saved.format()), Some(saved));
        }
        assert_eq!(
            Place::parse(&format!("{DISPLAY} -1440 25 900 700")).map(|saved| saved.bounds),
            Some(bounds(-1440., 25., 900., 700.))
        );
        let places = vec![
            place(BUILT_IN, bounds(0., 40., 1512., 900.)),
            place(DISPLAY, bounds(170., 61.5, 2300., 1300.)),
        ];
        assert_eq!(Place::parse_all(&Place::format_all(&places)), places);
        // As one place was saved before: a line.
        assert_eq!(
            Place::parse_all(&format!("{DISPLAY} 170 61.5 1100 820")),
            [place(DISPLAY, bounds(170., 61.5, 1100., 820.))]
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
            assert_eq!(Place::parse(value), None, "{value:?}");
        }
        // A damaged line among good ones, and a display twice: its first.
        let value =
            format!("{DISPLAY} 10 20 900\n{BUILT_IN} 0 40 1200 800\n{BUILT_IN} 5 5 900 600");
        assert_eq!(
            Place::parse_all(&value),
            [place(BUILT_IN, bounds(0., 40., 1200., 800.))]
        );
    }

    #[test]
    fn the_place_used_last_goes_first_in_its_displays_old_ones_stead() {
        let studio = place(DISPLAY, bounds(170., 61., 2300., 1300.));
        let mut places = vec![studio.clone()];
        let built_in = place(BUILT_IN, bounds(0., 40., 1512., 900.));
        keep(&mut places, built_in.clone());
        assert_eq!(places, [built_in.clone(), studio]);
        let moved = place(DISPLAY, bounds(400., 100., 2000., 1200.));
        keep(&mut places, moved.clone());
        assert_eq!(places, [moved, built_in]);
        for n in 0..PLACES + 3 {
            keep(
                &mut places,
                place(&format!("display-{n}"), bounds(0., 0., 900., 600.)),
            );
        }
        assert_eq!(places.len(), PLACES);
        assert_eq!(places[0].display, format!("display-{}", PLACES + 2));
    }

    #[test]
    fn opens_where_it_was_on_the_first_display_that_is_connected() {
        let studio = bounds(0., 25., 2560., 1380.);
        let built_in = bounds(0., 38., 1512., 900.);
        // At night the Studio Display dropped off, the lid closed: macOS woke the built-in
        // display and put the window there. In the morning the Studio Display is back alone.
        let places = [
            place(BUILT_IN, bounds(0., 38., 1512., 900.)),
            place(DISPLAY, bounds(170., 61., 2300., 1300.)),
        ];
        assert_eq!(
            pick(&places, &[(DISPLAY, studio)]),
            Some((0, WindowBounds::Windowed(bounds(170., 61., 2300., 1300.))))
        );
        // Both there: the built-in one's, used last.
        assert_eq!(
            pick(&places, &[(DISPLAY, studio), (BUILT_IN, built_in)]),
            Some((1, WindowBounds::Windowed(bounds(0., 38., 1512., 900.))))
        );
        // Neither: the default.
        assert_eq!(pick(&places, &[("ANOTHER", studio)]), None);
        assert_eq!(pick(&[], &[(DISPLAY, studio)]), None);
        // In full screen, it goes back to it.
        let full = [Place {
            fullscreen: true,
            ..places[1].clone()
        }];
        assert_eq!(
            pick(&full, &[(DISPLAY, studio)]),
            Some((0, WindowBounds::Fullscreen(bounds(170., 61., 2300., 1300.))))
        );
    }

    #[test]
    fn made_to_fit_a_display_with_less_room_now() {
        let visible = bounds(0., 38., 1512., 900.);
        let places = [place(DISPLAY, bounds(170., 61., 2300., 1300.))];
        assert_eq!(
            pick(&places, &[(DISPLAY, visible)]),
            Some((0, WindowBounds::Windowed(bounds(0., 38., 1512., 900.))))
        );
        // Only as much as it must: narrower alone, it keeps its height and where its top is.
        assert_eq!(
            fit(bounds(200., 60., 1800., 700.), visible),
            bounds(0., 60., 1512., 700.)
        );
        // With its toolbar out of reach there, the next place, or the default.
        let lost = [place(DISPLAY, bounds(1450., 60., 1000., 800.))];
        assert_eq!(pick(&lost, &[(DISPLAY, visible)]), None);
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

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_move_as_the_displays_change_is_macos_s() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        // No display changed: the move's mine.
        assert!(!by_macos(at(10), None));
        // A display gone, and the window moved off it then, or a moment after.
        assert!(by_macos(at(10), Some(at(10))));
        assert!(by_macos(at(12), Some(at(10))));
        // The move began, then a display changed before it settled.
        assert!(by_macos(at(10), Some(at(11))));
        // Moved well after: mine again.
        assert!(!by_macos(at(20), Some(at(10))));
        let refresh = DisplayEvent::Changed {
            id: DisplayId::new(1),
            changes: DisplayChanges::REFRESH_INTERVAL,
        };
        assert!(!rearranges(&refresh));
        assert!(rearranges(&DisplayEvent::Removed(DisplayId::new(1))));
        assert!(rearranges(&DisplayEvent::Changed {
            id: DisplayId::new(1),
            changes: DisplayChanges::BOUNDS | DisplayChanges::REFRESH_INTERVAL,
        }));
    }
}

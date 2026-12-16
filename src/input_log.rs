//! With `WATERWAY_DEBUG`, a line for every key, modifier change, click and scroll as the app takes
//! it off its queue, before gpui and macOS's text system see it: `input 17 key-down 36
//! t=1765450000.123`. The number is the tag the e2e test's driver put on the event (in its
//! `eventSourceUserData` field), and `t` when it got here, in seconds since 1970. The driver reads
//! it as the event's acknowledgment: it posts the next event only once the one before is here,
//! and posts one that never got here again, with the same tag. The app takes a tag once: one
//! that's here already is dropped (`input 17 key-down 36 again, dropped`), so a key the driver
//! thought lost, and posted again, isn't pressed twice.
//!
//! With `WATERWAY_TICKS` set to a file too, the main thread writes `tick N` to it every 50 ms: the
//! driver's clock for how long the app has had a chance to take an event (its run loop turning),
//! however slow the VM is.
//!
//! The driver's tag is under a marker in the field (`MARKER`, its top bits): a field without it, a
//! person's typing (0) or what another tool marked its own events with, is no tag here (`tag`),
//! logged as 0 and never dropped.
//!
//! An event with no tag (a person's typing) is logged without its key code: what's typed stays out
//! of the log, as in `keys::log_keystrokes`. Moves and drags are logged only with a tag.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io::Write;
use std::ptr::NonNull;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use gpui::App;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventField};

use crate::{LogErr, debug_log, debugging, keys};

/// How often the main thread ticks, with `WATERWAY_TICKS`.
const TICK: Duration = Duration::from_millis(50);

/// The top 16 bits of an event's `eventSourceUserData` when the e2e test's driver posted it: its
/// tag is the 48 bits under them (the macos-vm-e2e skill's app-contract.md).
const MARKER: i64 = 0x7E2E;

/// The driver's tag in an event's `eventSourceUserData`, or 0: none, or another tool's mark.
fn tag(field: i64) -> i64 {
    if field >> 48 == MARKER {
        field & 0xFFFF_FFFF_FFFF
    } else {
        0
    }
}

thread_local! {
    /// The tags taken, on the main thread, where AppKit calls the monitors.
    static TAKEN: RefCell<HashSet<i64>> = RefCell::new(HashSet::new());
}

/// Starts logging input, from now on, and ticking.
pub fn start(cx: &mut App) {
    if !debugging() {
        return;
    }
    let mask = NSEventMask::KeyDown
        | NSEventMask::KeyUp
        | NSEventMask::FlagsChanged
        | NSEventMask::LeftMouseDown
        | NSEventMask::LeftMouseUp
        | NSEventMask::RightMouseDown
        | NSEventMask::RightMouseUp
        | NSEventMask::OtherMouseDown
        | NSEventMask::OtherMouseUp
        | NSEventMask::LeftMouseDragged
        | NSEventMask::MouseMoved
        | NSEventMask::ScrollWheel;
    let monitor = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor an event that lives while it runs.
        let taken = unsafe { event.as_ref() };
        // ⇧⌥Tab is given another event in its place (`keys::let_shift_option_tab_through`),
        // with no tag, and AppKit may call that monitor first: it calls `take` itself, with the
        // one that came.
        if keys::is_shift_option_tab_down(taken) || take(taken) {
            event.as_ptr()
        } else {
            std::ptr::null_mut()
        }
    });
    // SAFETY: the block hands back the event it was given, or none.
    let token = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &monitor) };
    // It stays for as long as the app runs.
    std::mem::forget(token);

    if let Some(path) = std::env::var_os("WATERWAY_TICKS") {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .log_err("open the ticks' file");
        if let Some(mut file) = file {
            cx.spawn(async move |cx| {
                let mut tick = 0u64;
                loop {
                    cx.background_executor().timer(TICK).await;
                    tick += 1;
                    writeln!(file, "tick {tick}").log_err("tick");
                }
            })
            .detach();
        }
    }
}

/// Logs an event as the app takes it, and says whether to take it: not when its tag was taken
/// already, the driver having posted it again. Only with `WATERWAY_DEBUG`.
pub fn take(event: &NSEvent) -> bool {
    if !debugging() {
        return true;
    }
    let tag = tag(event.CGEvent().map_or(0, |event| {
        CGEvent::integer_value_field(Some(&event), CGEventField::EventSourceUserData)
    }));
    let kind = event.r#type();
    let Some(name) = name(kind) else {
        return true;
    };
    let keyboard = matches!(
        kind,
        NSEventType::KeyDown | NSEventType::KeyUp | NSEventType::FlagsChanged
    );
    let moving = matches!(
        kind,
        NSEventType::MouseMoved | NSEventType::LeftMouseDragged
    );
    if tag == 0 && moving {
        return true;
    }
    let code = if keyboard && tag != 0 {
        format!(" {}", event.keyCode())
    } else {
        String::new()
    };
    let first = tag == 0 || TAKEN.with_borrow_mut(|taken| taken.insert(tag));
    let again = if first { "" } else { " again, dropped" };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    debug_log(format_args!("input {tag} {name}{code}{again} t={now:.3}"));
    first
}

/// What the e2e test's driver calls each kind of event (its `uihelper`, the same names).
fn name(kind: NSEventType) -> Option<&'static str> {
    Some(match kind {
        NSEventType::KeyDown => "key-down",
        NSEventType::KeyUp => "key-up",
        NSEventType::FlagsChanged => "flags",
        NSEventType::LeftMouseDown => "mouse-down",
        NSEventType::LeftMouseUp => "mouse-up",
        NSEventType::RightMouseDown => "right-mouse-down",
        NSEventType::RightMouseUp => "right-mouse-up",
        NSEventType::OtherMouseDown => "other-mouse-down",
        NSEventType::OtherMouseUp => "other-mouse-up",
        NSEventType::LeftMouseDragged => "mouse-dragged",
        NSEventType::MouseMoved => "mouse-moved",
        NSEventType::ScrollWheel => "scroll",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_the_drivers_only_under_its_marker() {
        assert_eq!(tag(0x7E2E << 48 | 17), 17);
        assert_eq!(tag(0x7E2E << 48 | 0xFFFF_FFFF_FFFF), 0xFFFF_FFFF_FFFF);
        // A person's typing, and what other tools put there, are no tag: never dropped.
        assert_eq!(tag(0), 0);
        assert_eq!(tag(17), 0);
        assert_eq!(tag(0x7E2F << 48 | 17), 0);
        assert_eq!(tag(-1), 0);
    }
}

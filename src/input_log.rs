//! With `WATERWAY_DEBUG`, a line for every key, modifier change, click and scroll as the app takes
//! it off its queue, before gpui and macOS's text system see it: `input 17 key-down 36
//! t=1765450000.123`. The number is the tag the e2e test's driver put on the event (in its
//! `eventSourceUserData` field), and `t` when it got here, in seconds since 1970. With the
//! driver's own log of what it posted, it says which of its events the app got, and when.
//!
//! An event with no tag (a person's typing) is logged without its key code: what's typed stays out
//! of the log, as in `keys::log_keystrokes`. Moves and drags are logged only with a tag.

use std::ptr::NonNull;
use std::time::{SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventField};

use crate::{debug_log, debugging};

/// Starts logging input, from now on. After any other monitor that hands the app a new event in
/// place of the one it got (`keys::let_shift_option_tab_through`): the monitor added last sees an
/// event first, and a new event has no tag.
pub fn start() {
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
        | NSEventMask::LeftMouseDragged
        | NSEventMask::MouseMoved
        | NSEventMask::ScrollWheel;
    let monitor = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor an event that lives while it runs.
        log(unsafe { event.as_ref() });
        event.as_ptr()
    });
    // SAFETY: the block hands back the event it was given.
    let token = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &monitor) };
    // It stays for as long as the app runs.
    std::mem::forget(token);
}

fn log(event: &NSEvent) {
    let tag = event.CGEvent().map_or(0, |event| {
        CGEvent::integer_value_field(Some(&event), CGEventField::EventSourceUserData)
    });
    let kind = event.r#type();
    let Some(name) = name(kind) else {
        return;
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
        return;
    }
    let code = if keyboard && tag != 0 {
        format!(" {}", event.keyCode())
    } else {
        String::new()
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    debug_log(format_args!("input {tag} {name}{code} t={now:.3}"));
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
        NSEventType::LeftMouseDragged => "mouse-dragged",
        NSEventType::MouseMoved => "mouse-moved",
        NSEventType::ScrollWheel => "scroll",
        _ => return None,
    })
}

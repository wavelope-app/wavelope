//! Rich text on the pasteboard: HTML beside the text gpui writes and reads, so what's copied
//! from a message (or a message being written) is pasted with its formatting, and what's
//! copied in a browser is pasted through our subset of HTML (`rich::from_html`).

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML};
use objc2_foundation::NSString;

/// The HTML on the general pasteboard, if what's there has some.
pub fn html() -> Option<String> {
    if crate::off_screen() {
        return None;
    }
    // SAFETY: a static AppKit gives.
    let html_type = unsafe { NSPasteboardTypeHTML };
    let html = NSPasteboard::generalPasteboard().stringForType(html_type)?;
    Some(html.to_string())
}

/// Adds `html` to what was just written to the general pasteboard (gpui writes the text and
/// clears what was there before).
pub fn add_html(html: &str) {
    if crate::off_screen() {
        return;
    }
    // SAFETY: a static AppKit gives.
    let html_type = unsafe { NSPasteboardTypeHTML };
    NSPasteboard::generalPasteboard().setString_forType(&NSString::from_str(html), html_type);
}

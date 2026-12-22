//! The app's badge in the Dock: how many messages are unread in Sort through, a new sender's left
//! out (`Store::unread_to_sort`), as Mail's badge counts its inbox. None when there are none.
//! Counted again whenever mail changes (`MailEvent`), here or by the sync, and when another
//! account's mail replaces what was here (`account::connect`). Off screen, the count is logged and
//! the Dock left alone.

use gpui::{App, Global};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSString;

use crate::LogErr;
use crate::mail::{self, MailEvent};
use crate::store::StoreContext as _;

/// The count on the badge now.
struct Badge(usize);

impl Global for Badge {}

/// Shows the count, and counts again as mail changes. A draft saved as it's written changes
/// nothing in Sort through.
pub fn init(cx: &mut App) {
    cx.subscribe(&mail::mail(cx), |_, event, cx| {
        if !matches!(event, MailEvent::DraftChanged) {
            refresh(cx);
        }
    })
    .detach();
    refresh(cx);
}

/// Counts again, and shows the count if it changed.
pub fn refresh(cx: &mut App) {
    let Some(count) = cx
        .store()
        .unread_to_sort()
        .log_err("count Sort through's unread mail")
    else {
        return;
    };
    if cx
        .try_global::<Badge>()
        .is_some_and(|badge| badge.0 == count)
    {
        return;
    }
    cx.set_global(Badge(count));
    log::debug!("Dock badge: {count} unread in Sort through");
    if !crate::off_screen() {
        show(count);
    }
}

/// The badge's label: the count, or none.
fn label(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

fn show(count: usize) {
    let Some(main_thread) = MainThreadMarker::new() else {
        log::warn!("the Dock's badge can only be set on the main thread");
        return;
    };
    let label = label(count).map(|label| NSString::from_str(&label));
    NSApplication::sharedApplication(main_thread)
        .dockTile()
        .setBadgeLabel(label.as_deref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_says_how_many_or_nothing() {
        assert_eq!(label(0), None);
        assert_eq!(label(1).as_deref(), Some("1"));
        assert_eq!(label(1234).as_deref(), Some("1234"));
    }
}

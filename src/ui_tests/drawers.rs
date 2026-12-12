//! Going from mailbox to mailbox by keys: Tab and ⇧Tab through the inbox's drawers, ⇧ and the key
//! that sorts a message into one, ⌥Tab and ⇧⌥Tab through the toolbar's tabs, and the digits.
//! (That macOS's text system lets ⇧⌥Tab through, `keys::let_shift_option_tab_through`, is the
//! VM's to check.)

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("Tab and ⇧Tab go from drawer to drawer of the inbox's, and around");
    ui.key_logs("shift-x", "⇧X shows Spam", "showed tab junk")?;
    ui.key_logs("tab", "Tab from Spam: Blocked", "showed tab blocked")?;
    ui.key_logs("tab", "then the Trash", "showed tab trash")?;
    ui.key_logs(
        "tab",
        "then around to the archive, the first",
        "showed tab archive",
    )?;
    ui.key_logs("tab", "then Sort through", "showed tab inbox")?;
    ui.key_logs("tab", "then Get back to", "showed tab later")?;
    let loaded = ui.log_since("loaded 1 emails in later");
    ui.check("with the sample's message there", loaded)?;
    ui.wait(Duration::from_millis(800));
    ui.shot("get-back-to-by-tab");
    ui.key_logs("shift-tab", "⇧Tab back to Sort through", "showed tab inbox")?;
    ui.key_logs("shift-tab", "then the archive", "showed tab archive")?;
    ui.key_logs("shift-tab", "then around to the Trash", "showed tab trash")?;

    ui.step("⇧ and the key that moves a message into a drawer opens it: ⇧A ⇧S ⇧D ⇧X ⇧E ⇧⌫");
    for (key, mailbox) in [
        ("shift-a", "archive"),
        ("shift-s", "inbox"),
        ("shift-d", "later"),
        ("shift-x", "junk"),
        ("shift-e", "blocked"),
        ("shift-backspace", "trash"),
    ] {
        let line = format!("showed tab {mailbox}");
        ui.key_logs(key, &format!("shows {mailbox}"), &line)?;
    }
    ui.key_logs("cmd-1", "⌘1 back to the inbox", "showed tab inbox")?;

    ui.step("⌥Tab and ⇧⌥Tab go from tab to tab of the toolbar's, and around; the digits are the tabs alone");
    ui.key_logs("alt-tab", "⌥Tab from the inbox: Sent", "showed tab sent")?;
    ui.key_logs("alt-tab", "then News", "showed tab news")?;
    ui.key_logs("alt-tab", "then Drafts", "showed tab drafts")?;
    ui.key_logs("alt-tab", "then Contacts, the last", "showed tab contacts")?;
    ui.key_logs(
        "alt-tab",
        "then around to the inbox, Sort through",
        "showed tab inbox",
    )?;
    ui.key_logs(
        "alt-shift-tab",
        "⇧⌥Tab back around to Contacts",
        "showed tab contacts",
    )?;
    ui.key_logs("alt-shift-tab", "then Drafts", "showed tab drafts")?;
    ui.key_logs(
        "shift-d",
        "⇧D shows Get back to, a drawer under the Inbox tab",
        "showed tab later",
    )?;
    ui.key_logs(
        "alt-tab",
        "⌥Tab from there: Sent, the tab after the Inbox",
        "showed tab sent",
    )?;
    ui.key_logs("cmd-4", "⌘4 shows Drafts", "showed tab drafts")?;
    ui.key_logs(
        "cmd-5",
        "⌘5 shows Contacts, the last tab",
        "showed tab contacts",
    )?;
    ui.log_mark();
    ui.key("cmd-6");
    let showed = ui.log_since("showed tab");
    ui.check("⌘6 shows nothing", !showed)?;
    ui.key_logs("4", "4 alone is a count", "count 4")?;
    let showed = ui.log_since("showed tab");
    ui.check("not a tab", !showed)?;
    ui.key_logs("cmd-1", "⌘1 back to the inbox", "showed tab inbox")
}

//! Moving through a list by keys: j and k, g and G, h and l (Sort through is one list, read or
//! not: they have nowhere to jump), and c, which copies the selected message's sender's address.

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("In Sort through, the newest is selected");
    let selected = ui.selected_subject();
    ui.equals(
        "the newest",
        selected.as_str(),
        "[wavelope] Build failed on main",
    )?;

    ui.step("j and k move through the list; l has nowhere to jump; G and g go to its ends");
    for (keys, what, subject) in [
        ("j", "j selects the next message", "Q4 numbers"),
        ("k", "k goes back", "[wavelope] Build failed on main"),
        (
            "l",
            "l stays: no section after this one",
            "[wavelope] Build failed on main",
        ),
        (
            "shift-g",
            "G jumps to the last message, the oldest read",
            "[self] Pull request merged: Spelling page",
        ),
        (
            "g",
            "g back to the first",
            "[wavelope] Build failed on main",
        ),
        (
            "j j j",
            "three down, a new sender's, among the rest by its date",
            "5 Rust roles that match your profile",
        ),
    ] {
        ui.key(keys);
        let selected = ui.selected_subject();
        ui.equals(what, selected.as_str(), subject)?;
    }

    ui.step("c copies the sender's address");
    ui.key("c");
    let copied = ui.log_has("copied sender address emma@talenthub.io");
    ui.check("c copies the address", copied)?;
    let clipboard = ui.clipboard();
    ui.equals(
        "it's on the clipboard",
        clipboard.as_deref(),
        Some("emma@talenthub.io"),
    )?;

    paged(ui)
}

/// A list loaded a page at a time (100 messages).
fn paged(ui: &mut Ui) -> Checked {
    ui.step("The archive, over two pages: 120j goes on past the first, at once");
    for n in 0..130 {
        ui.deliver_to(
            crate::store::Mailbox::Archive,
            "maria@acme-design.com",
            &format!("Kept {n}"),
        );
    }
    ui.key("shift-a g");
    ui.key("1 2 0 j");
    let subject = ui.selected_subject();
    ui.equals("120 down from the newest", subject.as_str(), "Kept 9")?;

    ui.step("The last row loaded stays selected as mail comes in above it");
    ui.key("# ! shift-a g");
    ui.key("1 0 0 shift-g");
    let last = ui.selected();
    ui.deliver_to(
        crate::store::Mailbox::Archive,
        "maria@acme-design.com",
        "One more",
    );
    let after = ui.selected();
    ui.check("still the one selected", last.is_some() && last == after)
}

//! The ⋮ menu by keyboard (0 opens it, the keys move through it as through a list), and dark mode
//! from it: the pages in dark (Sent's, Contacts' and News's drawers, a page in Spam), and `a` in
//! Sent archiving a thread of mine with someone's in it.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let contract = ui.id_of("Contract for the redesign");
    let proposal_reply = ui.id_of("Re: Proposal: website redesign");

    ui.step("The ⋮ menu by keyboard: 0 opens it, and the keys move through it as through a list");
    ui.key_logs("0", "0 opens the ⋮ menu", "opened the more menu")?;
    let first = ui.log_since("more menu: system");
    ui.check(
        "its first row picked: the appearance, as the system has it",
        first,
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("more-menu");
    ui.key_logs(
        "l",
        "l: the next group, the settings",
        "more menu: settings",
    )?;
    ui.key_logs("h", "h: back to the appearance", "more menu: system")?;
    ui.key_logs(
        "shift-g",
        "G: the last row, the shortcuts",
        "more menu: shortcuts",
    )?;
    ui.key_logs("g", "g: the first row", "more menu: system")?;
    ui.key_logs("escape", "Escape closes it", "closed the menu")?;
    ui.key_logs("j", "and the keys are the list's again", "selected email")?;

    ui.step("Dark mode, from the ⋮ menu");
    ui.key_logs("cmd-1", "⌘1 shows the inbox", "showed tab inbox")?;
    ui.key_logs("0 j j", "the Dark row", "more menu: dark")?;
    ui.key_logs("enter", "Return switches to dark", "appearance: dark")?;
    let theme = ui.sql("select value from settings where key = 'theme'");
    ui.equals("remembered", theme.as_str(), "dark")?;
    ui.wait(Duration::from_millis(600));
    ui.shot("dark-inbox");
    ui.key_logs("cmd-2", "⌘2 shows Writings, on Sent", "showed tab sent")?;
    let title = ui.log_since("title sent at ");
    ui.check("its name over it", title)?;
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals(
        "G: my reply to Maria's proposal, the oldest",
        selected,
        Some(proposal_reply),
    )?;
    ui.key_logs(
        "enter",
        "in its thread",
        &format!("showed thread of email {proposal_reply}: 3 messages"),
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("dark-thread");
    ui.key_logs(
        "escape",
        "Escape back to Sent's list, my reply selected",
        "showed list",
    )?;
    ui.key_logs(
        "a",
        "a on it there archives its thread too: Maria's contract",
        &format!("archived email {contract}"),
    )?;
    let mailbox = ui.mailbox_of(proposal_reply);
    ui.equals("mine stays in Sent", mailbox.as_str(), "sent")?;
    ui.key_logs(
        "cmd-z",
        "⌘Z brings hers back",
        &format!("undid Archived of email {proposal_reply}"),
    )?;
    let mailbox = ui.mailbox_of(contract);
    ui.equals("to the inbox", mailbox.as_str(), "inbox")?;
    // The archive's drawer, come up for the undo, gone back down.
    ui.wait(Duration::from_millis(1_500));
    ui.advance(Duration::from_millis(3_200));
    ui.wait(Duration::from_millis(600));
    let down = ui.log_since("drawer archive went back down");
    ui.check("the archive's drawer, come up for it, back down", down)?;
    ui.shot("dark-sent");
    ui.key_logs(
        "cmd-4",
        "⌘4: Contacts, its drawers dark",
        "showed tab contacts",
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("dark-contacts");
    ui.key_logs("cmd-3", "⌘3: News, its drawers dark", "showed tab news")?;
    ui.wait(Duration::from_millis(600));
    ui.shot("dark-news");
    ui.key_logs("cmd-1", "⌘1: the inbox", "showed tab inbox")?;
    ui.key_logs("shift-x", "⇧X: Spam", "showed tab junk")?;
    ui.key_logs(
        "enter",
        "Return opens its newest, Spam's band red in the dark too",
        "opened email",
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("dark-spam");
    ui.key_logs("escape", "Escape: Spam's list", "showed list")?;
    ui.key_logs(
        "0 enter",
        "back to the system's appearance, the ⋮ menu's first row",
        "appearance: system",
    )
}

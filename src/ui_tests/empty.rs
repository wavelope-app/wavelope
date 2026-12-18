//! Every list, empty, says so in one line (`empty.rs`): each drawer's and mailbox's under its
//! drawing (Contacts' drawers' too, Approved's under my card), a search's alone. On my own
//! database, as it starts, with nothing in it; a picture of each.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    // Shows the list `key` opens (`line` in the log), its drawing (`code`), and takes its picture.
    let drawn = |ui: &mut Ui, key: &str, what: &str, line: &str, code: &str| -> Checked {
        ui.key_logs(key, what, line)?;
        ui.wait(ms(300));
        let drawing = ui.at(&format!("drawing of empty {code}"));
        ui.check(
            &format!("{code}'s drawing, over its line"),
            drawing.is_some(),
        )?;
        ui.shot(&format!("empty-{}", code.replace(' ', "-")));
        Ok(())
    };

    ui.step("The Inbox's drawers, each empty: its drawing and its line");
    ui.wait(ms(300));
    let drawing = ui.at("drawing of empty inbox");
    ui.check("Sort through: All sorted.", drawing.is_some())?;
    ui.shot("empty-inbox");
    for (key, what, code) in [
        ("shift-d", "⇧D: Get back to", "later"),
        ("shift-a", "⇧A: the archive", "archive"),
        ("shift-e", "⇧E: Blocked", "blocked"),
        ("shift-x", "⇧X: Spam", "junk"),
        ("shift-t", "⇧T: the Trash", "trash"),
    ] {
        drawn(ui, key, what, &format!("showed tab {code}"), code)?;
    }

    ui.step("Writings' and News's");
    drawn(ui, "@", "⇧2: Writings, on Sent", "showed tab sent", "sent")?;
    drawn(ui, "shift-d", "⇧D: Drafts", "showed tab drafts", "drafts")?;
    drawn(ui, "#", "⇧3: News", "showed tab news", "news")?;
    for (key, what, code) in [
        ("shift-a", "⇧A: News's archive", "news_archive"),
        ("shift-d", "⇧D: Read later", "read_later"),
    ] {
        drawn(ui, key, what, &format!("showed tab {code}"), code)?;
    }

    ui.step("The search, before anything's typed and finding nothing");
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.wait(ms(300));
    ui.shot("empty-search");
    ui.type_text("zzz");
    let none = ui.log_since("loaded 0 emails for search \"zzz\"");
    ui.check("nothing matches zzz", none)?;
    ui.wait(ms(300));
    ui.shot("empty-search-none");
    ui.key_logs("escape", "Escape closes it", "showed list")?;

    ui.step("Contacts' drawers: Approved has only me, the rest no one, each under its drawing");
    ui.key_logs("$", "⇧4: Contacts", "showed tab contacts")?;
    ui.wait(ms(300));
    let me = ui.at("letter Me");
    let drawing = ui.at("drawing of empty approved");
    ui.check(
        "Approved: its drawing under me, my card between",
        matches!((me, drawing), (Some(me), Some(drawing)) if drawing.1 > me.1 + 100),
    )?;
    ui.shot("empty-approved");
    for (key, what, line) in [
        ("shift-s", "⇧S: New senders", "new senders"),
        ("shift-d", "⇧D: Blocked", "blocked senders"),
        ("shift-x", "⇧X: Spammers", "spammers"),
    ] {
        drawn(ui, key, what, &format!("showed drawer {line}"), line)?;
    }
    ui.key_logs("/", "/ searches them", "showed search")?;
    ui.type_text("zzz");
    let none = ui.log_since("loaded 0 contacts for search \"zzz\"");
    ui.check("no one matches zzz", none)?;
    ui.wait(ms(300));
    ui.shot("empty-contacts-search");
    Ok(())
}

//! Get back to: d putting a message there from a list (its row closing up, flying to the drawer), a
//! click on the drawer opening it, S putting it back in Sort through and ⌘Z; and sorting from a
//! page going on to the message under it, or the list's first, or the list, emptied, with its
//! drawing, ⌘Z going back to each page in turn; S in a list staying on the list.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let q4 = ui.id_of("Q4 numbers");
    let placed = |ui: &Ui, id: i64| format!("{} {}", ui.mailbox_of(id), ui.seen_of(id));

    ui.step("D puts a message in Get back to, a drawer of its own; S back in Sort through");
    ui.key("j");
    let selected = ui.selected();
    ui.equals("j: the Q4 numbers, the second", selected, Some(q4))?;
    ui.log_mark();
    ui.key("d");
    ui.wait(ms(150));
    ui.shot("row-shrinking");
    let moved = ui.log_since(&format!("moved email {q4} to later"));
    ui.check("D moves the Q4 numbers to Get back to", moved)?;
    let flew = ui.log_since(&format!("flew email {q4} to later"));
    ui.check("it flies to its drawer", flew)?;
    ui.wait(ms(500));
    // The rows close up: the one under it rising, or, with the list at its end, those above coming
    // down.
    let under = ui.selected().expect("a message selected");
    let closed_up =
        ui.on_its_way(&format!("email {under} in the list")) || ui.on_its_way("title inbox");
    ui.check(
        "its row shrinks into its envelope, the rows closing up into its room",
        closed_up,
    )?;
    ui.equals(
        "it's there, unread as it was",
        placed(ui, q4).as_str(),
        "later 0",
    )?;
    let change = ui.sql(&format!(
        "select change from pending_changes where email_id = {q4} order by id desc limit 1"
    ));
    ui.equals(
        "the change waits to be sent to the server",
        change.as_str(),
        "mailbox=later",
    )?;
    ui.wait(ms(800));
    let drawer = ui.at("drawer later");
    ui.check("the Get back to drawer is on the page", drawer.is_some())?;
    ui.log_mark();
    ui.click(drawer.unwrap());
    let shown = ui.log_since("showed tab later");
    ui.check("a click on it opens it", shown)?;
    let loaded = ui.log_since("loaded 2 emails in later");
    ui.check("with the sample's message waiting there", loaded)?;
    let selected = ui.selected();
    ui.equals("the Q4 numbers first, the newest", selected, Some(q4))?;
    ui.wait(ms(800));
    ui.shot("get-back-to");
    ui.key_logs(
        "s",
        "S moves it back to the inbox",
        &format!("moved email {q4} to inbox"),
    )?;
    let flew = ui.log_since(&format!("flew email {q4} to inbox"));
    ui.check("flying to Sort through's drawer", flew)?;
    let mailbox = ui.mailbox_of(q4);
    ui.equals("it's in the inbox", mailbox.as_str(), "inbox")?;
    ui.wait(ms(1300));
    ui.key_logs(
        "cmd-z",
        "⌘Z puts it back in Get back to",
        &format!("undid Moved to Sort through of email {q4}"),
    )?;
    let mailbox = ui.mailbox_of(q4);
    ui.equals("in the database too", mailbox.as_str(), "later")?;
    ui.wait(ms(1300));

    ui.step(
        "Sorted from its page, a message makes way for the one under it, or the first; the last, for the empty drawer",
    );
    // The sample's message is under the Q4 numbers, the last in Get back to.
    let waiting: i64 = ui
        .sql(&format!(
            "select id from {MAIL} where mailbox = 'later' and id != {q4}"
        ))
        .parse()
        .unwrap();
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals(
        "G: the sample's message, the last in Get back to",
        selected,
        Some(waiting),
    )?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {waiting}"),
    )?;
    ui.wait(ms(500));
    ui.key_logs(
        "s",
        "S moves it to the inbox",
        &format!("moved email {waiting} to inbox"),
    )?;
    let next = ui.log_since(&format!("opened email {q4}"));
    ui.check(
        "with nothing under it, the page goes on to Get back to's first, the Q4 numbers",
        next,
    )?;
    ui.wait(ms(1300));
    // S on the last message there empties the drawer, which loses its red (the page's color, only
    // its check green), and its list says so (see the picture).
    ui.key_logs(
        "s",
        "S on the Q4 numbers, the last one there",
        &format!("moved email {q4} to inbox"),
    )?;
    let left = ui.sql(&format!(
        "select count(*) from {MAIL} where mailbox = 'later'"
    ));
    ui.equals("empties it", left.as_str(), "0")?;
    let loaded = ui.log_since("loaded 0 emails in later");
    ui.check("the page goes back to its list, empty", loaded)?;
    let list = ui.log_since("showed list");
    ui.check("a list, not a message", list)?;
    let drawing = ui.log_has("drawing of empty later at ");
    ui.check(
        "which has its drawing, an alarm clock asleep: nothing to get back to",
        drawing,
    )?;
    ui.wait(ms(1300));
    ui.shot("get-back-to-empty");
    ui.key_logs(
        "cmd-z",
        "⌘Z puts it back",
        &format!("undid Moved to Sort through of email {q4}"),
    )?;
    let mailbox = ui.mailbox_of(q4);
    ui.equals("in Get back to", mailbox.as_str(), "later")?;
    let page = ui.log_since(&format!("opened email {q4}"));
    ui.check("and goes back to its page", page)?;
    let back = ui.log_since(&format!("flew email {q4} back from inbox"));
    ui.check(
        "its envelope flying back out of Sort through's drawer",
        back,
    )?;
    ui.wait(ms(1300));
    ui.key_logs(
        "cmd-z",
        "⌘Z again puts the one sorted before it back",
        &format!("undid Moved to Sort through of email {waiting}"),
    )?;
    let mailbox = ui.mailbox_of(waiting);
    ui.equals("in Get back to too", mailbox.as_str(), "later")?;
    let page = ui.log_since(&format!("opened email {waiting}"));
    ui.check("and goes back to its page", page)?;
    ui.wait(ms(1300));

    ui.step("⇧⌘Z sorts them again, one by one, the page going on as it did; ⌘Z comes back again");
    for _ in 0..2 {
        ui.key_logs(
            "cmd-shift-z",
            "⇧⌘Z moves the first again",
            &format!("redid Moved to Sort through of email {waiting}"),
        )?;
        let mailbox = ui.mailbox_of(waiting);
        ui.equals("to the inbox", mailbox.as_str(), "inbox")?;
        let flew = ui.log_since(&format!("flew email {waiting} to inbox"));
        ui.check("its envelope flies there", flew)?;
        let next = ui.log_since(&format!("opened email {q4}"));
        ui.check("and the page goes on to the Q4 numbers", next)?;
        ui.wait(ms(1300));
        ui.key_logs(
            "cmd-shift-z",
            "⇧⌘Z again moves those",
            &format!("redid Moved to Sort through of email {q4}"),
        )?;
        let list = ui.log_since("showed list");
        ui.check("and the page goes back to the list, empty", list)?;
        ui.wait(ms(1300));
        ui.key_logs("cmd-z", "⌘Z puts them back", &format!("opened email {q4}"))?;
        ui.wait(ms(1300));
        ui.key_logs(
            "cmd-z",
            "one by one, each to its page",
            &format!("opened email {waiting}"),
        )?;
        let mailbox = ui.mailbox_of(waiting);
        ui.equals("in Get back to", mailbox.as_str(), "later")?;
        ui.wait(ms(1300));
    }
    ui.key_logs("escape", "Escape: Get back to's list", "showed list")?;
    ui.key("k");
    let selected = ui.selected();
    ui.equals("k: the Q4 numbers", selected, Some(q4))?;
    ui.key_logs(
        "s",
        "S in the list moves it to the inbox",
        &format!("moved email {q4} to inbox"),
    )?;
    ui.wait(ms(500));
    let opened = ui.log_since("opened email");
    ui.check("and the list stays", !opened)?;
    ui.wait(ms(800));
    let drawer = ui.at("drawer inbox").expect("Sort through's drawer drawn");
    ui.log_mark();
    ui.click(drawer);
    let shown = ui.log_since("showed tab inbox");
    ui.check("a click on Sort through's drawer opens it", shown)
}

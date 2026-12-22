//! Going from mailbox to mailbox by keys: Tab and ⇧Tab through the inbox's drawers (and
//! Writings', Sent and Drafts, an empty Drafts saying 0), ⇧ and a drawer's key, among the
//! section's drawers only, ⌥Tab and ⇧⌥Tab through the toolbar's tabs (the Inbox, Writings, News,
//! Contacts), and the digits. Escape goes up to the Inbox's Sort through from any other list or
//! Contacts' index, and no higher.
//! (That macOS's text system lets ⇧⌥Tab through, `keys::let_shift_option_tab_through`, is the
//! VM's to check.)

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("Tab and ⇧Tab go from drawer to drawer of the inbox's, and around");
    ui.key_logs("shift-e", "⇧E shows Blocked", "showed tab blocked")?;
    ui.key_logs("tab", "Tab from Blocked: Spam", "showed tab junk")?;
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

    ui.step("⇧ and a drawer's key, on it in a keycap, opens it: ⇧A ⇧S ⇧D ⇧E ⇧X ⇧T");
    for (key, mailbox) in [
        ("shift-a", "archive"),
        ("shift-s", "inbox"),
        ("shift-d", "later"),
        ("shift-e", "blocked"),
        ("shift-x", "junk"),
        ("shift-t", "trash"),
    ] {
        let line = format!("showed tab {mailbox}");
        ui.key_logs(key, &format!("shows {mailbox}"), &line)?;
    }
    ui.log_mark();
    ui.key("shift-backspace");
    ui.wait(Duration::from_millis(300));
    let showed = ui.log_since("showed tab");
    ui.check("⇧⌫ opens nothing now: ⇧T is the Trash's", !showed)?;
    ui.key_logs("!", "⇧1 back to the inbox", "showed tab inbox")?;

    ui.step("⌥Tab and ⇧⌥Tab go from tab to tab of the toolbar's, and around; the digits are the tabs alone");
    ui.key_logs(
        "alt-tab",
        "⌥Tab from the inbox: Writings, on Sent",
        "showed tab sent",
    )?;
    ui.key_logs("alt-tab", "then News", "showed tab news")?;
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
    ui.key_logs("alt-shift-tab", "then News", "showed tab news")?;
    ui.key_logs(
        "shift-d",
        "⇧D on News's pages: its Read later, not Get back to",
        "showed tab read_later",
    )?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key_logs(
        "shift-d",
        "⇧D on the Inbox's: Get back to",
        "showed tab later",
    )?;
    ui.key_logs(
        "alt-tab",
        "⌥Tab from there: Writings, the tab after the Inbox",
        "showed tab sent",
    )?;

    ui.step("Writings' drawers, Sent and Drafts: Tab and ⇧Tab go from one to the other");
    ui.key_logs("tab", "Tab from Sent: Drafts", "showed tab drafts")?;
    ui.key_logs("tab", "then around to Sent", "showed tab sent")?;
    ui.key_logs("shift-tab", "⇧Tab from Sent: Drafts", "showed tab drafts")?;
    ui.key_logs(
        "shift-s",
        "⇧S on Writings' pages opens Sent",
        "showed tab sent",
    )?;
    ui.log_mark();
    ui.key("shift-a");
    ui.wait(Duration::from_millis(300));
    let showed = ui.log_since("showed tab");
    ui.check(
        "⇧A opens nothing there: Writings has no drawer under A",
        !showed,
    )?;
    ui.key_logs("shift-d", "⇧D opens Drafts", "showed tab drafts")?;
    ui.wait(Duration::from_millis(800));
    ui.equals("Drafts pulled out", ui.pulled_out().as_str(), "drafts")?;
    let open = ui.log_has("open tab: writings");
    ui.check("under Writings", open)?;
    ui.shot("writings-drawers");

    ui.step(
        "⇧A, ⇧S and ⇧D on News's pages open its drawers: its archive, the latest news, Read later",
    );
    ui.key_logs("#", "⇧3: News", "showed tab news")?;
    for (keys, what, code) in [
        ("shift-d", "⇧D: Read later", "read_later"),
        ("shift-a", "⇧A: News's archive", "news_archive"),
        ("shift-s", "⇧S: the latest news", "news"),
    ] {
        ui.key_logs(keys, what, &format!("showed tab {code}"))?;
        ui.equals("its drawer pulled out", ui.pulled_out().as_str(), code)?;
        let open = ui.log_has("open tab: news");
        ui.check("under News", open)?;
    }
    ui.key_logs("@", "⇧2: Writings, on Sent", "showed tab sent")?;
    ui.key_logs("shift-d", "⇧D back to Drafts", "showed tab drafts")?;
    ui.wait(Duration::from_millis(800));

    ui.step("Drafts empty says 0 (no check: that's Sort through's and Get back to's)");
    let draft = ui.selected().expect("a draft selected");
    ui.key_logs(
        "backspace enter",
        "⌫ deletes the only draft",
        &format!("deleted draft {draft} for good"),
    )?;
    let empty = ui.log_since("drawer drafts holds 0");
    ui.check("Drafts' drawer holds none", empty)?;
    ui.wait(Duration::from_millis(400));
    ui.shot("drafts-empty");
    ui.key_logs(
        "cmd-z",
        "⌘Z brings it back",
        &format!("undid Deleted the draft of email {draft}"),
    )?;
    let back = ui.log_since("drawer drafts holds 1");
    ui.check("and Drafts' drawer counts it again", back)?;

    ui.step(
        "A message moved into a drawer the page doesn't show has it come up: Writings' drawers \
         sink, the Trash's rises alone, at its place in the inbox's row, takes the envelope in, \
         and goes back down 3 s after, Writings' rising back; undone, it comes up again first",
    );
    let ms = Duration::from_millis;
    ui.key_logs("@", "⇧2: Sent", "showed tab sent")?;
    ui.key("g");
    ui.wait(ms(300));
    let sent = ui.selected().expect("a message selected");
    let home = ui.at("drawer sent").expect("Sent's drawer");
    ui.key_asked(
        "backspace",
        &format!("moving email {sent} to trash"),
        "⌫ moves it to the Trash",
        &format!("moved email {sent} to trash"),
    )?;
    let flew = ui.log_since(&format!("flew email {sent} to trash"));
    ui.check("its envelope flies off", flew)?;
    let came = ui.log_since("drawer trash came up");
    ui.check("the Trash's drawer comes up for it", came)?;
    ui.wait(ms(560));
    let sunk = ui.at("drawer sent").is_some_and(|(_, y)| y > home.1 + 40);
    ui.check("Writings' drawers have sunk out of sight", sunk)?;
    let trash = ui.at("drawer trash");
    ui.check(
        &format!("the Trash's is up, at the end of the row ({trash:?})"),
        trash.is_some_and(|(x, y)| x > home.0 && (y - home.1).abs() < 8),
    )?;
    let others = ui.log_since("drawer archive at ") || ui.log_since("drawer inbox at ");
    ui.check("alone: none of the inbox's others drawn", !others)?;
    ui.wait(ms(160));
    ui.shot("trash-comes-up");
    ui.wait(ms(600));
    let flight = ui.at("drawer trash");
    ui.check("it takes the envelope in", flight.is_some())?;
    ui.log_mark();
    ui.advance(ms(2_500));
    let down = ui.log_since("drawer trash went back down");
    ui.check("it stays up", !down)?;
    ui.advance(ms(700));
    let down = ui.log_since("drawer trash went back down");
    ui.check("3 s after it took the envelope in, it goes back down", down)?;
    ui.wait(ms(600));
    let back = ui.at("drawer sent");
    ui.equals("Writings' drawers back in their place", back, Some(home))?;
    ui.key_logs(
        "cmd-z",
        "⌘Z puts it back",
        &format!("undid Moved to Trash of email {sent}"),
    )?;
    let came = ui.log_since("drawer trash came up");
    ui.check(
        "the Trash's drawer comes up again, to let the envelope out",
        came,
    )?;
    ui.wait(ms(1_800));
    let place = ui.mailbox_of(sent);
    ui.equals("back in Sent", place.as_str(), "sent")?;
    // Its stay over, it's gone.
    ui.advance(ms(3_200));
    ui.wait(ms(600));

    ui.step(
        "A drawer come up is its section's: another tab shown, it's gone at once, that tab's \
         drawers in their place, not rising",
    );
    ui.key("g");
    ui.wait(ms(300));
    let sent = ui.selected().expect("a message selected");
    ui.key_asked(
        "backspace",
        &format!("moving email {sent} to trash"),
        "⌫ moves it to the Trash again",
        &format!("moved email {sent} to trash"),
    )?;
    ui.wait(ms(560));
    let up = ui.log_since("drawer trash came up");
    ui.check("the Trash's drawer is up", up)?;
    ui.key_logs("$", "⇧4: Contacts, as it's up", "showed tab contacts")?;
    let gone = ui.log_since("drawer trash gone");
    ui.check("it's gone at once", gone)?;
    ui.wait(ms(16));
    let approved = ui.at("drawer approved");
    ui.check(
        &format!("Contacts' drawers in their place at once ({approved:?})"),
        approved.is_some_and(|(_, y)| (y - home.1).abs() < 8),
    )?;
    ui.key_logs("#", "⇧3: News", "showed tab news")?;
    let newsletter = ui.selected().expect("a newsletter selected");
    ui.key_asked(
        "backspace",
        &format!("moving email {newsletter} to trash"),
        "⌫ moves a newsletter to the Trash",
        "drawer trash came up",
    )?;
    ui.wait(ms(400));
    ui.key_logs("@", "⇧2: Writings", "showed tab sent")?;
    let gone = ui.log_since("drawer trash gone");
    ui.check("it's gone at once", gone)?;
    ui.wait(ms(16));
    let sent_at = ui.at("drawer sent");
    ui.equals(
        "Writings' drawers in their place at once",
        sent_at,
        Some(home),
    )?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key("g");
    ui.wait(ms(300));
    let first = ui.selected().expect("a message selected");
    ui.key_logs(
        "a",
        "a archives one, its drawer on the page",
        &format!("archived email {first}"),
    )?;
    ui.wait(ms(100));
    ui.key_logs("#", "⇧3: News, as it flies", "showed tab news")?;
    ui.wait(ms(1_400));
    let came = ui.log_since(" came up");
    ui.check(
        "no drawer comes up on the page gone to after it set off",
        !came,
    )?;

    ui.key_logs("@", "⇧2 shows Writings, on Sent", "showed tab sent")?;
    ui.key_logs("#", "⇧3 shows News", "showed tab news")?;
    ui.key_logs(
        "$",
        "⇧4 shows Contacts, the last tab",
        "showed tab contacts",
    )?;
    ui.log_mark();
    ui.key("%");
    let showed = ui.log_since("showed tab");
    ui.check("⇧5 shows nothing", !showed)?;
    ui.key("cmd-1");
    let showed = ui.log_since("showed tab");
    ui.check("nor ⌘1, now", !showed)?;
    ui.key_logs("4", "4 alone is a count", "count 4")?;
    let showed = ui.log_since("showed tab");
    ui.check("not a tab", !showed)?;
    ui.key_logs("!", "⇧1 back to the inbox", "showed tab inbox")?;

    ui.step(
        "Escape goes up to Sort through, the top, from any other list or Contacts' index; on Sort through, nowhere",
    );
    for (keys, from, shown) in [
        ("@", "Writings' Sent", "showed tab sent"),
        ("@ shift-d", "Drafts", "showed tab drafts"),
        ("#", "News", "showed tab news"),
        ("# shift-a", "News's archive", "showed tab news_archive"),
        ("shift-a", "the archive", "showed tab archive"),
        ("shift-d", "Get back to", "showed tab later"),
        ("shift-t", "the Trash", "showed tab trash"),
        ("$", "Contacts' index", "showed tab contacts"),
        ("$ shift-x", "Spammers", "showed drawer spammer"),
    ] {
        ui.key_logs(keys, &format!("on {from}"), shown)?;
        ui.key_logs(
            "escape",
            &format!("from {from}: Sort through"),
            "showed tab inbox",
        )?;
    }
    ui.log_mark();
    ui.key("escape");
    let showed = ui.log_since("showed tab");
    ui.check("on Sort through, Escape goes nowhere", !showed)?;
    ui.key("#");
    ui.key_logs("enter", "a newsletter, opened", "opened email")?;
    ui.key_logs("escape", "Escape: its list, News", "showed list")?;
    let showed = ui.log_since("showed tab");
    ui.check("not Sort through yet", !showed)?;
    ui.key_logs("escape", "Escape again: Sort through", "showed tab inbox")
}

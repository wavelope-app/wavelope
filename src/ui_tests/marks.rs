//! Vim's combos in a list (`marks.rs`): a count before j, k, g and G goes that far, and before a
//! key that does something to a message (`4a`) does it to as many rows from the cursor down; `v`
//! marks rows as the cursor moves (the mouse with a click alone, ⇧ taking those between too), `v`
//! again keeps them for another stretch, `⇧V` unmarks the row
//! the cursor's on (marking, it stops there), Escape unmarks them all; a key then does it to every
//! row marked, and ⌘Z undoes all of it at once, their envelopes gathering into the one that flies
//! and splitting from it as it comes back, and ⇧⌘Z does it again; a question asked once for all of them (Escape
//! keeping them marked), two of one sender's going the same way; refused for all, they stay
//! marked. In the Contacts tab too, and in a search's results. The tabs are on ⇧1…⇧4.

use std::time::Duration;

use super::{Checked, Ui};
use crate::text_field;

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step("A count before j, k, g and G goes that far");
    // The inbox's first rows, top down.
    let mut rows = vec![ui.selected().expect("the first row selected")];
    for _ in 0..6 {
        ui.key("j");
        rows.push(ui.selected().expect("a row selected"));
    }
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: the first row", selected, Some(rows[0]))?;
    ui.key_logs("3", "3 waits for its key", "count 3")?;
    ui.wait(ms(100));
    ui.shot("count");
    ui.key("j");
    let selected = ui.selected();
    ui.equals("3j: three rows down", selected, Some(rows[3]))?;
    ui.key("2 k");
    let selected = ui.selected();
    ui.equals("2k: two up", selected, Some(rows[1]))?;
    ui.key("5 shift-g");
    let selected = ui.selected();
    ui.equals("5G: the fifth row", selected, Some(rows[4]))?;
    ui.key("1 g");
    let selected = ui.selected();
    ui.equals("1g: the first", selected, Some(rows[0]))?;
    ui.key_logs("4 escape", "Escape: never mind", "count ended")?;
    ui.key("j");
    let selected = ui.selected();
    ui.equals("j goes one row again", selected, Some(rows[1]))?;

    ui.step("4a archives the row the cursor's on and the three under it; ⌘Z puts them all back");
    ui.key("g");
    ui.log_mark();
    ui.key("4 a");
    for (index, &id) in rows[..4].iter().enumerate() {
        let archived = ui.log_since(&format!("archived email {id}"));
        ui.check(&format!("row {} archived", index + 1), archived)?;
        let mailbox = ui.mailbox_of(id);
        ui.equals("in the archive", mailbox.as_str(), "archive")?;
    }
    let mailbox = ui.mailbox_of(rows[4]);
    ui.equals("the fifth isn't", mailbox.as_str(), "inbox")?;
    ui.wait(ms(1500));
    let selected = ui.selected();
    ui.equals("the cursor on the row under them", selected, Some(rows[4]))?;
    ui.shot("count-archived");
    ui.log_mark();
    ui.key("cmd-z");
    for &id in &rows[..4] {
        let undone = ui.log_since(&format!("undid Archived of email {id}"));
        ui.check(&format!("⌘Z puts back email {id}"), undone)?;
        let mailbox = ui.mailbox_of(id);
        ui.equals("in the inbox again", mailbox.as_str(), "inbox")?;
    }
    let selected = ui.selected();
    ui.equals("the first of them selected", selected, Some(rows[0]))?;
    ui.wait(ms(1500));

    ui.step("v marks rows as the cursor goes; v again keeps them, for another stretch");
    ui.key("g");
    let marked = |ids: &[i64]| {
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        format!("marked emails: {}", ids.join(", "))
    };
    ui.key_logs(
        "v",
        "v marks from the row the cursor's on",
        &format!("marking from email {}", rows[0]),
    )?;
    let first = ui.log_has(&marked(&rows[..1]));
    ui.check("that row marked", first)?;
    ui.key_logs("j j", "j j: the rows it passes", &marked(&rows[..3]))?;
    ui.key_logs("k", "k: back, one less", &marked(&rows[..2]))?;
    ui.key_logs("j", "j", &marked(&rows[..3]))?;
    ui.wait(ms(100));
    ui.shot("marking");
    ui.key_logs("v", "v again stops", "stopped marking")?;
    ui.log_mark();
    ui.key("j j");
    let changed = ui.log_since("marked emails:");
    ui.check("the cursor goes on, the marks staying", !changed)?;
    ui.key_logs(
        "v j",
        "another stretch, from there",
        &marked(&[rows[0], rows[1], rows[2], rows[4], rows[5]]),
    )?;
    ui.key("v");
    ui.wait(ms(100));
    ui.shot("marked");

    ui.step("⇧V unmarks the row the cursor's on; marking, it stops there");
    ui.key_logs(
        "shift-v",
        "⇧V: the row the cursor's on",
        &format!("unmarked email {}", rows[5]),
    )?;
    let left = ui.log_has(&marked(&[rows[0], rows[1], rows[2], rows[4]]));
    ui.check("the others still marked", left)?;
    ui.key("k k k");
    ui.key_logs(
        "shift-v",
        "⇧V on one in the middle of a stretch",
        &marked(&[rows[0], rows[1], rows[4]]),
    )?;
    ui.key("j");
    ui.log_mark();
    ui.key("shift-v");
    ui.wait(ms(100));
    let nothing = !ui.log_since("unmarked email") && !ui.log_since("marked emails:");
    ui.check("on a row not marked, nothing", nothing)?;
    ui.key_logs(
        "v j j",
        "marking from it, two down",
        &marked(&[rows[0], rows[1], rows[3], rows[4], rows[5]]),
    )?;
    ui.key_logs(
        "shift-v",
        "⇧V while marking: that row unmarked",
        &marked(&[rows[0], rows[1], rows[3], rows[4]]),
    )?;
    ui.log_mark();
    ui.key("j");
    ui.wait(ms(100));
    let stopped = !ui.log_since("marked emails:");
    ui.check("marking stopped there: j marks nothing", stopped)?;
    ui.shot("unmarked");
    ui.key_logs("escape", "Escape unmarks them all", "marked emails: none")?;
    let mailbox = ui.mailbox_of(rows[0]);
    ui.equals("and does nothing else", mailbox.as_str(), "inbox")?;

    ui.step(
        "Marking, the mouse moving selects nothing; a click marks its row, ⇧ those up to it too",
    );
    ui.key("g");
    let mut places = Vec::new();
    for &id in &rows[..5] {
        let place = ui.at(&format!("email {id} in the list"));
        places.push(place.expect("the row drawn"));
        ui.key("j");
    }
    ui.key("g v");
    ui.log_mark();
    ui.mouse_to(places[3]);
    ui.mouse_to((places[2].0 + 20, places[2].1));
    let still = !ui.log_since("selected email") && !ui.log_since("marked emails:");
    ui.check(
        "the mouse over other rows: nothing selected or marked",
        still,
    )?;
    ui.click(places[2]);
    let clicked = ui.log_since(&marked(&[rows[0], rows[2]]));
    ui.check("a click on the third marks it, not the second", clicked)?;
    let opened = ui.log_since("opened email");
    ui.check("and doesn't open it", !opened)?;
    ui.wait(ms(100));
    ui.shot("clicked");
    ui.shift_click(places[4]);
    let through = ui.log_since(&marked(&[rows[0], rows[2], rows[3], rows[4]]));
    ui.check("⇧click on the fifth: the fourth too", through)?;
    ui.key_logs(
        "j",
        "j goes on marking from there",
        &marked(&[rows[0], rows[2], rows[3], rows[4], rows[5]]),
    )?;
    ui.key("k");
    ui.shift_click(places[1]);
    let up = ui.log_since(&marked(&rows[..5]));
    ui.check("⇧click up, on the second: all five", up)?;
    ui.wait(ms(100));
    ui.shot("shift-clicked");
    ui.click(places[2]);
    let unmarked = ui.log_since(&marked(&[rows[0], rows[1], rows[3], rows[4]]));
    ui.check("a click on the third, marked, unmarks it", unmarked)?;
    let opened = ui.log_since("opened email") || ui.log_since("stopped marking");
    ui.check("not opening it, marking still on", !opened)?;
    ui.wait(ms(100));
    ui.shot("click-unmarked");
    ui.log_mark();
    ui.click(places[2]);
    let again = ui.log_since(&marked(&rows[..5]));
    ui.check("clicked again, it's marked", again)?;
    ui.key_logs("v", "v again stops", "stopped marking")?;
    ui.log_mark();
    ui.mouse_to((places[3].0 + 30, places[3].1));
    let selected = ui.log_since(&format!("selected email {}", rows[3]));
    ui.check("the mouse selects as it moves again", selected)?;
    let same = !ui.log_since("marked emails:");
    ui.check("the marks staying", same)?;
    ui.key_logs("escape", "Escape unmarks them all", "marked emails: none")?;
    ui.log_mark();
    ui.click(places[3]);
    let opened = ui.log_since(&format!("opened email {}", rows[3]));
    ui.check("a click opens a thread again", opened)?;
    ui.key("escape");
    ui.log_mark();
    ui.shift_click(places[1]);
    let started = ui.log_since(&format!("marking from email {}", rows[1]));
    ui.check("not marking, ⇧click starts it", started)?;
    let one = ui.log_has(&marked(&rows[1..2])) && !ui.log_since("opened email");
    ui.check("with that row alone marked, not opened", one)?;
    ui.shift_click(places[3]);
    let through = ui.log_since(&marked(&rows[1..4]));
    ui.check("⇧click again, on the fourth: those up to it", through)?;
    ui.key_logs("escape", "Escape unmarks them all", "marked emails: none")?;
    ui.mouse_to((5, 300));

    ui.step("A key does it to every row marked; ⌘Z undoes it all at once");
    ui.key("g v j v j j v v");
    let picked = [rows[0], rows[1], rows[3]];
    let marks = ui.log_has(&marked(&picked));
    ui.check("rows 1, 2 and 4 marked", marks)?;
    ui.log_mark();
    ui.key("a");
    for &id in &picked {
        let archived = ui.log_since(&format!("archived email {id}"));
        ui.check(&format!("email {id} archived"), archived)?;
    }
    let mailbox = ui.mailbox_of(rows[2]);
    ui.equals("the third, not marked, stays", mailbox.as_str(), "inbox")?;
    let none = ui.log_since("marked emails: none");
    ui.check("done, none marked", none)?;
    ui.wait(ms(1500));
    ui.shot("marked-archived");
    ui.log_mark();
    ui.key("cmd-z");
    for &id in &picked {
        let mailbox = ui.mailbox_of(id);
        ui.equals("⌘Z: back in the inbox", mailbox.as_str(), "inbox")?;
    }
    let once = (ui.lines_since().iter())
        .filter(|line| line.starts_with("undid Archived of email"))
        .count();
    ui.equals("all three with one ⌘Z", once, 3)?;
    ui.wait(ms(1500));

    ui.step(
        "Rows marked and deleted fold into envelopes that gather into one, which flies to the \
         Trash; ⌘Z has it come back out, split into theirs, and each unfold in its place",
    );
    // Where each row is, from the top: the cursor's (the last marked) and the two others.
    ui.key("g");
    ui.wait(ms(300));
    let row = |id: i64| format!("email {id} in the list");
    let homes: Vec<_> = picked.iter().map(|&id| ui.at(&row(id))).collect();
    let apart = |ui: &Ui, n: usize| ui.apart("envelope flying", &format!("envelope {n} flying"));
    ui.key("v j v j j v v");
    ui.key("backspace");
    ui.log_mark();
    ui.key("enter");
    for &id in &picked {
        let mailbox = ui.mailbox_of(id);
        ui.equals("deleted", mailbox.as_str(), "trash")?;
    }
    ui.wait(ms(200));
    ui.shot("deleting-folding");
    ui.wait(ms(200));
    ui.shot("deleting-gathering");
    ui.wait(ms(200));
    ui.shot("deleting-one");
    ui.wait(ms(900));
    for n in [2, 3] {
        let gathered = apart(ui, n);
        let closer = gathered.first() > gathered.last() && gathered.len() >= 4;
        ui.check(
            &format!("envelope {n} gathers into the one flying: {gathered:?} apart"),
            closer,
        )?;
    }
    ui.log_mark();
    ui.key("cmd-z");
    for shot in ["one", "splitting", "unfolding"] {
        ui.wait(ms(200));
        ui.shot(&format!("undeleting-{shot}"));
    }
    ui.wait(ms(800));
    for n in [2, 3] {
        let split = apart(ui, n);
        let farther = split.first() < split.last() && split.len() >= 4;
        ui.check(
            &format!("⌘Z: envelope {n} splits from the one that's back: {split:?} apart"),
            farther,
        )?;
    }
    ui.wait(ms(500));
    let back: Vec<_> = picked.iter().map(|&id| ui.at(&row(id))).collect();
    ui.equals("each row where it was", back, homes.clone())?;

    ui.step("⇧⌘Z deletes them again, unasked, as they went; ⌘Z brings them back; over and over");
    for round in 1..=3 {
        let redo = ui.enabled(&text_field::Redo);
        ui.check("Edit → Redo is enabled", redo)?;
        ui.log_mark();
        ui.key("cmd-shift-z");
        for &id in &picked {
            let redone = ui.log_since(&format!("redid Moved to Trash of email {id}"));
            ui.check(&format!("⇧⌘Z deletes email {id} again, {round}"), redone)?;
            let mailbox = ui.mailbox_of(id);
            ui.equals("in the Trash", mailbox.as_str(), "trash")?;
        }
        let asked = ui.log_since("asked about");
        ui.check("without asking", !asked)?;
        ui.wait(ms(400));
        if round == 1 {
            ui.shot("redeleting-gathering");
        }
        ui.wait(ms(1000));
        for n in [2, 3] {
            let gathered = apart(ui, n);
            let closer = gathered.first() > gathered.last() && gathered.len() >= 4;
            ui.check(&format!("envelope {n} gathers into the one flying"), closer)?;
        }
        let redo = ui.enabled(&text_field::Redo);
        ui.check("nothing more to redo", !redo)?;
        ui.key("cmd-z");
        ui.wait(ms(1500));
        let back: Vec<_> = picked.iter().map(|&id| ui.at(&row(id))).collect();
        ui.equals("⌘Z: each row where it was", back, homes.clone())?;
    }

    ui.step("⌘Z while they're still folding: each row is there once, where it was");
    ui.key("g v j v j j v v backspace enter");
    ui.wait(ms(150));
    ui.key("cmd-z");
    ui.wait(ms(200));
    ui.shot("undone-early");
    ui.wait(ms(1500));
    let back: Vec<_> = picked.iter().map(|&id| ui.at(&row(id))).collect();
    ui.equals("each row where it was", back, homes)?;

    ui.step("v on one row, then a: only that row leaves, the one under it rising into its room");
    ui.key("g j");
    let what = format!("email {} in the list", rows[1]);
    let (_, below) = ui.at(&what).expect("the second row drawn");
    ui.key("k v v");
    let one = ui.log_has(&marked(&rows[..1]));
    ui.check("the first row alone marked", one)?;
    ui.log_mark();
    ui.key("a");
    ui.wait(ms(1000));
    let archived = (ui.lines_since().iter())
        .filter(|line| line.starts_with("archived email"))
        .count();
    ui.equals("one archived", archived, 1)?;
    let ys: Vec<i32> = ui.positions_since(&what).iter().map(|&(_, y)| y).collect();
    let never_lower = ys.iter().all(|&y| y <= below + 1);
    if !never_lower {
        println!("    drawn at {ys:?}, its row at {below}");
    }
    ui.check(
        "the row under it never lower than its own place: one row's room closing, not two",
        never_lower,
    )?;
    let rose = ui.rose(&what);
    ui.check("it rose into the first row's place", rose)?;
    ui.key("cmd-z");
    let mailbox = ui.mailbox_of(rows[0]);
    ui.equals("⌘Z: back in the inbox", mailbox.as_str(), "inbox")?;
    ui.wait(ms(1500));

    ui.step("m on rows marked leaves them alike: all read, then all unread");
    // Whether all of a row's thread is read.
    let read = |ui: &Ui, id: i64| {
        let unread = ui.sql(&format!(
            "select count(*) from emails where seen = 0
               and thread_id = (select thread_id from emails where id = {id})"
        ));
        unread == "0"
    };
    ui.key("g v j j v m");
    let all: Vec<bool> = rows[..3].iter().map(|&id| read(ui, id)).collect();
    ui.equals("m: all three read", all, vec![true; 3])?;
    ui.key("g v j j v m");
    let all: Vec<bool> = rows[..3].iter().map(|&id| read(ui, id)).collect();
    ui.equals("m again: all three unread", all, vec![false; 3])?;
    ui.key("cmd-z cmd-z");

    ui.step("A question once for all the rows marked: x on Jana's and Sarah's (approved)");
    ui.wait(ms(1500));
    ui.key("g j v j v");
    let marks = ui.log_has(&marked(&rows[1..3]));
    ui.check("rows 2 and 3 marked", marks)?;
    ui.key_logs("x", "x asks once", "asked about moving 2 emails to spam")?;
    ui.wait(ms(300));
    ui.shot("asked-for-all");
    ui.key_logs("escape", "Escape: no", "cancelled moving 2 emails to spam")?;
    let mailbox = ui.mailbox_of(rows[1]);
    ui.equals("nothing moved", mailbox.as_str(), "inbox")?;
    let kept = !ui.log_since("marked emails: none");
    ui.check("still marked", kept)?;
    ui.log_mark();
    ui.key("x enter");
    for &id in &rows[1..3] {
        let mailbox = ui.mailbox_of(id);
        ui.equals("Return: to Spam", mailbox.as_str(), "junk")?;
    }
    ui.wait(ms(1500));
    ui.key("cmd-z");
    for &id in &rows[1..3] {
        let mailbox = ui.mailbox_of(id);
        ui.equals("⌘Z: both back", mailbox.as_str(), "inbox")?;
    }
    ui.wait(ms(1500));

    ui.step("⇧N on two of one sender's: both to News, not there and back; ⌘Z puts both back");
    let issues = [
        ui.deliver("weekly@paper.example", "Issue 1"),
        ui.deliver("weekly@paper.example", "Issue 2"),
    ];
    ui.key("g v j v");
    let marks = ui.log_has(&marked(&[issues[1], issues[0]]));
    ui.check("both marked", marks)?;
    ui.log_mark();
    ui.key("shift-n");
    let asked = ui.log_since("asked about moving the senders of 2 emails to news");
    ui.check("⇧N asks once", asked)?;
    ui.key("enter");
    for id in issues {
        let mailbox = ui.mailbox_of(id);
        ui.equals("Return: in News", mailbox.as_str(), "news")?;
    }
    let refused = ui.log_since("refused news of email");
    ui.check(
        "the second, gone along with the first, isn't refused",
        !refused,
    )?;
    let none = ui.log_since("marked emails: none");
    ui.check("nor marked still", none)?;
    ui.wait(ms(1500));
    ui.key("cmd-z");
    for id in issues {
        let mailbox = ui.mailbox_of(id);
        ui.equals("⌘Z: both back", mailbox.as_str(), "inbox")?;
    }
    ui.wait(ms(1500));

    ui.step("Refused for all of them (a in the archive), the rows stay marked, v still on");
    ui.key_logs("shift-a", "⇧A: the archive", "showed tab archive")?;
    let mut archived = vec![ui.selected().expect("its first row selected")];
    for _ in 0..2 {
        ui.key("j");
        archived.push(ui.selected().expect("a row selected"));
    }
    ui.key("g v j");
    let two = ui.log_has(&marked(&archived[..2]));
    ui.check("two marked", two)?;
    ui.log_mark();
    ui.key("a");
    for &id in &archived[..2] {
        let refused = ui.log_since(&format!("refused archive of email {id}"));
        ui.check(&format!("a refused for email {id}"), refused)?;
        let shook = ui.log_since(&format!("shook email {id}"));
        ui.check("it shakes", shook)?;
    }
    let kept = !ui.log_since("marked emails:");
    ui.check("both still marked", kept)?;
    ui.wait(ms(100));
    ui.shot("refused-still-marked");
    ui.key_logs("j", "j: still marking", &marked(&archived))?;
    ui.key_logs("escape", "Escape unmarks them", "marked emails: none")?;

    ui.step("Contacts: v marks cards too, and a count goes as far");
    ui.key_logs("$", "⇧4 shows the contacts", "showed tab contacts")?;
    let contact = |ui: &Ui| {
        (ui.lines_since().iter().rev())
            .find_map(|line| line.strip_prefix("selected contact ")?.parse::<i64>().ok())
    };
    ui.key("g");
    ui.log_mark();
    ui.key("j j j");
    let third = contact(ui);
    ui.key("g");
    ui.log_mark();
    ui.key("3 j");
    let selected = contact(ui);
    ui.equals("3j: three cards down", selected, third)?;
    ui.log_mark();
    ui.key("v j j");
    let three = (ui.lines_since().iter().rev())
        .find_map(|line| line.strip_prefix("marked contacts: "))
        .is_some_and(|ids| ids.split(", ").count() == 3);
    ui.check("v j j marks three", three)?;
    ui.wait(ms(100));
    ui.shot("contacts-marked");
    ui.log_mark();
    ui.key("shift-v");
    let unmarked = ui.log_since("unmarked contact ");
    let two = (ui.lines_since().iter().rev())
        .find_map(|line| line.strip_prefix("marked contacts: "))
        .is_some_and(|ids| ids.split(", ").count() == 2);
    ui.check(
        "⇧V unmarks the card the cursor's on, two left",
        unmarked && two,
    )?;
    ui.key_logs("escape", "Escape unmarks them", "marked contacts: none")?;
    ui.key("g");
    let mut cards = Vec::new();
    for _ in 0..4 {
        ui.log_mark();
        ui.key("j");
        let id = contact(ui).expect("a contact selected");
        let place = ui.at(&format!("contact {id} in the list"));
        cards.push((id, place.expect("its card drawn")));
    }
    ui.key("k k k v");
    ui.log_mark();
    ui.mouse_to(cards[2].1);
    let still = !ui.log_since("selected contact") && !ui.log_since("marked contacts:");
    ui.check("the mouse over another card, marking: nothing", still)?;
    ui.click(cards[1].1);
    let ids = |cards: &[(i64, (i32, i32))]| {
        let ids: Vec<String> = cards.iter().map(|(id, _)| id.to_string()).collect();
        format!("marked contacts: {}", ids.join(", "))
    };
    let clicked = ui.log_since(&ids(&cards[..2]));
    ui.check("a click marks a card", clicked)?;
    ui.click(cards[1].1);
    let unmarked = ui.lines_since().contains(&ids(&cards[..1]));
    ui.check("again, unmarks it", unmarked)?;
    ui.click(cards[1].1);
    ui.shift_click(cards[3].1);
    let through = ui.log_since(&ids(&cards));
    ui.check("⇧click, those up to it", through)?;
    let opened = ui.log_since("showed contact ");
    ui.check("none opened", !opened)?;
    ui.key_logs("escape", "Escape unmarks them", "marked contacts: none")?;
    ui.log_mark();
    ui.shift_click(cards[2].1);
    let started = ui.log_since(&format!("marking from contact {}", cards[2].0));
    let one = ui.log_since(&ids(&cards[2..3])) && !ui.log_since("showed contact ");
    ui.check(
        "not marking, ⇧click on a card starts it there",
        started && one,
    )?;
    ui.key_logs("escape", "Escape unmarks it", "marked contacts: none")?;

    ui.step("In a search's results");
    ui.key_logs("!", "⇧1: the inbox", "showed tab inbox")?;
    ui.key_logs("/", "/ searches", "showed search")?;
    ui.type_text("redesign");
    ui.key("down");
    let found = ui.selected().expect("a result selected");
    ui.key_logs(
        "v",
        "v marks there too",
        &format!("marking from email {found}"),
    )?;
    ui.key_logs("escape", "Escape unmarks", "marked emails: none")?;

    ui.step("The shortcuts say so");
    ui.key("escape cmd-/");
    ui.wait(ms(400));
    ui.shot("shortcuts");
    Ok(())
}

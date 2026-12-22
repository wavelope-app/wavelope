//! Moving contacts on Contacts' index: `q` to Approved, `s` to New senders, `e` to Blocked (once
//! asked: Escape first, then Return), their mail with them; where they are already, nothing. The
//! card folds onto its picture, which flies to the group's drawer, and the card under it rises
//! into its room, selected. ⌘Z flies the picture back, the card unfolding out of it. Cards marked
//! with `v` (or a count's) move together, their pictures gathering into the one that flies, and
//! splitting from it undone. In a search's results the card stays
//! where it is, and unfolds again (back, it fades out first).

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let id_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    let emma = id_of(ui, "emma@talenthub.io");
    let recruiter = ui.id_of("5 Rust roles that match your profile");
    let flags = |ui: &Ui, id: &str| -> String {
        ui.sql(&format!(
            "select approved || ',' || blocked from contacts where id = {id}"
        ))
    };
    let count = |ui: &Ui, flags: &str| -> String {
        ui.sql(&format!("select count(*) from contacts where {flags}"))
    };
    let new_senders = |ui: &Ui| count(ui, "not approved and not blocked and not spam");
    // From the top of the index (g), down with j to `id`'s card. The log marked as the index
    // showed, which selected its first: `g` there logs nothing.
    let go_to = |ui: &mut Ui, id: &str| -> Checked {
        let selected = |ui: &Ui| {
            (ui.lines_since().into_iter().rev())
                .find_map(|line| line.strip_prefix("selected contact ").map(str::to_string))
        };
        ui.key("g");
        for _ in 0..20 {
            if selected(ui).as_deref() == Some(id) {
                break;
            }
            ui.key("j");
        }
        let there = selected(ui).as_deref() == Some(id);
        ui.check(&format!("j down to contact {id}"), there)
    };
    // The picture flew, frame by frame, into `drawer`'s drawer.
    let flew_into = |ui: &mut Ui, id: &str, drawer: &str| -> Checked {
        let flying = format!("picture of contact {id} flying");
        let on_its_way = ui.on_its_way(&flying);
        ui.check("their picture drawn on its way, frame by frame", on_its_way)?;
        let (end, into) = (ui.at_since(&flying), ui.at(&format!("drawer {drawer}")));
        let near = end
            .zip(into)
            .is_some_and(|(end, into)| (end.0 - into.0).abs() < 30 && (end.1 - into.1).abs() < 30);
        ui.check(&format!("into {drawer}' drawer ({end:?}, {into:?})"), near)
    };

    ui.step(
        "On New senders' index, q approves the one selected: their card folds onto their \
         picture, which flies to Approved's drawer, and the card under it rises into its room",
    );
    ui.key_logs("$", "⇧4: Contacts", "showed tab contacts")?;
    ui.key_logs("shift-s", "⇧S: New senders", "showed drawer new senders")?;
    go_to(ui, &emma)?;
    ui.wait(ms(300));
    let before = new_senders(ui);
    ui.log_mark();
    ui.key("q");
    let moved = ui.log_since(&format!("moved contact {emma} to drawer approved"));
    ui.check("q moves her to Approved", moved)?;
    let flew = ui.log_since(&format!("flew contact {emma} to approved"));
    ui.check("her picture flies there", flew)?;
    let now = flags(ui, &emma);
    ui.equals("approved", now.as_str(), "1,0")?;
    let next = (ui.lines_since().into_iter().rev())
        .find_map(|line| line.strip_prefix("selected contact ").map(str::to_string))
        .expect("the card under hers selected");
    ui.check("the card under hers selected", next != emma)?;
    ui.wait(ms(150));
    ui.shot("folding");
    ui.wait(ms(450));
    ui.shot("picture-flying");
    ui.wait(ms(750));
    flew_into(ui, &emma, "approved")?;
    let rose = ui.rose(&format!("contact {next} in the list"));
    ui.check("the card under hers rose into its room", rose)?;
    let left = format!("loaded {} contacts in new senders", new_senders(ui));
    let gone = ui.log_since(&left) && new_senders(ui) != before;
    ui.check(&format!("gone from the index: {left}"), gone)?;
    // Me in Approved, but not counted there.
    let approved = count(ui, "approved and not me");
    let counted = ui.log_since(&format!("drawer approved holds {approved}"));
    ui.check("Approved's drawer counts her", counted)?;
    ui.shot("approved");

    ui.step("⌘Z flies her picture back: her card's room opens, and it unfolds out of it, selected");
    ui.log_mark();
    ui.key_logs(
        "cmd-z",
        "⌘Z undoes it",
        &format!("undid moving contact {emma} to drawer approved"),
    )?;
    let back = ui.log_since(&format!("flew contact {emma} back from approved"));
    ui.check("her picture flies back", back)?;
    let selected = ui.log_since(&format!("selected contact {emma}"));
    ui.check("her card selected", selected)?;
    let now = flags(ui, &emma);
    ui.equals("a new sender again", now.as_str(), "0,0")?;
    ui.wait(ms(300));
    ui.shot("picture-back");
    ui.wait(ms(900));
    let on_its_way = ui.on_its_way(&format!("picture of contact {emma} flying"));
    ui.check("drawn on its way back", on_its_way)?;
    let landed = ui.log_since(&format!("gold dot on contact {emma}"));
    ui.check("her card there again, the gold dot on it", landed)?;
    ui.shot("back");

    ui.step(
        "s where she is already does nothing; e asks first, Escape leaves her, Return blocks her",
    );
    ui.log_mark();
    ui.key_logs(
        "s",
        "s: a new sender already",
        &format!("refused moving contact {emma} to drawer new senders"),
    )?;
    let flew = ui.log_since("flew contact");
    ui.check("nothing flies", !flew)?;
    ui.key_logs(
        "e",
        "e asks first",
        &format!("asked about blocking contact {emma}"),
    )?;
    ui.wait(ms(200));
    ui.shot("block-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled blocking contact {emma}"),
    )?;
    let now = flags(ui, &emma);
    ui.equals("not blocked", now.as_str(), "0,0")?;
    ui.key("e");
    ui.log_mark();
    ui.key_logs(
        "enter",
        "Return blocks her",
        &format!("moved contact {emma} to drawer blocked senders"),
    )?;
    let flew = ui.log_since(&format!("flew contact {emma} to blocked senders"));
    ui.check("her picture flies to Blocked", flew)?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("her mail to Blocked", place.as_str(), "blocked")?;
    ui.wait(ms(1300));
    flew_into(ui, &emma, "blocked senders")?;

    ui.step(
        "On Blocked's index, q approves her (her mail back in the inbox), ⌘Z blocks her again, \
         and s lets her in as a new sender",
    );
    ui.key_logs("shift-d", "⇧D: Blocked", "showed drawer blocked senders")?;
    go_to(ui, &emma)?;
    ui.key_logs(
        "q",
        "q: Approved",
        &format!("moved contact {emma} to drawer approved"),
    )?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("her mail back in the inbox", place.as_str(), "inbox")?;
    ui.wait(ms(1300));
    ui.key_logs(
        "cmd-z",
        "⌘Z: blocked again",
        &format!("undid moving contact {emma} to drawer approved"),
    )?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("her mail in Blocked again", place.as_str(), "blocked")?;
    ui.wait(ms(1300));
    ui.key_logs(
        "s",
        "s: New senders",
        &format!("moved contact {emma} to drawer new senders"),
    )?;
    let now = flags(ui, &emma);
    ui.equals("a new sender", now.as_str(), "0,0")?;
    let place = ui.mailbox_of(recruiter);
    ui.equals("her mail in the inbox", place.as_str(), "inbox")?;
    ui.wait(ms(1300));

    ui.step(
        "Marked with v on Approved, two move together to New senders, their pictures gathering \
         into the cursor's, which flies; one ⌘Z brings it back, split into both",
    );
    ui.key_logs("shift-a", "⇧A: Approved", "showed drawer approved")?;
    // Past me, the first.
    ui.key("g j");
    ui.wait(ms(300));
    ui.log_mark();
    ui.key("v j");
    let marked = (ui.lines_since().into_iter().rev())
        .find_map(|line| line.strip_prefix("marked contacts: ").map(str::to_string))
        .expect("two marked");
    let pair: Vec<String> = marked.split(", ").map(str::to_string).collect();
    ui.equals("two marked", pair.len(), 2)?;
    let (first, second) = (&pair[0], &pair[1]);
    let approved = count(ui, "approved");
    ui.log_mark();
    ui.key("s");
    for id in [first, second] {
        let moved = ui.log_since(&format!("moved contact {id} to drawer new senders"));
        ui.check(&format!("contact {id} moved"), moved)?;
    }
    let flew = ui.log_since(&format!("flew contact {second} to new senders"));
    ui.check("the cursor's picture flies", flew)?;
    let unmarked = ui.log_since("marked contacts: none");
    ui.check("none marked after", unmarked)?;
    ui.wait(ms(150));
    ui.shot("two-folding");
    ui.wait(ms(200));
    ui.shot("two-gathering");
    ui.wait(ms(1000));
    let flying = |id: &str| format!("picture of contact {id} flying");
    let gathered = ui.apart(&flying(second), &flying(first));
    let closer = gathered.first() > gathered.last() && gathered.len() >= 4;
    ui.check(
        &format!("the other's gathers into it: {gathered:?} apart"),
        closer,
    )?;
    let fewer = count(ui, "approved").parse::<i32>().unwrap();
    ui.equals(
        "two fewer approved",
        fewer,
        approved.parse::<i32>().unwrap() - 2,
    )?;
    ui.log_mark();
    ui.key("cmd-z");
    for id in [first, second] {
        let undone = ui.log_since(&format!("undid moving contact {id} to drawer new senders"));
        ui.check(&format!("contact {id} back"), undone)?;
    }
    let back = ui.log_since(&format!("flew contact {first} back from new senders"));
    ui.check("one picture flies back", back)?;
    let now = count(ui, "approved");
    ui.equals("both approved again", now, approved.clone())?;
    for shot in ["one", "splitting", "unfolding"] {
        ui.wait(ms(200));
        ui.shot(&format!("two-back-{shot}"));
    }
    ui.wait(ms(700));
    let split = ui.apart(&flying(first), &flying(second));
    let farther = split.first() < split.last() && split.len() >= 4;
    ui.check(
        &format!("the other's splits from it: {split:?} apart"),
        farther,
    )?;
    ui.shot("two-back");
    ui.log_mark();
    ui.key("cmd-shift-z");
    for id in [first, second] {
        let redone = ui.log_since(&format!("redid moving contact {id} to drawer new senders"));
        ui.check(&format!("⇧⌘Z: contact {id} moved again"), redone)?;
    }
    let flew = ui.log_since(&format!("flew contact {first} to new senders"));
    ui.check("the selected one's picture flies", flew)?;
    ui.wait(ms(1400));
    let gathered = ui.apart(&flying(first), &flying(second));
    let closer = gathered.first() > gathered.last() && gathered.len() >= 4;
    ui.check("the other's gathers into it", closer)?;
    ui.key("cmd-z");
    let now = count(ui, "approved");
    ui.equals("⌘Z: both approved again", now, approved)?;
    ui.wait(ms(1300));

    ui.step("A count moves as many from the selected one down: 2s");
    ui.key("g j");
    ui.log_mark();
    ui.key("2 s");
    let moved = (ui.lines_since().iter())
        .filter(|line| line.starts_with("moved contact ") && line.ends_with("new senders"))
        .count();
    ui.equals("two moved", moved, 2)?;
    ui.wait(ms(1300));
    ui.key_logs("cmd-z", "⌘Z brings them back", "undid moving contact")?;
    ui.wait(ms(1300));

    ui.step(
        "In a search's results, her card stays where it is: q approves her, it folds, her \
         picture flies to Approved's drawer, and it unfolds again, no longer a new sender; ⌘Z \
         flies it back",
    );
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("talenthub");
    let found = ui.log_since("loaded 1 contacts for search \"talenthub\"");
    ui.check("she's found", found)?;
    ui.key("enter");
    ui.wait(ms(100));
    ui.log_mark();
    ui.key_logs(
        "q",
        "q: Approved",
        &format!("moved contact {emma} to drawer approved"),
    )?;
    let still = ui.log_since("loaded 1 contacts for search \"talenthub\"");
    ui.check("still found", still)?;
    ui.wait(ms(600));
    ui.shot("search-picture-flying");
    ui.wait(ms(750));
    flew_into(ui, &emma, "approved")?;
    ui.shot("search-approved");
    ui.key_logs(
        "cmd-z",
        "⌘Z: a new sender again",
        &format!("undid moving contact {emma} to drawer approved"),
    )?;
    let back = ui.log_since(&format!("flew contact {emma} back from approved"));
    ui.check("her picture flies back", back)?;
    let now = flags(ui, &emma);
    ui.equals("a new sender again", now.as_str(), "0,0")?;
    ui.wait(ms(60));
    ui.shot("search-fading");
    ui.wait(ms(1300));

    ui.step(
        "Every new sender approved (`9q` from the first), New senders' drawer has a check in \
         place of its count, white as an empty Sort through; ⌘Z fills it again, yellow",
    );
    ui.key("escape");
    ui.key_logs("shift-s", "⇧S: New senders", "showed drawer new senders")?;
    let before = new_senders(ui);
    ui.key("g 9 q");
    ui.wait(ms(1300));
    let left = new_senders(ui);
    ui.equals("none left", left.as_str(), "0")?;
    let empty = ui.log_since("drawer new senders holds 0");
    ui.check("its drawer says so", empty)?;
    ui.shot("new-senders-empty");
    ui.key("cmd-z");
    ui.wait(ms(1300));
    let again = new_senders(ui);
    ui.equals(
        "all of them new senders again",
        again.as_str(),
        before.as_str(),
    )?;
    let full = ui.log_since(&format!("drawer new senders holds {before}"));
    ui.check("its drawer says how many", full)?;
    ui.shot("new-senders-yellow");
    Ok(())
}

//! Who a message went to, at the top of its sheet (`memo.rs`): a group message names everyone,
//! me first as "you", after a column as wide as "Bcc", a name showing its contact's card as
//! the mouse rests on it ("you", mine, and a click on it my page); a Reply-To, its names and the others' lined up after "Reply to",
//! a row over them, at the same domain as the sender or at another (the lookalike's invoice, in
//! Spam), its tooltip saying to check it; a message to me alone says so, and mine to one person.

use std::time::Duration;

use super::{Checked, Ui};

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
fn select(ui: &mut Ui, id: i64) -> bool {
    ui.key("g");
    for _ in 0..20 {
        if ui.selected() == Some(id) {
            return true;
        }
        ui.key("j");
    }
    false
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let chata = ui.id_of("Chata cez Silvestra");
    let moodboard = ui.id_of("Moodboard for the new site");
    let dinner = ui.id_of("Večera v sobotu?");
    let lookalike = ui.id_of("Invoice overdue - action required");
    let jana = ui
        .sql("select contact_id from contact_addresses where address = 'jana.novakova@zoznam.sk'");
    let me = ui.sql("select id from contacts where me");
    let mine = ui.sql(&format!(
        "select address from contact_addresses where contact_id = {me} order by position limit 1"
    ));

    ui.step("A message to me alone says so: the memo is always there");
    let found = select(ui, dinner);
    ui.check("Jana's dinner, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it: to you",
        &format!("memo of email {dinner}: to you"),
    )?;
    ui.wait(ms(500));
    ui.shot("to-me-alone");
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A group message names everyone it went to, me first, at the top of its sheet");
    let found = select(ui, chata);
    ui.check("Peter's message about the cottage", found)?;
    ui.key_logs(
        "enter",
        "Return opens it: to me, Jana and Lucia",
        &format!("memo of email {chata}: to you, Jana Nováková, Lucia Urbanová"),
    )?;
    ui.wait(ms(500));
    ui.shot("group");
    let start = |ui: &Ui, what: &str, label: &str| {
        ui.at(&format!("memo's {label} {what} of email {chata}"))
    };
    let (to, names) = (start(ui, "label", "To"), start(ui, "names", "To"));
    let gap = names.zip(to).map(|(names, to)| names.0 - to.0);
    ui.check(
        &format!("the names after a column as wide as Bcc ({gap:?} px from To's start)"),
        gap.is_some_and(|gap| gap > 30 && gap < 60),
    )?;
    let name = format!("recipient jana.novakova@zoznam.sk of email {chata}");
    let at = ui.at(&name).expect("Jana's name in it");
    let text = ui.at(&format!("text of email {chata}")).expect("its text");
    ui.check("over the text", at.1 < text.1)?;
    ui.log_mark();
    ui.mouse_to(at);
    ui.wait(ms(400));
    let card = ui.log_since(&format!("showed the card of contact {jana}"));
    ui.check("the mouse resting on Jana's name shows her card", card)?;
    ui.wait(ms(300));
    ui.shot("her-card");
    ui.mouse_to((at.0, at.1 + 400));
    ui.wait(ms(400));

    ui.step("The mouse resting on \"you\" shows my card, for the address it went to");
    let you = ui
        .at(&format!("recipient {mine} of email {chata}"))
        .expect("\"you\" in it");
    ui.check("before Jana, on her line", you.0 < at.0 && you.1 == at.1)?;
    ui.log_mark();
    ui.mouse_to(you);
    ui.wait(ms(400));
    let card = ui.log_since(&format!("showed the card of contact {me} for {mine}"));
    ui.check("my card", card)?;
    ui.wait(ms(300));
    ui.shot("my-card");
    ui.log_mark();
    ui.click(you);
    let shown = ui.log_since(&format!("showed contact {me}"));
    ui.check("a click on it shows my page", shown)?;
    ui.mouse_to((you.0, you.1 + 400));
    ui.key_logs(
        "escape",
        "Escape: the message",
        &format!("went back from contact {me}"),
    )?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A Reply-To at the sender's own domain is a row over the others");
    let found = select(ui, moodboard);
    ui.check("Maria's moodboard", found)?;
    ui.key_logs(
        "enter",
        "Return opens it: replies to her studio's address, Sarah copied",
        &format!(
            "memo of email {moodboard}: reply to hello@acme-design.com (same domain); to you; cc \
             Sarah Miller"
        ),
    )?;
    ui.wait(ms(500));
    ui.shot("reply-to-same-domain");
    let start = |ui: &Ui, label: &str| ui.at(&format!("memo's {label} names of email {moodboard}"));
    let (reply_to, to, cc) = (start(ui, "Reply to"), start(ui, "To"), start(ui, "Cc"));
    let gap = names.zip(reply_to).map(|(group, here)| here.0 - group.0);
    ui.check(
        &format!("further in after Reply to ({gap:?} px more than the group's)"),
        gap.is_some_and(|gap| gap > 10),
    )?;
    ui.check(
        "To's and Cc's lined up with it",
        [to, cc]
            .iter()
            .all(|other| other.is_some() && other.map(|o| o.0) == reply_to.map(|r| r.0)),
    )?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A Reply-To at another domain: the lookalike's invoice, in Spam");
    ui.key_logs("shift-x", "⇧X shows Spam", "showed tab junk")?;
    let found = select(ui, lookalike);
    ui.check("the invoice", found)?;
    ui.key_logs(
        "enter",
        "Return opens it: replies to a Gmail address",
        &format!(
            "memo of email {lookalike}: reply to maria.chen.payments@gmail.com (elsewhere); to you"
        ),
    )?;
    ui.wait(ms(500));
    ui.shot("reply-to-elsewhere");
    Ok(())
}

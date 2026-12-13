//! Who a message went to, at the top of its sheet (`memo.rs`): a group message names everyone,
//! me first as "you", a name showing its contact's card as the mouse rests on it; a Reply-To at
//! the same domain as the sender gray, and at another (the lookalike's invoice, in Spam) red,
//! with a word on checking it; a message to me alone says nothing.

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

    ui.step("A message to me alone says nothing about who it went to");
    let found = select(ui, dinner);
    ui.check("Jana's dinner, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {dinner}"),
    )?;
    let memo = ui.log_has(&format!("memo of email {dinner}"));
    ui.check("no memo: it's to me alone", !memo)?;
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
    let name = format!("recipient jana.novakova@zoznam.sk of email {chata}");
    let at = ui.at(&name).expect("Jana's name in it");
    let text = ui.at(&format!("text of email {chata}")).expect("its text");
    ui.check("over the text", at.1 < text.1)?;
    let picture = ui.at(&format!(
        "picture of recipient jana.novakova@zoznam.sk of email {chata}"
    ));
    let face = picture.is_some_and(|at| ui.is_face(at, crate::memo::PICTURE));
    let before = picture.is_some_and(|picture| picture.0 < at.0);
    ui.check(
        "her picture before her name, as on her pill (her face: none of her own)",
        face && before,
    )?;
    let none = ["lucia@urbanova.sk", "me@example.com"]
        .iter()
        .all(|address| {
            ui.at(&format!("picture of recipient {address} of email {chata}"))
                .is_none()
        });
    ui.check("Lucia, no contact: no picture; you: none", none)?;
    ui.log_mark();
    ui.mouse_to(at);
    ui.wait(ms(400));
    let card = ui.log_since(&format!("showed the card of contact {jana}"));
    ui.check("the mouse resting on Jana's name shows her card", card)?;
    ui.wait(ms(300));
    ui.shot("her-card");
    ui.mouse_to((at.0, at.1 + 400));
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A Reply-To at the sender's own domain is a gray row over the others");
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
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("A Reply-To at another domain is red: the lookalike's invoice, in Spam");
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

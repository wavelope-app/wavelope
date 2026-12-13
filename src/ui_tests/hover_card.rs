//! Someone's card over the page, as the mouse rests on their name on a list's row, beside their
//! message or in the band over it: after a moment, not at once; their name and address to select
//! and copy, the switch for where their mail goes, Edit opening the editor on their page, their
//! picture their page; staying while the mouse goes onto it, going once it has left both, with a
//! key, with a click beside it, or with another page (and not showing over it: a click on her
//! name before it has shown).

use std::time::Duration;

use super::{Checked, Ui};
use crate::hover_card::{HIDE_AFTER, SHOW_AFTER};
use crate::keys::ShowContacts;

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let emma =
        ui.sql("select contact_id from contact_addresses where address = 'emma@talenthub.io'");
    let recruiter = ui.id_of("5 Rust roles that match your profile");
    let shown = format!("showed the card of contact {emma}");
    let hid = format!("hid the card of contact {emma}");

    ui.step("The mouse resting on a row's sender shows their card, after a moment");
    ui.key("g j j j");
    let selected = ui.selected();
    ui.equals(
        "the recruiter's message selected",
        selected,
        Some(recruiter),
    )?;
    let sender = ui
        .at(&format!("sender of email {recruiter} in the list"))
        .expect("who it's from, on its row");
    ui.log_mark();
    ui.mouse_to(sender);
    ui.wait(SHOW_AFTER / 2);
    let early = ui.log_since(&shown);
    ui.check(&format!("not at once ({SHOW_AFTER:?} on)"), !early)?;
    ui.wait(SHOW_AFTER);
    let card = ui.log_since(&shown);
    ui.check("after a moment, Emma's card", card)?;
    ui.wait(ms(300));
    ui.shot("on-a-row");

    ui.step(
        "On it, her name and address to select and copy (dragged across, past their end); it \
         stays as the mouse goes onto it",
    );
    let name = ui.at("name on the hover card").expect("her name on it");
    ui.log_mark();
    ui.drag(name, (name.0 + 250, name.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her name, dragged across: ⌘C copies it",
        copied.as_deref(),
        Some("Emma from TalentHub"),
    )?;
    let address = ui
        .at("address 0 on the hover card")
        .expect("her address on it");
    ui.drag(address, (address.0 + 250, address.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her address too",
        copied.as_deref(),
        Some("emma@talenthub.io"),
    )?;
    ui.wait(ms(600));
    let gone = ui.log_since(&hid);
    ui.check("the card stays while the mouse is on it", !gone)?;

    ui.step(
        "It goes once the mouse has left it and her name; a key, or a click beside it, at once",
    );
    ui.log_mark();
    ui.mouse_to((40, 700));
    ui.wait(HIDE_AFTER / 2);
    let early = ui.log_since(&hid);
    ui.check(
        &format!("not at once: time to come back to it ({HIDE_AFTER:?} after)"),
        !early,
    )?;
    ui.wait(HIDE_AFTER);
    let gone = ui.log_since(&hid);
    ui.check("then it goes", gone)?;
    ui.mouse_to(sender);
    ui.wait(ms(600));
    ui.log_mark();
    ui.key("k");
    let gone = ui.log_since(&hid);
    ui.check("k hides it at once", gone)?;
    ui.key("j");
    ui.mouse_to((sender.0 + 2, sender.1));
    ui.wait(ms(600));
    let card = ui.log_since(&shown);
    ui.check("back on her name: her card again", card)?;
    ui.log_mark();
    ui.click((40, 700));
    let gone = ui.log_since(&hid);
    ui.check("a click beside it hides it", gone)?;

    ui.step("Beside her message, and on the band's address, the same");
    ui.mouse_to((40, 700));
    ui.key_logs(
        "enter",
        "Return opens her message",
        &format!("opened email {recruiter}"),
    )?;
    ui.wait(ms(300));
    let name = ui
        .at(&format!("name of email {recruiter}"))
        .expect("her name beside it");
    ui.log_mark();
    ui.mouse_to(name);
    ui.wait(ms(650));
    let card = ui.log_since(&shown);
    ui.check("her name beside her message: her card", card)?;
    ui.wait(ms(300));
    ui.shot("beside-a-message");
    ui.mouse_to((40, 700));
    ui.wait(ms(500));
    let address = ui
        .at(&format!("address of email {recruiter}"))
        .expect("the band's address");
    ui.log_mark();
    ui.mouse_to(address);
    ui.wait(ms(650));
    let card = ui.log_since(&shown);
    ui.check("the band's address: her card", card)?;
    ui.step(
        "Its switch sends her mail to News (which approves her, as on her page), and back; the \
         card shows it, and stays",
    );
    let news = ui
        .at("news switch on the hover card")
        .expect("the switch's News");
    ui.log_mark();
    ui.click(news);
    let moved = ui.log_since(&format!("moved contact {emma} to news"));
    ui.check("a click on News: her mail goes there", moved)?;
    let flag = ui.sql(&format!("select news from contacts where id = {emma}"));
    ui.equals("from now on", flag.as_str(), "1")?;
    ui.wait(ms(300));
    ui.shot("switched");
    let gone = ui.log_since(&hid);
    ui.check("the card stays, a click on it", !gone)?;
    let back = ui
        .at("sort through switch on the hover card")
        .expect("the switch's Sort through");
    ui.click(back);
    let flag = ui.sql(&format!("select news from contacts where id = {emma}"));
    ui.equals("back to Sort through", flag.as_str(), "0")?;

    ui.step("Its Edit: the editor over her page, in the main window");
    let edit = ui
        .at("edit button on the hover card")
        .expect("the card's Edit");
    ui.log_mark();
    ui.mouse_to(edit);
    ui.click(edit);
    ui.wait(ms(100));
    let gone = ui.log_since(&hid);
    ui.check("Edit: the card goes", gone)?;
    let page = ui.log_since(&format!("showed contact {emma}"));
    ui.check("her page", page)?;
    let editing = ui.log_since(&format!("editing contact {emma}"));
    ui.check("the editor over it", editing)?;
    ui.wait(ms(300));
    ui.shot("edit-from-the-card");
    ui.key_logs(
        "escape",
        "Escape leaves the editor",
        &format!("cancelled editing contact {emma}"),
    )?;
    ui.key_logs(
        "escape",
        "Escape again: back to her message",
        &format!("went back from contact {emma}"),
    )?;

    ui.step("A click on her name before her card has shown opens her page, and no card over it");
    ui.mouse_to((40, 700));
    ui.wait(ms(500));
    let name = ui
        .at(&format!("name of email {recruiter}"))
        .expect("her name beside her message");
    ui.log_mark();
    ui.mouse_to(name);
    ui.wait(ms(100));
    ui.click(name);
    ui.wait(ms(100));
    let page = ui.log_since(&format!("showed contact {emma}"));
    ui.check("her page", page)?;
    ui.wait(ms(800));
    let card = ui.log_since(&shown);
    ui.check("no card over it, once it would have shown", !card)?;
    ui.shot("clicked-before-it-showed");
    ui.key_logs(
        "escape",
        "Escape: back to her message",
        &format!("went back from contact {emma}"),
    )?;

    ui.step("Its picture opens her page; the card goes, and doesn't come back over it");
    ui.mouse_to((40, 700));
    ui.wait(ms(500));
    ui.log_mark();
    ui.mouse_to(name);
    ui.wait(ms(650));
    let card = ui.log_since(&shown);
    ui.check("her card", card)?;
    let picture = ui
        .at("picture on the hover card")
        .expect("her picture on the card");
    ui.mouse_to(picture);
    ui.wait(ms(100));
    ui.log_mark();
    ui.click(picture);
    ui.wait(ms(100));
    let gone = ui.log_since(&hid);
    ui.check("a click on her picture: the card goes", gone)?;
    let page = ui.log_since(&format!("showed contact {emma}"));
    ui.check("her page", page)?;
    ui.wait(ms(800));
    let card = ui.log_since(&shown);
    ui.check("no card over it", !card)?;
    ui.key_logs(
        "escape",
        "Escape: back to her message",
        &format!("went back from contact {emma}"),
    )?;

    ui.step("Another page with neither a click nor a key (View → Contacts): the card goes");
    ui.mouse_to((40, 700));
    ui.wait(ms(500));
    ui.log_mark();
    ui.mouse_to(name);
    ui.wait(ms(650));
    let card = ui.log_since(&shown);
    ui.check("her card", card)?;
    ui.log_mark();
    let picked = ui.menu(&ShowContacts);
    ui.check("View → Contacts", picked)?;
    let tab = ui.log_since("showed tab contacts");
    ui.check("the Contacts tab", tab)?;
    let gone = ui.log_since(&hid);
    ui.check("the card goes with the page it was over", gone)
}

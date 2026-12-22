//! Someone's card over the page, as the mouse rests on their name on a list's row (sent, in
//! Writings, whom it's to; elsewhere, mine is me), beside their message, in the band over it or on
//! their pill in To: after a moment, not at once (an address no contact has, a pill of its own, has
//! a tooltip instead); their name and address to select and copy, the switch for where their mail
//! goes, Edit opening the editor over the page, back there after, their picture their page; staying while the mouse
//! goes onto it, going once it has left both, with a key, with a click beside it, or with another
//! page (and not showing over it: a click on her name before it has shown); a name drawn under the
//! mouse at rest (a message come in) showing none till the mouse moves. A window behind another
//! app's showing none is the VM's: off screen, the window is never in front.

use std::time::Duration;

use super::{Checked, Ui};
use crate::hover_card::{HIDE_AFTER, SHOW_AFTER};
use crate::keys::ShowContacts;
use crate::store::{ContactId, EmailId, Mailbox, StoreContext as _};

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
    let mark = ui
        .at(&format!("picture of email {recruiter} in the list"))
        .expect("the mark in her picture's place");
    ui.check(
        "a new sender's mark in her picture's place, before her name",
        mark.0 < sender.0 && mark.1.abs_diff(sender.1) <= 2,
    )?;
    ui.mouse_to((40, 700));
    ui.wait(ms(600));
    ui.log_mark();
    ui.mouse_to(mark);
    ui.wait(ms(650));
    let card = ui.log_since(&shown);
    ui.check("on the mark: her card too", card)?;
    ui.log_mark();
    ui.click((40, 700));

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
        .at("inbox switch on the hover card")
        .expect("the switch's Inbox");
    ui.click(back);
    let flag = ui.sql(&format!("select news from contacts where id = {emma}"));
    ui.equals("back to the Inbox", flag.as_str(), "0")?;

    ui.step("Its Edit: the editor over the page, which is back once it's saved or left");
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
    ui.check("not her page", !page)?;
    let editing = ui.log_since(&format!("editing contact {emma}"));
    ui.check("the editor", editing)?;
    ui.wait(ms(300));
    ui.shot("edit-from-the-card");
    ui.key_logs(
        "escape",
        "Escape leaves the editor",
        &format!("cancelled editing contact {emma}"),
    )?;
    ui.wait(ms(300));
    let list = ui.log_since("showed list");
    ui.check("on her message, not the list", !list)?;
    ui.shot("back-from-the-editor");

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
    ui.check("the card goes with the page it was over", gone)?;

    ui.step("On a sent message's row, whom it's to: their card");
    let sarah =
        ui.sql("select contact_id from contact_addresses where address = 'sarah@millerlabs.io'");
    let roadmap =
        ui.sql("select id from emails where role = 'sent' and subject = 'Re: Roadmap for 2027'");
    ui.mouse_to((40, 700));
    ui.key_logs("@", "⇧2: Writings, Sent", "showed tab sent")?;
    ui.key("g");
    let selected = ui.selected().map(|id| id.to_string());
    ui.equals(
        "my answer to Sarah's roadmap first",
        selected.as_deref(),
        Some(roadmap.as_str()),
    )?;
    let recipient = ui
        .at(&format!("recipient of email {roadmap} in the list"))
        .expect("whom it's to, on its row");
    ui.log_mark();
    ui.mouse_to(recipient);
    ui.wait(ms(650));
    let card = ui.log_since(&format!("showed the card of contact {sarah}"));
    ui.check("Sarah's card", card)?;
    ui.wait(ms(300));
    ui.shot("on-a-sent-row");
    let picture = ui
        .at(&format!("picture of email {roadmap} in the list"))
        .expect("her picture on its row");
    let to = ui
        .at(&format!("To of email {roadmap} in the list"))
        .expect("\"To\" on its row");
    ui.check(
        "\"To\", her picture, her name",
        to.0 < picture.0
            && picture.0 + 15 < recipient.0
            && picture.1.abs_diff(recipient.1) <= 2
            && to.1.abs_diff(recipient.1) <= 2,
    )?;
    ui.mouse_to((40, 700));
    ui.wait(ms(600));
    ui.log_mark();
    ui.mouse_to(picture);
    ui.wait(ms(650));
    let card = ui.log_since(&format!("showed the card of contact {sarah}"));
    ui.check("on her picture: her card too", card)?;

    ui.step("Mine outside Writings (a search's row): my picture and my name, as anyone's");
    let me = ui.sql("select id from contacts where me");
    let reply =
        ui.sql("select id from emails where role = 'sent' and subject = 'Re: Fotky z výletu'");
    ui.mouse_to((40, 700));
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("krasne");
    let found = ui.log_since("loaded 1 emails for search \"krasne\"");
    ui.check("“krasne” finds my answer to Jana's photos", found)?;
    ui.key_logs("down", "↓ selects it", &format!("selected email {reply}"))?;
    ui.wait(ms(300));
    let to = ui.at(&format!("To of email {reply} in the list"));
    let recipient = ui.at(&format!("recipient of email {reply} in the list"));
    ui.check("not whom it's to", to.is_none() && recipient.is_none())?;
    let sender = ui
        .at(&format!("sender of email {reply} in the list"))
        .expect("me, on its row");
    let picture = ui
        .at(&format!("picture of email {reply} in the list"))
        .expect("my picture on its row");
    ui.check(
        "my picture before my name",
        picture.0 + 15 < sender.0 && picture.1.abs_diff(sender.1) <= 2,
    )?;
    ui.shot("mine-outside-writings");
    ui.log_mark();
    ui.mouse_to(sender);
    ui.wait(ms(650));
    let card = ui.log_since(&format!("showed the card of contact {me}"));
    ui.check("on my name: my card", card)?;
    ui.mouse_to((40, 700));
    ui.wait(ms(600));
    ui.log_mark();
    ui.mouse_to(picture);
    ui.wait(ms(650));
    let card = ui.log_since(&format!("showed the card of contact {me}"));
    ui.check("on my picture: my card too", card)?;

    ui.step("On a contact's pill in To: their card; on an address no contact has, none");
    let jana = ui
        .sql("select contact_id from contact_addresses where address = 'jana.novakova@zoznam.sk'");
    ui.mouse_to((40, 700));
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("jan,marek@vesely.sk,");
    ui.wait(ms(300));
    let pill = ui
        .at("pill jana.novakova@zoznam.sk in to")
        .expect("Jana's pill");
    ui.log_mark();
    ui.mouse_to(pill);
    ui.wait(ms(650));
    let card = ui.log_since(&format!("showed the card of contact {jana}"));
    ui.check("Jana's card", card)?;
    ui.wait(ms(300));
    ui.shot("on-a-pill");
    let marek = ui.at("pill marek@vesely.sk in to").expect("Marek's pill");
    ui.mouse_to(marek);
    ui.wait(ms(400));
    ui.log_mark();
    ui.wait(ms(650));
    let card = ui.log_since("showed the card of contact");
    ui.check("Marek's: no card (he's no contact)", !card)?;

    ui.step(
        "Two addresses of hers: beside each of her messages, her card has the one it came from \
         alone; her page has both",
    );
    let dinner = ui.id_of("Večera v sobotu?");
    ui.mouse_to((40, 700));
    ui.key_logs(
        "escape",
        "Escape keeps the message in Drafts",
        "closed compose",
    )?;
    let work = ui.deliver_written(
        Mailbox::Inbox,
        "jana@praca.sk",
        "Re: Večera v sobotu?",
        "Píšem z práce: v sobotu o siedmej.",
    );
    let other = ui.sql("select contact_id from contact_addresses where address = 'jana@praca.sk'");
    ui.check("a new contact for that address", other != jana)?;
    let (id, other_id) = (jana.parse().unwrap(), other.parse().unwrap());
    ui.cx.update(|cx| {
        let store = cx.store();
        let thread = (store.thread_of(EmailId(dinner)).unwrap()).expect("the dinner's thread");
        store.join_thread(EmailId(work), thread).unwrap();
        crate::mail::mail(cx).update(cx, |mail, cx| {
            let ids = [ContactId(id), ContactId(other_id)];
            mail.merge_contacts(&ids, &[], cx).expect("merge them");
        });
    });
    ui.settle();
    let hers = ui.sql(&format!(
        "select group_concat(address, ' ') from contact_addresses where contact_id = {jana}"
    ));
    ui.equals(
        "merged into Jana: both are hers",
        hers.as_str(),
        "jana.novakova@zoznam.sk jana@praca.sk",
    )?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key("g");
    for _ in 0..12 {
        if ui.selected() == Some(dinner) {
            break;
        }
        ui.key("j");
    }
    let selected = ui.selected();
    ui.equals("her dinner's row", selected, Some(dinner))?;
    ui.key_logs(
        "enter",
        "Return: her two messages",
        &format!("showed thread of email {dinner}: 2 messages"),
    )?;
    ui.wait(ms(300));
    for (email, address) in [(dinner, "jana.novakova@zoznam.sk"), (work, "jana@praca.sk")] {
        let name = ui
            .at(&format!("name of email {email}"))
            .expect("her name beside it");
        ui.mouse_to((40, 700));
        ui.wait(ms(500));
        ui.log_mark();
        ui.mouse_to(name);
        ui.wait(ms(650));
        let card = ui.log_since(&format!("showed the card of contact {jana} for {address}"));
        ui.check(
            &format!("beside email {email}: her card, for {address}"),
            card,
        )?;
        let field = ui.at("address 0 on the hover card").expect("its address");
        ui.drag(field, (field.0 + 250, field.1));
        ui.key("cmd-c");
        let copied = ui.clipboard();
        ui.equals("that address on it", copied.as_deref(), Some(address))?;
        let another = ui.at("address 1 on the hover card");
        ui.check("and no other", another.is_none())?;
        if email == work {
            ui.wait(ms(300));
            ui.shot("one-of-two-addresses");
        }
    }
    let picture = ui
        .at("picture on the hover card")
        .expect("her picture on the card");
    ui.mouse_to(picture);
    ui.wait(ms(100));
    ui.click(picture);
    ui.wait(ms(300));
    let page = ui.log_since(&format!("showed contact {jana}"));
    ui.check("its picture: her page", page)?;
    let both = ui.at("address 1 on the card");
    ui.check("her page's card has both addresses", both.is_some())?;

    ui.step(
        "A name drawn under the mouse at rest shows no card till the mouse moves on it: a \
         message come in, the rows moving down under it",
    );
    let sarah =
        ui.sql("select contact_id from contact_addresses where address = 'sarah@millerlabs.io'");
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key("g j j j");
    let sender = ui
        .at(&format!("sender of email {recruiter} in the list"))
        .expect("who it's from, on its row");
    ui.mouse_to(sender);
    ui.wait(SHOW_AFTER * 2);
    ui.log_mark();
    ui.deliver("someone@new.example", "Just in");
    ui.wait(ms(600));
    let moved = ui.at(&format!("sender of email {recruiter} in the list"));
    ui.check(
        "a message come in, the rows move down: Sarah's name, on the row above, under the mouse",
        moved.is_some_and(|(_, y)| y > sender.1),
    )?;
    let gone = ui.log_since(&hid);
    ui.check("Emma's card goes, her name gone from under the mouse", gone)?;
    let card = ui.log_since("showed the card of contact");
    ui.check(
        "and Sarah's doesn't show: the mouse didn't move onto her",
        !card,
    )?;
    ui.log_mark();
    ui.mouse_to((sender.0 + 3, sender.1));
    ui.wait(SHOW_AFTER * 2);
    let card = ui.log_since(&format!("showed the card of contact {sarah}"));
    ui.check("the mouse moving on her name: her card", card)?;
    Ok(())
}

//! Contacts: the toolbar's last tab (5, ⌘5, ⌥Tab past Drafts, the View menu), its index of
//! everyone who has written, in alphabetical order under their letters, and the keys through it
//! (⌃D and ⌃U gliding half a page);
//! a contact's page (their card, the switch between Sort through and News, a new sender's
//! Approve, their mail under it), opened from the index and from a message (its name, picture and
//! band's address), and back from it; the search there, which finds contacts.

use std::time::Duration;

use super::{Checked, Ui};
use crate::keys::ShowContacts;

pub fn run(ui: &mut Ui) -> Checked {
    let id_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    // In alphabetical order, ignoring case and diacritics: Account Security (a spammer's name),
    // then Denník Ráno, Dr. Williams, Emma from TalentHub, … Výhra Dnes the last.
    let first = id_of(ui, "security@paypa1-verify.com");
    let dennik = id_of(ui, "newsletter@dennikrano.sk");
    let emma = id_of(ui, "emma@talenthub.io");
    let last = id_of(ui, "info@vyhra-dnes.sk");
    let jana = id_of(ui, "jana.novakova@zoznam.sk");
    let dinner = ui.id_of("Večera v sobotu?");
    let photos = ui.id_of("Fotky z výletu");
    let recruiter = ui.id_of("5 Rust roles that match your profile");

    ui.step("5 shows Contacts, the last tab: everyone who has written, in alphabetical order");
    ui.key_logs("cmd-5", "⌘5 shows the contacts", "showed tab contacts")?;
    let count = ui.sql("select count(*) from contacts");
    ui.equals("every sender is a contact", count.as_str(), "17")?;
    let loaded = ui.log_since("loaded 17 contacts");
    ui.check("all of them listed", loaded)?;
    let title = ui.log_since("title contacts at ");
    ui.check("its name over it", title)?;
    let selected = ui.log_since(&format!("selected contact {first}"));
    ui.check("the first in alphabetical order selected", selected)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contacts");

    ui.step("The keys go through it as through a list, h and l from letter to letter");
    ui.key_logs(
        "j",
        "j: the next, Denník Ráno (diacritics don't count)",
        &format!("selected contact {dennik}"),
    )?;
    ui.key_logs(
        "l",
        "l: the next letter's first, past Dr. Williams",
        &format!("selected contact {emma}"),
    )?;
    ui.key_logs(
        "h",
        "h: back to D's first",
        &format!("selected contact {dennik}"),
    )?;
    ui.key_logs(
        "shift-g",
        "G: the last",
        &format!("selected contact {last}"),
    )?;
    ui.key_logs("g", "g: the first", &format!("selected contact {first}"))?;

    ui.step("⌃D and ⌃U glide half a page down and up, the selection keeping its place on the page");
    let ms = Duration::from_millis;
    ui.wait(ms(300));
    let card = |id: &str| format!("contact {id} in the list");
    let before = ui.at(&card(&first)).expect("the first card drawn");
    ui.key_logs(
        "ctrl-d",
        "⌃D: half a page down",
        "scrolled half a page down",
    )?;
    let picked = ui
        .lines_since()
        .iter()
        .rev()
        .find_map(|line| line.strip_prefix("selected contact ").map(str::to_string));
    ui.check(
        "the selection goes as far, to another card",
        picked.as_ref().is_some_and(|id| *id != first),
    )?;
    let picked = picked.unwrap();
    ui.wait(ms(600));
    let smoothly = ui.moved_smoothly(&card(&picked));
    ui.check("its card glides up to where it goes", smoothly)?;
    let after = ui.at(&card(&picked));
    ui.check(
        &format!("where the first was on the page ({before:?}, {after:?})"),
        after.is_some_and(|(_, y)| (y - before.1).abs() < 60),
    )?;
    ui.shot("half-page-down");
    ui.key_logs(
        "ctrl-u",
        "⌃U: back up, the first selected again",
        &format!("selected contact {first}"),
    )?;
    ui.wait(ms(600));
    let at = ui.at(&card(&first));
    ui.equals("where it was", at, Some(before))?;

    ui.step("⌥Tab goes around the tabs, Contacts the last; the tab and the View menu show it");
    ui.key_logs(
        "alt-tab",
        "⌥Tab from Contacts: the Inbox",
        "showed tab inbox",
    )?;
    ui.key_logs(
        "alt-shift-tab",
        "⇧⌥Tab from the Inbox: Contacts",
        "showed tab contacts",
    )?;
    ui.key_logs("cmd-4", "⌘4: Drafts", "showed tab drafts")?;
    ui.key_logs(
        "alt-tab",
        "⌥Tab from Drafts: Contacts",
        "showed tab contacts",
    )?;
    ui.key_logs("cmd-2", "⌘2: Sent", "showed tab sent")?;
    let tab = ui.at("tab contacts").expect("the Contacts tab");
    ui.log_mark();
    ui.click(tab);
    let clicked = ui.log_since("showed tab contacts");
    ui.check("a click on its tab shows it", clicked)?;
    ui.key_logs("cmd-1", "⌘1: the Inbox", "showed tab inbox")?;
    ui.log_mark();
    let picked = ui.menu(&ShowContacts);
    let shown = ui.log_since("showed tab contacts");
    ui.check("View → Contacts shows it", picked && shown)?;
    ui.key_logs(
        "/",
        "/ opens the search, its field with the keyboard",
        "showed search",
    )?;
    ui.key_logs(
        "cmd-5",
        "⌘5 from the search field shows the contacts",
        "showed tab contacts",
    )?;

    ui.step(
        "Return on a contact opens their page: their card, and their mail under it, wherever it is",
    );
    ui.key_logs(
        "g l l l l",
        "l to J: Jana",
        &format!("selected contact {jana}"),
    )?;
    ui.key_logs(
        "enter",
        "Return opens her page",
        &format!("showed contact {jana}"),
    )?;
    let loaded = ui.log_since(&format!("loaded 2 emails for contact {jana}"));
    ui.check(
        "her two threads, the one in the inbox and the archived one",
        loaded,
    )?;
    let selected = ui.selected();
    ui.equals("the newest selected", selected, Some(dinner))?;
    ui.key("j");
    let selected = ui.selected();
    ui.equals("j: the archived one", selected, Some(photos))?;
    ui.wait(Duration::from_millis(600));
    ui.shot("contact");

    ui.step(
        "Her name and addresses on her card are text to select and copy, dragged across past \
         their end; the keys still work",
    );
    let name = ui.at("name on the card").expect("her name");
    ui.drag(name, (name.0 + 900, name.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her name, dragged across: ⌘C copies it",
        copied.as_deref(),
        Some("Jana Nováková"),
    )?;
    let address = ui.at("address 0 on the card").expect("her address");
    ui.drag(address, (address.0 + 900, address.1));
    ui.key("cmd-c");
    let copied = ui.clipboard();
    ui.equals(
        "her address too",
        copied.as_deref(),
        Some("jana.novakova@zoznam.sk"),
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("contact-selected");
    ui.key("k");
    let selected = ui.selected();
    ui.equals("k: the one above, as before", selected, Some(dinner))?;
    ui.key("j");

    ui.step("The switch on her card sends her mail to News, and back to Sort through");
    let switch = ui.at("news switch").expect("the switch's News");
    ui.log_mark();
    ui.click(switch);
    let moved = ui.log_since(&format!("moved contact {jana} to news"));
    ui.check("a click on News: her mail goes to News", moved)?;
    let news = ui.sql(&format!("select news from contacts where id = {jana}"));
    ui.equals("from now on", news.as_str(), "1")?;
    let place = ui.mailbox_of(dinner);
    ui.equals("what's in the inbox moves there", place.as_str(), "news")?;
    let place = ui.mailbox_of(photos);
    ui.equals("what's archived stays", place.as_str(), "archive")?;
    let undo = ui.enabled(&crate::text_field::Undo);
    ui.check("not an action to undo: the switch goes back", !undo)?;
    let switch = ui
        .at("sort through switch")
        .expect("the switch's Sort through");
    ui.log_mark();
    ui.click(switch);
    let moved = ui.log_since(&format!("moved contact {jana} to sort through"));
    ui.check("a click on Sort through: back", moved)?;
    let place = ui.mailbox_of(dinner);
    ui.equals("her news back in the inbox", place.as_str(), "inbox")?;

    ui.step("A message opened from her page goes back to it, and the page back to the index");
    ui.key("g");
    ui.key_logs(
        "enter",
        "Return opens her newest",
        &format!("opened email {dinner}"),
    )?;
    let pulled_out = ui.pulled_out();
    ui.check(
        "no drawers over it, in Contacts",
        !ui.log_since("drawer inbox pulled out") && !pulled_out.is_empty(),
    )?;
    ui.key_logs("escape", "Escape: back to her page", "showed list")?;
    let selected = ui.selected();
    ui.equals("her message still selected", selected, Some(dinner))?;
    ui.key_logs("escape", "Escape again: the index", "showed contacts")?;
    let listed = ui.at(&format!("contact {jana} in the list")).is_some();
    ui.check("Jana selected there", listed)?;

    ui.step("A new sender's name, picture or address beside their message opens their page; back goes back to the message");
    ui.key_logs("cmd-1", "⌘1: the Inbox", "showed tab inbox")?;
    ui.key("g j j j");
    ui.key_logs(
        "enter",
        "a new sender's message",
        &format!("opened email {recruiter}"),
    )?;
    let name = ui.at(&format!("name of email {recruiter}"));
    ui.check("their name is beside the sheet", name.is_some())?;
    ui.log_mark();
    ui.click(name.unwrap());
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("a click on it shows their page", shown)?;
    let tab = ui.log_since("showed tab");
    ui.check("in the Contacts tab (no other tab shown)", !tab)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("new-sender-contact");
    ui.key_logs(
        "escape",
        "Escape goes back to the message",
        &format!("went back from contact {emma}"),
    )?;
    let address = ui
        .at(&format!("address of email {recruiter}"))
        .expect("the band's address");
    ui.log_mark();
    ui.click(address);
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("a click on the band's address shows their page too", shown)?;
    ui.key("escape");
    let picture = ui
        .at(&format!("picture of email {recruiter}"))
        .expect("their picture: their face, with none of their own");
    ui.log_mark();
    ui.click(picture);
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("and on their picture", shown)?;

    ui.step("Their card's Approve approves them, as the band's does");
    let approve = ui.at("approve contact button").expect("the card's Approve");
    ui.log_mark();
    ui.click(approve);
    let approved = ui.log_since("approved sender emma@talenthub.io");
    ui.check("approved", approved)?;
    let known = ui.sql(&format!("select approved from contacts where id = {emma}"));
    ui.equals("known now", known.as_str(), "1")?;
    ui.wait(Duration::from_millis(300));
    ui.shot("approved-contact");
    ui.key_logs(
        "escape",
        "back to the message",
        &format!("went back from contact {emma}"),
    )?;
    ui.key_logs("escape", "and to the inbox", "showed list")?;

    ui.step(
        "In Contacts, the search finds contacts, by name or address, diacritics aside; \
         back from one goes back to them",
    );
    let maria = id_of(ui, "maria@acme-design.com");
    ui.key_logs("cmd-5", "⌘5: the contacts", "showed tab contacts")?;
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("novak");
    let found = ui.log_since("loaded 1 contacts for search \"novak\"");
    ui.check("novak finds Jana Nováková", found)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("contacts-search");
    ui.key("cmd-a");
    ui.type_text("acme");
    let found = ui.log_since("loaded 2 contacts for search \"acme\"");
    ui.check("acme finds both Maria Chens, by their addresses", found)?;
    let mail = ui.log_since("emails for search");
    ui.check("no mail searched", !mail)?;
    ui.key("enter");
    ui.key_logs(
        "enter",
        "Return, and Return again, opens the first found",
        &format!("showed contact {maria}"),
    )?;
    ui.key_logs(
        "escape",
        "Escape goes back to what was found",
        &format!("went back from contact {maria}"),
    )?;
    let listed = ui.at(&format!("contact {maria} in the list")).is_some();
    ui.check("her card, among them", listed)?;
    ui.key_logs("escape", "Escape closes the search", "showed contacts")?;
    let everyone = ui.log_since("loaded 17 contacts");
    ui.check("everyone again", everyone)
}

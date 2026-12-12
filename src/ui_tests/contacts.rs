//! Contacts: the toolbar's last tab (5, ⌘5, ⌥Tab past Drafts, the View menu), its index of
//! everyone who has written, in alphabetical order under their letters, and the keys through it.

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

    ui.step("5 shows Contacts, the last tab: everyone who has written, in alphabetical order");
    ui.key_logs("5", "5 shows the contacts", "showed tab contacts")?;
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
    ui.key_logs("4", "4: Drafts", "showed tab drafts")?;
    ui.key_logs(
        "alt-tab",
        "⌥Tab from Drafts: Contacts",
        "showed tab contacts",
    )?;
    ui.key_logs("2", "2: Sent", "showed tab sent")?;
    let tab = ui.at("tab contacts").expect("the Contacts tab");
    ui.log_mark();
    ui.click(tab);
    let clicked = ui.log_since("showed tab contacts");
    ui.check("a click on its tab shows it", clicked)?;
    ui.key_logs("1", "1: the Inbox", "showed tab inbox")?;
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
    Ok(())
}

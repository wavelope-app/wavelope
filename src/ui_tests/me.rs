//! Me (`Contact::me`): first in Approved, under Me; my page, my card alone (no mail under it),
//! my signatures on it in place of where my mail goes, and no key moving me out of Approved;
//! editing my card (another address of mine, my signatures, Return a new line in them); my picture
//! beside my message, a click on it showing my page; Settings' button to my card.

use std::time::Duration;

use super::{Checked, Ui};
use crate::keys::ShowSettings;

pub fn run(ui: &mut Ui) -> Checked {
    let me = ui.sql("select id from contacts where me");
    let addresses = format!(
        "select group_concat(address, ' ') from \
         (select address from contact_addresses where contact_id = {me} order by position)"
    );
    let signature = |ui: &Ui, code: &str| {
        ui.sql(&format!(
            "select body from signatures where language = '{code}'"
        ))
    };
    let ms = Duration::from_millis;

    ui.step("Approved has me first, under Me; Return opens my page, my card alone");
    ui.key_logs("cmd-4", "⌘4 shows the contacts", "showed tab contacts")?;
    let first = ui.log_since(&format!("selected contact {me}"));
    ui.check("me first, selected", first)?;
    let letter = ui.at("letter Me").zip(ui.at("letter D"));
    ui.check("under Me, over D", letter.is_some_and(|(me, d)| me.1 < d.1))?;
    ui.key_logs(
        "enter",
        "Return opens my page",
        &format!("showed contact {me}"),
    )?;
    let none = ui.log_since(&format!("loaded 0 emails for contact {me}"));
    ui.check("no mail under my card", none)?;
    ui.wait(ms(300));
    let signatures = ui
        .at("en_US signature on the card")
        .zip(ui.at("sk_SK signature on the card"));
    ui.check(
        "my signatures on it, English over Slovak",
        signatures.is_some_and(|(en, sk)| en.1 < sk.1),
    )?;
    let switch = ui.at("inbox switch").is_some() || ui.at("news switch").is_some();
    ui.check("no switch for where my mail goes", !switch)?;
    let buttons =
        ui.at("approve contact button").is_some() || ui.at("block contact button").is_some();
    ui.check("no Approve or Block", !buttons)?;
    let language = ui.at("language on the card");
    ui.check("no language: my signatures say mine", language.is_none())?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "Approved's drawer pulled out",
        pulled_out.as_str(),
        "approved",
    )?;
    ui.shot("my-page");

    ui.step("s and e on my page move me nowhere, and nothing's asked");
    for (key, drawer) in [("s", "new senders"), ("e", "blocked senders")] {
        ui.key_logs(
            key,
            &format!("{key}: refused"),
            &format!("refused moving contact {me} to drawer {drawer}"),
        )?;
    }
    let asked = ui.log_since("asked about blocking");
    ui.check("not asked about blocking me", !asked)?;
    let flags = ui.sql(&format!(
        "select approved || ',' || blocked from contacts where id = {me}"
    ));
    ui.equals("approved still", flags.as_str(), "1,0")?;

    ui.step(
        "i edits my card: another address of mine, and my Slovak signature, Return a new line in \
         it; ⌘S saves",
    );
    ui.key_logs("i", "i edits me", &format!("editing contact {me}"))?;
    let fields = ui.at("en_US signature").zip(ui.at("sk_SK signature"));
    ui.check("a field for each signature", fields.is_some())?;
    let language = ui.at("contact language");
    ui.check("no language for me", language.is_none())?;
    ui.key("tab tab tab");
    ui.type_text("me@work.example");
    // Another address field under it now, the signatures lower.
    ui.wait(ms(100));
    let slovak = ui
        .at("sk_SK signature")
        .expect("the Slovak signature's field");
    ui.click(slovak);
    ui.key("cmd-a");
    ui.type_text("Ahoj");
    ui.log_mark();
    ui.key("enter");
    let saved = ui.log_since("saved contact");
    ui.check("Return there is a new line, nothing saved", !saved)?;
    ui.type_text("Ja");
    ui.wait(ms(300));
    ui.shot("editing-me");
    ui.key_logs("cmd-s", "⌘S saves it", &format!("saved contact {me}"))?;
    let saved = signature(ui, "sk_SK");
    ui.equals("my Slovak signature", saved.as_str(), "Ahoj\nJa")?;
    let english = signature(ui, "en_US");
    ui.equals(
        "the English one as it was",
        english.as_str(),
        "Best regards,\nMe",
    )?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "my new address, after the primary",
        saved.as_str(),
        "me@example.com me@work.example",
    )?;
    ui.wait(ms(300));
    let second = ui.at("address 1 on the card").is_some();
    ui.check("both on my card", second)?;
    ui.shot("edited-me");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    let other = ui.log_since("selected contact ");
    let card = ui.at(&format!("contact {me} in the list"));
    ui.check("me still selected there", !other && card.is_some())?;

    ui.step("My picture beside my message; a click on it shows my page, Escape the message");
    let sent = ui.sql(
        "select id from emails where role = 'sent' order by received_at desc, id desc limit 1",
    );
    ui.key_logs("cmd-2", "⌘2: Writings, on Sent", "showed tab sent")?;
    ui.key_logs(
        "enter",
        "Return opens my newest",
        &format!("opened email {sent}"),
    )?;
    ui.wait(ms(300));
    let picture = ui.at(&format!("picture of email {sent}"));
    ui.check("my picture beside it", picture.is_some())?;
    ui.shot("my-message");
    ui.log_mark();
    ui.click(picture.unwrap());
    let shown = ui.log_since(&format!("showed contact {me}"));
    ui.check("a click on it shows my page", shown)?;
    ui.key_logs(
        "escape",
        "Escape: the message",
        &format!("went back from contact {me}"),
    )?;

    ui.step("Settings has no signatures any more: a button shows my card");
    ui.log_mark();
    ui.menu(&ShowSettings);
    ui.wait(ms(300));
    let button = ui.at("my card button");
    ui.check("My card in Settings", button.is_some())?;
    ui.shot("settings");
    ui.log_mark();
    ui.click(button.unwrap());
    let shown = ui.log_since(&format!("showed contact {me}"));
    ui.check("a click on it shows my page", shown)?;
    Ok(())
}

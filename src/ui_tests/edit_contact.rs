//! Editing a contact: `i` on their page (or the card's Edit, or on the index), their name, another
//! address (the empty field at the end grows another), the primary made another, one taken off,
//! what's wrong said and nothing saved, Escape leaving it; an address that was someone else's
//! moving here with its mail; her picture, an image dropped on it (choosing one is macOS's panel,
//! which nothing reaches off screen), and taken off; a contact added by hand (New contact, `n`).

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let contact_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    let jana = contact_of(ui, "jana.novakova@zoznam.sk");
    let digest = contact_of(ui, "digest@rustdigest.org");
    let addresses = format!(
        "select group_concat(address, ' ') from \
         (select address from contact_addresses where contact_id = {jana} order by position)"
    );
    let name = format!("select name from contacts where id = {jana}");

    ui.step("i on her page edits her: her name, and another address in the empty field at the end");
    ui.key_logs("5", "5 shows the contacts", "showed tab contacts")?;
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
    ui.key_logs("i", "i edits her", &format!("editing contact {jana}"))?;
    ui.wait(Duration::from_millis(300));
    ui.shot("editing");
    ui.key("cmd-a");
    ui.type_text("Jana N.");
    ui.key("tab tab");
    ui.type_text("jana@work.example");
    let fields = ui.at("make primary 1").is_some();
    ui.check("the address typed can be made the primary", fields)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("editing-typed");
    ui.key_logs("enter", "Return saves it", &format!("saved contact {jana}"))?;
    let saved = ui.sql(&name);
    ui.equals("her name", saved.as_str(), "Jana N.")?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "her new address, after the primary",
        saved.as_str(),
        "jana.novakova@zoznam.sk jana@work.example",
    )?;
    let back = ui.log_since(&format!("loaded 2 emails for contact {jana}"));
    ui.check("back on her page, her mail under her card", back)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("edited");

    ui.step("The card's Edit: another made the primary, then the first taken off");
    let edit = ui.at("edit contact button").expect("the card's Edit");
    ui.log_mark();
    ui.click(edit);
    let editing = ui.log_since(&format!("editing contact {jana}"));
    ui.check("a click on Edit edits her too", editing)?;
    let primary = ui.at("make primary 1").expect("Make primary");
    ui.click(primary);
    ui.key_logs("cmd-s", "⌘S saves it", &format!("saved contact {jana}"))?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "the work address her primary",
        saved.as_str(),
        "jana@work.example jana.novakova@zoznam.sk",
    )?;
    ui.key("i");
    let remove = ui.at("remove address 0").expect("the primary's ×");
    ui.click(remove);
    ui.key_logs(
        "cmd-enter",
        "⌘Return saves it",
        &format!("saved contact {jana}"),
    )?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "the work address taken off (it never wrote: gone)",
        saved.as_str(),
        "jana.novakova@zoznam.sk",
    )?;
    let gone = ui.sql("select count(*) from contact_addresses where address = 'jana@work.example'");
    ui.equals("no one's", gone.as_str(), "0")?;

    ui.step("What isn't an address is said, and nothing saved; Escape leaves it as it was");
    ui.key("i tab cmd-a");
    ui.type_text("jana@");
    ui.key_logs(
        "enter",
        "Return says what's wrong",
        "couldn't save the contact: jana@ isn't an e-mail address.",
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("wrong-address");
    ui.key_logs(
        "escape",
        "Escape leaves it",
        &format!("cancelled editing contact {jana}"),
    )?;
    let saved = ui.sql(&addresses);
    ui.equals("nothing saved", saved.as_str(), "jana.novakova@zoznam.sk")?;

    ui.step("Someone else's address moves here, their mail with it, filed as hers");
    let issue = ui.id_of("This week in Rust: GPU-rendered UIs and faster builds");
    let place = ui.mailbox_of(issue);
    ui.equals("Rust Digest's issue in News", place.as_str(), "news")?;
    ui.key("i tab tab");
    ui.type_text("digest@rustdigest.org");
    ui.wait(Duration::from_millis(300));
    ui.shot("someone-elses");
    ui.key_logs("enter", "saved", &format!("saved contact {jana}"))?;
    let theirs = contact_of(ui, "digest@rustdigest.org");
    ui.equals("the address hers", theirs, jana.clone())?;
    let gone = ui.sql(&format!(
        "select count(*) from contacts where id = {digest}"
    ));
    ui.equals("Rust Digest's contact gone", gone.as_str(), "0")?;
    let place = ui.mailbox_of(issue);
    ui.equals(
        "its issue filed as hers is: Sort through",
        place.as_str(),
        "inbox",
    )?;
    let listed = ui.log_since(&format!("loaded 3 emails for contact {jana}"));
    ui.check("on her page, with hers", listed)?;

    ui.step("On the index, i edits the contact selected; Escape goes back to it");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    ui.key_logs("i", "i edits her", &format!("editing contact {jana}"))?;
    ui.key_logs(
        "escape",
        "Escape: back to the index",
        &format!("cancelled editing contact {jana}"),
    )?;
    let listed = ui.at(&format!("contact {jana} in the list")).is_some();
    ui.check("Jana selected there", listed)?;

    ui.step("Her picture: an image dropped on it, kept small and square as she's saved, on her cards and beside her mail; Remove takes it off");
    // A landscape picture: a sky over a field.
    let face = ui.file("landscape.png");
    image::RgbaImage::from_fn(900, 600, |_, y| {
        if y < 380 {
            image::Rgba([120, 180, 235, 255])
        } else {
            image::Rgba([90, 160, 70, 255])
        }
    })
    .save(&face)
    .expect("write the picture");
    let notes = ui.file("notes.txt");
    std::fs::write(&notes, "Not a picture").expect("write the notes");
    ui.key_logs("i", "i edits her", &format!("editing contact {jana}"))?;
    let at = ui.at("contact picture").expect("her picture");
    ui.log_mark();
    ui.drop_file(at, &notes);
    let said = ui.log_since("couldn't take the picture: That isn't a picture Waterway can read.");
    ui.check("a file that isn't a picture, dropped on it: said", said)?;
    ui.log_mark();
    ui.drop_file(at, &face);
    let taken = ui.log_since("took a picture: 256×256");
    ui.check("a picture dropped on it: taken, small and square", taken)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("picture-taken");
    let kept = ui.sql(&format!(
        "select picture is null from contacts where id = {jana}"
    ));
    ui.equals("not kept before she's saved", kept.as_str(), "1")?;
    ui.key_logs(
        "enter",
        "Return saves her",
        &format!("saved contact {jana}"),
    )?;
    let kept = ui.sql(&format!(
        "select length(picture) > 0 from contacts where id = {jana}"
    ));
    ui.equals("kept", kept.as_str(), "1")?;
    let drawn = ui.log_since(&format!("loaded the picture of contact {jana}"));
    ui.check("on her card on the index", drawn)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("index-picture");
    ui.key_logs("enter", "her page", &format!("showed contact {jana}"))?;
    ui.wait(Duration::from_millis(300));
    ui.shot("card-picture");
    ui.key_logs("g enter", "her newest message", "opened email")?;
    ui.wait(Duration::from_millis(300));
    ui.shot("picture-beside");
    ui.key("escape i");
    let remove = ui.at("remove picture").expect("Remove");
    ui.click(remove);
    ui.key_logs("enter", "saved", &format!("saved contact {jana}"))?;
    let kept = ui.sql(&format!(
        "select picture is null from contacts where id = {jana}"
    ));
    ui.equals("Remove takes it off", kept.as_str(), "1")?;

    ui.step("New contact on the index (or n) adds one by hand: known, their page shown");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    let button = ui.at("new contact button").expect("New contact");
    ui.log_mark();
    ui.click(button);
    let adding = ui.log_since("adding a contact");
    ui.check("a click on New contact: an empty editor", adding)?;
    ui.key_logs(
        "enter",
        "Return with nothing written says what's missing",
        "couldn't save the contact: A contact needs an address.",
    )?;
    ui.key_logs("escape", "Escape leaves it", "cancelled adding a contact")?;
    ui.key_logs("n", "n adds one too", "adding a contact")?;
    ui.type_text("Zuzana Malá");
    ui.key("tab");
    ui.type_text("zuzana@example.sk");
    ui.wait(Duration::from_millis(300));
    ui.shot("new-contact");
    ui.key_logs("enter", "Return adds her", "added contact ")?;
    let zuzana = contact_of(ui, "zuzana@example.sk");
    let shown = ui.log_since(&format!("showed contact {zuzana}"));
    ui.check("her page shows", shown)?;
    let known = ui.sql(&format!(
        "select approved from contacts where id = {zuzana}"
    ));
    ui.equals("known: approved", known.as_str(), "1")?;
    let empty = ui.log_since(&format!("loaded 0 emails for contact {zuzana}"));
    ui.check("nothing from her yet", empty)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("new-contact-page");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    let listed = ui.at(&format!("contact {zuzana} in the list")).is_some();
    ui.check("listed, under Z, selected", listed)
}

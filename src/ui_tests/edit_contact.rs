//! Editing a contact: `i` on their page (or the card's Edit, or on the index), their name, another
//! address (the empty field at the end grows another), one dragged by its handle above another and
//! moved with ⌥↓ and ⌥↑ (the empty field staying last), one taken off,
//! what's wrong said and nothing saved, Escape leaving it; an address that's someone else's
//! refused (an address is one contact's: merging is `merge`'s); her language, on her card and
//! picked in the editor; her picture, an image dropped on it (choosing one is macOS's panel,
//! which nothing reaches off screen), and taken off; a contact added by hand (New contact, at the
//! top right of the index, or `n`), and a logo as her picture, zoomed out past its edges, white
//! or see-through around it as its edges are.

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

    ui.step(
        "i on her page edits her: her name, the company she's with, and another address in the \
         empty field at the end",
    );
    ui.key_logs("$", "⇧4 shows the contacts", "showed tab contacts")?;
    ui.key_logs(
        "g l l l",
        "l to J, in Approved: Jana",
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
    ui.key("tab");
    ui.type_text("Acme s.r.o.");
    ui.key("tab tab");
    ui.type_text("jana@work.example");
    let handles = ui.at("address handle 0").is_some() && ui.at("address handle 1").is_some();
    ui.check("two addresses: each has a handle to move it by", handles)?;
    let none = ui.at("address handle 2").is_none();
    ui.check("the empty field at the end none", none)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("editing-typed");
    ui.key_logs("enter", "Return saves it", &format!("saved contact {jana}"))?;
    let saved = ui.sql(&name);
    ui.equals("her name", saved.as_str(), "Jana N.")?;
    let saved = ui.sql(&format!("select company from contacts where id = {jana}"));
    ui.equals("her company", saved.as_str(), "Acme s.r.o.")?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "her new address, after the first",
        saved.as_str(),
        "jana.novakova@zoznam.sk jana@work.example",
    )?;
    let back = ui.log_since(&format!("loaded 2 emails for contact {jana}"));
    ui.check("back on her page, her mail under her card", back)?;
    let company = ui.at("company on the card");
    let name_at = ui.at("name on the card");
    let address = ui.at("address 0 on the card");
    ui.check(
        "her company on her card, under her name, over her addresses",
        matches!((name_at, company, address), (Some(n), Some(c), Some(a)) if n.1 < c.1 && c.1 < a.1),
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("edited");

    ui.step("The card's Edit: the second dragged by its handle above the first, then saved");
    let edit = ui.at("edit contact button").expect("the card's Edit");
    ui.log_mark();
    ui.click(edit);
    let editing = ui.log_since(&format!("editing contact {jana}"));
    ui.check("a click on Edit edits her too", editing)?;
    ui.wait(Duration::from_millis(300));
    let handle = ui.at("address handle 1").expect("the second's handle");
    let first = ui.at("address field 0").expect("the first's field");
    // Past the first's middle, going up: it makes room.
    let over = (handle.0, first.1 - 6);
    ui.log_mark();
    ui.hold_and_drag(handle, over);
    let dragging = ui.log_since("dragging address 1");
    ui.check("the handle takes it", dragging)?;
    let moved = ui.log_since("moved address 1 to 0");
    ui.check("past the first's middle, it's first", moved)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("dragging");
    ui.release(over);
    let dropped = ui.log_since("dropped address 1 at 0");
    ui.check("let go, it stays there", dropped)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("dropped");
    ui.key_logs("cmd-s", "⌘S saves it", &format!("saved contact {jana}"))?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "the work address her first",
        saved.as_str(),
        "jana@work.example jana.novakova@zoznam.sk",
    )?;

    ui.step("⌥↓ and ⌥↑ move the address being typed in; the empty field at the end stays there");
    ui.key_logs("i", "i edits her", &format!("editing contact {jana}"))?;
    ui.key("tab tab");
    ui.key_logs(
        "alt-down",
        "⌥↓ moves the first down",
        "moved address 0 to 1",
    )?;
    ui.log_mark();
    ui.key("alt-down");
    let stays = !ui.log_since("moved address");
    ui.check("again, nothing: the empty field stays last", stays)?;
    ui.key_logs(
        "alt-up",
        "⌥↑ back up, the keyboard with it",
        "moved address 1 to 0",
    )?;
    ui.log_mark();
    ui.key("alt-up");
    let top = !ui.log_since("moved address");
    ui.check("again, nothing: it's first", top)?;
    ui.key_logs(
        "escape",
        "Escape leaves it",
        &format!("cancelled editing contact {jana}"),
    )?;
    let saved = ui.sql(&addresses);
    ui.equals(
        "as it was",
        saved.as_str(),
        "jana@work.example jana.novakova@zoznam.sk",
    )?;

    ui.step("The first taken off");
    ui.key("i");
    let remove = ui.at("remove address 0").expect("the first's ×");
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
    ui.key("i tab tab cmd-a");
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

    ui.step("Someone else's address is refused: an address is one contact's");
    let issue = ui.id_of("This week in Rust: GPU-rendered UIs and faster builds");
    ui.key("i tab tab tab");
    ui.type_text("digest@rustdigest.org");
    ui.wait(Duration::from_millis(300));
    ui.shot("someone-elses");
    ui.key_logs(
        "enter",
        "Return says whose it is",
        "couldn't save the contact: digest@rustdigest.org is Rust Digest's already. To make them \
         one, merge them on the index.",
    )?;
    let theirs = contact_of(ui, "digest@rustdigest.org");
    ui.equals("the address still Rust Digest's", theirs, digest.clone())?;
    let place = ui.mailbox_of(issue);
    ui.equals("its issue still in News", place.as_str(), "news")?;
    ui.key_logs(
        "escape",
        "Escape leaves it",
        &format!("cancelled editing contact {jana}"),
    )?;
    let saved = ui.sql(&addresses);
    ui.equals("nothing saved", saved.as_str(), "jana.novakova@zoznam.sk")?;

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

    ui.step(
        "Her language on her card: Slovenčina, for .sk; the editor's Language picks English, a \
         rule for her address as she's saved, her card saying so",
    );
    let rule = "select language from language_rules where pattern = 'jana.novakova@zoznam.sk'";
    ui.key_logs(
        "enter",
        "Return opens her page",
        &format!("showed contact {jana}"),
    )?;
    ui.wait(Duration::from_millis(300));
    let language = ui.at("language on the card");
    let status = ui.at("address 0 on the card");
    ui.check(
        "her language on her card, under her address",
        matches!((status, language), (Some(a), Some(l)) if a.1 < l.1),
    )?;
    ui.shot("language");
    ui.key_logs("i", "i edits her", &format!("editing contact {jana}"))?;
    let button = ui
        .at("contact language")
        .expect("her language in the editor");
    ui.log_mark();
    ui.click(button);
    let picked = ui.log_since("picked en_US for the contact");
    ui.check("a click picks the next: English", picked)?;
    ui.wait(Duration::from_millis(300));
    ui.shot("language-picked");
    ui.key_logs("cmd-s", "⌘S saves it", &format!("saved contact {jana}"))?;
    let saved = ui.sql(rule);
    ui.equals("mail to her starts in English", saved.as_str(), "en_US")?;
    ui.wait(Duration::from_millis(300));
    ui.shot("language-saved");
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;

    ui.step(
        "Her picture: an image dropped on it, moved and zoomed under a circle, what's in it kept \
         small and square as she's saved, on her cards and beside her mail; Remove takes it off",
    );
    // A landscape picture in three bands, red, green and blue, to see where the circle was.
    let face = ui.file("landscape.png");
    let (red, green, blue) = ([220, 80, 60, 255], [90, 160, 70, 255], [70, 120, 220, 255]);
    image::RgbaImage::from_fn(900, 600, |x, _| {
        image::Rgba(match x {
            0..300 => red,
            300..600 => green,
            _ => blue,
        })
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
    let cropping = ui.log_since("cropping a picture: 900×600");
    ui.check(
        "a picture dropped on it: under a circle, to move and zoom",
        cropping,
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("crop");
    // The editor's own keys do nothing under it: she isn't saved, nor the keyboard moved.
    ui.log_mark();
    ui.key("cmd-s cmd-enter tab");
    ui.wait(Duration::from_millis(300));
    let saved = ui.log_since("saved contact");
    ui.check("⌘S, ⌘Return and Tab aren't the editor's then", !saved)?;
    let still = ui.at("picture crop").is_some();
    ui.check("the picture still under its circle", still)?;
    ui.key_logs(
        "escape",
        "Escape cancels it",
        "cancelled cropping the picture",
    )?;
    let taken = ui.log_since("took a picture");
    ui.check("nothing taken", !taken)?;
    ui.drop_file(at, &face);
    // The slider, near its right end, then = as far as it goes: zoomed in all the way.
    let slider = ui.at("zoom slider").expect("the zoom slider");
    ui.click((slider.0 + 95, slider.1));
    ui.key_logs("=", "= zooms in", "key =: picture_crop::ZoomIn")?;
    ui.key_logs(
        "- =",
        "- zooms out (and = in again)",
        "key -: picture_crop::ZoomOut",
    )?;
    // Dragged right: the circle goes left on it, onto the red.
    let view = ui.at("picture crop").expect("the picture");
    ui.drag(view, (view.0 + 200, view.1));
    ui.wait(Duration::from_millis(300));
    ui.shot("crop-moved");
    let done = ui.at("crop done button").expect("Done");
    ui.log_mark();
    ui.click(done);
    let cropped = ui.log_since("cropped the picture at zoom 5.00: 120×120 at 290,240");
    ui.check(
        "Done: the circle where it was put, zoomed in all the way",
        cropped,
    )?;
    let taken = ui.log_since("took a picture: 120×120");
    ui.check("kept square, as big as it was (never blown up)", taken)?;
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
    let picture: Vec<u8> = rusqlite::Connection::open(&ui.db)
        .unwrap()
        .query_row(
            "select picture from contacts where id = ?1",
            [&jana],
            |row| row.get(0),
        )
        .unwrap_or_default();
    let pixels = image::load_from_memory(&picture)
        .map(|image| image.to_rgba8())
        .ok();
    // 10 of its 120 pixels across red, the rest green.
    let at = |x| pixels.as_ref().map(|pixels| pixels.get_pixel(x, 60).0);
    ui.check(
        "what was in the circle: the red's edge on the left, the green",
        at(3) == Some(red) && at(60) == Some(green) && at(117) == Some(green),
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
    // Her photos, and my answer: a thread (the sheet of a thread's message says where it is).
    let message: i64 = ui.id_of("Fotky z výletu");
    ui.key("g");
    for _ in 0..5 {
        if ui.selected() == Some(message) {
            break;
        }
        ui.key("j");
    }
    ui.key_logs(
        "enter",
        "her photos, in their thread",
        &format!("opened email {message}"),
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("picture-beside");
    let sheet = |ui: &Ui| {
        let at = ui
            .at(&format!("email {message} in its thread"))
            .expect("her message's sheet (14 down from its top)");
        at.1 - 14
    };
    let top = sheet(ui);
    let picture = ui
        .at(&format!("picture of email {message}"))
        .expect("her picture beside her message");
    let below_top = picture.1 - top;
    ui.check(
        &format!(
            "her picture beside her message, {} across, centred on the sheet's first line (its \
             middle {below_top} down)",
            crate::margin::PICTURE
        ),
        (below_top - (crate::margin::PICTURE_TOP + crate::margin::PICTURE / 2.) as i32).abs() <= 1,
    )?;
    let name = ui
        .at(&format!("name of email {message}"))
        .expect("her name beside it");
    ui.check(
        "her name under it",
        name.1 - top > crate::margin::PICTURE as i32,
    )?;
    let face = ui.is_face(picture, crate::margin::PICTURE);
    ui.check("hers, not her face", !face)?;
    ui.log_mark();
    ui.click(picture);
    let shown = ui.log_since(&format!("showed contact {jana}"));
    ui.check("a click on it shows her page", shown)?;
    ui.key("i");
    let remove = ui.at("remove picture").expect("Remove");
    ui.click(remove);
    ui.key_logs("enter", "saved", &format!("saved contact {jana}"))?;
    let kept = ui.sql(&format!(
        "select picture is null from contacts where id = {jana}"
    ));
    ui.equals("Remove takes it off", kept.as_str(), "1")?;
    ui.log_mark();
    ui.key_logs(
        "escape",
        "back to her message",
        &format!("went back from contact {jana}"),
    )?;
    ui.wait(Duration::from_millis(300));
    let picture = ui
        .at(&format!("picture of email {message}"))
        .expect("a picture beside it still");
    let face = ui.is_face(picture, crate::margin::PICTURE);
    ui.check(
        "her face beside it now, in her colors (not a silhouette)",
        face,
    )?;
    ui.shot("face-beside");
    ui.key_logs("escape", "back to her page", "showed list")?;

    ui.step(
        "New contact, at the top right of the index, on its title's line (or n), adds one by \
         hand: known, their page shown",
    );
    ui.key_logs("escape", "Escape: the index", "showed contacts")?;
    let button = ui.at("new contact button").expect("New contact");
    // The title's position is its underline's, under its line.
    let title = ui.at("title approved").expect("the index's title");
    let above = title.1 - button.1;
    ui.check(
        "on the title's line, right of it",
        (10..40).contains(&above) && button.0 > title.0 + 200,
    )?;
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
    ui.key("tab tab");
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
    ui.check("listed, under Z, selected", listed)?;

    ui.step(
        "A logo with no room around it, zoomed out past its edges: its background around it, \
         white as its edges are, as it's kept; see-through, it stays so",
    );
    let (black, white, clear) = ([20, 20, 20, 255], [255; 4], [0; 4]);
    for (name, background, said) in [
        ("logo.png", white, "#ffffffff"),
        ("clear-logo.png", clear, "#00000000"),
    ] {
        // Black from its top to its bottom, in its middle: touching its edges.
        let path = ui.file(name);
        image::RgbaImage::from_fn(300, 100, |x, _| {
            image::Rgba(if (100..200).contains(&x) {
                black
            } else {
                background
            })
        })
        .save(&path)
        .expect("write the logo");
        ui.key_logs("i", "i edits her", &format!("editing contact {zuzana}"))?;
        let at = ui.at("contact picture").expect("her picture");
        ui.log_mark();
        ui.drop_file(at, &path);
        let cropping = ui.log_since("cropping a picture: 300×100");
        ui.check(&format!("{name} dropped on it, under its circle"), cropping)?;
        let found = ui.log_since(&format!("its background: {said}"));
        ui.check(&format!("its background: {said}"), found)?;
        // The slider near its left end, then - as far as it goes: twice its height across.
        let slider = ui.at("zoom slider").expect("the zoom slider");
        ui.click((slider.0 - 95, slider.1));
        ui.key_logs("-", "- zooms out", "key -: picture_crop::ZoomOut")?;
        ui.wait(Duration::from_millis(300));
        ui.shot(&format!("crop-{}", name.trim_end_matches(".png")));
        let done = ui.at("crop done button").expect("Done");
        ui.log_mark();
        ui.click(done);
        let cropped = ui.log_since("cropped the picture at zoom 0.50: 200×200 at 50,-50");
        ui.check(
            "Done: zoomed out all the way, past its top and bottom",
            cropped,
        )?;
        ui.key_logs(
            "enter",
            "Return saves her",
            &format!("saved contact {zuzana}"),
        )?;
        let picture: Vec<u8> = rusqlite::Connection::open(&ui.db)
            .unwrap()
            .query_row(
                "select picture from contacts where id = ?1",
                [&zuzana],
                |row| row.get(0),
            )
            .unwrap_or_default();
        let pixels = image::load_from_memory(&picture)
            .map(|image| image.to_rgba8())
            .ok();
        let at = |x, y| pixels.as_ref().map(|pixels| pixels.get_pixel(x, y).0);
        ui.check(
            "kept: the logo in the middle, its background past its top, beside it and in the \
             corners",
            at(100, 100) == Some(black)
                && at(100, 10) == Some(background)
                && at(10, 100) == Some(background)
                && at(3, 3) == Some(background),
        )?;
    }
    ui.wait(Duration::from_millis(300));
    ui.shot("logo-kept");
    Ok(())
}

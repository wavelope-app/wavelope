//! A right-click on an image drawn in a message's text: its menu, at the mouse. Nothing on the
//! text around it; a key closes it and does nothing else (`a` archives nothing, Escape doesn't
//! leave the message). Save to Downloads, a copy there under its file's name (again: the next
//! name); Open Image in Browser (off screen, only said); Use as Contact's Picture, the sender's
//! page with the editor over it and the image under its circle, kept as she's saved. A new
//! sender's images are chips: no menu. On a square icon only, Ignore Images This Size and
//! Smaller: it's left out, Settings' Reading says its size, and 0 typed there shows it again.

use std::time::Duration;

use super::attachments::{PHOTOS, photo_files, select};
use super::{Checked, Ui};

/// What `PHOTOS`' photo is.
const PHOTO: &[u8] = include_bytes!("../../assets/sample/weekly-byte-hero.png");

/// A message with a square icon, 48 pixels (its HTML doesn't say), in a link of its own.
const ICONS: &str = r#"<p>Our new icons are in.</p>
<p><a href="https://mastodon.example/@acme"><img src="cid:icon@acme-design.com" alt="Mastodon"></a></p>
<p>Maria</p>"#;

/// Right-clicks the photo, then its menu's item `code` (`save to downloads`).
fn pick(ui: &mut Ui, code: &str) -> Checked {
    let picture = ui.at("image cid:photo@hey.com").expect("the photo");
    ui.right_click(picture);
    ui.wait(Duration::from_millis(100));
    let item = ui.at(&format!("image menu: {code}"));
    ui.check(&format!("its menu has {code}"), item.is_some())?;
    ui.log_mark();
    ui.click(item.unwrap());
    let picked = ui.log_since(&format!("image menu: {code} image cid:photo@hey.com"));
    ui.check(&format!("{code}, picked"), picked)
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step(
        "An approved sender's photo: a right-click on it opens its menu, one on the text nothing; a key closes it and does nothing else",
    );
    let (photos, _) = ui.deliver_html(
        "maria@acme-design.com",
        "Site photos",
        PHOTOS,
        &photo_files(),
    );
    let found = select(ui, photos);
    ui.check("the message, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {photos}"),
    )?;
    ui.wait(ms(300));
    let drawn = ui.log_has("drew image cid:photo@hey.com");
    ui.check("the photo is drawn", drawn)?;
    let text = ui.at(&format!("text of email {photos}")).expect("its text");
    ui.log_mark();
    ui.right_click(text);
    let opened = ui.log_since("opened the menu of image");
    ui.check("a right-click on the text: no menu", !opened)?;
    let picture = ui.at("image cid:photo@hey.com");
    ui.check("the photo is on the page", picture.is_some())?;
    ui.right_click(picture.unwrap());
    let opened = ui.log_since("opened the menu of image cid:photo@hey.com");
    ui.check("a right-click on the photo: its menu", opened)?;
    ui.wait(ms(100));
    for code in ["open in browser", "use as picture", "save to downloads"] {
        let item = ui.at(&format!("image menu: {code}"));
        ui.check(&format!("{code}, in it"), item.is_some())?;
    }
    let ignore = ui.at("image menu: ignore this size");
    ui.check("not ignore this size: it isn't square", ignore.is_none())?;
    ui.shot("image-menu");
    let drawer = ui.drawer_of(photos);
    ui.log_mark();
    ui.key("a");
    let closed = ui.log_since("closed the image menu");
    ui.check("a closes it", closed)?;
    let after = ui.drawer_of(photos);
    ui.equals("and archives nothing", after.as_str(), drawer.as_str())?;
    ui.right_click(picture.unwrap());
    ui.log_mark();
    ui.key("escape");
    let closed = ui.log_since("closed the image menu");
    ui.check("Escape closes it", closed)?;
    let left = ui.log_since("showed list");
    ui.check("and leaves the message open", !left)?;

    ui.step("Save to Downloads: a copy there, under its file's name; again, the next name");
    let downloads = ui.dir.join("Downloads");
    pick(ui, "save to downloads")?;
    ui.wait(ms(300));
    let copy = downloads.join("IMG_4278.jpg");
    let saved = ui.log_since("saved image cid:photo@hey.com as ");
    ui.check("saved", saved)?;
    ui.check("under its file's name", copy.exists())?;
    let same = std::fs::read(&copy).ok().as_deref() == Some(PHOTO);
    ui.check("the photo as it came", same)?;
    pick(ui, "save to downloads")?;
    ui.wait(ms(300));
    let again = downloads.join("IMG_4278-2.jpg");
    ui.check("again: the next name, never over it", again.exists())?;

    ui.step("Open Image in Browser: off screen, only said");
    pick(ui, "open in browser")?;
    let said = ui.log_since("opened image cid:photo@hey.com in the browser");
    ui.check("said", said)?;

    ui.step(
        "Use as Contact's Picture: the editor over her message, the photo under its circle; Done and Return keep it, and her message is back, scrolled where it was",
    );
    let maria =
        ui.sql("select contact_id from contact_addresses where address = 'maria@acme-design.com'");
    let place = "image cid:photo@hey.com";
    let top = ui.at(place).expect("the photo's place");
    ui.scroll(top, -30, 4, 16);
    ui.wait(ms(400));
    let scrolled = ui.at(place).expect("the photo's place");
    ui.check("the page scrolled down a little", scrolled.1 < top.1)?;
    pick(ui, "use as picture")?;
    ui.wait(ms(300));
    let page = ui.log_since(&format!("showed contact {maria}"));
    ui.check("not her page", !page)?;
    for (what, line) in [
        ("the editor", format!("editing contact {maria}")),
        (
            "the photo under its circle",
            "cropping a picture: 1200×600".to_string(),
        ),
    ] {
        let logged = ui.log_since(&line);
        ui.check(what, logged)?;
    }
    ui.shot("picture-crop");
    let done = ui.at("crop done button").expect("Done");
    ui.click(done);
    let taken = ui.log_since("took a picture");
    ui.check("Done takes it", taken)?;
    ui.key_logs(
        "enter",
        "Return saves her",
        &format!("saved contact {maria}"),
    )?;
    let kept = ui.sql(&format!(
        "select length(picture) > 0 from contacts where id = {maria}"
    ));
    ui.equals("her picture, kept", kept.as_str(), "1")?;
    let list = ui.log_since("showed list");
    ui.check("not the list", !list)?;
    // Where it's drawn now: logged only as it changes.
    ui.wait(ms(400));
    ui.shot("her-picture");
    let shown = ui.at(place);
    ui.equals(
        "her message again, scrolled where it was",
        shown,
        Some(scrolled),
    )?;
    ui.right_click(scrolled);
    let opened = ui.log_since("opened the menu of image cid:photo@hey.com");
    ui.check("the photo's there under the mouse", opened)?;
    ui.key("escape");

    ui.step("A new sender's photos are chips: a right-click there opens nothing");
    ui.key("escape");
    let (theirs, _) = ui.deliver_html(
        "someone@new-sender.example",
        "Site photos",
        PHOTOS,
        &photo_files(),
    );
    let found = select(ui, theirs);
    ui.check("their message, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {theirs}"),
    )?;
    ui.wait(ms(300));
    let text = ui.at(&format!("text of email {theirs}")).expect("its text");
    ui.log_mark();
    // Down the text, over the chips under its first line.
    for step in 0..12 {
        ui.right_click((text.0 + 20, text.1 + step * 12));
    }
    let opened = ui.log_since("opened the menu of image");
    ui.check("no menu", !opened)?;

    ui.step(
        "Ignore Images This Size and Smaller, on a square icon: it's left out, in every message from then on",
    );
    ui.key("escape");
    let icon_file = (
        "mastodon.png",
        "image/png",
        include_bytes!("../../assets/sample/weekly-byte-mastodon.png").as_slice(),
        Some("icon@acme-design.com"),
    );
    let (icons, _) = ui.deliver_html("maria@acme-design.com", "New icons", ICONS, &[icon_file]);
    let found = select(ui, icons);
    ui.check("her message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {icons}"))?;
    ui.wait(ms(300));
    let drawn = ui.log_has("drew image cid:icon@acme-design.com");
    ui.check("the icon, 48 pixels, bigger than 32: drawn", drawn)?;
    let icon = ui.at("image cid:icon@acme-design.com").expect("the icon");
    ui.right_click(icon);
    ui.wait(ms(100));
    let item = ui.at("image menu: ignore this size");
    ui.check("its menu has ignore this size", item.is_some())?;
    ui.shot("image-menu-square");
    ui.log_mark();
    ui.click(item.unwrap());
    ui.wait(ms(300));
    for (what, line) in [
        (
            "picked",
            "ignoring square images up to 48 pixels, as image cid:icon@acme-design.com",
        ),
        ("up to 48 now", "square images left out up to 48 pixels"),
        (
            "the icon, left out",
            "skipped image cid:icon@acme-design.com: 48×48, a small square",
        ),
    ] {
        let logged = ui.log_since(line);
        ui.check(what, logged)?;
    }
    let saved = ui.sql("select value from settings where key = 'small_squares'");
    ui.equals("saved", saved.as_str(), "48")?;
    ui.shot("square-left-out");

    ui.step(
        "Settings' Reading says 48; 0 typed there shows it again; 200 isn't taken, what was typed before it kept",
    );
    ui.key("escape");
    ui.key_logs("cmd-,", "⌘, shows the settings", "showed settings")?;
    ui.wait(ms(300));
    // Down to Reading, the last of them. The mouse is over the middle of the page, as the field may
    // be below the window's edge: a window is no taller than the display.
    ui.scroll((640, 480), -400, 2, 50);
    let Some(field) = ui.at("small squares field") else {
        return ui.check("the field is drawn", false);
    };
    ui.shot("settings-small-squares");
    ui.click(field);
    ui.key("cmd-a");
    ui.log_mark();
    ui.type_text("0");
    let none = ui.log_since("square images left out up to 0 pixels");
    ui.check("0: none left out", none)?;
    let saved = ui.sql("select value from settings where key = 'small_squares'");
    ui.equals("saved", saved.as_str(), "0")?;
    ui.key("cmd-a");
    ui.log_mark();
    ui.type_text("200");
    ui.wait(ms(300));
    let refused = ui.log_since("small squares not taken: 200");
    ui.check("200: not taken", refused)?;
    let kept = ui.sql("select value from settings where key = 'small_squares'");
    ui.equals("20, typed on the way, kept", kept.as_str(), "20")?;
    ui.shot("settings-small-squares-too-big");
    ui.key("cmd-a");
    ui.type_text("0");
    ui.key_logs("escape", "Escape leaves the settings", "showed list")?;
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    let drawn = ui.log_since("drew image cid:icon@acme-design.com");
    ui.check("her message again: the icon is drawn", drawn)
}

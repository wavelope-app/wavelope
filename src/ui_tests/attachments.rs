//! Attachments (doc/attachments.md, Phase 7.7). Reading: a photo in the text that names its file
//! (as HEY writes one, its alt text its name) is drawn and listed under the text too; an inline
//! image that doesn't load is a chip and listed; a newsletter's logo isn't, whether its images
//! load or not (from a new sender, nothing loads: still not listed); a double-click on a drawn
//! photo opens it.
//!
//! Writing: files from the panel (a test hook gives its paths: none opens off screen), a folder
//! refused; a file dropped on the sheet, the box showing where while it's dragged over; an image
//! pasted, as `Image.png`; the keys into the box from the text's last line, along it, ⌫
//! removing one, back to the text; the server's limit known, the file over it red and Send
//! refused; closed, the draft keeps its files. A forward of the photos carries the photo and the
//! PDF in its box (and the images its text shows, unlisted); one removed with its × before it's
//! first saved isn't kept.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, FileDropEvent, Image, ImageFormat, px};

use super::{Checked, MAIL, Ui};

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
pub(super) fn select(ui: &mut Ui, id: i64) -> bool {
    ui.key("g");
    for _ in 0..30 {
        if ui.selected() == Some(id) {
            return true;
        }
        ui.key("j");
    }
    false
}

/// A message with a photo named by its file, one that can't be decoded, a logo, and a PDF.
pub(super) const PHOTOS: &str = r#"<p>The photos from this morning:</p>
<p><img src="cid:photo@hey.com" alt="IMG_4278.jpg"></p>
<p>And the plan:</p><p><img src="cid:plan@hey.com" alt="Plan"></p>
<p><img src="cid:logo@acme-design.com" alt="Acme Design"></p>"#;

/// The files `PHOTOS` comes with.
pub(super) fn photo_files() -> [(
    &'static str,
    &'static str,
    &'static [u8],
    Option<&'static str>,
); 4] {
    [
        (
            "IMG_4278.jpg",
            "image/png",
            include_bytes!("../../assets/sample/weekly-byte-hero.png"),
            Some("photo@hey.com"),
        ),
        (
            "plan.png",
            "image/png",
            b"not a picture",
            Some("plan@hey.com"),
        ),
        (
            "logo.png",
            "image/png",
            include_bytes!("../../assets/sample/weekly-byte-logo.png"),
            Some("logo@acme-design.com"),
        ),
        ("notes.pdf", "application/pdf", b"%PDF-1.4 notes", None),
    ]
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step(
        "An approved sender's photos: the one that names its file drawn and listed, the one that can't be decoded a chip and listed, the logo drawn alone; a double-click on the photo opens it",
    );
    let files = photo_files();
    let (photos, ids) = ui.deliver_html("maria@acme-design.com", "Site photos", PHOTOS, &files);
    let [photo, plan, logo, notes] = ids[..] else {
        unreachable!()
    };
    let found = select(ui, photos);
    ui.check("the message, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {photos}"),
    )?;
    ui.wait(ms(300));
    for (what, line) in [
        ("the photo is drawn", "drew image cid:photo@hey.com"),
        ("the logo too", "drew image cid:logo@acme-design.com"),
        (
            "the plan can't be decoded: listed",
            &format!("inline image plan@hey.com of email {photos} failed: listed"),
        ),
    ] {
        let logged = ui.log_has(line);
        ui.check(what, logged)?;
    }
    let listed = |ui: &Ui, id: i64| ui.at(&format!("attachment {id}")).is_some();
    ui.check("the photo is listed: it names its file", listed(ui, photo))?;
    ui.check("the plan is listed: it didn't load", listed(ui, plan))?;
    ui.check("the PDF is", listed(ui, notes))?;
    ui.check("the logo isn't: it's no file of hers", !listed(ui, logo))?;
    ui.shot("photos-listed");
    let picture = ui.at("image cid:photo@hey.com");
    ui.check("the photo is on the page", picture.is_some())?;
    ui.log_mark();
    ui.double_click(picture.unwrap());
    let opened = ui.log_since("opened picture cid:photo@hey.com");
    ui.check(
        "a double-click on it opens it, as one on its row does",
        opened,
    )?;

    // Hers, to forward.
    let forwarded = (photos, photo, notes);

    ui.step(
        "The same from a new sender: nothing loads, the images are chips, and what's listed is the same but the plan, which never failed",
    );
    ui.key("escape");
    let (theirs, ids) =
        ui.deliver_html("someone@new-sender.example", "Site photos", PHOTOS, &files);
    let [photo, plan, logo, notes] = ids[..] else {
        unreachable!()
    };
    let found = select(ui, theirs);
    ui.check("their message, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {theirs}"),
    )?;
    ui.wait(ms(300));
    let drew = ui.log_since("drew image");
    ui.check("nothing's drawn", !drew)?;
    ui.check("the photo is listed", listed(ui, photo))?;
    ui.check("the PDF is", listed(ui, notes))?;
    ui.check(
        "the logo isn't, a chip in the text: what's listed goes by the message",
        !listed(ui, logo),
    )?;
    ui.check(
        "nor the plan, which didn't fail: it never loaded",
        !listed(ui, plan),
    )?;
    ui.shot("new-sender-photos");

    disguised(ui)?;
    writing(ui)?;
    forwarding(ui, forwarded)
}

/// A file that isn't a picture, shown as one in the text.
fn disguised(ui: &mut Ui) -> Checked {
    ui.step(
        "A new sender's program under an image's chip: a click on the chip opens nothing and says why; the file is listed, to open by its name",
    );
    ui.key("escape");
    let files: [(&str, &str, &[u8], Option<&str>); 1] = [(
        "photo.command",
        "image/png",
        b"#!/bin/sh",
        Some("photo@new-sender.example"),
    )];
    let html =
        r#"<p><img src="cid:photo@new-sender.example" alt="See the photo"> of the garden.</p>"#;
    let (id, ids) = ui.deliver_html("someone@new-sender.example", "A photo", html, &files);
    let found = select(ui, id);
    ui.check("their message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {id}"))?;
    ui.wait(Duration::from_millis(300));
    let row = ui.at(&format!("attachment {}", ids[0]));
    ui.check("the file is listed", row.is_some())?;
    let chip = ui.at(&format!("text of email {id}"));
    ui.check("the chip in the text", chip.is_some())?;
    ui.log_mark();
    ui.click(chip.unwrap());
    let refused = ui.log_since(&format!("attachment {} is no picture: not opened", ids[0]));
    ui.check("a click on it is refused", refused)?;
    let opened = ui.log_since("opened attachment");
    ui.check("nothing's opened", !opened)?;
    ui.shot("disguised-attachment");
    ui.log_mark();
    ui.double_click(ui.at(&format!("attachment {}", ids[0])).unwrap());
    let opened = ui.log_since(&format!("opened attachment {}", ids[0]));
    ui.check("a double-click on its row opens it, as any file", opened)
}

/// The attachments of draft `id`: their names, in order.
fn names(ui: &Ui, id: &str) -> String {
    ui.sql(&format!(
        "select group_concat(name, ', ') from (select name from attachments \
         where email_id = {id} order by id)"
    ))
}

fn writing(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step(
        "A new message: files from the panel, a folder refused; a file dropped on the sheet, the box showing where as it's dragged over; an image pasted",
    );
    ui.key("escape");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    // The tabs' pill done sliding over to Writings.
    ui.wait(ms(600));
    ui.type_text("maria@acme-design.com");
    ui.key("tab");
    ui.type_text("Plans for Thursday");
    ui.key("tab");
    ui.type_text("Hi Maria, the plan and the photos.");
    let plan = ui.file("floor-plan.pdf");
    std::fs::write(&plan, b"%PDF-1.4 the floor plan").unwrap();
    let folder = ui.file("Photos");
    std::fs::create_dir_all(&folder).unwrap();
    let given: Vec<PathBuf> = vec![plan.clone(), folder];
    ui.cx
        .update(|cx| cx.set_global(crate::compose::PanelFiles(given)));
    ui.log_mark();
    ui.key("cmd-shift-a");
    let panel = ui.log_since("compose: the panel gave 2 files");
    ui.check(
        "⇧⌘A opens the panel, which gives a file and a folder",
        panel,
    )?;
    let draft = ui.sql(&format!(
        "select id from {MAIL} where mailbox = 'drafts' and subject = 'Plans for Thursday'"
    ));
    ui.check("the draft, saved to attach to", !draft.is_empty())?;
    ui.equals(
        "the file attached",
        names(ui, &draft),
        "floor-plan.pdf".into(),
    )?;
    let refused = ui.log_since("couldn't attach a file: A folder can't be attached");
    ui.check("the folder refused, and said why under the rows", refused)?;
    let copied = ui.sql(&format!(
        "select path from attachments where email_id = {draft}"
    ));
    ui.check(
        "copied beside the database, at once",
        copied.contains("/Attachments/") && std::path::Path::new(&copied).exists(),
    )?;
    let first = ui.sql(&format!(
        "select id from attachments where email_id = {draft}"
    ));
    let row = ui.at(&format!("compose attachment {first}"));
    ui.check("its row in the box", row.is_some())?;
    let paperclip = ui.at("band attach");
    ui.check("the paperclip on the band", paperclip.is_some())?;
    ui.shot("writing-one-file");

    let photo = ui.file("IMG_4282.png");
    std::fs::write(
        &photo,
        include_bytes!("../../assets/sample/weekly-byte-hero.png"),
    )
    .unwrap();
    let over = ui.at("compose attachments").unwrap();
    // Dragged over the sheet: the box says where they'll go.
    let position = gpui::point(px(over.0 as f32), px(over.1 as f32));
    let paths = ExternalPaths(vec![photo.clone()].into());
    ui.cx
        .simulate_mouse_move(ui.window, position, None, Default::default());
    ui.cx
        .simulate_event(ui.window, FileDropEvent::Entered { position, paths });
    ui.settle();
    ui.cx
        .simulate_event(ui.window, FileDropEvent::Pending { position });
    ui.settle();
    ui.shot("writing-dropping");
    ui.cx.simulate_event(ui.window, FileDropEvent::Exited);
    ui.settle();
    ui.log_mark();
    ui.drop_file(over, &photo);
    let dropped = ui.log_since("compose: dropped 1 files");
    ui.check("dropped on the sheet, it's attached", dropped)?;
    ui.equals(
        "both files, in order",
        names(ui, &draft),
        "floor-plan.pdf, IMG_4282.png".into(),
    )?;

    let image = Image {
        format: ImageFormat::Png,
        bytes: include_bytes!("../../assets/sample/weekly-byte-logo.png").to_vec(),
        id: 1,
    };
    ui.cx.write_to_clipboard(ClipboardItem {
        entries: vec![ClipboardEntry::Image(image)],
    });
    ui.log_mark();
    ui.key("cmd-v");
    let pasted = ui.log_since("compose: pasted an image");
    ui.check("an image pasted in the text is attached", pasted)?;
    ui.equals(
        "as Image.png",
        names(ui, &draft),
        "floor-plan.pdf, IMG_4282.png, Image.png".into(),
    )?;
    let text = ui.sql(&format!("select body from {MAIL} where id = {draft}"));
    ui.check(
        "the text as it was",
        text.trim() == "Hi Maria, the plan and the photos.",
    )?;
    ui.wait(ms(300));
    ui.shot("writing-three-files");

    ui.step(
        "The keys: ↓ from the text's last line into the box, along it, ⌫ removing a file for good, ↑ from the first row back to the text",
    );
    ui.key_logs(
        "down",
        "↓ from the last line",
        "compose: keys on the attachments",
    )?;
    ui.key_logs("down", "↓ along the rows", "compose: attachment row 1")?;
    ui.shot("writing-keys-on-a-row");
    let second = ui.sql(&format!(
        "select id from attachments where email_id = {draft} and name = 'IMG_4282.png'"
    ));
    ui.key_logs(
        "backspace",
        "⌫ removes the photo",
        &format!("compose: removed attachment {second}"),
    )?;
    ui.equals(
        "gone from the draft",
        names(ui, &draft),
        "floor-plan.pdf, Image.png".into(),
    )?;
    ui.key("j");
    let moved = ui.log_since("opened email");
    ui.check("j is nothing in the box: the thread stays", !moved)?;
    ui.key("up");
    ui.key_logs(
        "up",
        "↑ from the first row",
        "compose: keys back in the text",
    )?;
    ui.type_text(" Thanks!");
    ui.wait(ms(800));
    let text = ui.sql(&format!("select body from {MAIL} where id = {draft}"));
    ui.check(
        "typed at the text's end",
        text.trim() == "Hi Maria, the plan and the photos. Thanks!",
    )?;

    ui.step(
        "The server's limit known: what's over it is red and said under the rows, and Send is refused till it's removed",
    );
    ui.execute(
        "INSERT OR REPLACE INTO sync_state (key, value) VALUES ('max_size_attachments', '100')",
    );
    ui.key("left");
    ui.wait(ms(100));
    ui.shot("writing-too-large");
    ui.key_logs("cmd-enter", "⌘Return", "refused sending: its attachments")?;
    let still = ui.sql(&format!("select mailbox from {MAIL} where id = {draft}"));
    ui.equals("still a draft", still, "drafts".into())?;
    ui.execute("DELETE FROM sync_state WHERE key = 'max_size_attachments'");

    ui.step("Closed, the draft keeps its files");
    ui.key_logs("escape", "Escape closes it", "closed compose")?;
    ui.equals(
        "its files kept",
        names(ui, &draft),
        "floor-plan.pdf, Image.png".into(),
    )?;
    Ok(())
}

/// A forward of `photos` (with the photo `photo` and the PDF `notes`).
fn forwarding(ui: &mut Ui, (photos, photo, notes): (i64, i64, i64)) -> Checked {
    let ms = Duration::from_millis;
    ui.step(
        "A forward of the photos: the photo and the PDF in its box, the images its text shows carried too; the PDF removed before it's first saved isn't kept",
    );
    ui.key_logs("shift-1", "⇧1 goes back to the Inbox", "open tab: inbox")?;
    ui.wait(ms(300));
    let found = select(ui, photos);
    ui.check("the photos, in the inbox", found)?;
    ui.key_logs("f", "f forwards them", "opened compose (Forward")?;
    ui.wait(ms(300));
    let listed = |ui: &Ui, id: i64| ui.at(&format!("compose attachment {id}")).is_some();
    ui.check("the photo in its box", listed(ui, photo))?;
    ui.check("the PDF too", listed(ui, notes))?;
    // The box at the sheet's foot, on the page, over the band (which takes no scrolling).
    let band = ui.at("band").unwrap();
    ui.scroll((band.0, band.1 / 2), -2000, 1, 0);
    ui.wait(ms(300));
    ui.shot("forward-files");
    let remove = ui.at(&format!("remove attachment {notes}")).unwrap();
    let band = ui.at("band").unwrap();
    ui.check("its × on the page, over the band", remove.1 < band.1 - 40)?;
    ui.log_mark();
    ui.click(remove);
    let left = ui.log_since(&format!("compose: left out attachment {notes}"));
    ui.check("its × leaves the PDF out", left)?;
    ui.type_text("tom@acme-design.com");
    ui.wait(ms(800));
    let carried = ui.log_since("compose: carried 3 forwarded attachments");
    ui.check(
        "saved, it keeps the photo and the images its text shows",
        carried,
    )?;
    let forward = ui.sql(&format!(
        "select id from {MAIL} where mailbox = 'drafts' and subject = 'Fwd: Site photos'"
    ));
    ui.equals(
        "its rows: the server's blobs, no PDF",
        names(ui, &forward),
        "IMG_4278.jpg, plan.png, logo.png".into(),
    )?;
    let blobs = ui.sql(&format!(
        "select count(*) from attachments where email_id = {forward} and blob_id is not null \
         and path is null"
    ));
    ui.equals("none copied: the server has them", blobs, "3".into())?;
    ui.key_logs("escape", "Escape closes it", "closed compose")?;
    Ok(())
}

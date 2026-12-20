//! Attachments (doc/attachments.md, Phase 7.7). Reading: a photo in the text that names its file
//! (as HEY writes one, its alt text its name) is drawn and listed under the text too; an inline
//! image that doesn't load is a chip and listed; a newsletter's logo isn't, whether its images
//! load or not (from a new sender, nothing loads: still not listed); a double-click on a drawn
//! photo opens it.

use std::time::Duration;

use super::{Checked, Ui};

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
fn select(ui: &mut Ui, id: i64) -> bool {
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
const PHOTOS: &str = r#"<p>The photos from this morning:</p>
<p><img src="cid:photo@hey.com" alt="IMG_4278.jpg"></p>
<p>And the plan:</p><p><img src="cid:plan@hey.com" alt="Plan"></p>
<p><img src="cid:logo@acme-design.com" alt="Acme Design"></p>"#;

/// The files `PHOTOS` comes with.
fn photo_files() -> [(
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
    Ok(())
}

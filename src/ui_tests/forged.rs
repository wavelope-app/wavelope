//! Mail with an approved sender's address that Fastmail couldn't confirm is theirs: a red band over
//! it says so, its images are chips and nothing of it loads, until Load images, for that message
//! alone. Hers that passed has no band. In a thread, the band's over the message it's about.

use std::time::Duration;

use super::attachments::{PHOTOS, photo_files};
use super::{Checked, Ui};

/// Message `id` as if it came in from Fastmail, which found `results`.
fn delivered(ui: &mut Ui, id: i64, results: &str) {
    ui.execute(&format!(
        "update emails set jmap_id = 'M{id}', headers =
             'Authentication-Results: mx1.messagingengine.com; {results}' || char(13, 10)
         where id = {id};
         insert into sync_state (key, value) values ('server', 'https://api.fastmail.com')
         on conflict (key) do update set value = excluded.value;"
    ));
    ui.cx.update(crate::mail::changed_on_server);
    ui.settle();
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let maria = "maria@acme-design.com";
    let photo = "image cid:photo@hey.com";
    let domain = "header.from=acme-design.com";

    ui.step("From Maria, who's approved, and confirmed: its photos drawn, no band");
    let (hers, _) = ui.deliver_html(maria, "Site photos", PHOTOS, &photo_files());
    delivered(ui, hers, &format!("dmarc=pass {domain}"));
    ui.key_logs(
        "g enter",
        "Return opens it",
        &format!("opened email {hers}"),
    )?;
    ui.wait(ms(400));
    let drawn = ui.log_since(&format!("{photo} at "));
    ui.check("her photo drawn", drawn)?;
    let doubt = ui.log_has("doubt about email");
    ui.check("no band", !doubt)?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("The same, but Fastmail found it failed: a band says so, and nothing loads");
    let (forged, _) = ui.deliver_html(maria, "Pay this today", PHOTOS, &photo_files());
    let (other, _) = ui.deliver_html(maria, "And this", PHOTOS, &photo_files());
    for id in [forged, other] {
        delivered(ui, id, &format!("dmarc=fail {domain}"));
    }
    let open = |ui: &mut Ui, id: i64| -> Checked {
        ui.key("g");
        for _ in 0..12 {
            if ui.selected() == Some(id) {
                break;
            }
            ui.key("j");
        }
        ui.key_logs("enter", "Return opens it", &format!("opened email {id}"))?;
        ui.wait(ms(400));
        Ok(())
    };
    open(ui, forged)?;
    let band = ui.log_since(&format!("doubt about email {forged} at "));
    ui.check("the band over it", band)?;
    let drawn = ui.log_since(&format!("{photo} at "));
    ui.check("no photo drawn", !drawn)?;
    ui.shot("unconfirmed");

    ui.step("Load images: this message's, the band staying");
    let button = ui.at("load images button").expect("Load images");
    ui.log_mark();
    ui.click(button);
    ui.wait(ms(400));
    let drawn = ui.log_since(&format!("{photo} at "));
    ui.check("the photo's drawn", drawn)?;
    ui.shot("loaded-anyway");
    ui.log_mark();
    ui.click(button);
    let again = ui.log_since("loading the images of");
    ui.check("the button's gone", !again)?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;
    open(ui, other)?;
    let drawn = ui.log_since(&format!("{photo} at "));
    ui.check("not another's of hers", !drawn)?;
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("Forged into her thread: the band's over that message, not the thread's top");
    let thread = ui.sql(&format!("select thread_id from emails where id = {hers}"));
    ui.execute(&format!(
        "update emails set thread_id = {thread} where id = {other}"
    ));
    ui.cx.update(crate::mail::changed_on_server);
    ui.settle();
    ui.key("g");
    for _ in 0..12 {
        let selected = ui.selected().unwrap_or_default();
        if [hers, other].contains(&selected) {
            break;
        }
        ui.key("j");
    }
    ui.key("enter");
    ui.wait(ms(600));
    let band = ui.at(&format!("doubt about email {other}"));
    ui.check("the band's on the page", band.is_some())?;
    let sheets = [hers, other].map(|id| ui.at(&format!("email {id} in its thread")));
    ui.check(
        "between her message and the forged one",
        matches!((sheets, band), ([Some(hers), Some(forged)], Some(band))
            if hers.1 < band.1 && band.1 < forged.1),
    )?;
    ui.shot("in-her-thread");
    Ok(())
}

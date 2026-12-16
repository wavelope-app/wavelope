//! The first launch on a database of my own, opened as the app opens it with no arguments
//! (`Args::mine`): nothing in it. No mail and no one but me, no signature, Sort through's
//! drawing, Settings saying no account is connected, my card with no signature on it, and a new
//! message with none under it.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let count = |ui: &Ui, of: &str| ui.sql(&format!("select count(*) from {of}"));

    ui.step("My own database starts with nothing in it, and Sort through says so");
    for of in [
        "emails",
        "threads",
        "contacts where not me",
        "signatures",
        "pending_changes",
        "sync_state",
    ] {
        let rows = count(ui, of);
        ui.equals(&format!("no {of}"), rows.as_str(), "0")?;
    }
    let sample = ui.log_has("added sample mail");
    ui.check("the sample mail isn't added", !sample)?;
    ui.wait(ms(300));
    let drawing = ui.at("drawing of empty inbox");
    ui.check("Sort through's drawing, nothing to sort", drawing.is_some())?;
    ui.shot("first-launch");

    ui.step("Settings says no account is connected");
    ui.key_logs("cmd-,", "⌘, shows the settings", "showed settings")?;
    ui.wait(ms(300));
    let line = ui.log_since("settings: Not connected: this mail is only on this Mac.");
    ui.check("not connected", line)?;
    ui.shot("settings");
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;

    ui.step("Contacts has me alone, my card with no signature on it");
    let me = ui.sql("select id from contacts where me");
    ui.key_logs("cmd-4", "⌘4 shows the contacts", "showed tab contacts")?;
    let selected = ui.log_since(&format!("selected contact {me}"));
    ui.check("me, selected", selected)?;
    ui.key_logs(
        "enter",
        "Return opens my page",
        &format!("showed contact {me}"),
    )?;
    ui.wait(ms(300));
    let signatures = ui
        .at("en_US signature on the card")
        .zip(ui.at("sk_SK signature on the card"));
    ui.check("a place for each signature", signatures.is_some())?;
    let rows = count(ui, "signatures");
    ui.equals("and none in them", rows.as_str(), "0")?;
    ui.shot("me");

    ui.step("A new message has no signature under it");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.shot("new-message");
    Ok(())
}

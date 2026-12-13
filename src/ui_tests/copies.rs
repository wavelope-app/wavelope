//! Cc and Bcc, hidden while writing till they're asked for (`compose.rs`): their words at the
//! right end of To, a click on one showing its row with the cursor in it; ⌥⌘C and ⌥⌘B from any
//! field, in an empty row hiding it again (the cursor back where it was), in one with anyone in
//! it shaking it; a row left empty hiding again as the cursor leaves it, one with anyone in it
//! staying; Tab and ⇧Tab past what's hidden; the draft with whom they hold.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let draft = |ui: &mut Ui, column: &str| {
        ui.advance(ms(1000));
        ui.sql(&format!(
            "select {column} from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
    };

    ui.step("A new message: Cc and Bcc hidden, their words at the right end of To");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    let (cc, bcc) = (ui.at("cc button"), ui.at("bcc button"));
    ui.check(
        &format!("Cc, then Bcc, on one line ({cc:?}, {bcc:?})"),
        matches!((cc, bcc), (Some(cc), Some(bcc)) if cc.0 < bcc.0 && cc.1 == bcc.1),
    )?;
    let shown = ui.log_has("showed the cc row") || ui.log_has("showed the bcc row");
    ui.check("neither row shows", !shown)?;
    ui.shot("hidden");

    ui.step("Tab goes from To past them, to the subject");
    ui.type_text("maria@acme-design.com");
    ui.key("tab");
    ui.type_text("Hello");
    let subject = draft(ui, "subject");
    ui.equals(
        "what's typed after Tab is the subject",
        subject.as_str(),
        "Hello",
    )?;

    // Its word goes with it (drawn by the same `ComposeView::shows`): the picture shows it.
    ui.step("A click on Cc shows its row, the cursor in it, its word gone; Bcc's stays");
    let word = ui.at("cc button").expect("Cc's word");
    ui.log_mark();
    ui.click(word);
    let shown = ui.log_since("showed the cc row");
    ui.check("Cc shows", shown)?;
    ui.type_text("sarah@millerlabs.io,");
    let added = ui.log_since("added sarah@millerlabs.io to cc");
    ui.check("what's typed goes in Cc", added)?;
    ui.shot("cc-shown");

    ui.step("Left empty, a row hides again as the cursor leaves it; Cc, with Sarah in it, stays");
    ui.key_logs("alt-cmd-b", "⌥⌘B shows Bcc", "showed the bcc row")?;
    ui.key_logs("tab", "Tab, Bcc left empty: it hides", "hid the bcc row")?;
    let hid = ui.log_since("hid the cc row");
    ui.check("Cc stays", !hid)?;
    ui.type_text(" there");
    let subject = draft(ui, "subject");
    ui.equals(
        "and the cursor's in the subject",
        subject.as_str(),
        "Hello there",
    )?;

    ui.step("⌥⌘B in its row while it's empty hides it, the cursor back where it was");
    ui.key_logs("alt-cmd-b", "⌥⌘B shows Bcc", "showed the bcc row")?;
    ui.key_logs(
        "alt-cmd-b",
        "⌥⌘B again, nobody in it: it hides",
        "hid the bcc row",
    )?;
    ui.type_text("!");
    let subject = draft(ui, "subject");
    ui.equals(
        "the cursor back at the end of the subject",
        subject.as_str(),
        "Hello there!",
    )?;

    ui.step("⌥⌘C goes to Cc; in it, with Sarah there, it shakes; taken out, it hides as it's left");
    ui.key("alt-cmd-c");
    ui.key_logs(
        "alt-cmd-c",
        "⌥⌘C in Cc, Sarah in it: it shakes",
        "shook the cc row",
    )?;
    let hid = ui.log_since("hid the cc row");
    ui.check("and stays", !hid)?;
    ui.wait(ms(500));
    ui.key("backspace");
    ui.key_logs(
        "backspace",
        "⌫ ⌫ takes Sarah out",
        "removed sarah@millerlabs.io from cc",
    )?;
    let hid = ui.log_since("hid the cc row");
    ui.check("emptied, it stays while the cursor's in it", !hid)?;
    ui.key_logs("shift-tab", "⇧Tab to To: it hides", "hid the cc row")?;
    ui.type_text("anna.weber@weber.example,");
    let added = ui.log_since("added anna.weber@weber.example to to");
    ui.check("⇧Tab went to To", added)?;
    ui.shot("hidden-again");

    ui.step("The draft has To alone");
    let to = draft(ui, "to_addresses");
    ui.check(
        &format!("Maria and Anna in To: {to}"),
        to.contains("maria@acme-design.com") && to.contains("anna.weber@weber.example"),
    )?;
    let copies = draft(ui, "cc_addresses || '|' || bcc_addresses");
    ui.equals("nobody in Cc nor Bcc", copies.as_str(), "|")?;
    ui.key_logs("cmd-w", "⌘W closes it, kept", "closed compose")?;
    Ok(())
}

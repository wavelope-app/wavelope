//! Diacritics as you type: in a Slovak message, a word typed without them gets them when a space,
//! a punctuation mark or Return finishes it, or Tab leaves its field, if it's clearly one word; ⌘Z
//! takes them off again, leaving what finished it, and ⇧⌘Z puts them back. Settings turns it off.
//! Typed through macOS's text system, with the Slovak keyboard, is the VM's (its compose scenario
//! types `sanky.`).

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    // What the message being written has in its body, once its draft is saved (it is 600 ms
    // after the last change).
    let body = |ui: &mut Ui| {
        ui.wait(ms(800));
        ui.sql(&format!(
            "select body from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
    };

    ui.load_spelling();

    ui.step("A Slovak message: a word typed without its diacritics gets them as it's finished");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.log_mark();
    ui.type_text("peter@horvath.sk");
    let slovak = ui.log_since("compose language: sk_SK");
    ui.check("a .sk recipient makes it Slovak", slovak)?;
    // Past Cc and Bcc, hidden, to the subject.
    ui.key("tab");
    ui.type_text("Vecera v sobotu vecer");
    ui.log_mark();
    ui.key("tab");
    let tabbed = ui.log_since("added diacritics: vecer → večer");
    ui.check(
        "Tab out of the subject finishes its last word: vecer → večer",
        tabbed,
    )?;
    let subject = |ui: &mut Ui| {
        ui.wait(ms(800));
        ui.sql(&format!(
            "select subject from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
    };
    let typed = subject(ui);
    ui.equals(
        "a space finished Vecera",
        typed.as_str(),
        "Večera v sobotu večer",
    )?;
    ui.key("shift-tab cmd-z");
    let undone = subject(ui);
    ui.equals(
        "⇧Tab back to it, ⌘Z takes them off",
        undone.as_str(),
        "Večera v sobotu vecer",
    )?;
    ui.log_mark();
    ui.key("tab");
    let again = ui.log_since("added diacritics");
    ui.check("and Tab leaves it as it is: it wasn't being typed", !again)?;
    ui.log_mark();
    ui.type_text("Beriem aj sanky");
    let early = ui.log_since("added diacritics");
    ui.check("not while the word's being typed", !early)?;
    ui.type_text(".");
    let added = ui.log_since("added diacritics: sanky → sánky");
    ui.check("a period finishes it: sanky → sánky", added)?;
    let typed = body(ui);
    ui.equals("in the body", typed.as_str(), "Beriem aj sánky.")?;

    ui.step("⌘Z takes them off again, leaving the period; ⇧⌘Z puts them back");
    ui.key("cmd-z");
    let undone = body(ui);
    ui.equals("⌘Z", undone.as_str(), "Beriem aj sanky.")?;
    ui.key("cmd-shift-z");
    let redone = body(ui);
    ui.equals("⇧⌘Z", redone.as_str(), "Beriem aj sánky.")?;

    ui.step("Only a word that's clearly one: nas could be nás or náš; Return finishes one too");
    ui.type_text(" Uz nas, napriklad?");
    ui.key("enter");
    ui.type_text("Dakujem");
    ui.key("enter");
    let typed = body(ui);
    ui.equals(
        "už and napríklad, not nas; Ďakujem with Return",
        typed.as_str(),
        "Beriem aj sánky. Už nas, napríklad?\nĎakujem",
    )?;
    ui.wait(ms(400));
    ui.shot("diacritics");
    ui.key_logs("cmd-w", "⌘W closes it", "closed compose")?;
    ui.wait(ms(1000));

    ui.step("Settings turns it off");
    ui.key_logs("cmd-,", "⌘, shows the settings", "showed settings")?;
    ui.wait(ms(300));
    let Some(switch) = ui.at("diacritics switch") else {
        return ui.check("the switch is drawn", false);
    };
    ui.shot("settings-diacritics-on");
    ui.log_mark();
    ui.click(switch);
    let off = ui.log_since("diacritics as you type off");
    ui.check("a click on its switch turns it off", off)?;
    let saved = ui.sql("select value from settings where key = 'add_diacritics'");
    ui.equals("and it's saved", saved.as_str(), "off")?;
    ui.wait(ms(300));
    ui.shot("settings-diacritics-off");
    ui.key_logs("escape", "Escape leaves the settings", "showed list")?;
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("peter@horvath.sk");
    ui.key("tab");
    ui.type_text("Obed");
    ui.key("tab");
    ui.log_mark();
    ui.type_text("Napriklad zajtra. ");
    let added = ui.log_since("added diacritics");
    ui.check("nothing gets diacritics", !added)?;
    let typed = body(ui);
    ui.equals("as typed", typed.as_str(), "Napriklad zajtra.")
}

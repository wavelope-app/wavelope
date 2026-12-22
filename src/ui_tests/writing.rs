//! What's typed, composed, pasted and fixed in the fields of a message being written. `1. ` starts
//! a list and `24. ` doesn't; a character being composed (a dead key's `´`) stays where it was as
//! its field is left or the text clicked; ⌘Z after a pill takes back what's typed since. What's
//! pasted has one kind of line break, and files copied are attached, never their paths written,
//! from the Edit menu too. A misspelled word fixed keeps its bold and its link. The dead keys and
//! the clipboard of macOS itself are the VM's.

use std::time::Duration;

use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths};

use super::{Checked, MAIL, Ui};
use crate::text_field::{ComposeText, Paste};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let draft = |ui: &mut Ui, column: &str| {
        ui.advance(ms(1000));
        ui.sql(&format!(
            "select {column} from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
    };
    ui.load_spelling();

    ui.step("A character being composed as its field is left, then typing there again");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("marek@example.com");
    ui.menu(&ComposeText("´".into()));
    ui.key("tab");
    ui.key("shift-tab");
    ui.log_mark();
    ui.type_text("x");
    let typed = ui.log_since("for \"x\"");
    ui.check("goes on in the empty field", typed)?;
    ui.key("backspace backspace backspace");

    ui.step("⌘Z after a pill takes back what's typed since, not the pill's text");
    ui.type_text("marek@example.com,x");
    ui.key("cmd-z");
    ui.log_mark();
    ui.type_text("y");
    let alone = ui.log_since("for \"y\"");
    ui.check("the x is gone", alone)?;
    ui.key("backspace");

    ui.step("Line breaks pasted: spaces in the subject, and one each in the text");
    let lines = "one\r\ntwo\rthree\nfour";
    (ui.cx).write_to_clipboard(ClipboardItem::new_string(lines.into()));
    ui.key("tab");
    ui.key("cmd-v");
    let written = draft(ui, "subject");
    ui.equals("one line", written, "one two three four".into())?;
    ui.key("tab");
    ui.key("cmd-v");
    let written = draft(ui, "body");
    ui.equals("four", written, "one\ntwo\nthree\nfour".into())?;

    ui.step("Files copied are attached, wherever they're pasted, and their paths never written");
    let path = ui.file("floor-plan.pdf");
    std::fs::write(&path, b"%PDF plan").unwrap();
    ui.cx.write_to_clipboard(ClipboardItem {
        entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
            vec![path].into(),
        ))],
    });
    ui.log_mark();
    let enabled = ui.menu(&Paste);
    let pasted = ui.log_since("compose: pasted 1 files");
    ui.check("Edit → Paste attaches it", enabled && pasted)?;
    ui.key("shift-tab");
    ui.key_logs("cmd-v", "⌘V in the subject too", "compose: pasted 1 files")?;
    let written = draft(ui, "subject || '|' || body");
    ui.equals(
        "the subject and the text as they were",
        written,
        "one two three four|one\ntwo\nthree\nfour".into(),
    )?;
    ui.key("tab");
    ui.key("cmd-a");
    ui.key_logs("cmd-k", "⌘K, for a link", "opened the link popup")?;
    ui.log_mark();
    ui.key("cmd-v");
    ui.key("enter");
    let refused = ui.log_since("the link popup refused");
    let attached = ui.log_since("compose: pasted");
    ui.check("nothing's pasted for a URL", !refused && !attached)?;
    let id = draft(ui, "id");
    let files = ui.sql(&format!(
        "select count(*) from attachments where email_id = {id}"
    ));
    ui.equals("attached twice", files, "2".into())?;
    ui.shot("pasted");

    ui.step("1. starts a list, 24. is a date");
    ui.key("cmd-a backspace");
    ui.type_text("24. decembra");
    ui.key("enter");
    ui.type_text("1. prve");
    ui.key("enter");
    ui.type_text("druhe");
    let written = draft(ui, "body");
    ui.equals(
        "the date as typed, and a list of two",
        written,
        "24. decembra\n1. prve\n2. druhe".into(),
    )?;
    ui.shot("numbered");

    ui.step("A character being composed as the text is clicked: typing goes on at the click");
    ui.key("cmd-a backspace backspace");
    ui.type_text("www.example.com and caf");
    ui.menu(&ComposeText("´".into()));
    ui.wait(ms(100));
    let link = ui.at("link in compose").expect("the link drawn");
    ui.click(link);
    ui.type_text("x");
    let body = draft(ui, "body");
    let kept = body.ends_with(" and caf´") && body.matches('x').count() == 2;
    if !kept {
        println!("    {body}");
    }
    ui.check("in the link, the ´ still at the end", kept)?;

    ui.step("A misspelled word fixed keeps its bold, and its link");
    ui.key("cmd-a backspace");
    ui.key("cmd-b");
    ui.type_text("recieve");
    ui.key("cmd-b");
    ui.type_text(" it");
    ui.key_logs("cmd-s", "⌘S finds it", "next misspelling: recieve")?;
    ui.wait(ms(400));
    ui.key("1");
    let html = |ui: &mut Ui| {
        let rich = draft(ui, "rich");
        crate::rich::Rich::from_json(&rich).map_or(rich, |rich| rich.to_html())
    };
    let fixed = html(ui);
    ui.equals("bold", fixed, "<p><b>receive</b> it</p>".into())?;
    ui.key("cmd-a backspace");
    ui.key("cmd-\\");
    ui.type_text("recieve");
    ui.key("cmd-a");
    ui.key_logs("cmd-k", "⌘K links one", "opened the link popup")?;
    ui.key("cmd-a");
    ui.type_text("example.com");
    ui.key("enter");
    ui.type_text(" it");
    ui.key_logs("cmd-s", "⌘S finds it", "next misspelling: recieve")?;
    ui.wait(ms(400));
    ui.key("1");
    let fixed = html(ui);
    ui.equals(
        "linked",
        fixed,
        "<p><a href=\"https://example.com\">receive</a> it</p>".into(),
    )?;
    ui.shot("fixed");
    Ok(())
}

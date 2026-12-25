//! Deleting: ⌫ to the Trash (a drawer, clicked), ⌫ there refused, `s` taking it out; and the
//! questions: ⇧N moving a sender to News, `x` on an approved sender's message, `e` blocking them,
//! each asking first (Escape, then Return, then ⌘Z); Edit → Undo greyed out under a question.

use std::time::Duration;

use super::{Checked, MAIL, Ui};
use crate::mail::{self, MailAction};
use crate::store::StoreContext as _;
use crate::text_field;

pub fn run(ui: &mut Ui) -> Checked {
    let build = ui.id_of("[wavelope] Build failed on main");

    ui.step("Delete: to the Trash, a drawer, and back");
    let selected = ui.selected();
    ui.equals("the build is selected, the newest", selected, Some(build))?;
    ui.key_logs(
        "backspace",
        "⌫ asks first",
        &format!("asked about moving email {build} to trash"),
    )?;
    ui.wait(Duration::from_millis(300));
    let pointed = ui.log_since(&format!("question points at the row of email {build}"));
    ui.check("in a bubble under its row", pointed)?;
    ui.shot("trash-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled moving email {build} to trash"),
    )?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("still in the inbox", mailbox.as_str(), "inbox")?;
    ui.key_asked(
        "backspace",
        &format!("moving email {build} to trash"),
        "⌫ moves the message to the Trash",
        &format!("moved email {build} to trash"),
    )?;
    let flew = ui.log_since(&format!("flew email {build} to trash"));
    ui.check("flying to the Trash's drawer", flew)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("in the database", mailbox.as_str(), "trash")?;
    let drawer = ui.at("drawer trash");
    ui.check("the Trash's drawer is on the page", drawer.is_some())?;
    ui.log_mark();
    ui.click(drawer.unwrap());
    let shown = ui.log_since("showed tab trash");
    ui.check("a click on it shows the Trash", shown)?;
    let loaded = ui.log_since("loaded 3 emails in trash");
    ui.check("has the sample's two, and the message", loaded)?;
    ui.wait(Duration::from_millis(500));
    ui.shot("trash");
    // Newest first: the message comes after what's newer in the Trash.
    let newer: usize = ui
        .sql(&format!(
            "select count(*) from {MAIL} where mailbox = 'trash'
               and received_at > (select received_at from emails where id = {build})"
        ))
        .parse()
        .unwrap();
    for _ in 0..newer {
        ui.key("j");
    }
    let selected = ui.selected();
    ui.equals("then, by its date, the message", selected, Some(build))?;
    // Opened from the Trash: its thread is the message alone there, the Trash's drawer pulled
    // out.
    ui.key_logs("enter", "Return opens it", &format!("opened email {build}"))?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "the Trash's drawer stays pulled out",
        pulled_out.as_str(),
        "trash",
    )?;
    ui.wait(Duration::from_millis(500));
    ui.shot("deleted");
    ui.key_logs("escape", "Escape: the Trash's list again", "showed list")?;
    let selected = ui.selected();
    ui.equals("and the message still selected", selected, Some(build))?;
    // In the Trash, ⌫ does nothing (it doesn't put it back): the row shakes. s takes it out.
    ui.key_logs(
        "backspace",
        "⌫ in the Trash does nothing",
        &format!("refused delete of email {build}"),
    )?;
    let shook = ui.log_since(&format!("shook email {build}"));
    ui.check("its row shakes", shook)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("still in the Trash", mailbox.as_str(), "trash")?;
    ui.key_logs(
        "s",
        "s takes it out of the Trash, to Sort through",
        &format!("restored email {build} to inbox"),
    )?;
    let flew = ui.log_since(&format!("flew email {build} to inbox"));
    ui.check("flying to Sort through's drawer", flew)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("it's in the inbox again", mailbox.as_str(), "inbox")?;

    ui.step("⇧N moves a sender's mail to News from now on, after asking");
    ui.key_logs("!", "⇧1 shows the inbox", "showed tab inbox")?;
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: the build, the newest", selected, Some(build))?;
    let forge = ui.sql(&format!(
        "select from_address from emails where id = {build}"
    ));
    let news = format!(
        "select c.news from contacts c join contact_addresses a on a.contact_id = c.id
         where a.address = '{forge}'"
    );
    let undo = ui.enabled(&text_field::Undo);
    ui.check("Edit → Undo is enabled: s's restore to undo", undo)?;
    ui.key_logs(
        "shift-n",
        "⇧N asks first",
        &format!("asked about moving sender {forge} to news"),
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("news-question");
    ui.key("a");
    let archived = ui.log_since("archived email");
    ui.check(
        "the question keeps the keys: a doesn't archive under it",
        !archived,
    )?;
    // ⌘Z finds no binding under the question, and macOS gives it to the Edit menu's Undo.
    let undone = ui.menu(&text_field::Undo);
    ui.check("Edit → Undo is greyed out under it", !undone)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals(
        "and the restore isn't undone behind it",
        mailbox.as_str(),
        "inbox",
    )?;
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled moving sender {forge} to news"),
    )?;
    let in_news = ui.sql(&news);
    ui.equals("the sender isn't in News", in_news.as_str(), "0")?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("nor is the message", mailbox.as_str(), "inbox")?;
    ui.key_logs(
        "shift-n",
        "⇧N asks again",
        &format!("asked about moving sender {forge} to news"),
    )?;
    ui.key_logs(
        "enter",
        "Return: yes",
        &format!("moved sender {forge} to news"),
    )?;
    let in_news = ui.sql(&news);
    ui.equals("the sender's mail goes to News now", in_news.as_str(), "1")?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("and the message is there", mailbox.as_str(), "news")?;
    let flew = ui.log_since(&format!("flew email {build} to news"));
    ui.check("flying to the News tab", flew)?;
    let left = ui.sql(&format!(
        "select count(*) from {MAIL} where from_address = '{forge}' and mailbox = 'inbox'"
    ));
    ui.equals("nothing of theirs left in the inbox", left.as_str(), "0")?;
    ui.key_logs("cmd-z", "⌘Z takes it back", "undid")?;
    let in_news = ui.sql(&news);
    ui.equals("the sender out of News", in_news.as_str(), "0")?;
    let mailbox = ui.mailbox_of(build);
    ui.equals(
        "and the message in the inbox again",
        mailbox.as_str(),
        "inbox",
    )?;

    ui.step("x on an approved sender's message asks first, and so does e");
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: the sender's message", selected, Some(build))?;
    ui.key_logs(
        "x",
        "x asks first: the sender is approved",
        &format!("asked about moving email {build} to spam"),
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("spam-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled moving email {build} to spam"),
    )?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("the message stays in the inbox", mailbox.as_str(), "inbox")?;
    ui.key_logs(
        "x",
        "x asks again",
        &format!("asked about moving email {build} to spam"),
    )?;
    ui.key_logs(
        "enter",
        "Return: yes, to spam",
        &format!("moved email {build} to spam"),
    )?;
    let flew = ui.log_since(&format!("flew email {build} to junk"));
    ui.check("flying to Spam's drawer", flew)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("in Spam", mailbox.as_str(), "junk")?;
    ui.key_logs("cmd-z", "⌘Z takes it back", "undid")?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("in the inbox again", mailbox.as_str(), "inbox")?;
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: the sender's message again", selected, Some(build))?;
    ui.key_logs(
        "e",
        "e asks first too",
        &format!("asked about blocking sender {forge}"),
    )?;
    ui.wait(Duration::from_millis(400));
    ui.shot("block-question");
    ui.key_logs(
        "escape",
        "Escape: not blocked",
        &format!("cancelled blocking sender {forge}"),
    )?;
    let blocked = ui.sql(&format!(
        "select c.blocked from contacts c join contact_addresses a on a.contact_id = c.id
         where a.address = '{forge}'"
    ));
    ui.equals("the sender isn't blocked", blocked.as_str(), "0")?;

    ui.step("Moved away on another device while it's asked about: the question's a no");
    ui.key_logs(
        "backspace",
        "⌫ asks",
        &format!("asked about moving email {build} to trash"),
    )?;
    ui.wait(Duration::from_millis(400));
    let build_id = crate::store::EmailId(build);
    ui.cx.update(|cx| {
        let store = cx.store();
        mail::apply(store, MailAction::Archive, build_id).expect("archive it");
        mail::changed_on_server(cx);
    });
    ui.wait(Duration::from_millis(100));
    let cancelled = ui.log_since(&format!("cancelled moving email {build} to trash"));
    ui.check("its row gone, it answers no by itself", cancelled)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("where it was moved to", mailbox.as_str(), "archive")?;
    let next = ui.selected().filter(|&id| id != build);
    ui.check("the row that took its place selected", next.is_some())?;
    ui.log_mark();
    ui.key("backspace");
    ui.wait(Duration::from_millis(400));
    let asked = format!("asked about moving email {} to trash", next.unwrap());
    ui.check(
        "the keyboard is on the list: ⌫ asks about it",
        ui.log_since(&asked),
    )?;

    ui.step("New mail under a question: the bubble goes along with its row");
    let next = next.unwrap();
    let before = ui.at("question").expect("the bubble");
    ui.log_mark();
    ui.deliver("someone@example.com", "Hot off the press");
    ui.wait(Duration::from_millis(600));
    let cancelled = ui.log_since("cancelled moving email");
    ui.check("still asked: its row's still there", !cancelled)?;
    let after = ui.at("question").expect("the bubble");
    let row = ui
        .at(&format!("email {next} in the list"))
        .expect("its row");
    ui.check(
        &format!("lower, with its row: {before:?}, now {after:?}, the row at {row:?}"),
        after.1 > before.1 + 30,
    )?;
    ui.shot("question-with-its-row");
    ui.key("escape");
    let mailbox = ui.mailbox_of(next);
    ui.equals("Escape: it stays", mailbox.as_str(), "inbox")
}

//! The Trash: Permanently delete this thread, under a thread there, and Permanently delete all,
//! under its list, each clicked, asking first (Escape, then Return). What's been there 30 days
//! going as the app starts is the VM's (a relaunch).

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    ui.key_logs("cmd-2", "Writings, on Sent", "showed tab sent")?;
    ui.key_logs("shift-d", "⇧D: Drafts", "showed tab drafts")?;
    let draft = ui.selected().expect("a draft");
    ui.key_logs(
        "backspace",
        "Delete an unrelated draft",
        &format!("deleted draft {draft} for good"),
    )?;
    let lunch = ui.id_of("Lunch moved to Thursday");
    let in_trash = format!("select count(*) from {MAIL} where mailbox = 'trash'");

    ui.step(
        "Permanently delete this thread, under a thread in the Trash, deletes it for good, after asking",
    );
    ui.key_logs("cmd-1", "⌘1: the Inbox", "showed tab inbox")?;
    ui.key_logs("shift-t", "⇧T shows the Trash", "showed tab trash")?;
    let mailbox = ui.mailbox_of(lunch);
    ui.equals("the sample's lunch is there", mailbox.as_str(), "trash")?;
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals("G: the lunch, the oldest", selected, Some(lunch))?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {lunch}"))?;
    let button = format!("delete thread button of email {lunch}");
    let shown = ui.log_since(&format!("{button} at "));
    ui.check("Permanently delete this thread is on the page", shown)?;
    let centered = ui.centered_under(&button, &format!("text of email {lunch}"));
    ui.check("under it, in the middle", centered)?;
    ui.wait(Duration::from_millis(800));
    ui.shot("delete-thread");
    let position = ui.at(&button).expect("the button's place");
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since(&format!("asked about deleting the thread of email {lunch}"));
    ui.check("it asks first", asked)?;
    ui.wait(Duration::from_millis(400));
    ui.shot("delete-thread-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled deleting the thread of email {lunch}"),
    )?;
    let mailbox = ui.mailbox_of(lunch);
    ui.equals("it's still there", mailbox.as_str(), "trash")?;
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since(&format!("asked about deleting the thread of email {lunch}"));
    ui.check("it asks again", asked)?;
    ui.key_logs(
        "enter",
        "Return: deleted for good",
        &format!("deleted the thread of email {lunch} for good: 1 emails"),
    )?;
    let count = ui.sql(&format!("select count(*) from emails where id = {lunch}"));
    ui.equals("gone from the database", count.as_str(), "0")?;
    let list = ui.log_since("showed list");
    ui.check("the page goes back to the Trash's list", list)?;
    let selected = ui.selected().expect("a message selected");
    let mailbox = ui.mailbox_of(selected);
    ui.equals(
        "with the row before it selected, the last now",
        mailbox.as_str(),
        "trash",
    )?;

    ui.step(
        "The Trash keeps mail 30 days; Permanently delete all, under it, deletes all of it for good, after asking",
    );
    ui.key_logs("shift-t", "⇧T shows the Trash", "showed tab trash")?;
    let title = ui.log_has("title trash at ");
    ui.check("its name over it", title)?;
    let trashed: usize = ui.sql(&in_trash).parse().unwrap();
    // What's waiting to be sent (a send still queued for the server) stays until it's gone.
    let waiting: usize = ui
        .sql(&format!(
            "select count(*) from {MAIL} e where mailbox = 'trash' and exists
               (select 1 from pending_changes p where p.email_id = e.id and p.change = 'send')"
        ))
        .parse()
        .unwrap();
    let doomed = trashed - waiting;
    ui.check("with mail in it", doomed > 0)?;
    ui.key("shift-g");
    let last = ui.selected().expect("a message selected");
    let shown = ui.log_has("empty trash button at ");
    ui.check("Permanently delete all is on the page", shown)?;
    let centered = ui.centered_under("empty trash button", &format!("email {last} in the list"));
    ui.check("under the last, in the middle", centered)?;
    ui.wait(Duration::from_millis(800));
    ui.shot("trash");
    let position = ui.at("empty trash button").expect("the button's place");
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since("asked about emptying the trash");
    ui.check("it asks first", asked)?;
    ui.wait(Duration::from_millis(400));
    ui.shot("empty-trash-question");
    ui.key_logs("escape", "Escape: no", "cancelled emptying the trash")?;
    let count: usize = ui.sql(&in_trash).parse().unwrap();
    ui.equals("the Trash keeps it all", count, trashed)?;
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since("asked about emptying the trash");
    ui.check("it asks again", asked)?;
    ui.key_logs(
        "enter",
        "Return: everything in it deleted for good (but what's waiting to be sent)",
        &format!("emptied the trash: {doomed} emails"),
    )?;
    let count: usize = ui.sql(&in_trash).parse().unwrap();
    ui.equals("nothing else left in it", count, waiting)?;
    if waiting == 0 {
        let drawn = ui.log_since("drawing of empty trash at ");
        ui.check("its list says so, with its drawing", drawn)?;
    }
    ui.wait(Duration::from_millis(800));
    ui.shot("trash-emptied");
    ui.key_logs(
        "cmd-z",
        "Emptying Trash preserves draft undo",
        &format!("undid Deleted the draft of email {draft}"),
    )?;
    let mailbox = ui.mailbox_of(draft);
    ui.equals("Restored to Drafts", mailbox.as_str(), "drafts")?;
    Ok(())
}

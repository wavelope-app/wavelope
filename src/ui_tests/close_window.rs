//! Closing the main window (⌘W, `crate::closing_main_window`) leaves the app running, as Mail
//! does: the Dock's badge counts what comes in, and the Dock's icon, ⌘N or a menu bar item opens
//! the window again. ⌘Q quits (the VM's `relaunch`, which closes it with its button too, and
//! opens it again as the Dock does).

use super::{Checked, MAIL, Ui};
use crate::keys::{NewMessage, ShowSettings};

/// The threads in Sort through, as its list loads them.
fn in_sort_through(ui: &Ui) -> String {
    ui.sql("select count(*) from threads where mailbox = 'inbox'")
}

/// ⌘W in the main window: it closes, and the app doesn't quit.
fn close(ui: &mut Ui) -> Checked {
    ui.key_logs(
        "cmd-w",
        "⌘W closes the main window",
        "closed the main window",
    )?;
    let windows = ui.windows();
    ui.equals("no window open", windows, 0)?;
    let quit = ui.log_since("quit");
    ui.check("the app runs on", !quit)
}

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("a archives a thread, then ⌘W closes the main window: the app runs on");
    ui.key("g");
    let archived = ui.selected();
    ui.check("the newest thread selected", archived.is_some())?;
    let archived = archived.unwrap();
    ui.key_logs("a", "a archives it", &format!("archived email {archived}"))?;
    close(ui)?;

    ui.step("Mail comes in with it closed: the Dock's badge counts it");
    let before = super::dock::counted(ui);
    let approved_sender = ui.sql(
        "select a.address from contacts c join contact_addresses a on a.contact_id = c.id
         where c.approved and not c.me and not c.news and not c.blocked and not c.spam
         order by c.id limit 1",
    );
    ui.log_mark();
    let delivered = ui.deliver(&approved_sender, "Delivered with the window closed");
    let counted = ui.log_since(&format!(
        "Dock badge: {} unread in Sort through",
        before + 1
    ));
    ui.check(&format!("the badge says {}", before + 1), counted)?;

    ui.step("The Dock's icon opens it again, on Sort through, what came in at the top");
    ui.log_mark();
    ui.click_in_dock();
    let opened = ui.log_since("opened the main window again");
    ui.check("opened again", opened)?;
    let windows = ui.windows();
    ui.equals("one window", windows, 1)?;
    let threads = in_sort_through(ui);
    let loaded = ui.log_since(&format!("loaded {threads} emails in inbox"));
    ui.check(&format!("Sort through's {threads} threads listed"), loaded)?;
    let selected = ui.selected();
    ui.equals("the one that came in selected", selected, Some(delivered))?;
    ui.shot("opened-again");

    ui.step("⌘Z undoes what was done before it closed: the thread comes back");
    ui.log_mark();
    ui.key("cmd-z");
    let undid = ui.log_since(&format!("undid Archived of email {archived}"));
    ui.check("the archiving undone", undid)?;
    let back = ui.sql(&format!("select mailbox from {MAIL} where id = {archived}"));
    ui.equals("in Sort through again", back.as_str(), "inbox")?;

    ui.step("Closed, ⌘N opens it again, writing a new message; ⌘W closes the message, then it");
    close(ui)?;
    ui.log_mark();
    let enabled = ui.menu_with_no_window(&NewMessage);
    ui.check("New Message is there with no window", enabled)?;
    let opened = ui.log_since("opened the main window again");
    ui.check("the main window opened again", opened)?;
    let writing = ui.log_since("opened compose (New)");
    ui.check("writing a new message in it", writing)?;
    ui.key_logs("cmd-w", "⌘W closes the message first", "closed compose")?;
    let windows = ui.windows();
    ui.equals("the window stays", windows, 1)?;
    close(ui)?;

    ui.step("Closed, Settings… opens it again on Settings");
    ui.log_mark();
    let enabled = ui.menu_with_no_window(&ShowSettings);
    ui.check("Settings… is there with no window", enabled)?;
    let opened = ui.log_since("opened the main window again");
    ui.check("the main window opened again", opened)?;
    let settings = ui.log_since("showed settings");
    ui.check("on Settings", settings)?;
    let windows = ui.windows();
    ui.equals("one window", windows, 1)?;
    ui.shot("settings");
    Ok(())
}

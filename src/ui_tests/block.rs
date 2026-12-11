//! `e` blocks a new sender (without asking), ⌘Z lets them in again, and Blocked, a drawer, has
//! their mail: Space opens its newest, as Return does.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let partnership = ui.id_of("Partnership opportunity");
    let blocked_sender = "select blocked from senders where address = 'lukas@bergerconsulting.de'";

    ui.step(
        "e blocks a sender: their mail goes to Blocked, a drawer (a new sender's: it doesn't ask)",
    );
    ui.key("g j j j j j");
    let selected = ui.selected();
    ui.equals(
        "g and j five times: the new sender's, unread",
        selected,
        Some(partnership),
    )?;
    ui.key_logs(
        "e",
        "e blocks its sender",
        "blocked sender lukas@bergerconsulting.de",
    )?;
    let flew = ui.log_since(&format!("flew email {partnership} to blocked"));
    ui.check("the message flies to Blocked's drawer", flew)?;
    let mailbox = ui.mailbox_of(partnership);
    ui.equals("it's in Blocked", mailbox.as_str(), "blocked")?;
    let blocked = ui.sql(blocked_sender);
    ui.equals("the sender is blocked", blocked.as_str(), "1")?;
    let change = ui.sql(&format!(
        "select change from pending_changes where email_id = {partnership} order by id desc limit 1"
    ));
    ui.equals(
        "the change waits to be sent to the server",
        change.as_str(),
        "mailbox=blocked",
    )?;

    ui.key_logs(
        "cmd-z",
        "⌘Z unblocks them",
        &format!("undid Blocked lukas@bergerconsulting.de of email {partnership}"),
    )?;
    let mailbox = ui.mailbox_of(partnership);
    ui.equals(
        "the message is back in the inbox",
        mailbox.as_str(),
        "inbox",
    )?;
    let blocked = ui.sql(blocked_sender);
    ui.equals("the sender isn't blocked", blocked.as_str(), "0")?;
    let selected = ui.selected();
    ui.equals("and it's selected again", selected, Some(partnership))?;
    ui.key_logs(
        "e",
        "e blocks them again",
        "blocked sender lukas@bergerconsulting.de",
    )?;
    let mailbox = ui.mailbox_of(partnership);
    ui.equals("in Blocked again", mailbox.as_str(), "blocked")?;

    ui.key_logs("shift-e", "⇧E shows Blocked", "showed tab blocked")?;
    let loaded = ui.log_since("loaded 2 emails in blocked");
    ui.check("with their message and the sample's", loaded)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("blocked");
    let kevin = ui.id_of("Quick question about your signups");
    ui.key_logs(
        "space",
        "Space opens the newest, the sample's, as Return does",
        &format!("opened email {kevin}"),
    )?;
    ui.wait(Duration::from_millis(600));
    ui.shot("blocked-message");
    ui.key_logs("escape", "Escape goes back", "showed list")?;
    ui.key_logs("1", "1 back to the inbox", "showed tab inbox")
}

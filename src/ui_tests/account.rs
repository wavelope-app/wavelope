//! Settings' Account (`settings_page.rs`, `account.rs`): Settings under its name, as a list is,
//! under no tab; Tab and ⇧Tab through the fields; a token the server refuses, never copied out of
//! its field; a pasted one it takes, which replaces the sample mail with the account's once asked
//! (me, my signatures and the language rules staying), kept in the Keychain (the tests' own, off
//! screen); another account asked about and left as it was; a token that can't read mail refused,
//! one that can't send and one that's read-only taken, Settings saying so under the fields and
//! what to make instead; mail written here waiting to be sent (the sync stays connecting off
//! screen), refused (through the store, as the sync does), and sent, its row in Sent and the time
//! beside its sheet saying so (light and dark), Settings counting it, a new token making it due
//! now; how far the server's mail has come in, as the sync would say it; what the environment
//! gives shown and not typed in; what my file names (`config.rs`), and Connect writing it. The
//! address book kept there without asking, and the rule for the News group copied. The log file
//! (`app_log.rs`) has what happened, and no token.

use std::path::Path;
use std::time::Duration;

use gpui::ClipboardItem;

use chrono::{Local, Utc};

use super::{Checked, GOOD_TOKEN, NO_MAIL_TOKEN, READ_ONLY_TOKEN, UNSENDING_TOKEN, Ui};
use crate::account::{self, Overrides};
use crate::store::{Change, StoreContext as _};
use crate::sync::Status;

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let count = |ui: &Ui, table: &str| ui.sql(&format!("select count(*) from {table}"));

    ui.step("⌘, shows Settings, under its name and no tab");
    ui.log_mark();
    ui.key_logs("cmd-,", "⌘, shows the settings", "showed settings")?;
    ui.wait(ms(600));
    let none = ui.log_since("open tab: none");
    ui.check("no tab has the pill", none)?;
    let title = ui.at("title settings");
    ui.check("its name over it, as a list's", title.is_some())?;
    let my_card = ui.at("my card button");
    ui.check("no Sending as: my card is in Contacts", my_card.is_none())?;
    let messages = count(ui, "emails");
    let rules = count(ui, "language_rules");
    let signatures = count(ui, "signatures");
    ui.shot("settings");

    ui.step("Tab and ⇧Tab go through the fields");
    ui.key_logs("tab", "Tab: the server", "settings field: server")?;
    ui.key_logs("tab", "then the username", "settings field: user")?;
    ui.type_text("me@example.com");
    ui.key_logs("tab", "then the token", "settings field: token")?;
    ui.key_logs(
        "shift-tab",
        "⇧Tab: back to the username",
        "settings field: user",
    )?;
    ui.key_logs("tab", "Tab: the token again", "settings field: token")?;

    ui.step("No token typed, and none kept: asked for one");
    ui.key_logs("enter", "Return says so", "no token to sign in with")?;
    ui.shot("no-token");

    ui.step("A token the server refuses");
    ui.type_text("fmu1-wrong");
    ui.key_logs(
        "enter",
        "Return checks it with the server",
        "checking the token for me@example.com at https://api.fastmail.com",
    )?;
    let refused =
        ui.log_since("the server didn't take the token for me@example.com: the server refused");
    ui.check("refused", refused)?;
    ui.shot("refused");
    ui.key("cmd-a cmd-c");
    let copied = ui.clipboard();
    ui.check(
        "⌘C copies nothing out of it",
        copied.as_deref() != Some("fmu1-wrong"),
    )?;

    ui.step("One it takes, but what's here can't be read: said, and Connect can be tried again");
    let change = |ui: &Ui, sql: &str| {
        let path = ui.cx.read(|cx| cx.store().path().map(Path::to_path_buf));
        let connection = crate::store::connect(&path.expect("a database's file"));
        connection.and_then(|connection| Ok(connection.execute_batch(sql)?))
    };
    ui.key("cmd-a backspace");
    ui.type_text(GOOD_TOKEN);
    change(ui, "ALTER TABLE sync_state RENAME TO away").expect("take the account's table away");
    ui.key_logs("enter", "Return fails", "failed to read what's here: ")?;
    change(ui, "ALTER TABLE away RENAME TO sync_state").expect("put it back");
    ui.shot("unread");

    ui.step("A pasted one it takes: asked first, Escape keeps the sample mail");
    ui.key("cmd-a backspace");
    let pasted = ClipboardItem::new_string(format!(" {GOOD_TOKEN}\n"));
    ui.cx.write_to_clipboard(pasted);
    ui.key("cmd-v");
    ui.log_mark();
    ui.key("enter");
    let taken = ui.log_since("the server took the token for me@example.com");
    ui.check("taken, pasted without the space and line break", taken)?;
    let asked = ui.log_since("asked about replacing the mail with me@example.com's");
    ui.check("asks before the sample mail goes", asked)?;
    ui.wait(ms(300));
    let pointed = ui.log_since("question points at the connect button");
    ui.check("in a bubble beside Connect", pointed)?;
    ui.shot("asked");
    ui.key_logs(
        "escape",
        "Escape doesn't",
        "cancelled replacing the mail with me@example.com's",
    )?;
    ui.equals("the mail's here", count(ui, "emails"), messages.clone())?;
    ui.equals("no account", count(ui, "sync_state"), "0".to_string())?;
    let saved = ui.log_since("saved the token");
    ui.check("nor its token", !saved)?;

    ui.step("Connect again, and Return: the account's mail in place of the sample's");
    let Some(connect) = ui.at("connect button") else {
        return ui.check("Connect is drawn", false);
    };
    ui.log_mark();
    ui.click(connect);
    let asked = ui.log_since("asked about replacing the mail with me@example.com's");
    ui.check("asked again", asked)?;
    ui.key("enter");
    ui.wait(ms(300));
    for line in [
        "saved the token for me@example.com in the Keychain",
        &format!("replaced {messages} messages and"),
        "connected to https://api.fastmail.com as me@example.com",
        "started the main window over",
        "sync: started for me@example.com at https://api.fastmail.com",
    ] {
        let logged = ui.log_since(line);
        ui.check(line, logged)?;
    }
    let settings = ui.log_since("showed settings");
    ui.check("on Settings still", settings)?;
    ui.equals("no mail here", count(ui, "emails"), "0".to_string())?;
    let contacts = ui.sql("select count(*), sum(me) from contacts");
    ui.equals("me alone", contacts, "1|1".to_string())?;
    let account = ui.sql(
        "select group_concat(value, ' ') from (select value from sync_state \
         where key in ('server', 'username') order by key)",
    );
    ui.equals(
        "the account, kept",
        account,
        "https://api.fastmail.com me@example.com".to_string(),
    )?;
    ui.equals(
        "the language rules stay",
        count(ui, "language_rules"),
        rules,
    )?;
    ui.equals("my signatures stay", count(ui, "signatures"), signatures)?;
    let said = ui.log_since("settings: the token may do it all");
    ui.check("a token that may do it all: no line about it", said)?;
    ui.shot("connected");

    ui.step("The address book: kept there without asking, the rule to paste in Fastmail");
    let kept = ui.log_since("settings: the address book kept there");
    ui.check("says approved contacts are kept there", kept)?;
    ui.check("asks nothing", ui.at("keep cards button").is_none())?;
    let Some(copy) = ui.at("copy rule button") else {
        return ui.check("the rule's Copy is drawn", false);
    };
    ui.click(copy);
    ui.wait(ms(200));
    let copied = ui.log_since("copied the News rule");
    ui.check("Copy copies the rule", copied)?;
    ui.shot("contacts-kept");

    ui.step("Another account asks first too; Escape keeps this one's");
    ui.key_logs("tab", "Tab: the server", "settings field: server")?;
    ui.key_logs("tab", "the username", "settings field: user")?;
    ui.type_text("other@example.com");
    ui.key_logs("tab", "the token", "settings field: token")?;
    ui.type_text(GOOD_TOKEN);
    ui.log_mark();
    ui.key("enter");
    let asked = ui.log_since("asked about replacing the mail with other@example.com's");
    ui.check("asked", asked)?;
    ui.shot("another");
    ui.key("escape");
    let username = ui.sql("select value from sync_state where key = 'username'");
    ui.equals(
        "still me@example.com's",
        username,
        "me@example.com".to_string(),
    )?;

    ui.step("A token that can't read mail is refused, saying what to make");
    ui.key_logs("cmd-,", "⌘, shows Settings afresh", "showed settings")?;
    ui.key_logs("tab", "Tab: the server", "settings field: server")?;
    ui.key_logs("tab", "the username", "settings field: user")?;
    ui.key_logs("tab", "the token", "settings field: token")?;
    ui.type_text(NO_MAIL_TOKEN);
    ui.key_logs(
        "enter",
        "refused: it can't read mail",
        "the server didn't take the token for me@example.com: the token can't read mail",
    )?;
    let connected = ui.log_since("connected to https://api.fastmail.com");
    ui.check("not connected with it", !connected)?;
    ui.shot("no-mail");

    ui.step("One that can't send connects, and Settings says what to make");
    ui.key("cmd-a backspace");
    ui.type_text(UNSENDING_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    for line in [
        "the token for me@example.com can't send mail",
        "saved the token for me@example.com in the Keychain",
        "connected to https://api.fastmail.com as me@example.com",
        "settings: the token can't send mail",
    ] {
        let logged = ui.log_since(line);
        ui.check(line, logged)?;
    }
    let asked = ui.log_since("asked about replacing");
    ui.check("the account's own: nothing asked", !asked)?;
    ui.shot("unsending");

    ui.step(
        "Mail written here waits to be sent (the sync's still connecting): its row in Sent, and the time beside its sheet, say so",
    );
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("friend@example.com");
    ui.key("tab");
    ui.type_text("Plans");
    ui.key("tab");
    ui.type_text("Saturday?");
    ui.key_logs("cmd-enter", "⌘Return sends it", "sent email")?;
    let plans = ui.id_of("Plans");
    let queued = ui.sql(&format!(
        "select change from pending_changes where email_id = {plans}"
    ));
    ui.equals("its sending queued", queued.as_str(), "send")?;
    ui.log_mark();
    ui.key_logs("@", "⇧2 shows Writings, on Sent", "showed tab sent")?;
    let row = ui.log_since(&format!("email {plans} in the list: waiting to be sent"));
    ui.check("its row: waiting to be sent", row)?;
    ui.wait(ms(600));
    ui.shot("waiting-row");
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("date of email {plans}: Waiting to be sent"),
    )?;
    ui.wait(ms(600));
    ui.shot("waiting");

    ui.step(
        "Refused (as the sync does with a token that can't send): not sent, why, and when it's tried again, as it happens",
    );
    let retry = ui.cx.update(|cx| {
        let store = cx.store();
        let due = store.due_changes(Utc::now(), 10).unwrap_or_default();
        let send = due
            .into_iter()
            .find(|pending| pending.email.0 == plans && pending.change == Change::Send)
            .expect("its send");
        let retry = Utc::now() + chrono::Duration::hours(1);
        store
            .postpone(&send, "the token can't send mail", retry)
            .expect("put off");
        crate::mail::changed_on_server(cx);
        retry
    });
    let at = retry.with_timezone(&Local).format("%H:%M");
    ui.wait(ms(300));
    let said = ui.log_since(&format!(
        "date of email {plans}: Not sent: the token can't send mail. Trying again at {at}."
    ));
    ui.check(
        "beside its sheet: not sent, why, and when it's tried again",
        said,
    )?;
    let row = ui.log_since(&format!("email {plans} in the list: not sent"));
    ui.check("and Sent under it, read again: its row, not sent", row)?;
    ui.wait(ms(300));
    ui.shot("not-sent");
    ui.key_logs("escape", "Escape: back to Sent", "showed list")?;
    ui.wait(ms(600));
    ui.shot("not-sent-row");

    ui.step("Dark, the same, in dark's color for what warns");
    ui.key_logs("0 j j", "the ⋮ menu's Dark row", "more menu: dark")?;
    ui.key_logs("enter", "Return switches to dark", "appearance: dark")?;
    ui.wait(ms(600));
    ui.shot("not-sent-row-dark");
    ui.key_logs("enter", "Return opens it", &format!("opened email {plans}"))?;
    ui.wait(ms(600));
    ui.shot("not-sent-dark");
    ui.key_logs("0 j", "the ⋮ menu's Light row", "more menu: light")?;
    ui.key_logs("enter", "Return switches back", "appearance: light")?;

    ui.step("Settings counts it among what's to send, and says it isn't sent");
    ui.key_logs(
        "cmd-,",
        "⌘, shows Settings",
        "settings: Connecting… · 1 change to send · 1 message not sent",
    )?;
    ui.key_logs("tab", "Tab: the server", "settings field: server")?;
    ui.key_logs("tab", "the username", "settings field: user")?;
    ui.key_logs("tab", "the token", "settings field: token")?;

    ui.step("A read-only one: nothing done here reaches the server");
    ui.type_text(READ_ONLY_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    for line in [
        "the token for me@example.com is read-only",
        "connected to https://api.fastmail.com as me@example.com",
        // A new token: what the last couldn't do is due now (the sync holds it, read-only).
        "1 change put off is due now, for the new token",
        "settings: the token is read-only",
    ] {
        let logged = ui.log_since(line);
        ui.check(line, logged)?;
    }
    ui.shot("read-only");

    ui.step("One that may do it all again: Settings says nothing more, the message due now");
    ui.type_text(GOOD_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    let said = ui.log_since("settings: the token may do it all");
    ui.check("the line's gone", said)?;
    let retry = ui.sql(&format!(
        "select retry_at is null from pending_changes where email_id = {plans}"
    ));
    ui.equals("no later time for the message", retry.as_str(), "1")?;

    ui.step("Sent (as the sync does): its sheet and its row say when it was written again");
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {plans}"))?;
    ui.log_mark();
    ui.cx.update(|cx| {
        let store = cx.store();
        let due = store.due_changes(Utc::now(), 10).unwrap_or_default();
        for pending in due.iter().filter(|pending| pending.email.0 == plans) {
            store.acknowledge(pending.id).expect("acknowledged");
        }
        crate::mail::changed_on_server(cx);
    });
    ui.wait(ms(300));
    let sent = ui.log_since(&format!("date of email {plans}: sent"));
    ui.check("beside its sheet: sent", sent)?;
    let loaded = ui.log_since("loaded 1 emails in sent");
    let row = ui.log_since(&format!("email {plans} in the list:"));
    ui.check(
        "Sent read again, its row saying nothing more",
        loaded && !row,
    )?;
    ui.shot("sent");
    ui.key_logs("escape", "Escape: back to Sent", "showed list")?;

    ui.step(
        "Another, put in the Trash before it's sent: held there, not sent, saying so quietly, and deleted for good with its thread",
    );
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("friend@example.com");
    ui.key("tab");
    ui.type_text("Second thoughts");
    ui.key("tab");
    ui.type_text("Never mind.");
    ui.key_logs("cmd-enter", "⌘Return sends it", "sent email")?;
    let second = ui.id_of("Second thoughts");
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key_logs("@", "⇧2: Sent", "showed tab sent")?;
    let selected = ui.selected();
    ui.equals("it's the first in Sent", selected, Some(second))?;
    ui.key_asked(
        "backspace",
        &format!("moving email {second} to trash"),
        "⌫ puts it in the Trash",
        &format!("moved email {second} to trash"),
    )?;
    let held = ui.cx.update(|cx| {
        let store = cx.store();
        let due = store.due_changes(Utc::now(), 10).unwrap_or_default();
        !due.iter()
            .any(|pending| pending.email.0 == second && pending.change == Change::Send)
    });
    ui.check("its sending isn't due from there", held)?;
    let queued = ui.sql(&format!(
        "select count(*) from pending_changes where email_id = {second} and change = 'send'"
    ));
    ui.equals("but kept, should it come out", queued.as_str(), "1")?;
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.log_mark();
    ui.key_logs("shift-t", "⇧T shows the Trash", "showed tab trash")?;
    let row = ui.log_since(&format!("email {second} in the list: not sent"));
    ui.check("its row: not sent", row)?;
    let selected = ui.selected();
    ui.equals("it's the first in the Trash", selected, Some(second))?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("date of email {second}: Not sent: it's in the Trash."),
    )?;
    let button = format!("delete thread button of email {second}");
    ui.wait(ms(600));
    ui.shot("not-sent-trash");
    let position = ui.at(&button).expect("the button's place");
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since(&format!(
        "asked about deleting the thread of email {second}"
    ));
    ui.check("Permanently delete this thread asks first", asked)?;
    ui.key_logs(
        "enter",
        "Return: deleted for good",
        &format!("deleted the thread of email {second} for good: 1 emails"),
    )?;
    let count = ui.sql(&format!("select count(*) from emails where id = {second}"));
    ui.equals("gone from the database", count.as_str(), "0")?;
    let queued = ui.sql(&format!(
        "select count(*) from pending_changes where email_id = {second}"
    ));
    ui.equals("its sending with it", queued.as_str(), "0")?;
    ui.key_logs("@", "⇧2: back to Sent", "showed tab sent")?;
    ui.key_logs("cmd-,", "⌘, shows Settings", "settings: Connecting…")?;

    ui.step("As the server's mail comes in, Settings says how far it has got");
    let says = |ui: &mut Ui, status: Status, line: &str| {
        ui.log_mark();
        ui.cx.update(|cx| crate::sync::set_status(status, cx));
        ui.wait(ms(100));
        let said = ui.log_since(&format!("settings: {line}"));
        ui.check(line, said)
    };
    let bringing = |here, checking| Status::BringingIn {
        here,
        total: Some(2255),
        checking,
    };
    says(
        ui,
        bringing(1250, false),
        "Bringing in mail: 1,250 of 2,255 messages",
    )?;
    ui.shot("bringing-in");
    let logged = ui.log_since("sync: Bringing in mail: 1,250 of 2,255 messages");
    ui.check("logged as it begins", logged)?;
    says(
        ui,
        bringing(1300, false),
        "Bringing in mail: 1,300 of 2,255 messages",
    )?;
    let logged = ui.log_since("sync: Bringing in mail");
    ui.check("and not with each batch", !logged)?;
    says(
        ui,
        bringing(2255, true),
        "Checking that all the mail is here…",
    )?;
    says(ui, Status::Connecting, "Connecting…")?;

    ui.step("My file (config.toml): what it names is Settings', and Connect writes it");
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    let file = ui.file("config.toml");
    let names = |username: &str, server: &str| {
        format!("# mine\n[account]\nserver = \"{server}\"\nusername = \"{username}\" # me\n")
    };
    std::fs::write(
        &file,
        names("other@example.com", "https://api.fastmail.com"),
    )
    .unwrap();
    let read = crate::config::read(&file);
    ui.cx.update(|cx| crate::config::set_file(read, cx));
    ui.log_mark();
    ui.key_logs("cmd-,", "⌘, reads it again", "showed settings")?;
    ui.wait(ms(400));
    let waits = ui.log_since(
        "config.toml names other@example.com at https://api.fastmail.com: Connect replaces",
    );
    ui.check("another account in it waits for Connect", waits)?;
    ui.shot("config-another");
    // The account it syncs with again, its server written as I might: Connect writes it as
    // Settings keeps it, my comments kept.
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    std::fs::write(&file, names("me@example.com", "https://api.fastmail.com/")).unwrap();
    ui.key_logs("cmd-,", "⌘, reads it again", "showed settings")?;
    ui.wait(ms(400));
    ui.key_logs("tab", "Tab: the server", "settings field: server")?;
    ui.key_logs("tab", "the username", "settings field: user")?;
    ui.key_logs("tab", "the token", "settings field: token")?;
    ui.type_text(GOOD_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(600));
    let wrote = ui.log_since("wrote me@example.com's account to");
    ui.check("Connect writes it", wrote)?;
    let written = std::fs::read_to_string(&file).unwrap_or_default();
    ui.equals(
        "as Settings keeps it, the comments mine",
        written.as_str(),
        names("me@example.com", "https://api.fastmail.com").as_str(),
    )?;

    ui.step("What the environment gives is shown, and can't be typed in");
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    ui.cx.update(|cx| {
        let given = Overrides {
            server: Some("https://api.fastmail.com".into()),
            user: Some("me@example.com".into()),
            token: Some("fmu1-from-the-environment".into()),
        };
        account::set_overrides(given, cx);
    });
    ui.key_logs(
        "cmd-,",
        "⌘, shows them",
        "the environment gives the account's server, user, token",
    )?;
    ui.wait(ms(600));
    ui.key_logs("tab", "Tab goes past them", "settings field: rule")?;
    ui.shot("given");

    ui.step("The log file has the account, and none of its tokens");
    let log = std::fs::read_to_string(ui.file("Wavelope.log")).unwrap_or_default();
    ui.check(
        "the token saved, in the Keychain",
        log.contains(" INFO  account      saved the token for me@example.com in the Keychain"),
    )?;
    ui.check(
        "the token refused",
        log.contains(" WARN  settings     the server didn't take the token for me@example.com"),
    )?;
    ui.check(
        "the mail replaced",
        log.lines()
            .any(|line| line.contains(" INFO  account      replaced 254 messages and ")),
    )?;
    ui.check(
        "no token, typed, pasted or the environment's",
        !log.contains("fmu1-"),
    )?;
    Ok(())
}

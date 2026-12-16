//! Settings' Account (`settings_page.rs`, `account.rs`): Settings under its name, as a list is,
//! under no tab; Tab and ⇧Tab through the fields; a token the server refuses, never copied out of
//! its field; a pasted one it takes, which replaces the sample mail with the account's once asked
//! (me, my signatures and the language rules staying), kept in the Keychain (the tests' own, off
//! screen); another account asked about and left as it was; a token that can't read mail refused,
//! one that can't send and one that's read-only taken, Settings saying so under the fields and
//! what to make instead; what the environment gives shown and not typed in. The log file
//! (`app_log.rs`) has what happened, and no token.

use std::time::Duration;

use gpui::ClipboardItem;

use super::{Checked, GOOD_TOKEN, NO_MAIL_TOKEN, READ_ONLY_TOKEN, UNSENDING_TOKEN, Ui};
use crate::account::Overrides;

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

    ui.step("A read-only one: nothing done here reaches the server");
    ui.type_text(READ_ONLY_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    for line in [
        "the token for me@example.com is read-only",
        "connected to https://api.fastmail.com as me@example.com",
        "settings: the token is read-only",
    ] {
        let logged = ui.log_since(line);
        ui.check(line, logged)?;
    }
    ui.shot("read-only");

    ui.step("One that may do it all again: Settings says nothing more");
    ui.type_text(GOOD_TOKEN);
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(300));
    let said = ui.log_since("settings: the token may do it all");
    ui.check("the line's gone", said)?;

    ui.step("What the environment gives is shown, and can't be typed in");
    ui.key_logs("escape", "Escape leaves Settings", "showed list")?;
    ui.cx.update(|cx| {
        cx.set_global(Overrides {
            server: Some("https://api.fastmail.com".into()),
            user: Some("me@example.com".into()),
            token: Some("fmu1-from-the-environment".into()),
        })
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
    let log = std::fs::read_to_string(ui.file("Waterway.log")).unwrap_or_default();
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

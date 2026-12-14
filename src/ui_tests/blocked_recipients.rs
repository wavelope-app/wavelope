//! A blocked contact among a message's recipients (`memo.rs`, `pills.rs`): the memo has Blocked's
//! icon before their name, a reply leaves them out, and a message to them isn't sent (their pill
//! red, the sheet saying why) till they're taken out.

use std::time::Duration;

use super::{Checked, Ui};

/// Selects message `id` in the list shown, from its top, with j: `false` if it isn't there.
fn select(ui: &mut Ui, id: i64) -> bool {
    ui.key("g");
    for _ in 0..20 {
        if ui.selected() == Some(id) {
            return true;
        }
        ui.key("j");
    }
    false
}

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let moodboard = ui.id_of("Moodboard for the new site");
    let sarah =
        ui.sql("select contact_id from contact_addresses where address = 'sarah@millerlabs.io'");

    ui.step("Sarah, copied on Maria's moodboard, blocked from her name in its memo");
    let found = select(ui, moodboard);
    ui.check("Maria's moodboard, in Sort through", found)?;
    ui.key_logs(
        "enter",
        "Return opens it: Sarah in Cc",
        &format!(
            "memo of email {moodboard}: reply to hello@acme-design.com (same domain); to you; cc \
             Sarah Miller"
        ),
    )?;
    ui.wait(ms(300));
    let name = ui.at(&format!(
        "recipient sarah@millerlabs.io of email {moodboard}"
    ));
    let name = name.expect("Sarah's name in the memo");
    ui.log_mark();
    ui.click(name);
    let page = ui.log_since(&format!("showed contact {sarah}"));
    ui.check("a click on her name opens her page", page)?;
    ui.key_logs(
        "e",
        "e asks",
        &format!("asked about blocking contact {sarah}"),
    )?;
    ui.key_logs(
        "enter",
        "Return blocks her",
        &format!("moved contact {sarah} to drawer blocked"),
    )?;
    ui.wait(ms(1300));

    ui.step("Back on the moodboard, the memo has Blocked's icon before her name");
    ui.key_logs(
        "escape",
        "Escape: the moodboard again, Sarah blocked",
        &format!(
            "memo of email {moodboard}: reply to hello@acme-design.com (same domain); to you; cc \
             Sarah Miller (blocked)"
        ),
    )?;
    ui.wait(ms(500));
    ui.shot("memo-blocked");

    ui.step("A reply goes to the studio, and leaves Sarah out of Cc");
    ui.key_logs(
        "r",
        "r starts a reply",
        &format!("opened compose (Reply({moodboard}))"),
    )?;
    ui.wait(ms(500));
    let studio = ui.at("pill hello@acme-design.com in to");
    ui.check("To has the studio", studio.is_some())?;
    let (sarah_pill, cc) = (
        ui.log_since("pill sarah@millerlabs.io in"),
        ui.log_since("showed the cc row"),
    );
    ui.check("no Sarah, and no Cc row for nobody", !sarah_pill && !cc)?;
    ui.shot("reply-without-her");

    ui.step("Put in Cc by hand, her pill is red, and ⌘Return refuses to send it, saying why");
    ui.key_logs("alt-cmd-c", "⌥⌘C shows Cc", "showed the cc row")?;
    ui.type_text("sarah@millerlabs.io,");
    ui.wait(ms(300));
    let pill = ui.at("pill sarah@millerlabs.io in cc");
    ui.check("her pill, in Cc", pill.is_some())?;
    ui.shot("blocked-pill");
    ui.key_logs(
        "cmd-enter",
        "⌘Return: refused",
        "refused sending to blocked sarah@millerlabs.io",
    )?;
    let sent = ui.log_since("sent email");
    ui.check("not sent", !sent)?;
    // Past when a save still to come would have been: what it says stays.
    ui.wait(ms(900));
    ui.shot("refused");

    ui.step("Taken out again, it goes");
    let x = ui.at("remove sarah@millerlabs.io from cc");
    let x = x.expect("her pill's ×");
    ui.log_mark();
    ui.click(x);
    let removed = ui.log_since("removed sarah@millerlabs.io from cc");
    ui.check("her × takes her out", removed)?;
    ui.key_logs("cmd-enter", "⌘Return sends it", "sent email")?;
    ui.wait(ms(1200));
    let cc = ui.sql(&format!(
        "select cc_addresses from emails where in_reply_to = {moodboard} and role = 'sent'"
    ));
    ui.equals("to the studio alone", cc.as_str(), "")
}

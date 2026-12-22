//! Contacts suggested as recipients are written, in To, Cc and Bcc: known ones only (not a new
//! sender, the lookalike of a known one, nor a blocked one), each address of theirs that matches
//! on a row of its own, all alike (their picture, name and the address), in the order the
//! contact has them; ↓ and ↑ through them, Return, Tab (going on to the next field) or a click
//! picking one, Escape closing them, ⌘Z taking a pick back; an address typed whole picked as it
//! is, one that's none of theirs too.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    // Jana has a second address.
    let jana = ui
        .sql("select contact_id from contact_addresses where address = 'jana.novakova@zoznam.sk'");
    let db = rusqlite::Connection::open(&ui.db).unwrap();
    db.execute(
        &format!(
            "insert into contact_addresses (address, contact_id, position)
             values ('jana@praca.example', {jana}, 1)"
        ),
        [],
    )
    .unwrap();

    ui.step(
        "In To, a known contact is suggested as their name is typed: each of their addresses, \
         in their order, a row alike for each",
    );
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("jan");
    let suggested =
        ui.log_since("suggested for \"jan\": jana.novakova@zoznam.sk, jana@praca.example");
    ui.check("jan: Jana's addresses, in her order", suggested)?;
    ui.wait(ms(300));
    ui.shot("suggested");
    let size = crate::compose::SUGGESTION_PICTURE;
    for index in 0..2 {
        let what = format!("suggestion {index} picture");
        let face = ui.at(&what).is_some_and(|at| ui.is_face(at, size));
        ui.check(&format!("row {index}: her face before her name"), face)?;
    }
    let (first, second) = (ui.at("suggestion 0"), ui.at("suggestion 1"));
    let alike = matches!((first, second), (Some(a), Some(b)) if a.0 == b.0 && b.1 > a.1);
    ui.check("the two rows alike, one under the other", alike)?;
    ui.key_logs("down", "↓ goes down them", "key down: compose::SuggestNext")?;
    ui.key_logs("up", "↑ back up", "key up: compose::SuggestPrevious")?;
    ui.key_logs(
        "enter",
        "Return picks the one highlighted",
        "picked suggestion jana.novakova@zoznam.sk",
    )?;
    ui.type_text("praca");
    let other = ui.log_since("suggested for \"praca\": jana@praca.example");
    ui.check(
        "her other address alone: the first's in the field already",
        other,
    )?;
    ui.key_logs(
        "escape",
        "Escape closes the suggestions",
        "dismissed the suggestions",
    )?;
    let closed = ui.log_since("closed compose");
    ui.check("and not the message", !closed)?;

    ui.step("New senders, a known one's lookalike and blocked senders aren't suggested");
    ui.key("alt-backspace");
    ui.type_text("emma");
    let emma = ui.log_since("suggested nothing for \"emma\"");
    ui.check("not Emma, a new sender", emma)?;
    ui.key("alt-backspace");
    ui.type_text("kevin");
    let kevin = ui.log_since("suggested nothing for \"kevin\"");
    ui.check("not Kevin, blocked", kevin)?;
    ui.key("alt-backspace");
    ui.type_text("maria");
    let maria = ui.log_since("suggested for \"maria\": maria@acme-design.com");
    ui.check("Maria Chen, and not her lookalike (acme-design.co)", maria)?;
    ui.key_logs(
        "tab",
        "Tab picks one too",
        "picked suggestion maria@acme-design.com",
    )?;

    ui.step(
        "In Cc (⌥⌘C shows it, Tab having gone on past it), a click picks one; ⌘Z takes it back",
    );
    ui.key_logs("alt-cmd-c", "⌥⌘C shows Cc", "showed the cc row")?;
    ui.type_text("horv");
    let peter = ui.log_since("suggested for \"horv\": peter@horvath.sk");
    ui.check("Peter Horváth, by his name without its diacritics", peter)?;
    ui.wait(ms(300));
    let row = ui.at("suggestion 0").expect("a suggestion");
    ui.log_mark();
    ui.click(row);
    let picked = ui.log_since("picked suggestion peter@horvath.sk");
    ui.check("a click on it picks it", picked)?;
    ui.wait(ms(300));
    ui.shot("picked");
    ui.key_logs("cmd-z", "⌘Z takes it back", "suggested for \"horv\"")?;
    ui.key_logs(
        "enter",
        "and Return picks it again",
        "picked suggestion peter@horvath.sk",
    )?;

    ui.step("Bcc: Jana's other address typed whole is the one picked, not her first");
    ui.key_logs("alt-cmd-b", "⌥⌘B shows Bcc", "showed the bcc row")?;
    ui.type_text("jana@praca.example");
    let one = ui.log_since("suggested for \"jana@praca.example\": jana@praca.example");
    ui.check("that one of hers suggested, alone", one)?;
    ui.key_logs(
        "tab",
        "Tab picks the one typed",
        "picked suggestion jana@praca.example",
    )?;
    ui.key_logs("cmd-w", "⌘W closes it, kept", "closed compose")?;
    let kept = ui.sql(&format!(
        "select to_addresses, cc_addresses, bcc_addresses from {MAIL} where mailbox = 'drafts'
           order by id desc limit 1"
    ));
    ui.equals(
        "the draft has them, as a header does",
        kept.as_str(),
        "Jana Nováková <jana.novakova@zoznam.sk>, Maria Chen <maria@acme-design.com>|\
         Peter Horváth <peter@horvath.sk>|Jana Nováková <jana@praca.example>",
    )?;

    ui.step("Her addresses in another order (as the editor saves them): suggested in that one");
    db.execute(
        &format!("update contact_addresses set position = 1 - position where contact_id = {jana}"),
        [],
    )
    .unwrap();
    ui.key_logs("cmd-n", "⌘N starts another", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("jan");
    let suggested =
        ui.log_since("suggested for \"jan\": jana@praca.example, jana.novakova@zoznam.sk");
    ui.check("jan: her work address first now", suggested)?;
    ui.key_logs(
        "enter",
        "Return picks the first",
        "picked suggestion jana@praca.example",
    )?;

    ui.step(
        "An address typed whole that's only a part of hers goes in as it is, not as hers: with a comma, Tab or Return; ↓ still goes to hers",
    );
    let part = "novakova@zoznam.sk";
    let suggested = format!("suggested for \"{part}\": jana.novakova@zoznam.sk");
    for (keys, how) in [(",", "a comma"), ("tab", "Tab"), ("enter", "Return")] {
        ui.log_mark();
        ui.type_text(part);
        let hers = ui.log_since(&suggested);
        ui.check("hers suggested", hers)?;
        ui.wait(ms(100));
        ui.shot("typed-whole");
        ui.log_mark();
        ui.key(keys);
        let added = ui.log_since(&format!("added {part} to to"));
        let picked = ui.log_since("picked suggestion");
        ui.check(&format!("{how} takes what's typed"), added && !picked)?;
        if keys != "," {
            ui.key("shift-tab");
        }
        ui.key("backspace backspace");
    }
    ui.type_text(part);
    ui.key("down");
    ui.key_logs(
        "enter",
        "↓, then Return picks hers",
        "picked suggestion jana.novakova@zoznam.sk",
    )
}

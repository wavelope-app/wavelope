//! Recipients as pills in To, Cc and Bcc (`pills.rs`): a comma finishes one (the contact
//! suggested for what was typed, if there is one), Tab the last; an address no contact has is a
//! gray pill, what isn't an address a red one; ⌫ from what's typed selects the last, ⌫ again
//! takes it away, ⌘Z puts it back; ← and ⌦; a click on a pill's × takes it away; a long list
//! wraps. A reply to the lookalike's invoice, whose Reply-To is at Gmail, has its address in To
//! with the red ↩, and a click on that replies to the sender's address instead (⌘Z, back). A
//! reply goes to everyone: the moodboard's has Sarah in Cc, and her × narrows it. A double-click
//! to edit one is the VM's (macOS counts the clicks).

use std::time::Duration;

use super::{Checked, MAIL, Ui};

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
    let lookalike = ui.id_of("Invoice overdue - action required");
    let draft_to = |ui: &mut Ui| {
        ui.advance(ms(1000));
        ui.sql(&format!(
            "select to_addresses from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
    };

    ui.step("A comma finishes a recipient: as it was typed, or the contact suggested for it");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.log_mark();
    ui.type_text("marek@vesely.sk,");
    let marek = ui.log_since("added marek@vesely.sk to to");
    ui.check("an address no contact has: a pill of its own", marek)?;
    ui.type_text("jan");
    let suggested = ui.log_since("suggested for \"jan\": jana.novakova@zoznam.sk");
    ui.check("jan: Jana suggested", suggested)?;
    ui.log_mark();
    ui.type_text(",");
    let jana = ui.log_since("picked suggestion jana.novakova@zoznam.sk");
    ui.check("a comma after it puts her in, as Return would", jana)?;
    ui.type_text("jozef@firma");
    ui.key_logs(
        "tab",
        "Tab finishes what's typed, not an address",
        "added jozef@firma to to",
    )?;
    ui.wait(ms(300));
    let pills = [
        "pill marek@vesely.sk in to",
        "pill jana.novakova@zoznam.sk in to",
        "pill jozef@firma in to",
    ]
    .map(|pill| ui.at(pill));
    ui.check(
        "three pills along To, in the order they came",
        pills.iter().all(Option::is_some)
            && pills.windows(2).all(|two| match (two[0], two[1]) {
                (Some((left, y)), Some((right, y2))) => left < right && y == y2,
                _ => false,
            }),
    )?;
    ui.shot("pills");
    let picture = ui.at("picture on pill jana.novakova@zoznam.sk in to");
    let face = picture.is_some_and(|at| ui.is_face(at, crate::pills::PICTURE));
    ui.check(
        "Jana's pill has her picture at its left end (her face: she has none of her own)",
        face,
    )?;
    let none = ui.at("picture on pill marek@vesely.sk in to").is_none()
        && ui.at("picture on pill jozef@firma in to").is_none();
    ui.check(
        "an address no contact has, or what isn't one: no picture",
        none,
    )?;
    let to = draft_to(ui);
    ui.equals(
        "the draft has them, as a header does",
        to.as_str(),
        "marek@vesely.sk, Jana Nováková <jana.novakova@zoznam.sk>, jozef@firma",
    )?;

    ui.step("⌫ from what's typed selects the last pill, ⌫ again takes it away, ⌘Z puts it back");
    ui.key_logs(
        "shift-tab",
        "⇧Tab, back to To",
        "key shift-tab: compose::PreviousField",
    )?;
    ui.key_logs(
        "backspace",
        "⌫ selects the last pill",
        "selected pill jozef@firma in to",
    )?;
    ui.wait(ms(300));
    ui.shot("selected");
    ui.key_logs(
        "backspace",
        "⌫ again takes it away",
        "removed jozef@firma from to",
    )?;
    ui.key_logs("cmd-z", "⌘Z puts it back", "put back jozef@firma in to")?;
    ui.key_logs(
        "left",
        "← selects the last again",
        "selected pill jozef@firma in to",
    )?;
    ui.key_logs(
        "left",
        "← again, the one before",
        "selected pill jana.novakova@zoznam.sk in to",
    )?;
    ui.key_logs(
        "delete",
        "⌦ takes that one away",
        "removed jana.novakova@zoznam.sk from to",
    )?;
    ui.log_mark();
    ui.type_text("x");
    let typed = ui.log_since("suggested");
    ui.check("typing goes on after the pills", typed)?;
    ui.key("backspace");

    ui.step("A click on a pill's × takes it away");
    let x = ui.at("remove marek@vesely.sk from to").expect("Marek's ×");
    ui.log_mark();
    ui.click(x);
    let removed = ui.log_since("removed marek@vesely.sk from to");
    ui.check("Marek's pill goes", removed)?;
    let to = draft_to(ui);
    ui.equals("the draft has the one left", to.as_str(), "jozef@firma")?;

    ui.step("A long list wraps onto the lines it needs");
    ui.key("tab tab");
    let addresses: Vec<String> = (1..=9).map(|n| format!("guest{n}@example.com")).collect();
    ui.type_text(&format!("{},", addresses.join(", ")));
    ui.wait(ms(300));
    let first = ui.at("pill guest1@example.com in bcc");
    let last = ui.at("pill guest9@example.com in bcc");
    ui.check(
        "nine pills in Bcc, the last on a line under the first",
        matches!((first, last), (Some((_, top)), Some((_, below))) if below > top),
    )?;
    ui.shot("wrapped");
    ui.key_logs("cmd-w", "⌘W closes it, kept", "closed compose")?;

    ui.step(
        "A reply to the lookalike's invoice goes to its Reply-To at Gmail, its pill marked red",
    );
    ui.key_logs("shift-x", "⇧X opens Spam", "showed tab junk")?;
    let found = select(ui, lookalike);
    ui.check("the lookalike's invoice, in Spam", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {lookalike}"),
    )?;
    ui.key_logs("r", "r starts a reply", "opened compose (Reply")?;
    ui.wait(ms(500));
    let pill = ui.at("pill maria.chen.payments@gmail.com in to");
    ui.check("To has the address it asked for replies at", pill.is_some())?;
    let cue = ui.at("reply-to cue of maria.chen.payments@gmail.com");
    ui.check(
        "with the ↩ on its pill, before its name",
        matches!((cue, pill), (Some((cx, cy)), Some((px, py))) if cx < px && cy == py),
    )?;
    ui.shot("reply-to");

    ui.step("A click on the ↩ replies to the sender's address instead; ⌘Z, back");
    ui.log_mark();
    ui.click(cue.unwrap());
    let swapped =
        ui.log_since("swapped maria.chen.payments@gmail.com for maria@acme-design.co in to");
    ui.check("the sender's address in its place", swapped)?;
    ui.wait(ms(300));
    ui.shot("swapped");
    let to = draft_to(ui);
    ui.equals(
        "the draft goes to where it came from",
        to.as_str(),
        "Maria Chen <maria@acme-design.co>",
    )?;
    ui.key_logs(
        "cmd-z",
        "⌘Z puts the Reply-To back",
        "put back maria.chen.payments@gmail.com in to",
    )?;
    let to = draft_to(ui);
    ui.equals(
        "and the draft has it again",
        to.as_str(),
        "Maria Chen <maria.chen.payments@gmail.com>",
    )?;
    ui.key_logs("cmd-w", "⌘W closes it, kept", "closed compose")?;
    // Its envelope lands in Drafts first.
    ui.wait(ms(1300));

    ui.step(
        "A reply goes to everyone: the moodboard's to its studio, Sarah in Cc; taking her out narrows it",
    );
    let moodboard = ui.id_of("Moodboard for the new site");
    ui.key_logs("shift-s", "⇧S opens Sort through", "showed tab inbox")?;
    let found = select(ui, moodboard);
    ui.check("Maria's moodboard, in Sort through", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {moodboard}"),
    )?;
    ui.key_logs(
        "r",
        "r starts a reply",
        &format!("opened compose (Reply({moodboard}))"),
    )?;
    ui.wait(ms(500));
    let studio = ui.at("pill hello@acme-design.com in to");
    ui.check(
        "To has the studio, where it asked for replies",
        studio.is_some(),
    )?;
    let sarah = ui.at("pill sarah@millerlabs.io in cc");
    ui.check("Cc has Sarah, who it was copied to", sarah.is_some())?;
    ui.shot("reply-to-all");
    let x = ui
        .at("remove sarah@millerlabs.io from cc")
        .expect("Sarah's ×");
    ui.log_mark();
    ui.click(x);
    let removed = ui.log_since("removed sarah@millerlabs.io from cc");
    ui.check("her × takes her out", removed)?;
    ui.advance(ms(1000));
    let cc = ui.sql(&format!(
        "select cc_addresses from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
    ));
    ui.equals("the reply goes to the studio alone", cc.as_str(), "")
}

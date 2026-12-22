//! Recipients as pills in To, Cc and Bcc (`pills.rs`): a comma finishes one (the contact
//! suggested for what was typed, if there is one), Tab the last; an address no contact has is a
//! gray pill, what isn't an address a red one; ⌫ from what's typed selects the last, ⌫ again
//! takes it away, ⌘Z puts it back; ← and ⌦; a click on a pill's × takes it away; a long list
//! wraps (in Bcc, shown by a click on its word). A reply to the lookalike's invoice, whose
//! Reply-To is at Gmail, has its address in To, a pill as any other (the memo says where it asked
//! for replies). A reply goes to everyone: the moodboard's has Sarah in Cc, its row showing, and
//! her × narrows it. A double-click takes one out to edit, what was being typed going in as a pill
//! (macOS counting the clicks is the VM's).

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
    ui.wait(ms(300));
    // Hers, a contact's: her name and which address of hers it is, `<jana.novakova@zoznam.sk>`.
    ui.shot("selected-contact");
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

    ui.step("A double-click takes one out to fix; what was being typed isn't lost to it");
    ui.type_text("peter@horvath.sk");
    ui.wait(ms(100));
    let pill = ui.at("pill jozef@firma in to").expect("Jozef's pill");
    ui.log_mark();
    ui.double_click(pill);
    let added = ui.log_since("added peter@horvath.sk to to");
    ui.check("what was typed goes in as a pill", added)?;
    let editing = ui.log_since("editing jozef@firma in to");
    ui.check("and Jozef's comes out", editing)?;
    ui.wait(ms(300));
    ui.shot("editing");
    ui.type_text(".sk");
    ui.key_logs("tab", "Tab puts it back", "added jozef@firma.sk to to")?;
    let to = draft_to(ui);
    ui.equals(
        "both kept, each in its place",
        to.as_str(),
        "jozef@firma.sk, peter@horvath.sk",
    )?;

    ui.step("A long list wraps onto the lines it needs, in Bcc, shown by a click on its word");
    let word = ui.at("bcc button").expect("Bcc's word at the end of To");
    ui.log_mark();
    ui.click(word);
    let shown = ui.log_since("showed the bcc row");
    ui.check("a click on Bcc shows its row", shown)?;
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
        "A reply to the lookalike's invoice goes to its Reply-To at Gmail, a pill as any other",
    );
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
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
    let cue = ui.log_has("reply-to cue of ");
    ui.check("no ↩ on its pill", !cue)?;
    ui.shot("reply-to");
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
    let (cc, bcc) = (
        ui.log_since("showed the cc row"),
        ui.log_since("showed the bcc row"),
    );
    ui.check("its row shows, with her in it; Bcc's hidden", cc && !bcc)?;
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

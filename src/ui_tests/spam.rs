//! Spam, a drawer with an icon for a name; and the lookalike's invoice, written in Maria's thread
//! and held out of it into Spam: the band says where it was written (a link to it), `s` puts it
//! back, ⌘Z holds it out again. `q` approves a sender in Spam and takes their message out of it.
//! A message in Spam in a window of its own is the VM's.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step("Spam, a drawer with an icon for a name, shows each sender's whole address");
    let drawers = ["drawer junk at ", "drawer blocked at ", "drawer trash at "];
    let along = drawers.iter().all(|drawer| ui.log_has(drawer));
    ui.check(
        "its drawer is along the bottom, with Blocked's and the Trash's",
        along,
    )?;
    ui.key_logs("shift-x", "⇧X shows Spam", "showed tab junk")?;
    let title = ui.log_has("title junk at ");
    ui.check("its name over it, as every list has", title)?;
    let loaded = ui.log_has("loaded 4 emails in junk");
    ui.check("with the sample's four", loaded)?;
    ui.wait(ms(500));
    ui.shot("spam");

    ui.step(
        "Written in someone else's thread, a message in Spam is held out of it, and says where; s puts it back, ⌘Z holds it out again",
    );
    let lookalike = ui.id_of("Invoice overdue - action required");
    let maria = ui.id_of("Proposal: website redesign");
    let written_at = ui.id_of("Re: Proposal: website redesign");
    let held = ui.sql(&format!(
        "select t.held_out_of = (select thread_id from emails where id = {maria})
           from emails e join threads t on t.id = e.thread_id where e.id = {lookalike}"
    ));
    ui.equals(
        "the lookalike's invoice is on a thread of its own, held out of Maria's",
        held.as_str(),
        "1",
    )?;
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals(
        "G: it's the last in Spam, the oldest",
        selected,
        Some(lookalike),
    )?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {lookalike}"),
    )?;
    let link = format!("written in link of email {lookalike}");
    let shown = ui.at_since(&link);
    ui.check(
        "the band over it says where it was written, a link",
        shown.is_some(),
    )?;
    ui.wait(ms(500));
    ui.shot("held-out");
    ui.log_mark();
    ui.click(shown.unwrap());
    let opened = ui.log_since(&format!("opened email {written_at}"));
    ui.check(
        "a click opens Maria's thread, at my reply, which it came after",
        opened,
    )?;
    let without = ui.log_since(&format!("showed thread of email {written_at}: 3 messages"));
    ui.check("without it: 3 messages", without)?;
    ui.wait(ms(500));
    ui.shot("written-in");
    ui.key_logs("escape", "Escape: Spam's list", "showed list")?;
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals("the invoice selected", selected, Some(lookalike))?;
    ui.key_logs(
        "s",
        "s puts it back in its thread",
        &format!("put email {lookalike} back in its thread, in inbox"),
    )?;
    let same = ui.same_thread(lookalike, maria);
    ui.check("Maria's", same)?;
    let mailbox = ui.mailbox_of(lookalike);
    ui.equals("in Sort through with it", mailbox.as_str(), "inbox")?;
    let flew = ui.log_since(&format!("flew email {lookalike} to inbox"));
    ui.check("its envelope flies to Sort through's drawer", flew)?;
    let listed = ui.log_since("loaded 3 emails in junk");
    ui.check("Spam lists 3 now", listed)?;
    ui.wait(ms(1300));
    ui.log_mark();
    ui.key("cmd-z");
    ui.wait(ms(600));
    ui.shot("row-growing-back");
    let undone = ui.log_since(&format!(
        "undid Put back in its thread of email {lookalike}"
    ));
    ui.check("⌘Z holds it out again", undone)?;
    let same = ui.same_thread(lookalike, maria);
    ui.check("out of Maria's thread", !same)?;
    let mailbox = ui.mailbox_of(lookalike);
    ui.equals("in Spam", mailbox.as_str(), "junk")?;
    let flew = ui.log_since(&format!("flew email {lookalike} back from inbox"));
    ui.check("its envelope flies back out of Sort through's drawer", flew)?;
    let listed = ui.log_since("loaded 4 emails in junk");
    ui.check("listed there again", listed)?;

    ui.step("q approves a new sender in Spam, and their message comes out of it to Sort through");
    let prize = ui.id_of("You have won €1,000,000");
    ui.key("g j");
    let selected = ui.selected();
    ui.equals("g j: the prize, the second", selected, Some(prize))?;
    ui.key_logs(
        "q",
        "q approves its sender",
        "approved sender claims@lottery-intl.biz",
    )?;
    let moved = ui.log_since(&format!("moved email {prize} to inbox"));
    ui.check("and moves it to Sort through", moved)?;
    let mailbox = ui.mailbox_of(prize);
    ui.equals("in the inbox", mailbox.as_str(), "inbox")?;
    let flew = ui.log_since(&format!("flew email {prize} to inbox"));
    ui.check("its envelope flies to Sort through's drawer", flew)?;
    let listed = ui.log_since("loaded 3 emails in junk");
    ui.check("Spam lists 3 now", listed)?;
    ui.wait(ms(1300));
    ui.key_logs(
        "cmd-z",
        "⌘Z undoes it",
        &format!("undid Approved claims@lottery-intl.biz of email {prize}"),
    )?;
    let mailbox = ui.mailbox_of(prize);
    ui.equals("back in Spam", mailbox.as_str(), "junk")?;
    let approved = ui.sql(
        "select c.approved from contacts c join contact_addresses a on a.contact_id = c.id
         where a.address = 'claims@lottery-intl.biz'",
    );
    ui.equals("its sender new again", approved.as_str(), "0")
}

//! Spam, a drawer with an icon for a name; and the lookalike's invoice, written in Maria's thread
//! and held out of it into Spam: the band says where it was written (a link to it), `s` puts it
//! back, ⌘Z holds it out again. A message in Spam has Spam's red band over it, a new sender's
//! too; `q` (or the band's Not spam) takes it out, back where it
//! was, its sender as they were. A spammer's next message comes in to Spam, and `x` on a new
//! sender's takes the rest of theirs in Sort through along (⌘Z, all back). Mail the server put in
//! Junk does as `x` does: its new sender a spammer, the rest of theirs in Sort through along. A
//! message in Spam in a window of its own is the VM's.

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

    ui.step("A new sender's message in Spam has Spam's red band over it, not a new sender's");
    let prize = ui.id_of("You have won €1,000,000");
    let new_sender = "select c.approved from contacts c
         join contact_addresses a on a.contact_id = c.id
         where a.address = 'claims@lottery-intl.biz'";
    ui.key("g j");
    let selected = ui.selected();
    ui.equals("g j: the prize, the second", selected, Some(prize))?;
    let approved = ui.sql(new_sender);
    ui.equals("from a new sender", approved.as_str(), "0")?;
    ui.log_mark();
    ui.key_logs("enter", "Return opens it", &format!("opened email {prize}"))?;
    ui.wait(ms(300));
    let band = ui.at_since(&format!("band of email {prize}"));
    ui.check("a band over it", band.is_some())?;
    let not_spam = ui.at_since("not spam button");
    ui.check("Spam's: with Not spam", not_spam.is_some())?;
    let approve = ui.at_since("approve button");
    ui.check("not a new sender's: no Approve", approve.is_none())?;
    let block = ui.at_since("block button");
    ui.check("nor Block: Not spam alone", block.is_none())?;
    let sender = ui.sql(&format!(
        "{} and c.spam",
        new_sender.replace("c.approved", "c.id")
    ));
    ui.check("its sender a spammer", !sender.is_empty())?;
    let spammers = ui.log_has(&format!("picture of contact {sender} is a spammer's"));
    ui.check(
        "their picture the spammer's, the same for every spammer",
        spammers,
    )?;
    let picture = ui.at(&format!("picture of email {prize}"));
    let face = picture.is_some_and(|at| ui.is_face(at, crate::margin::PICTURE));
    ui.check("not a face made for them", picture.is_some() && !face)?;
    ui.shot("spam-band");

    ui.step(
        "q: not spam. It comes out of Spam to Sort through, where it'd have gone, its sender still new; ⌘Z puts it back",
    );
    let next = ui.id_of("Vyhrali ste nový iPhone!");
    ui.key_logs(
        "q",
        "q: not spam",
        &format!("marked email {prize} not spam"),
    )?;
    let moved = ui.log_since(&format!("moved email {prize} to inbox"));
    ui.check("it moves to Sort through", moved)?;
    let mailbox = ui.mailbox_of(prize);
    ui.equals("in the inbox", mailbox.as_str(), "inbox")?;
    let approved = ui.sql(new_sender);
    ui.equals("its sender still new", approved.as_str(), "0")?;
    let unmarked = ui.log_since("marked sender claims@lottery-intl.biz not spammer");
    ui.check("a new sender again, no spammer", unmarked)?;
    let flew = ui.log_since(&format!("flew email {prize} to inbox"));
    ui.check("its envelope flies to Sort through's drawer", flew)?;
    let went_on = ui.log_since(&format!("opened email {next}"));
    ui.check("the page goes on to the message under it in Spam", went_on)?;
    ui.wait(ms(1300));
    ui.key_logs(
        "cmd-z",
        "⌘Z undoes it",
        &format!("undid Not spam of email {prize}"),
    )?;
    let mailbox = ui.mailbox_of(prize);
    ui.equals("back in Spam", mailbox.as_str(), "junk")?;
    let spam = ui.sql(&new_sender.replace("c.approved", "c.spam"));
    ui.equals("its sender a spammer again", spam.as_str(), "1")?;

    ui.step(
        "An approved sender's message archived, then moved to Spam: the band's Not spam takes it back to the archive",
    );
    let build = ui.id_of("[wavelope] Build passed on main");
    ui.key_logs("escape", "Escape: Spam's list", "showed list")?;
    ui.key_logs("shift-a", "⇧A shows the archive", "showed tab archive")?;
    let newer = ui.sql(&format!(
        "select count(*) from threads where mailbox = 'archive' and latest_at >
           (select t.latest_at from threads t join emails e on e.thread_id = t.id
            where e.id = {build})"
    ));
    ui.key(&format!("g{}", " j".repeat(newer.parse().unwrap())));
    let selected = ui.selected();
    ui.equals("the forge's build passing selected", selected, Some(build))?;
    ui.key_logs(
        "x",
        "x asks first: the forge is approved",
        &format!("asked about moving email {build} to spam"),
    )?;
    ui.key_logs(
        "enter",
        "Return: to Spam",
        &format!("moved email {build} to spam"),
    )?;
    let from = ui.sql(&format!(
        "select t.spam_from from threads t join emails e on e.thread_id = t.id
         where e.id = {build}"
    ));
    ui.equals(
        "its thread remembers it was archived",
        from.as_str(),
        "archive",
    )?;
    ui.wait(ms(1300));
    ui.key_logs("shift-x", "⇧X shows Spam", "showed tab junk")?;
    ui.key("shift-g");
    let selected = ui.selected();
    ui.equals("G: the build's, the oldest in Spam", selected, Some(build))?;
    ui.log_mark();
    ui.key_logs("enter", "Return opens it", &format!("opened email {build}"))?;
    ui.wait(ms(300));
    let band = ui.at_since(&format!("band of email {build}"));
    // Where the prize's was: its position isn't logged again.
    let button = ui.at("not spam button");
    ui.check(
        "Spam's band is over an approved sender's message too, with Not spam",
        band.is_some() && button.is_some(),
    )?;
    ui.shot("spam-band-approved");
    ui.log_mark();
    ui.click(button.unwrap());
    let marked = ui.log_since(&format!("marked email {build} not spam"));
    ui.check("a click on Not spam: not spam", marked)?;
    let archived = ui.log_since(&format!("archived email {build}"));
    ui.check("back in the archive", archived)?;
    let mailbox = ui.mailbox_of(build);
    ui.equals("in the database too", mailbox.as_str(), "archive")?;
    let flew = ui.log_since(&format!("flew email {build} to archive"));
    ui.check("its envelope flies to the archive's drawer", flew)?;
    let approved = ui.sql(
        "select c.approved from contacts c join contact_addresses a on a.contact_id = c.id
         where a.address = 'notifications@forge.dev'",
    );
    ui.equals("the forge still approved", approved.as_str(), "1")?;

    ui.step(
        "A spammer's next message comes in to Spam; x on a new sender's takes the rest of theirs in Sort through along, ⌘Z puts it all back",
    );
    let again = ui.deliver("claims@lottery-intl.biz", "Your claim expires today");
    let mailbox = ui.mailbox_of(again);
    ui.equals(
        "the prize's sender, a spammer, has their next in Spam",
        mailbox.as_str(),
        "junk",
    )?;
    ui.key_logs("shift-s", "⇧S shows Sort through", "showed tab inbox")?;
    let first = ui.deliver("offers@deals.example", "Limited offer");
    let last = ui.deliver("offers@deals.example", "Last chance");
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: a new sender's last, the newest", selected, Some(last))?;
    ui.wait(ms(300));
    ui.shot("new-sender-twice");
    ui.key_logs(
        "x",
        "x: to Spam, nothing asked of a new sender",
        &format!("moved email {last} to spam"),
    )?;
    let spammer = ui.log_since("marked sender offers@deals.example spammer");
    ui.check("they're a spammer", spammer)?;
    let along = ui.log_since("of spammer offers@deals.example to spam");
    ui.check("their other thread goes along", along)?;
    let mailbox = ui.mailbox_of(first);
    ui.equals("their first in Spam too", mailbox.as_str(), "junk")?;
    ui.wait(ms(1300));
    ui.shot("spammer-gone");
    let listed = ui.sql(&format!(
        "select count(*) from {} where mailbox = 'inbox' and id in ({first}, {last})",
        super::MAIL
    ));
    ui.equals("neither in Sort through", listed.as_str(), "0")?;
    ui.key_logs(
        "cmd-z",
        "⌘Z undoes it",
        &format!("undid Moved to Spam of email {last}"),
    )?;
    let mailboxes = (ui.mailbox_of(first), ui.mailbox_of(last));
    ui.equals(
        "both back in Sort through",
        (mailboxes.0.as_str(), mailboxes.1.as_str()),
        ("inbox", "inbox"),
    )?;
    let spam = ui.sql(
        "select c.spam from contacts c join contact_addresses a on a.contact_id = c.id
         where a.address = 'offers@deals.example'",
    );
    ui.equals("a new sender again", spam.as_str(), "0")?;

    ui.step(
        "Mail the server's filter put in Junk makes its new sender a spammer, as x does: the rest of theirs in Sort through goes to Spam with it",
    );
    let hello = ui.deliver("promo@shop.example", "Hello from the shop");
    ui.log_mark();
    let sale = ui.deliver_to(
        crate::store::Mailbox::Junk,
        "promo@shop.example",
        "Spring sale",
    );
    let mailbox = ui.mailbox_of(sale);
    ui.equals("in Spam", mailbox.as_str(), "junk")?;
    let flags = ui.sql(
        "select c.approved || c.spam from contacts c
           join contact_addresses a on a.contact_id = c.id
         where a.address = 'promo@shop.example'",
    );
    ui.equals("its sender a spammer", flags.as_str(), "01")?;
    let marked = ui.log_since("marked sender promo@shop.example spammer");
    ui.check("said so", marked)?;
    let along = ui.log_since("of spammer promo@shop.example to spam");
    ui.check("their hello goes along", along)?;
    let mailbox = ui.mailbox_of(hello);
    ui.equals("their hello in Spam too", mailbox.as_str(), "junk")?;
    let queued = ui.sql(&format!(
        "select group_concat(email_id || ' ' || change) from pending_changes
         where email_id in ({hello}, {sale})"
    ));
    ui.equals(
        "the server told of the hello alone (it has the sale there)",
        queued.as_str(),
        format!("{hello} mailbox=junk").as_str(),
    )?;
    let listed = ui.sql(&format!(
        "select count(*) from {} where mailbox = 'inbox' and id = {hello}",
        super::MAIL
    ));
    ui.equals("out of Sort through", listed.as_str(), "0")?;
    // The undo before it lands first.
    ui.wait(ms(1500));
    ui.shot("spam-from-the-server");
    Ok(())
}

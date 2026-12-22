//! `e` blocks a new sender (without asking), ⌘Z lets them in again, and Blocked, a drawer, has
//! their mail: Space opens its newest, as Return does. All of a blocked sender's mail is there,
//! the archive's too: `a` on it is refused, and letting them in (`q`) takes each thread back where
//! it was.

use std::time::Duration;

use super::{Checked, Ui};
use crate::store::StoreContext as _;

pub fn run(ui: &mut Ui) -> Checked {
    let partnership = ui.id_of("Partnership opportunity");
    let blocked_sender = "select c.blocked from contacts c
         join contact_addresses a on a.contact_id = c.id
         where a.address = 'lukas@bergerconsulting.de'";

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
    ui.key_logs("!", "⇧1 back to the inbox", "showed tab inbox")?;

    ui.step(
        "All of a blocked sender's mail goes to Blocked, from the archive too, each thread \
         remembering where it was",
    );
    let jana = "jana.novakova@zoznam.sk";
    let dinner = ui.id_of("Večera v sobotu?");
    let photos = ui.id_of("Fotky z výletu");
    let mailbox = ui.mailbox_of(photos);
    ui.equals("her photos are in the archive", mailbox.as_str(), "archive")?;
    ui.key("g j j");
    let selected = ui.selected();
    ui.equals("g j j: her dinner, in Sort through", selected, Some(dinner))?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {dinner}"),
    )?;
    ui.wait(Duration::from_millis(400));
    ui.key_logs(
        "e",
        "e on it asks first",
        &format!("asked about blocking sender {jana}"),
    )?;
    ui.wait(Duration::from_millis(300));
    let pointed = ui.log_since(&format!("question points at the sender of email {dinner}"));
    ui.check("in a bubble beside her, in the margin", pointed)?;
    let picture = ui.at(&format!("picture of email {dinner}"));
    let bubble = ui.at("question");
    ui.check(
        &format!("right of her picture, {picture:?}, over the sheet: {bubble:?}"),
        picture
            .zip(bubble)
            .is_some_and(|(picture, bubble)| bubble.0 > picture.0 + 200),
    )?;
    ui.shot("thread-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled blocking sender {jana}"),
    )?;
    ui.key_logs("escape", "Escape: Sort through again", "showed list")?;
    ui.key_logs(
        "e",
        "e asks first (she's approved)",
        &format!("asked about blocking sender {jana}"),
    )?;
    ui.key_logs(
        "enter",
        "Return blocks her",
        &format!("blocked sender {jana}"),
    )?;
    let mailbox = ui.mailbox_of(dinner);
    ui.equals("her dinner is in Blocked", mailbox.as_str(), "blocked")?;
    let mailbox = ui.mailbox_of(photos);
    ui.equals(
        "her photos too, out of the archive",
        mailbox.as_str(),
        "blocked",
    )?;
    let from = ui.sql(&format!(
        "select blocked_from from threads where id = \
         (select thread_id from emails where id = {photos})"
    ));
    ui.equals("remembering the archive", from.as_str(), "archive")?;
    let hers = ui.sql(&format!(
        "select count(*) from emails e join threads t on t.id = e.thread_id \
         where t.mailbox = 'archive' and e.from_address = '{jana}'"
    ));
    ui.equals("none of hers in the archive", hers.as_str(), "0")?;
    ui.key_logs("shift-e", "⇧E shows Blocked", "showed tab blocked")?;
    let loaded = ui.log_since("loaded 4 emails in blocked");
    ui.check("her two threads with Lukas's and Kevin's", loaded)?;
    ui.wait(Duration::from_millis(600));
    ui.shot("blocked-all-of-hers");

    ui.step("Her mail stays there: a is refused; q lets her in, each thread back where it was");
    // Its row is its newest message, mine (a reply).
    let photos_row = |ui: &Ui| ui.selected().is_some_and(|id| ui.same_thread(id, photos));
    ui.key("g");
    for _ in 0..4 {
        if photos_row(ui) {
            break;
        }
        ui.key("j");
    }
    ui.check("her photos selected", photos_row(ui))?;
    let row = ui.selected().unwrap_or(photos);
    ui.key_logs(
        "a",
        "a doesn't archive it",
        &format!("refused archive of email {row}"),
    )?;
    let shook = ui.log_since(&format!("shook email {row}"));
    ui.check("it shakes", shook)?;
    let mailbox = ui.mailbox_of(photos);
    ui.equals("still in Blocked", mailbox.as_str(), "blocked")?;
    ui.key_logs("q", "q lets her in", &format!("approved sender {jana}"))?;
    let mailbox = ui.mailbox_of(photos);
    ui.equals(
        "her photos back in the archive",
        mailbox.as_str(),
        "archive",
    )?;
    let mailbox = ui.mailbox_of(dinner);
    ui.equals("her dinner back in Sort through", mailbox.as_str(), "inbox")?;
    let flew = ui.log_since(&format!("flew email {row} to archive"));
    ui.check("the photos fly to the archive's drawer", flew)?;

    ui.step(
        "Let in on their page, a message held out of a thread is back in it: back from their page \
         shows it there",
    );
    let stranger = "stranger@example.com";
    let written = ui.deliver_reply(dinner, stranger, "Re: Večera v sobotu?", "May I come too?");
    let together = ui.same_thread(written, dinner);
    ui.check("a stranger writes in Jana's thread", together)?;
    let blocked = ui.cx.update(|cx| {
        let store = cx.store();
        let id = crate::store::EmailId(written);
        let done = crate::mail::apply(store, crate::mail::MailAction::Block, id);
        crate::mail::changed_on_server(cx);
        done.expect("block them").is_some()
    });
    let apart = !ui.same_thread(written, dinner);
    ui.check("blocked, it's held out of it", blocked && apart)?;
    ui.key_logs("shift-e", "⇧E shows Blocked", "showed tab blocked")?;
    ui.key("g");
    let selected = ui.selected();
    ui.equals("g: theirs, the newest", selected, Some(written))?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {written}"),
    )?;
    ui.wait(Duration::from_millis(600));
    let name = ui.at(&format!("name of email {written}"));
    ui.check("their name's beside it", name.is_some())?;
    ui.log_mark();
    ui.click(name.unwrap());
    let page = ui.log_since("showed contact ");
    ui.check("a click on it: their page", page)?;
    ui.wait(Duration::from_millis(300));
    ui.key_logs("q", "q lets them in", "to drawer approved")?;
    let together = ui.same_thread(written, dinner);
    ui.check("their message back in Jana's thread", together)?;
    ui.wait(Duration::from_millis(1300));
    ui.key_logs(
        "escape",
        "Escape: back to the message",
        "went back from contact ",
    )?;
    ui.wait(Duration::from_millis(300));
    let thread = ui.log_since(&format!("showed thread of email {written}"));
    ui.check("in the thread it's in now", thread)?;
    ui.shot("back-in-its-thread");
    ui.key_logs("a", "and the keys act on it", "archived email")
}

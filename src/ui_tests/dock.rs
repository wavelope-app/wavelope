//! The Dock's badge (`dock.rs`): how many messages are unread in Sort through, a new sender's left
//! out, logged as it changes and checked against the database. Down as a thread's marked read or
//! archived, up as a new sender's approved or as mail comes in, and back with ⌘Z each time. Off
//! screen the Dock is left alone; the badge itself is the VM's (`lsappinfo`).

use super::{Checked, MAIL, Ui};

/// Unread messages that came in to Sort through, but a new sender's: worked out here apart from
/// `Store::unread_to_sort`.
pub(super) fn counted(ui: &Ui) -> usize {
    ui.sql(&format!(
        "select count(*) from {MAIL} e
         where e.mailbox = 'inbox' and e.role = 'received' and not e.seen
           and not exists (select 1 from contact_addresses a join contacts c
                           on c.id = a.contact_id
                           where a.id = e.from_address_id and not c.approved)"
    ))
    .parse()
    .expect("a count")
}

/// Whether the log says the badge shows `count` since its mark.
fn shows_since(ui: &Ui, count: usize) -> bool {
    ui.log_since(&format!("Dock badge: {count} unread in Sort through"))
}

/// The selected row's message's sender is a new sender.
fn new_sender(ui: &Ui, id: i64) -> bool {
    ui.sql(&format!(
        "select c.approved from emails e join contact_addresses a on a.id = e.from_address_id
         join contacts c on c.id = a.contact_id where e.id = {id}"
    )) == "0"
}

/// How many of the messages in message `id`'s thread are unread.
fn unread_in_thread(ui: &Ui, id: i64) -> usize {
    ui.sql(&format!(
        "select count(*) from emails where not seen and role = 'received'
         and thread_id = (select thread_id from emails where id = {id})"
    ))
    .parse()
    .expect("a count")
}

/// Goes down Sort through's list from its top to the first row that `wanted` picks: its message.
fn row_where(ui: &mut Ui, wanted: impl Fn(&Ui, i64) -> bool) -> Option<i64> {
    ui.key("g");
    for _ in 0..30 {
        let selected = ui.selected()?;
        if wanted(ui, selected) {
            return Some(selected);
        }
        ui.key("j");
    }
    None
}

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("At launch, the Dock's badge counts the unread messages in Sort through, but a new sender's");
    let all: usize = ui
        .sql(&format!(
            "select count(*) from {MAIL}
             where mailbox = 'inbox' and role = 'received' and not seen"
        ))
        .parse()
        .expect("a count");
    let at_launch = counted(ui);
    let logged = ui.log_has(&format!("Dock badge: {at_launch} unread in Sort through"));
    ui.check(
        &format!("the log says {at_launch}, as the database has it"),
        logged,
    )?;
    ui.check(
        &format!("fewer than all {all} unread there: new senders' are left out"),
        at_launch > 0 && at_launch < all,
    )?;

    ui.step(
        "m marks a thread read, and its unread messages come off the badge; m again puts them back",
    );
    let row = row_where(ui, |ui, id| {
        !new_sender(ui, id) && unread_in_thread(ui, id) > 0
    });
    ui.check("a row of an approved sender's, unread", row.is_some())?;
    let row = row.unwrap();
    let unread = unread_in_thread(ui, row);
    ui.log_mark();
    ui.key("m");
    let down = shows_since(ui, at_launch - unread);
    ui.check(&format!("down by its {unread} unread"), down)?;
    ui.log_mark();
    ui.key("m");
    let back = shows_since(ui, at_launch);
    ui.check("unread again, they're counted again", back)?;

    ui.step("q approves a new sender: their unread mail is counted; ⌘Z takes it off again");
    let row = row_where(ui, |ui, id| {
        new_sender(ui, id) && unread_in_thread(ui, id) > 0
    });
    ui.check("a row of a new sender's, unread", row.is_some())?;
    let row = row.unwrap();
    ui.log_mark();
    ui.key("q");
    let theirs = counted(ui) - at_launch;
    let up = theirs > 0 && shows_since(ui, at_launch + theirs);
    ui.check(&format!("up by their {theirs} unread"), up)?;
    ui.log_mark();
    ui.key("cmd-z");
    let back = shows_since(ui, at_launch);
    ui.check("⌘Z: a new sender again, theirs left out again", back)?;
    let seen = ui.seen_of(row);
    ui.equals("their message is still unread", seen.as_str(), "0")?;

    ui.step("a archives an unread thread: it's off the badge; ⌘Z brings it back");
    let row = row_where(ui, |ui, id| {
        !new_sender(ui, id) && unread_in_thread(ui, id) > 0
    });
    ui.check("a row of an approved sender's, unread", row.is_some())?;
    let unread = unread_in_thread(ui, row.unwrap());
    ui.log_mark();
    ui.key("a");
    let down = shows_since(ui, at_launch - unread);
    ui.check("archived, it isn't in Sort through to count", down)?;
    ui.log_mark();
    ui.key("cmd-z");
    let back = shows_since(ui, at_launch);
    ui.check("⌘Z: back, and counted", back)?;

    ui.step("Mail comes in: an approved sender's is counted at once, a new sender's isn't");
    let approved_sender = ui.sql(
        "select a.address from contacts c join contact_addresses a on a.contact_id = c.id
         where c.approved and not c.me and not c.news and not c.blocked and not c.spam
         order by c.id limit 1",
    );
    ui.log_mark();
    ui.deliver(&approved_sender, "Delivered to an approved sender's");
    let up = shows_since(ui, at_launch + 1);
    ui.check(&format!("one more, from {approved_sender} (approved)"), up)?;
    ui.log_mark();
    ui.deliver("someone@new.example", "From someone new");
    let same = !ui.log_since("Dock badge:");
    ui.check("a new sender's comes in: the badge stays as it was", same)?;
    let in_inbox = ui.sql(&format!(
        "select count(*) from {MAIL} where subject = 'From someone new' and mailbox = 'inbox'"
    ));
    ui.equals(
        "though it's in Sort through, unread",
        in_inbox.as_str(),
        "1",
    )?;
    let count = counted(ui);
    ui.equals("and the database agrees", count, at_launch + 1)
}

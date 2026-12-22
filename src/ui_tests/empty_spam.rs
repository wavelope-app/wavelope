//! Spam's "Permanently delete all spam", under its mail, clicked: with everything in Spam come
//! there in the last 30 seconds (the sample, just made), it asks nothing: a bubble over it says
//! why, OK alone.
//! A minute on, a message comes in to Spam as the sync brings one in; the button asks first
//! (Escape, then Return), and deletes the rest for good, the new one staying, and the thread the
//! lookalike's invoice was held out of too. That one goes by itself once it's been there 30 days.

use std::time::Duration;

use super::{Checked, Ui};
use crate::store::Mailbox;

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let in_spam = "select count(*) from emails e join threads t on t.id = e.thread_id
                   where t.mailbox = 'junk'";

    ui.step(
        "Permanently delete all spam is under Spam's mail; with all of it come there in the last 30 seconds, a bubble over it says why nothing goes",
    );
    ui.key_logs("shift-x", "⇧X shows Spam", "showed tab junk")?;
    let loaded = ui.log_has("loaded 4 emails in junk");
    ui.check("with the sample's four", loaded)?;
    let recent = ui.sql(
        "select count(*) from threads where mailbox = 'junk'
           and arrived_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-30 seconds')",
    );
    ui.equals(
        "each came there as the database was made, seconds ago",
        recent.as_str(),
        "4",
    )?;
    ui.key("shift-g");
    let last = ui.selected().expect("a message selected");
    let shown = ui.log_has("empty spam button at ");
    ui.check("Permanently delete all spam is on the page", shown)?;
    let centered = ui.centered_under("empty spam button", &format!("email {last} in the list"));
    ui.check("under the last, in the middle", centered)?;
    ui.wait(ms(800));
    ui.shot("spam");
    let position = ui.at("empty spam button").expect("the button's place");
    ui.log_mark();
    ui.click(position);
    let nothing =
        ui.log_since("nothing in spam to delete yet: 4 emails came in the last 30 seconds");
    ui.check("nothing to delete yet", nothing)?;
    let asked = ui.log_since("asked about emptying spam");
    ui.check("it doesn't ask", !asked)?;
    ui.wait(ms(400));
    let pointed = ui.log_since("question points at the empty-spam button");
    ui.check("it says why, beside the button", pointed)?;
    let bubble = ui.at("question");
    ui.check(
        &format!("in a bubble over the button, {bubble:?}, the button at {position:?}"),
        bubble.is_some_and(|(x, y)| y < position.1 - 40 && (x - position.0).abs() < 10),
    )?;
    ui.shot("nothing-to-delete-yet");
    ui.key_logs("escape", "Escape: OK", "closed nothing to delete yet")?;
    let count = ui.sql(in_spam);
    ui.equals("all four still there", count.as_str(), "4")?;

    ui.step(
        "A minute on, a message comes in to Spam; Permanently delete all spam asks first, and deletes the rest for good, the new one staying",
    );
    ui.execute(
        "update threads set arrived_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-60 seconds')
         where mailbox = 'junk'",
    );
    let lookalike = ui.id_of("Invoice overdue - action required");
    let maria = ui.id_of("Proposal: website redesign");
    let new = ui.deliver_to(Mailbox::Junk, "claims@lottery-intl.biz", "Claim your prize");
    let mailbox = ui.mailbox_of(new);
    ui.equals("it's in Spam", mailbox.as_str(), "junk")?;
    ui.key("shift-g");
    ui.wait(ms(400));
    let position = ui.at("empty spam button").expect("the button's place");
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since("asked about emptying spam");
    ui.check("it asks first", asked)?;
    ui.wait(ms(400));
    let pointed = ui.log_since("question points at the empty-spam button");
    ui.check("in a bubble beside the button", pointed)?;
    ui.shot("empty-spam-question");
    ui.key_logs("escape", "Escape: no", "cancelled emptying spam")?;
    let count = ui.sql(in_spam);
    ui.equals("Spam keeps it all", count.as_str(), "5")?;
    ui.log_mark();
    ui.click(position);
    let asked = ui.log_since("asked about emptying spam");
    ui.check("it asks again", asked)?;
    ui.key_logs(
        "enter",
        "Return: the four deleted for good",
        "emptied spam: 4 emails",
    )?;
    let count = ui.sql(&format!(
        "select count(*) from emails where id = {lookalike}"
    ));
    ui.equals(
        "the lookalike's invoice gone from the database",
        count.as_str(),
        "0",
    )?;
    let mailbox = ui.mailbox_of(new);
    ui.equals("the new one stays in Spam", mailbox.as_str(), "junk")?;
    let mailbox = ui.mailbox_of(maria);
    ui.equals(
        "Maria's thread, the invoice was held out of, where it was",
        mailbox.as_str(),
        "inbox",
    )?;
    let reloaded = ui.log_since("loaded 1 emails in junk");
    ui.check("the list has the new one alone", reloaded)?;
    let still = ui.log_since("empty spam button at ");
    ui.check("the button still under it", still)?;
    ui.wait(ms(800));
    ui.shot("spam-emptied");

    ui.step("Spam keeps mail 30 days, as the Trash does, and says so under its name");
    let note = ui.log_has("note of junk at ");
    ui.check("the note under its name", note)?;
    let days_ago = |ui: &Ui, days: u32| {
        ui.execute(&format!(
            "update threads set arrived_at =
                 strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-{days} days')
             where mailbox = 'junk'"
        ));
    };
    days_ago(ui, 29);
    ui.purge_hourly();
    let mailbox = ui.mailbox_of(new);
    ui.equals("there 29 days, it stays", mailbox.as_str(), "junk")?;
    days_ago(ui, 31);
    ui.log_mark();
    ui.advance(Duration::from_secs(60 * 60));
    let purged = ui.log_since("deleted 1 emails after 30 days in spam");
    ui.check("31 days, it's deleted for good within the hour", purged)?;
    let count = ui.sql(in_spam);
    ui.equals("nothing left in Spam", count.as_str(), "0")?;
    ui.wait(ms(400));
    ui.shot("spam-purged");
    Ok(())
}

//! A reply at the bottom of a thread: in Slovak for a .sk address, with its signature, saved as
//! it's written, its quote shown under the signature (↓ into it, ↑ back) and hidden with ⌃Q,
//! sent in its place, the signature above the quote (nothing flying, the page not jumping, then
//! gliding to it); `a` on my reply archiving the whole thread, going on, and ⌘Z; l and h from
//! page to page, m; the sent reply in its thread in Sent, the mouse over it and a click making it
//! the current one. The keyboard switched to Slovak and back, typing through macOS's text system
//! and the Slovak number row are the VM's.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let height = ui.height();
    let dinner = ui.id_of("Večera v sobotu?");
    let build = ui.id_of("[wavelope] Build failed on main");
    let q4 = ui.id_of("Q4 numbers");
    let in_thread = |id: i64| format!("showed email {id} in its thread");
    ui.load_spelling();

    ui.step("Jana's message, the third in the list, opened");
    ui.key("g j j");
    let subject = ui.selected_subject();
    ui.equals(
        "g, j, j: Jana's, the third",
        subject.as_str(),
        "Večera v sobotu?",
    )?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {dinner}"),
    )?;
    let marking = ui.log_since(&format!("marking email {dinner} as read"));
    ui.check(
        "Jana's is on the page to its end: it starts marking it read",
        marking,
    )?;

    ui.step(
        "Reply in Slovak at the bottom of the thread: the language comes from the .sk address, and so does the signature",
    );
    ui.key_logs("r", "r starts a reply", "opened compose (Reply")?;
    let bottom = ui.log_since(&format!(
        "replying at the bottom of the thread of email {dinner}"
    ));
    ui.check("at the bottom of the thread of Jana's message", bottom)?;
    let windows = ui.windows();
    ui.equals("in the main window, not one of its own", windows, 1)?;
    ui.wait(ms(500));
    let at = ui.at("reply in its thread");
    ui.check(
        "the page glides to it, a little above its middle as j and k put a message",
        at.is_some_and(|(_, y)| y > height * 15 / 100 && y < height / 2),
    )?;
    ui.type_text("Ďakujeme, prídeme radi!");
    ui.advance(ms(1000));
    let saved = ui.log_since("saved draft");
    ui.check("the reply is saved as a draft as it's written", saved)?;
    let reply: i64 = ui
        .sql(&format!(
            "select id from {MAIL} where mailbox = 'drafts' order by id desc limit 1"
        ))
        .parse()
        .unwrap();
    let language = ui.sql(&format!("select language from emails where id = {reply}"));
    ui.equals("in Slovak", language.as_str(), "sk_SK")?;
    let to = ui.sql(&format!(
        "select to_addresses from emails where id = {reply}"
    ));
    ui.equals(
        "to Jana, as a message's header has it (the field shows her pill, Jana Nováková)",
        to.as_str(),
        "Jana Nováková <jana.novakova@zoznam.sk>",
    )?;
    // Hers is still the current message while the reply is written: 3 seconds of it, and it's read.
    ui.advance(ms(2500));
    let seen = ui.log_since(&format!("email {dinner} seen after 3 s"));
    ui.check(
        "open for more than 3 seconds while replying, Jana's is read",
        seen,
    )?;
    ui.shot("reply");
    let body = |ui: &Ui| ui.sql(&format!("select body from emails where id = {reply}"));
    let quoted = body(ui).lines().any(|line| line.starts_with("> Ahoj,"));
    ui.check(
        "the draft has the quote of Jana's message, hidden as the reply's written",
        quoted,
    )?;
    let button = ui.at("compose quote button");
    ui.check(
        "under the signature, the quote's round button",
        button.is_some(),
    )?;
    ui.key_logs(
        "ctrl-q",
        "⌃Q shows it, under the signature, as it's sent",
        "compose quote: shown",
    )?;
    ui.wait(ms(300));
    let shown_at = ui.at("compose quote button");
    ui.check(
        "its button stays where it was, the quote opening under it",
        shown_at == button,
    )?;
    ui.shot("reply-quote");
    // A field of its own: ↓ from the text's last line goes into it, ↑ from its first back.
    ui.key_logs(
        "down down",
        "↓ from the text's last line goes into the quote",
        "compose: cursor under the signature",
    )?;
    ui.key("up");
    ui.type_text("Teším sa.");
    ui.key_logs("ctrl-q", "⌃Q again hides it", "compose quote: hidden")?;
    // The page shorter, the column back where it was: the button with it.
    let button = ui.at("compose quote button").expect("its button");
    ui.log_mark();
    ui.click(button);
    ui.check(
        "a click on its button shows it again",
        ui.log_since("compose quote: shown"),
    )?;
    ui.key_logs("ctrl-q", "⌃Q hides it again", "compose quote: hidden")?;
    let reply_at = ui.at("reply in its thread");
    ui.check("the reply's place is on the page", reply_at.is_some())?;
    ui.key_logs(
        "cmd-enter",
        "⌘Return sends it",
        &format!("sent email {reply}"),
    )?;
    ui.wait(ms(300));
    ui.shot("sent");
    let flew = ui.log_since(&format!("flew email {reply} to sent"));
    ui.check(
        "nothing flies to the Sent tab: a reply stays in its thread",
        !flew,
    )?;
    // Where it was drawn first, before the page glides to it.
    let sent_at = ui
        .positions_since(&format!("email {reply} in its thread"))
        .first()
        .copied();
    let in_place =
        matches!((reply_at, sent_at), (Some((_, a)), Some((_, b))) if (a - b).abs() <= 6);
    if !in_place {
        println!("    reply at {reply_at:?}, sent at {sent_at:?}");
    }
    ui.check(
        "the message sent shows at once in the reply's place: the page didn't jump",
        in_place,
    )?;
    let mailbox = ui.mailbox_of(reply);
    ui.equals("it's in Sent", mailbox.as_str(), "sent")?;
    let text = body(ui);
    let lines: Vec<&str> = text.lines().collect();
    ui.equals(
        "with what's written (↑ out of the quote went back to it), the Slovak signature under it",
        lines.get(..7).unwrap_or_default(),
        [
            "Ďakujeme, prídeme radi!",
            "Teším sa.",
            "",
            "-- ",
            "S pozdravom",
            "Ja",
            "",
        ]
        .as_slice(),
    )?;
    let quoted = (lines.get(7))
        .is_some_and(|line| line.starts_with("On ") && line.ends_with("wrote:"))
        && lines.iter().any(|line| line.starts_with("> Ahoj,"));
    ui.check("and the quote of Jana's message under that", quoted)?;
    let thread = ui.log_since(&format!("showed thread of email {dinner}: 2 messages"));
    ui.check(
        "the reply is in the thread of Jana's message, which shows it under hers",
        thread,
    )?;
    let current = ui.log_since(&in_thread(reply));
    ui.check("the current message of the thread now", current)?;
    let same = ui.same_thread(dinner, reply);
    ui.check("in the database", same)?;
    let seen = ui.seen_of(dinner);
    ui.equals("and stays read", seen.as_str(), "1")?;
    ui.wait(ms(800));
    ui.shot("thread");
    let glided = ui.glided_away(&format!("email {reply} in its thread"));
    ui.check(
        "then the page glides to it, as j and k go to a message",
        glided,
    )?;
    let sent_end = ui.sheet_at(reply).expect("the reply drawn");

    ui.step("In a thread, a archives all of it, from my reply too; ⌘Z brings it back");
    ui.key_logs("k", "k goes up the thread, to Jana's", &in_thread(dinner))?;
    ui.key_logs("j", "and j back down to the reply", &in_thread(reply))?;
    ui.wait(ms(800));
    let at = ui.sheet_at(reply);
    ui.check(
        "where sending it put it",
        at.is_some_and(|y| (y - sent_end).abs() <= 3),
    )?;
    ui.shot("thread-reply");
    ui.key_logs(
        "a",
        "a on my reply archives Jana's message",
        &format!("archived email {dinner}"),
    )?;
    let flew = ui.log_since(&format!("flew email {reply} to archive"));
    ui.check("my reply's envelope flies to the Archive drawer", flew)?;
    let mailbox = ui.mailbox_of(reply);
    ui.equals("mine stays in Sent", mailbox.as_str(), "sent")?;
    // My reply made the thread the newest in Sort through, the first: the build is under it.
    let next = ui.log_since(&format!("opened email {build}"));
    ui.check(
        "the page goes on to the thread under it in the list, the build",
        next,
    )?;
    ui.advance(ms(3000));
    let seen = ui.log_since(&format!("email {build} seen after 3 s"));
    ui.check("on the page 3 seconds, the build is read", seen)?;
    ui.key_logs(
        "cmd-z",
        "⌘Z brings it back",
        &format!("undid Archived of email {reply}"),
    )?;
    let placed = format!("{} {}", ui.mailbox_of(dinner), ui.seen_of(dinner));
    ui.equals(
        "in the inbox again, read as it was",
        placed.as_str(),
        "inbox 1",
    )?;
    let page = ui.log_since(&format!("opened email {reply}"));
    ui.check("and its thread's page, at my reply", page)?;
    let selected = ui.selected();
    ui.equals(
        "its thread's row selected in the list again: my reply, its newest",
        selected,
        Some(reply),
    )?;
    ui.wait(ms(400));
    ui.key_logs("escape", "Escape: the list", "showed list")?;

    ui.step("From the newest, l goes on down the list and h back; m marks it unread and read");
    ui.key("g");
    let first = ui.selected().is_some_and(|id| ui.same_thread(id, dinner));
    ui.check("g: Jana's thread, the newest since my reply", first)?;
    ui.key("j");
    ui.wait(ms(300));
    ui.key_logs(
        "enter",
        "j and Return open the build, under it",
        &format!("opened email {build}"),
    )?;
    ui.key_logs(
        "l",
        "l goes on to the next thread down the list",
        &format!("opened email {q4}"),
    )?;
    ui.key_logs("h", "h goes back up", &format!("opened email {build}"))?;
    let seen = ui.seen_of(q4);
    ui.equals(
        "the Q4 numbers, left within 3 seconds, are still unread",
        seen.as_str(),
        "0",
    )?;
    ui.key_logs(
        "m",
        "m marks it unread (read when archiving Jana's thread went on to it)",
        &format!("marked email {build} unread"),
    )?;
    ui.key_logs(
        "m",
        "m again marks it read",
        &format!("marked email {build} read"),
    )?;
    ui.key_logs("escape", "Escape goes back to the inbox", "showed list")?;
    ui.wait(ms(500));
    ui.shot("back-to-inbox");
    let subject = ui.selected_subject();
    ui.equals(
        "the build, read now, stays where it was, selected: the second",
        subject.as_str(),
        "[wavelope] Build failed on main",
    )?;
    ui.key("j");
    let subject = ui.selected_subject();
    ui.equals("j: the Q4 numbers", subject.as_str(), "Q4 numbers")?;

    ui.step(
        "A sent reply shows in its thread, every message in full; the mouse over another makes it the current one",
    );
    ui.key_logs("@", "⇧2 shows Sent", "showed tab sent")?;
    let selected = ui.selected();
    ui.equals("the reply just sent is first", selected, Some(reply))?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {reply}"))?;
    let thread = ui.log_since(&format!("showed thread of email {reply}: 2 messages"));
    ui.check("under Jana's message, in their thread", thread)?;
    let hers = ui.log_has(&format!("text of email {dinner} at "));
    ui.check("hers is in it, in full", hers)?;
    ui.wait(ms(400));
    ui.shot("sent-thread");
    ui.key_logs("k", "k goes up to hers", &in_thread(dinner))?;
    ui.wait(ms(600));
    let sheet = format!("email {reply} in its thread");
    let below = ui.at(&sheet);
    ui.check("the reply is on the page below it", below.is_some())?;
    ui.shot("thread-other");
    ui.log_mark();
    ui.mouse_to(below.unwrap());
    let current = ui.log_since(&in_thread(reply));
    ui.check(
        "the mouse moving over the reply makes it the current one again, as in a list",
        current,
    )?;
    ui.wait(ms(500));
    ui.shot("thread-hover");
    ui.key_logs(
        "k",
        "k goes up to hers again, the mouse still where it was",
        &in_thread(dinner),
    )?;
    ui.wait(ms(600));
    let lines = ui.lines_since();
    let moved = lines.iter().any(|line| *line == in_thread(reply));
    ui.check(
        "and she stays the current one: the mouse didn't move",
        !moved,
    )?;
    let at = ui.at(&sheet).expect("the reply drawn");
    ui.log_mark();
    ui.click(at);
    let clicked = ui.log_since(&in_thread(reply));
    ui.check("a click on the reply makes it the current one too", clicked)?;
    ui.key_logs("escape", "Escape goes back", "showed list")?;
    ui.key_logs("!", "⇧1, the inbox", "showed tab inbox")
}

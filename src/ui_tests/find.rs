//! Finding words in the thread open (⌘F): the field in the toolbar in the tabs' place, every match
//! marked as it's typed, the first from the page gone to; Return, ⇧Return, ⌘G and ⇧⌘G from match
//! to match, round from the last to the first, the gold dot on the message gone to; one in the
//! hidden quote at the end of the contract shown; ticks along the window's right edge, a count
//! under each writer; nothing found said so; Escape closing it (the marks gone, the message gone
//! to still the current one); ⌘G opening it again; ⌘F with it open selecting its words; ⌘F on a
//! list searching, as ever.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let contract = ui.id_of("Contract for the redesign");
    let proposal = ui.id_of("Proposal: website redesign");
    let reply = ui.id_of("Re: Proposal: website redesign");
    let in_thread = |id: i64| format!("showed email {id} in its thread");

    ui.step("The contract's thread: the proposal, my reply, the contract (its quote hidden)");
    ui.key("shift-g");
    ui.wait(ms(300));
    ui.key("k k k");
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("showed thread of email {contract}: 3 messages"),
    )?;
    ui.wait(ms(600));
    // Up a little: in a shorter window, as on a small display, the page starts below the word in
    // my reply.
    ui.scroll((640, 480), 100, 1, 300);

    ui.step("⌘F: the field in the toolbar; typing finds every match, the first from the page");
    ui.key_logs(
        "cmd-f",
        "⌘F finds in the thread",
        "showed find in the thread",
    )?;
    ui.log_mark();
    ui.type_text("phases");
    ui.wait(ms(600));
    ui.check(
        "phases: 3, the proposal's, my reply's and one in the contract's hidden quote",
        ui.log_since("found 3 in the thread for \"phases\""),
    )?;
    ui.check(
        "the first from the page: my reply's, the gold dot on it",
        ui.log_since(&format!("went to match 2 of 3 in email {reply}"))
            && ui.log_since(&in_thread(reply)),
    )?;
    ui.check(
        "the letters typed went to the field, not to the thread (a, s, e)",
        !ui.log_since("archived") && !ui.log_since("showed drawer"),
    )?;
    let ticks: Vec<_> = (0..3)
        .filter_map(|tick| ui.at(&format!("find tick {tick}")))
        .collect();
    ui.check(
        "a tick for each along the right edge, in the thread's order",
        ticks.len() == 3 && ticks[0].1 < ticks[1].1 && ticks[1].1 < ticks[2].1,
    )?;
    ui.shot("find-typed");

    ui.step("Return to the next: the contract's, in its quote, which shows");
    ui.log_mark();
    ui.key("enter");
    ui.wait(ms(600));
    ui.check(
        "the quote shown",
        ui.log_since(&format!("showed the quote of email {contract}")),
    )?;
    ui.check(
        "match 3 of 3, the contract the current message",
        ui.log_since(&format!("went to match 3 of 3 in email {contract}"))
            && ui.log_since(&in_thread(contract)),
    )?;
    ui.shot("find-in-quote");
    ui.key_logs(
        "enter",
        "Return again goes round to the first, the proposal's",
        &format!("went to match 1 of 3 in email {proposal}"),
    )?;
    ui.wait(ms(600));
    ui.shot("find-round");
    ui.key_logs(
        "shift-enter",
        "⇧Return back round to the last",
        &format!("went to match 3 of 3 in email {contract}"),
    )?;
    ui.key_logs(
        "cmd-shift-g",
        "⇧⌘G to the one before",
        &format!("went to match 2 of 3 in email {reply}"),
    )?;
    ui.key_logs(
        "cmd-g",
        "⌘G to the next",
        &format!("went to match 3 of 3 in email {contract}"),
    )?;

    ui.step("⌘F with the field open selects its words: typed over, case aside, or nothing found");
    ui.key_logs(
        "cmd-f",
        "⌘F selects the words",
        "selected the words to find",
    )?;
    ui.log_mark();
    ui.type_text("sauna oil");
    ui.wait(ms(300));
    ui.check(
        "sauna oil: nothing found",
        ui.log_since("found 0 in the thread for \"sauna oil\""),
    )?;
    ui.shot("find-none");
    ui.key("cmd-f");
    ui.log_mark();
    ui.type_text("TUESDAY");
    ui.wait(ms(600));
    ui.check(
        "TUESDAY: the contract's Tuesday",
        ui.log_since("found 1 in the thread for \"TUESDAY\"")
            && ui.log_since(&format!("went to match 1 of 1 in email {contract}")),
    )?;

    ui.step("Escape closes it, the contract still the current message; ⌘G opens it again");
    ui.key_logs("escape", "Escape closes it", "closed find in the thread")?;
    ui.check(
        "and stays on the thread",
        !ui.log_since("showed list") && !ui.log_since("showed email"),
    )?;
    ui.wait(ms(300));
    ui.shot("find-closed");
    ui.log_mark();
    ui.key("cmd-g");
    ui.check(
        "⌘G opens it with the words looked for last",
        ui.log_since("showed find in the thread")
            && ui.log_since("found 1 in the thread for \"TUESDAY\""),
    )?;
    ui.key_logs(
        "escape",
        "Escape closes it again",
        "closed find in the thread",
    )?;
    ui.key_logs("escape", "and then goes back to the list", "showed list")?;
    ui.key_logs("cmd-f", "⌘F on a list searches", "showed search")?;
    ui.key_logs("escape", "Escape closes the search", "showed list")?;

    ui.step("In the dark: the one gone to's words dark on its gold");
    ui.key_logs("0 j j", "the ⋮ menu's Dark row", "more menu: dark")?;
    ui.key_logs("enter", "Return switches to dark", "appearance: dark")?;
    ui.key("shift-g");
    ui.wait(ms(300));
    ui.key("k k k");
    ui.key_logs(
        "enter",
        "Return opens the contract again",
        &format!("opened email {contract}"),
    )?;
    ui.wait(ms(600));
    ui.key_logs("cmd-f", "⌘F", "showed find in the thread")?;
    ui.log_mark();
    ui.type_text("phases");
    ui.wait(ms(600));
    ui.check(
        "phases: 3 again",
        ui.log_since("found 3 in the thread for \"phases\""),
    )?;
    ui.shot("find-dark");
    Ok(())
}

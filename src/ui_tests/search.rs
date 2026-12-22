//! Search: `/` from News, a query typed (diacritics ignored; a digit typed, not a tab shown; `OR`,
//! in capitals only, brackets and a phrase; ⌘A selecting it, not archiving), the best match first
//! (BM25, as the store ranks), no drawer pulled out over the results and the one its thread is in
//! over it opened, `/` again leaving no gold dot (not even on the result a click opened) and
//! Return selecting the first result, a click in the field deselecting it again, the × emptying
//! the search with the keyboard still in it. Escape closing the search goes back to the thread it
//! was opened over; from the field, `/` pressed on a result, back to that result, the search's
//! words as they were. Also the VM's (`full`), typed through macOS's text system.

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step("Search ranks with BM25, ignoring diacritics");
    ui.key_logs("#", "⇧3 shows the news", "showed tab news")?;
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("faktura");
    let found = ui.log_since("loaded 1 emails for search \"faktura\"");
    ui.check(
        "“faktura” finds the Faktúra (diacritics don't matter), archived or not",
        found,
    )?;
    ui.log_mark();
    ui.type_text("2");
    let typed = ui.log_since("emails for search \"faktura2\"");
    ui.check("2 in the search field types a 2", typed)?;
    let tab = ui.log_since("showed tab");
    ui.check("instead of showing a tab", !tab)?;
    ui.log_mark();
    ui.key("@");
    let typed = ui.log_since("emails for search \"faktura2@\"");
    ui.check("⇧2 types an @ there too", typed)?;
    let tab = ui.log_since("showed tab");
    ui.check("not Writings", !tab)?;

    ui.step("OR finds either (in capitals only), brackets group, quotes make a phrase");
    ui.key("cmd-a");
    ui.type_text("faktura OR moodboard");
    let either = threads_matching(ui, "\"faktura\"* OR \"moodboard\"*");
    ui.check(
        "both are there to find",
        either.parse::<i64>().unwrap() >= 2,
    )?;
    let found = ui.log_since(&format!(
        "loaded {either} emails for search \"faktura OR moodboard\""
    ));
    ui.check("“faktura OR moodboard” finds either", found)?;
    ui.key("cmd-a");
    ui.type_text("faktura or moodboard");
    let found = ui.log_since("loaded 0 emails for search \"faktura or moodboard\"");
    ui.check("in lowercase, “or” is a word that none of them has", found)?;
    ui.key("cmd-a");
    let typed = "\"website redesign\" OR (faktura november)";
    ui.type_text(typed);
    let expected = threads_matching(
        ui,
        "\"website redesign\" OR (\"faktura\"* AND \"november\"*)",
    );
    let found = ui.log_since(&format!("loaded {expected} emails for search {typed:?}"));
    ui.check(&format!("{typed} finds the phrase, or both words"), found)?;
    ui.wait(ms(300));
    ui.shot("search-or");

    ui.log_mark();
    // ⌘A in a text field selects; it doesn't archive.
    ui.key("cmd-a");
    ui.type_text("redesign");
    // What BM25 makes of it, straight from the database (prefix match, as the app searches).
    let matches = "from emails_search s join emails e on e.id = s.rowid
        where emails_search match '\"redesign\"*' and e.role <> 'draft'";
    let threads = ui.sql(&format!("select count(distinct e.thread_id) {matches}"));
    let found = ui.log_since(&format!("loaded {threads} emails for search \"redesign\""));
    ui.check("“redesign” finds every message with it", found)?;
    let archived = ui.log_since("archived email");
    ui.check(
        "⌘A in the search field selected the text instead of archiving",
        !archived,
    )?;
    ui.key("down");
    let best: i64 = ui
        .sql(&format!(
            "select e.id {matches}
               order by bm25(emails_search, 10.0, 4.0, 4.0, 2.0, 1.0), e.received_at desc limit 1"
        ))
        .parse()
        .unwrap();
    let selected = ui.selected();
    ui.equals(
        "the best match (BM25, the subject weighing most) is first",
        selected,
        Some(best),
    )?;
    let pulled_out = ui.pulled_out();
    ui.equals(
        "no drawer is pulled out over the results",
        pulled_out.as_str(),
        "none",
    )?;
    ui.wait(ms(300));
    ui.shot("search");
    ui.key_logs("enter", "Return opens it", &format!("opened email {best}"))?;
    let drawer = ui.drawer_of(best);
    let pulled_out = ui.pulled_out();
    ui.equals(
        &format!("the drawer its thread is in ({drawer}) is pulled out"),
        pulled_out.as_str(),
        drawer.as_str(),
    )?;
    ui.wait(ms(500));
    ui.shot("search-opened");
    ui.key_logs("escape", "Escape goes back to the results", "showed list")?;
    let pulled_out = ui.pulled_out();
    ui.equals("none pulled out again", pulled_out.as_str(), "none")?;

    ui.step("Searching again leaves nothing selected; Return selects the first result");
    // The next result, opened with a click: the mouse picked it on its way there.
    ui.key("j");
    let next = ui.selected().filter(|&id| id != best);
    ui.check("j selects the next result", next.is_some())?;
    let next = next.unwrap();
    let at = ui.at(&format!("email {next} in the list"));
    ui.check("drawn with the gold dot", at.is_some())?;
    ui.mouse_to(at.unwrap());
    ui.log_mark();
    ui.click(at.unwrap());
    let opened = ui.log_since(&format!("opened email {next}"));
    ui.check("a click opens it", opened)?;
    ui.key_logs("escape", "Escape: back to the results", "showed list")?;
    ui.log_mark();
    ui.key_logs("/", "/ searches again", "showed search")?;
    ui.wait(ms(100));
    let dot =
        ui.lines_since().into_iter().rev().find(|line| {
            line.starts_with("gold dot on email ") || line == "no gold dot on an email"
        });
    ui.equals(
        "no gold dot is left on the result read last",
        dot.as_deref(),
        Some("no gold dot on an email"),
    )?;
    ui.shot("search-again");
    ui.log_mark();
    ui.key("enter");
    let first = ui.log_since(&format!("selected email {best}"));
    ui.check("Return selects the first result", first)?;
    let dotted = ui.log_since(&format!("gold dot on email {best}"));
    ui.check("the gold dot on it", dotted)?;
    ui.wait(ms(300));
    ui.shot("search-return");

    let clear = ui.at("clear search button");
    ui.check("the search has an × in its corner", clear.is_some())?;
    // In the field, left of the ×, on its text.
    let (x, y) = clear.unwrap();
    ui.log_mark();
    ui.click((x - 400, y));
    ui.wait(ms(100));
    let gone = ui.log_since("no gold dot on an email");
    ui.check("a click in the field leaves nothing selected again", gone)?;
    ui.log_mark();
    ui.key("cmd-d");
    let moved = ui.log_since("moved email");
    ui.check("so ⌘D there moves nothing", !moved)?;
    ui.log_mark();
    ui.click(clear.unwrap());
    let cleared = ui.log_since("cleared the search");
    ui.check("a click on it empties the search", cleared)?;
    let emptied = ui.log_since("loaded 0 emails for search \"\"");
    ui.check("and the results with it", emptied)?;
    ui.wait(ms(300));
    ui.shot("search-cleared");
    ui.log_mark();
    ui.type_text("faktura");
    let found = ui.log_since("loaded 1 emails for search \"faktura\"");
    ui.check("the keyboard is in the search, for the next one", found)?;
    ui.key_logs(
        "escape",
        "Escape: back to the news",
        "loaded 4 emails in news",
    )?;

    ui.step("Escape from the search goes back to the thread it was opened over");
    ui.key_logs("!", "⇧1: Sort through", "showed tab inbox")?;
    let reading = ui.selected();
    ui.check("a thread selected", reading.is_some())?;
    let reading = reading.unwrap();
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {reading}"),
    )?;
    ui.key_logs("/", "/ opens the search over it", "showed search")?;
    ui.key_logs(
        "escape",
        "Escape goes back to it",
        &format!("back to email {reading}"),
    )?;
    ui.wait(ms(300));
    ui.shot("search-closed-to-thread");
    ui.key_logs("escape", "Escape from it: Sort through", "showed list")?;
    let selected = ui.selected();
    ui.equals("its row still selected", selected, Some(reading))?;

    ui.step("From one of its results too, with the search's words as they were");
    ui.key_logs(
        "enter",
        "Return opens it again",
        &format!("opened email {reading}"),
    )?;
    ui.key_logs("/", "/ searches", "showed search")?;
    ui.type_text("faktura");
    ui.key_logs("enter", "Return: on to the results", "selected email")?;
    let result = ui.selected();
    ui.check(
        "the result selected",
        result.is_some_and(|id| id != reading),
    )?;
    let result = result.unwrap();
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {result}"),
    )?;
    ui.key_logs("/", "/ on the result's page", "showed search")?;
    ui.type_text("redesign");
    ui.log_mark();
    ui.key("escape");
    let back = ui.log_since(&format!("back to email {result}"));
    ui.check("Escape from the field goes back to the result", back)?;
    let words = ui.log_since("loaded 1 emails for search \"faktura\"");
    ui.check("its search's words as they were", words)?;
    ui.key_logs("escape", "Escape: the results", "showed list")?;
    ui.key_logs(
        "escape",
        "Escape closes the search, back to the thread it was opened over",
        &format!("back to email {reading}"),
    )?;

    ui.step("A question or the ⋮ menu closed on a result: the keyboard still on the results");
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;
    ui.key_logs("/", "/ searches", "showed search")?;
    ui.type_text("the");
    ui.key("enter");
    ui.wait(ms(200));
    let first = ui.selected().expect("a result selected");
    let on_it = |ui: &mut Ui, what: &str| -> Checked {
        ui.wait(ms(200));
        let dotted = ui.log_since(&format!("gold dot on email {first}"));
        ui.check(&format!("{what}: the gold dot on the result again"), dotted)?;
        let selected = ui.selected();
        ui.equals("still selected", selected, Some(first))?;
        ui.key_logs("j", "j goes on to the next one", "selected email")?;
        ui.key_logs("k", "and k back", &format!("selected email {first}"))
    };
    ui.key_logs("0", "0: the ⋮ menu", "opened the more menu")?;
    ui.log_mark();
    ui.key("escape");
    on_it(ui, "Escape from the menu")?;
    ui.log_mark();
    ui.key("backspace");
    let asked = ui.log_since(&format!("asked about moving email {first} to trash"));
    ui.check("⌫ asks", asked)?;
    ui.wait(ms(300));
    ui.log_mark();
    ui.key("escape");
    let cancelled = ui.log_since(&format!("cancelled moving email {first} to trash"));
    ui.check("Escape: no", cancelled)?;
    on_it(ui, "answered")?;
    ui.key("backspace enter");
    let mailbox = ui.mailbox_of(first);
    ui.equals("⌫ and Return: to the Trash", mailbox.as_str(), "trash")?;
    ui.key_logs(
        "j",
        "j goes on to another result, not typed",
        "selected email",
    )
}

/// How many threads FTS5 finds for `expression`, as the search lists them (drafts left out).
fn threads_matching(ui: &Ui, expression: &str) -> String {
    ui.sql(&format!(
        "select count(distinct e.thread_id) from emails_search s join emails e on e.id = s.rowid
         where emails_search match '{expression}' and e.role <> 'draft'"
    ))
}

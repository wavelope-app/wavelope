//! The main window's history (`root/history.rs`): the mouse's side buttons go back and forward
//! through the pages shown, as in Chrome, and ⌘[ and ⌘] with them. Back from a message to the list
//! it was opened from, its row selected, and forward to it again; through the threads `l` went on
//! to, one by one; another drawer and another tab, each with its row as it was left; somewhere new
//! dropping what was ahead; Escape still a level up, a place of its own; a message sorted from its
//! page giving its place to the one gone on to; a contact's page, from the index and from a
//! message (Escape still going back to the message after Settings and back); the search, its
//! query kept; a message written on a page of its own closing, as with Escape; nothing under a
//! question.

use super::{Checked, Ui};

/// Presses the mouse's back button (`forward`: its forward button), and checks that the log says
/// `line` since.
fn side_button_logs(ui: &mut Ui, forward: bool, what: &str, line: &str) -> Checked {
    ui.log_mark();
    ui.side_button(forward);
    let logged = ui.log_since(line);
    ui.check(what, logged)
}

/// Goes down the list from its top to message `id`'s row.
fn select(ui: &mut Ui, id: i64) -> Checked {
    ui.key("g");
    for _ in 0..20 {
        if ui.selected() == Some(id) {
            return Ok(());
        }
        ui.key("j");
    }
    let selected = ui.selected();
    ui.equals("its row selected", selected, Some(id))
}

pub fn run(ui: &mut Ui) -> Checked {
    let recruiter = ui.id_of("5 Rust roles that match your profile");
    let contact_of = |ui: &Ui, address: &str| -> String {
        ui.sql(&format!(
            "select contact_id from contact_addresses where address = '{address}'"
        ))
    };
    let dennik = contact_of(ui, "newsletter@dennikrano.sk");
    let emma = contact_of(ui, "emma@talenthub.io");

    ui.step(
        "The back button goes from a message to the list it was opened from, its row selected; \
         forward goes to the message again",
    );
    ui.key("g j");
    let first = ui.selected().expect("a row selected");
    ui.key_logs("enter", "Return opens it", &format!("opened email {first}"))?;
    side_button_logs(
        ui,
        false,
        "the back button: Sort through's list",
        "went back to list inbox",
    )?;
    let pressed = ui.log_since("mouse's back button");
    ui.check("the mouse's back button, as it came", pressed)?;
    let selected = ui.selected();
    ui.equals("its row selected", selected, Some(first))?;
    ui.wait(std::time::Duration::from_millis(600));
    ui.shot("back-to-the-list");
    side_button_logs(
        ui,
        true,
        "the forward button: the message again",
        &format!("went forward to email {first}"),
    )?;
    side_button_logs(
        ui,
        true,
        "forward again: nothing ahead",
        "nothing to go forward to",
    )?;

    ui.step("l goes on to the next thread; back goes through the threads read, one by one");
    ui.key_logs("l", "l: the next thread", "opened email ")?;
    let second = ui.selected().expect("its row selected");
    ui.check("another thread's", second != first)?;
    side_button_logs(
        ui,
        false,
        "back: the thread before",
        &format!("went back to email {first}"),
    )?;
    side_button_logs(ui, false, "back again: the list", "went back to list inbox")?;
    side_button_logs(ui, false, "and no further", "nothing to go back to")?;

    ui.step(
        "Another drawer, another tab: back goes to the one before, its row as it was left; \
         somewhere new drops what was ahead",
    );
    ui.key("j");
    let row = ui.selected().expect("a row selected");
    ui.check("the next row", row != first)?;
    ui.key_logs("shift-a", "⇧A: the archive", "showed tab archive")?;
    side_button_logs(ui, false, "back: Sort through", "went back to list inbox")?;
    let selected = ui.selected();
    ui.equals("its row selected as it was left", selected, Some(row))?;
    side_button_logs(
        ui,
        true,
        "forward: the archive",
        "went forward to list archive",
    )?;
    side_button_logs(ui, false, "back", "went back to list inbox")?;
    ui.key_logs("cmd-3", "⌘3: News", "showed tab news")?;
    side_button_logs(
        ui,
        true,
        "forward: nothing, the archive dropped",
        "nothing to go forward to",
    )?;
    side_button_logs(ui, false, "back: Sort through", "went back to list inbox")?;

    ui.step("⌘[ and ⌘] go back and forward as the buttons do; Escape is still a level up");
    ui.key_logs(
        "enter",
        "Return opens the row",
        &format!("opened email {row}"),
    )?;
    ui.key_logs("escape", "Escape: up to the list", "showed list")?;
    ui.key_logs(
        "cmd-[",
        "⌘[: back to the message Escape left",
        &format!("went back to email {row}"),
    )?;
    ui.key_logs(
        "cmd-[",
        "⌘[ again: the list it was opened from",
        "went back to list inbox",
    )?;
    ui.key_logs(
        "cmd-]",
        "⌘]: forward to the message",
        &format!("went forward to email {row}"),
    )?;

    ui.step(
        "A message sorted from its page gives its place to the next one: back goes to the list",
    );
    ui.key_logs("a", "a archives it", &format!("archived email {row}"))?;
    let next = ui.log_since("opened email ");
    ui.check("and the page goes on to the next", next)?;
    side_button_logs(
        ui,
        false,
        "back: Sort through's list",
        "went back to list inbox",
    )?;
    let archived = ui.log_since(&format!("went back to email {row}"));
    ui.check("not the message archived", !archived)?;

    ui.step("Contacts: back from a contact's page to the index, forward to it again");
    ui.key_logs("cmd-4", "⌘4: the contacts' index", "showed tab contacts")?;
    ui.key("j");
    ui.key_logs(
        "enter",
        "Return: Denník Ráno's page",
        &format!("showed contact {dennik}"),
    )?;
    side_button_logs(
        ui,
        false,
        "back: the index",
        "went back to contacts approved",
    )?;
    let selected = ui.selected_contact();
    ui.equals("their card selected", selected, Some(dennik.clone()))?;
    side_button_logs(
        ui,
        true,
        "forward: their page",
        &format!("went forward to contact {dennik}"),
    )?;

    ui.step(
        "A contact's page opened from a message, then Settings: back on their page, Escape still \
         goes to the message",
    );
    ui.key_logs("cmd-1", "⌘1: the Inbox", "showed tab inbox")?;
    select(ui, recruiter)?;
    ui.key_logs(
        "enter",
        "a new sender's message",
        &format!("opened email {recruiter}"),
    )?;
    let name = ui
        .at(&format!("name of email {recruiter}"))
        .expect("their name beside the sheet");
    ui.log_mark();
    ui.click(name);
    let shown = ui.log_since(&format!("showed contact {emma}"));
    ui.check("a click on their name: their page", shown)?;
    ui.key_logs("cmd-,", "⌘,: Settings", "showed settings")?;
    side_button_logs(
        ui,
        false,
        "back: their page",
        &format!("went back to contact {emma}"),
    )?;
    ui.wait(std::time::Duration::from_millis(600));
    ui.shot("back-to-their-page");
    ui.key_logs(
        "escape",
        "Escape: the message it was opened from",
        &format!("went back from contact {emma}"),
    )?;
    side_button_logs(
        ui,
        false,
        "a place of its own: back goes to their page",
        &format!("went back to contact {emma}"),
    )?;
    side_button_logs(
        ui,
        true,
        "forward: the message",
        &format!("went forward to email {recruiter}"),
    )?;

    ui.step("The search: back from a result to the results, its query kept");
    ui.key_logs("/", "/ opens the search", "showed search")?;
    ui.type_text("redesign");
    ui.key("down");
    let best = ui.selected().expect("the best match selected");
    ui.key_logs("enter", "Return opens it", &format!("opened email {best}"))?;
    side_button_logs(ui, false, "back: the results", "went back to search")?;
    let selected = ui.selected();
    ui.equals("the one opened selected", selected, Some(best))?;
    ui.wait(std::time::Duration::from_millis(600));
    ui.shot("back-to-the-search");
    side_button_logs(
        ui,
        false,
        "back: the message before the search",
        &format!("went back to email {recruiter}"),
    )?;
    side_button_logs(ui, true, "forward: the results", "went forward to search")?;
    let again = ui.log_since("emails for search \"redesign\"");
    ui.check("found again, for what it said", again)?;

    ui.step(
        "A message written on a page of its own: back closes it, as Escape does; forward doesn't \
         bring it back",
    );
    ui.key_logs("w", "w: a new message", "showed compose")?;
    side_button_logs(ui, false, "back closes it", "closed compose")?;
    let went = ui.log_since("went back to");
    ui.check("and goes no further back", !went)?;
    side_button_logs(
        ui,
        true,
        "forward: on to the result opened, not the message closed",
        &format!("went forward to email {best}"),
    )?;
    let compose = ui.log_since("showed compose");
    ui.check("no message written again", !compose)?;

    ui.step("Under a question, the buttons do nothing");
    let build = ui.id_of("[waterway] Build failed on main");
    ui.key_logs("cmd-1", "⌘1: the Inbox", "showed tab inbox")?;
    select(ui, build)?;
    ui.key_logs(
        "x",
        "x asks first: the forge is approved",
        &format!("asked about moving email {build} to spam"),
    )?;
    ui.log_mark();
    ui.side_button(false);
    let went = ui.log_since("went back to");
    ui.check("back stays under the question", !went)?;
    ui.key("escape");
    let moved = ui.mailbox_of(build);
    ui.equals("Escape: no, and it stays", moved.as_str(), "inbox")?;
    side_button_logs(
        ui,
        false,
        "answered, back goes back again: the result opened",
        &format!("went back to email {best}"),
    )
}

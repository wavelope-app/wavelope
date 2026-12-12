//! Writing: a new message on a page of its own, its language following the recipient, its last
//! misspelled word found with ⌘S and ignored, closed as a draft (its envelope flying to Drafts);
//! going on with the draft, written as rich text (a list, bold), sent back to Drafts' list; the
//! drawers over the drafts, ⌫ flying a draft into the Trash's and ⌘Z bringing it back; a message
//! being written discarded to the Trash. The keyboard switched to the message's language and back,
//! typing through macOS's text system, and leaving a field (a blur, which gpui sends only to an
//! active window: this one never is), are the VM's.

use std::time::Duration;

use super::{Checked, MAIL, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;
    let draft_titled = |ui: &Ui, subject: &str| {
        ui.sql(&format!(
            "select id from {MAIL} where mailbox = 'drafts' and subject = '{subject}'"
        ))
    };

    ui.load_spelling();

    ui.step(
        "A new message, on a page of its own: the language follows the recipient; closing keeps the draft",
    );
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    let page = ui.log_since("showed compose");
    ui.check("on a page of its own, in the main window", page)?;
    let windows = ui.windows();
    ui.equals("not a window of its own", windows, 1)?;
    ui.wait(ms(500));
    ui.log_mark();
    ui.type_text("peter@horvath.sk");
    let slovak = ui.log_since("compose language: sk_SK");
    ui.check("a .sk recipient switches it to Slovak", slovak)?;
    ui.key("tab tab");
    ui.type_text("mama@example.sk");
    ui.key("tab");
    ui.type_text("Silvester na chatee");
    // Leaving the subject checks its last word too: a blur, which gpui sends only to an active
    // window (the VM's).
    ui.key("tab");
    ui.type_text("Beriem aj sánky.");
    ui.key_logs(
        "cmd-s",
        "⌘S goes back to the closest misspelled word, in the subject",
        "next misspelling: chatee",
    )?;
    ui.wait(ms(400));
    ui.shot("new-message");
    ui.key("i");
    ui.key_logs(
        "cmd-s",
        "I ignores it; with none left, ⌘S says so",
        "next misspelling: none",
    )?;
    ui.step("A failed draft save keeps the editor open for another try");
    let db = rusqlite::Connection::open(&ui.db).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_draft BEFORE INSERT ON emails WHEN NEW.role = 'draft'
         BEGIN SELECT RAISE(ABORT, 'test write failure'); END;
         CREATE TRIGGER reject_edit BEFORE UPDATE ON emails WHEN NEW.role = 'draft'
         BEGIN SELECT RAISE(ABORT, 'test write failure'); END;",
    )
    .unwrap();
    ui.log_mark();
    ui.key("cmd-w");
    let closed = ui.log_since("closed compose");
    ui.check("⌘W leaves the unsaved draft open", !closed)?;
    ui.shot("save-failed");
    let sent = ui.at("tab sent").unwrap();
    ui.click(sent);
    let left = ui.log_since("showed tab sent");
    ui.check("switching tabs waits for the save too", !left)?;
    ui.key("cmd-shift-backspace");
    let left = ui.log_since("showed list");
    ui.check("discard waits for a successful save", !left)?;
    db.execute_batch("DROP TRIGGER reject_draft; DROP TRIGGER reject_edit;")
        .unwrap();
    ui.key_logs("cmd-w", "⌘W retries and closes it", "closed compose")?;
    let back = ui.log_since("showed list");
    ui.check("back to the inbox", back)?;
    let kept = ui.sql(&format!(
        "select language, body from {MAIL}
           where mailbox = 'drafts' and subject = 'Silvester na chatee'"
    ));
    ui.equals(
        "keeping the draft, in Slovak",
        kept.as_str(),
        "sk_SK|Beriem aj sánky.",
    )?;
    let bcc = ui.sql(&format!(
        "select bcc_addresses from {MAIL} where subject = 'Silvester na chatee'"
    ));
    ui.equals(
        "Bcc, under Cc, kept with it",
        bcc.as_str(),
        "mama@example.sk",
    )?;
    let silvester: i64 = draft_titled(ui, "Silvester na chatee").parse().unwrap();
    let flew = ui.log_since(&format!("flew email {silvester} to drafts"));
    ui.check(
        "its sheet folds up into an envelope that flies to the Drafts tab",
        flew,
    )?;
    ui.wait(ms(1000));

    ui.step("A new message sent goes back to where it was written from (Drafts here), not to Sent");
    ui.key_logs(
        "cmd-4",
        "⌘4 shows the drafts, the last mailbox's tab",
        "showed tab drafts",
    )?;
    ui.log_mark();
    ui.key("r shift-r");
    let opened = ui.log_since("opened compose");
    ui.check("neither reply shortcut answers a draft", !opened)?;
    let tab = ui.log_has("tab drafts at ");
    ui.check("its tab is on the toolbar, after News", tab)?;
    let title = ui.log_has("title drafts at ");
    ui.check("its name over its list", title)?;
    let selected = ui.selected();
    ui.equals("the one just written first", selected, Some(silvester))?;
    ui.key_logs(
        "enter",
        "Return goes on with it",
        &format!("opened compose (Draft({silvester}))"),
    )?;
    let page = ui.log_since("showed compose");
    ui.check("on its page", page)?;
    ui.wait(ms(500));
    // Written as rich text: "- " starts a list, Return on its empty item ends it, ⌘B is bold.
    ui.key("cmd-down enter");
    ui.type_text("- chlieb");
    ui.key("enter");
    ui.type_text("mlieko");
    ui.key("enter enter cmd-b");
    ui.type_text("Pozor");
    ui.key("cmd-b");
    ui.type_text(" na cestu.");
    ui.wait(ms(400));
    ui.shot("written-rich");
    let drafts: i64 = ui
        .sql(&format!(
            "select count(*) from {MAIL} where mailbox = 'drafts'"
        ))
        .parse()
        .unwrap();
    ui.key_logs(
        "cmd-enter",
        "⌘Return sends it",
        &format!("sent email {silvester}"),
    )?;
    let html = ui.sql(&format!("select html from emails where id = {silvester}"));
    ui.check(
        "with its HTML part: the list",
        html.contains("<p>Beriem aj sánky.</p><ul><li>chlieb</li><li>mlieko</li></ul>"),
    )?;
    ui.check(
        "and what's bold, after it",
        html.contains("</ul><p><b>Pozor</b> na cestu.</p>"),
    )?;
    let body = ui.sql(&format!("select body from emails where id = {silvester}"));
    let text: Vec<&str> = body.lines().take(4).collect();
    ui.equals(
        "and its text part has them as text",
        text,
        vec![
            "Beriem aj sánky.",
            "- chlieb",
            "- mlieko",
            "Pozor na cestu.",
        ],
    )?;
    let flew = ui.log_since(&format!("flew email {silvester} to sent"));
    ui.check("its sheet flies to the Sent tab", flew)?;
    let mailbox = ui.mailbox_of(silvester);
    ui.equals("it's in Sent", mailbox.as_str(), "sent")?;
    let list = ui.log_since("showed list");
    ui.check(
        "and the page is the one it was written from: the drafts' list",
        list,
    )?;
    let sent = ui.log_since("showed tab sent");
    ui.check("not Sent", !sent)?;
    let listed = ui.log_since(&format!("loaded {} emails in drafts", drafts - 1));
    ui.check("which doesn't list it any more", listed)?;
    ui.wait(ms(600));
    ui.shot("new-message-sent");

    ui.step(
        "The drawers are over the drafts too: ⌫ flies a draft into the Trash's, ⌘Z brings it back",
    );
    let draft = ui.selected().expect("a draft selected");
    let mailbox = ui.mailbox_of(draft);
    ui.equals(
        "a draft is selected in the drafts' list",
        mailbox.as_str(),
        "drafts",
    )?;
    ui.log_mark();
    ui.key("backspace");
    ui.wait(ms(350));
    ui.shot("draft-flying-to-trash");
    let moved = ui.log_since(&format!("moved email {draft} to trash"));
    ui.check("⌫ moves it to the Trash, without asking", moved)?;
    let asked = ui.log_since("asked about");
    ui.check("no question", !asked)?;
    let mailbox = ui.mailbox_of(draft);
    ui.equals("in the database", mailbox.as_str(), "trash")?;
    let flew = ui.log_since(&format!("flew email {draft} to trash"));
    ui.check("its envelope flies to the Trash", flew)?;
    let lines = ui.lines_since();
    let left = lines.iter().any(|line| {
        [
            "showed tab",
            "showed list",
            "showed compose",
            "opened email",
        ]
        .iter()
        .any(|page| line.starts_with(page))
    });
    ui.check("the page stays on the drafts' list", !left)?;
    ui.wait(ms(800));
    ui.key_logs(
        "cmd-z",
        "⌘Z puts it back",
        &format!("undid Moved to Trash of email {draft}"),
    )?;
    let mailbox = ui.mailbox_of(draft);
    ui.equals("in Drafts", mailbox.as_str(), "drafts")?;
    let back = ui.log_since(&format!("flew email {draft} back from trash"));
    ui.check("flying back out of the Trash", back)?;
    ui.wait(ms(800));
    ui.shot("drafts-drawers");
    // The drawers' places are logged as they change: they're where they were on every other page.
    let drawer = ui.at("drawer trash").expect("the Trash's drawer drawn");
    ui.log_mark();
    ui.click(drawer);
    let shown = ui.log_since("showed tab trash");
    ui.check(
        "a click on the Trash's drawer, over the drafts, shows the Trash",
        shown,
    )?;
    ui.key_logs("cmd-4", "⌘4 goes back to the drafts", "showed tab drafts")?;

    ui.step("Discarding a message being written moves its draft to the Trash");
    ui.key_logs("w", "w starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("nobody@example.com");
    ui.key("tab tab tab");
    ui.type_text("Not");
    // Saved as it's written, a moment after the last change: the first save, in the middle of the
    // subject, leaves the keyboard there (in the VM, what was typed after it once went missing).
    ui.advance(ms(2000));
    let first = draft_titled(ui, "Not");
    ui.check("saved as it's written", !first.is_empty())?;
    ui.type_text(" this one");
    ui.advance(ms(2000));
    let saved = draft_titled(ui, "Not this one");
    ui.check(
        "what's typed after it goes on in the subject, saved too",
        saved == first,
    )?;
    let discarded: i64 = saved.parse().unwrap();
    ui.key_logs(
        "cmd-shift-backspace",
        "⇧⌘⌫ discards it",
        &format!("discarded draft {discarded}"),
    )?;
    let back = ui.log_since("showed list");
    ui.check("back to the list", back)?;
    let mailbox = ui.mailbox_of(discarded);
    ui.equals("the draft is in the Trash", mailbox.as_str(), "trash")?;
    ui.key_logs("shift-backspace", "⇧⌫ shows the Trash", "showed tab trash")?;
    let selected = ui.selected();
    ui.equals(
        "the draft discarded last is first (a draft's date is when it was saved)",
        selected,
        Some(discarded),
    )
}

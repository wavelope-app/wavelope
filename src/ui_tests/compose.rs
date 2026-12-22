//! Writing: a new message on a page of its own, under Writings (no drawers while it's written:
//! the band at its sheet's foot), its language following the recipient, its last misspelled
//! word found with ⌘S and ignored, closed as a draft (its envelope flying to the Drafts drawer,
//! the page landing on the drafts' list); going on with the draft, written as rich text (a list,
//! bold), sent back to Drafts' list; the band's buttons and menus, and the band staying at the
//! page's bottom while the sheet runs past it, in light and dark; Writings' drawers over the
//! drafts, ⌫ deleting a draft for good (nothing flies: it goes nowhere) and ⌘Z bringing it back;
//! a message being written discarded, deleted for good too; my signature a sign-off (—Ja),
//! shown and sent without `-- `. Bcc, hidden till asked for, shown with ⌥⌘B (`copies` has the
//! rest). The keyboard switched to the message's language and back, typing through macOS's text
//! system, and leaving a field (a blur, which gpui sends only to an active window: this one never
//! is), are the VM's.

use std::time::Duration;

use gpui::{Font, FontStyle, FontWeight};

use super::{Checked, MAIL, Ui};
use crate::store::StoreContext as _;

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
    let writings = ui.log_since("open tab: writings");
    ui.check("under Writings, its tab open", writings)?;
    let drawers = ui.at_since("drawer sent").is_some() || ui.at_since("drawer drafts").is_some();
    ui.check("no drawers along the bottom while it's written", !drawers)?;
    let band = ui.at_since("band").is_some();
    ui.check("the band at its sheet's foot", band)?;
    ui.log_mark();
    ui.type_text("peter@horvath.sk");
    let slovak = ui.log_since("compose language: sk_SK");
    ui.check("a .sk recipient switches it to Slovak", slovak)?;
    // Bcc, hidden till asked for: ⌥⌘B shows it, the cursor in it.
    ui.key_logs("alt-cmd-b", "⌥⌘B shows Bcc", "showed the bcc row")?;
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
    let inbox = ui.at("tab inbox").unwrap();
    ui.click(inbox);
    let left = ui.log_since("showed tab inbox");
    ui.check("switching tabs waits for the save too", !left)?;
    ui.key("cmd-shift-backspace");
    ui.key("enter");
    let went = ui.log_since("went ahead with discarding");
    ui.check("⇧⌘⌫ asks; Return goes ahead", went)?;
    let left = ui.log_since("showed list");
    ui.check("discard waits for a successful save", !left)?;
    db.execute_batch("DROP TRIGGER reject_draft; DROP TRIGGER reject_edit;")
        .unwrap();
    ui.key_logs("cmd-w", "⌘W retries and closes it", "closed compose")?;
    let drafts = ui.log_since("showed tab drafts");
    ui.check("landing on the drafts' list", drafts)?;
    let count = ui.sql(&format!(
        "select count(*) from {MAIL} where mailbox = 'drafts'"
    ));
    let counted = ui.log_has(&format!("drawer drafts holds {count}"));
    ui.check(&format!("Drafts' drawer counts it: {count}"), counted)?;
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
        "its sheet folds up into an envelope that flies to the Drafts drawer",
        flew,
    )?;
    ui.wait(ms(1000));
    ui.equals(
        "Drafts' drawer pulled out, its list open",
        ui.pulled_out().as_str(),
        "drafts",
    )?;
    let selected = ui.selected();
    ui.equals("the one just written selected", selected, Some(silvester))?;

    ui.step("A new message sent goes back to where it was written from (Drafts here), not to Sent");
    ui.log_mark();
    ui.key("r cmd-r");
    let opened = ui.log_since("opened compose");
    ui.check("neither r nor ⌘R answers a draft", !opened)?;
    let tab = ui.log_has("tab writings at ");
    ui.check("Writings' tab is on the toolbar", tab)?;
    let title = ui.log_has("title drafts at ");
    ui.check("Drafts' name over its list", title)?;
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
    ui.type_text(" na cestu. ");
    // ⌘⇧X strikes through as it's written, opening nothing.
    ui.log_mark();
    ui.key("cmd-shift-x");
    ui.type_text("Teraz");
    ui.key("cmd-shift-x");
    ui.type_text(" ");
    ui.key("cmd-i");
    ui.type_text("spolu");
    ui.key("cmd-i");
    ui.wait(ms(400));
    let spammers = ui.log_since("showed drawer spammers");
    ui.check(
        "⌘⇧X in the message strikes through, not opening Spammers' drawer",
        !spammers,
    )?;
    // ⌘I's italics in an italic face of the app's font, in each weight it uses, not upright.
    let faces = ui.cx.update(|cx| {
        let text = cx.text_system();
        [
            FontWeight::NORMAL,
            FontWeight::MEDIUM,
            FontWeight::SEMIBOLD,
            FontWeight::BOLD,
        ]
        .map(|weight| {
            let face = |style| {
                let font = Font {
                    weight,
                    style,
                    ..gpui::font(crate::fonts::FAMILY)
                };
                text.resolve_font(&font)
            };
            (face(FontStyle::Normal), face(FontStyle::Italic))
        })
    });
    let mut ids: Vec<_> = faces
        .iter()
        .flat_map(|&(upright, italic)| [upright, italic])
        .collect();
    ids.sort_by_key(|id| id.0);
    ids.dedup();
    ui.equals(
        "an italic face for each weight, and an upright one",
        ids.len(),
        8,
    )?;
    ui.shot("written-rich");

    ui.step(
        "The band's buttons: a heading from its menu, bold, a quote, the language from its menu",
    );
    ui.key("enter");
    ui.type_text("Nákup");
    ui.log_mark();
    ui.click(ui.at("band heading").expect("the heading's button drawn"));
    let opened = ui.log_since("band menu: heading");
    ui.check("a click on the heading's button opens its menu", opened)?;
    ui.wait(ms(100));
    ui.shot("band-heading-menu");
    ui.log_mark();
    ui.click(ui.at("band menu h2").expect("Heading 2 in its menu"));
    let h2 = ui.log_since("format: Heading(2)");
    ui.check("Heading 2 there makes the paragraph one", h2)?;
    let closed = ui.log_since("band menu closed");
    ui.check("and closes the menu", closed)?;
    // The keyboard stayed in the text.
    ui.key("enter");
    ui.type_text("Teším sa");
    ui.key("alt-shift-left");
    ui.log_mark();
    ui.click(ui.at("band bold").expect("Bold drawn"));
    let bold = ui.log_since("format: Bold");
    ui.check("Bold bolds the word selected", bold)?;
    ui.click(ui.at("band quote").expect("Quote drawn"));
    let quote = ui.log_since("format: Quote");
    ui.check("Quote puts its paragraph in a quote", quote)?;
    ui.click(ui.at("band heading").expect("the heading's button drawn"));
    ui.key_logs(
        "escape",
        "Escape with a menu open closes the menu",
        "band menu closed",
    )?;
    let closed = ui.log_since("closed compose");
    ui.check("not the message", !closed)?;
    ui.log_mark();
    ui.click(ui.at("band language").expect("the language drawn"));
    let opened = ui.log_since("band menu: language");
    ui.check("a click on the language opens its menu", opened)?;
    ui.wait(ms(100));
    ui.shot("band-language-menu");
    ui.click(ui.at("band menu EN").expect("EN in its menu"));
    let english = ui.log_since("compose language: en_US");
    ui.check("EN there switches it to English", english)?;
    ui.key_logs("cmd-l", "⌘L back to Slovak", "compose language: sk_SK")?;
    ui.wait(ms(300));
    ui.shot("band");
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
        "and what's bold, struck through and italic, after it",
        html.contains("</ul><p><b>Pozor</b> na cestu. <s>Teraz</s> <i>spolu</i></p>"),
    )?;
    let banded = html
        .contains("<h2>Nákup</h2><blockquote type=\"cite\"><p>Teším <b>sa</b></p></blockquote>");
    if !banded {
        println!("    {html}");
    }
    ui.check(
        "and what the band's buttons did: a heading, a quote, bold",
        banded,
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
            "Pozor na cestu. Teraz spolu",
        ],
    )?;
    let flew = ui.log_since(&format!("flew email {silvester} to sent"));
    ui.check("its sheet flies to the Sent drawer", flew)?;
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

    ui.step("⌫ deletes a draft for good, not to the Trash: nothing flies; ⌘Z brings it back");
    let draft = ui.selected().expect("a draft selected");
    let mailbox = ui.mailbox_of(draft);
    ui.equals(
        "a draft is selected in the drafts' list",
        mailbox.as_str(),
        "drafts",
    )?;
    let drafts: usize = ui
        .sql(&format!(
            "select count(*) from {MAIL} where mailbox = 'drafts'"
        ))
        .parse()
        .unwrap();
    let trashed = ui.sql(&format!(
        "select count(*) from {MAIL} where mailbox = 'trash'"
    ));
    ui.log_mark();
    ui.key("backspace");
    ui.wait(ms(350));
    let asked = ui.log_since(&format!("asked about discarding draft {draft}"));
    ui.check("⌫ asks first", asked)?;
    ui.shot("discard-in-drafts");
    ui.key("enter");
    ui.wait(ms(350));
    let deleted = ui.log_since(&format!("deleted draft {draft} for good"));
    ui.check("Return deletes it for good", deleted)?;
    let gone = ui.sql(&format!("select count(*) from emails where id = {draft}"));
    ui.equals("gone from the database", gone.as_str(), "0")?;
    let now = ui.sql(&format!(
        "select count(*) from {MAIL} where mailbox = 'trash'"
    ));
    ui.equals("not in the Trash", now, trashed)?;
    let flew = ui.log_since(&format!("flew email {draft}"));
    ui.check("nothing flies: it went nowhere", !flew)?;
    let listed = ui.log_since(&format!("loaded {} emails in drafts", drafts - 1));
    ui.check("the drafts' list doesn't list it", listed)?;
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
    ui.shot("draft-deleted");
    ui.key_logs(
        "cmd-z",
        "⌘Z puts it back",
        &format!("undid Deleted the draft of email {draft}"),
    )?;
    let mailbox = ui.mailbox_of(draft);
    ui.equals("in Drafts, as it was", mailbox.as_str(), "drafts")?;
    let listed = ui.log_since(&format!("loaded {drafts} emails in drafts"));
    ui.check("listed again", listed)?;
    let selected = ui.selected();
    ui.equals("selected", selected, Some(draft))?;
    ui.wait(ms(800));
    ui.shot("drafts-drawers");
    let drawer = ui.at("drawer sent").expect("Sent's drawer drawn");
    ui.log_mark();
    ui.click(drawer);
    let shown = ui.log_since("showed tab sent");
    ui.check(
        "a click on Sent's drawer, beside Drafts', shows Sent",
        shown,
    )?;
    ui.key_logs(
        "tab",
        "Tab goes on to the drawer after it, Drafts",
        "showed tab drafts",
    )?;

    ui.step("Discarding a message being written deletes its draft for good; ⌘Z brings it back");
    ui.key_logs("w", "w starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("nobody@example.com");
    // Past Cc and Bcc, hidden, to the subject.
    ui.key("tab");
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
    // A text taller than the page: the band stays at the page's bottom while the sheet runs past
    // it, and comes to rest at its foot.
    let (width, height) = (ui.width(), ui.height());
    ui.log_mark();
    ui.key("tab");
    for line in 1..=24 {
        ui.type_text(&format!("Riadok {line}"));
        ui.key("enter");
    }
    ui.wait(ms(200));
    let stuck = ui.log_since("compose band stuck");
    ui.check("the band sticks at the page's bottom", stuck)?;
    let band = ui.at("band");
    ui.check(
        "where it's drawn, over the text",
        band.is_some_and(|(_, y)| y > height - 60 && y < height),
    )?;
    ui.shot("band-stuck");
    ui.log_mark();
    ui.scroll((width / 2, height / 2), 400, 6, 30);
    let still = ui.positions_since("band").is_empty() && !ui.log_since("compose band at rest");
    ui.check("scrolled up, it doesn't move", still)?;
    ui.scroll((width / 2, height / 2), -800, 8, 30);
    let rest = ui.log_since("compose band at rest");
    ui.check("scrolled to the sheet's end, it rests at its foot", rest)?;
    let band = ui.at("band");
    ui.check(
        "above the page's bottom, under the signature",
        band.is_some_and(|(_, y)| y < height - 100),
    )?;
    ui.shot("band-at-rest");
    // In dark, from the ⋮ menu (⌘0 while writing), and back to light.
    ui.key_logs("cmd-0 j j", "⌘0, the ⋮ menu's Dark row", "more menu: dark")?;
    ui.key_logs("enter", "Return: dark", "appearance: dark")?;
    ui.wait(ms(600));
    ui.shot("band-dark");
    ui.key_logs("cmd-0 j", "⌘0, its Light row", "more menu: light")?;
    ui.key_logs("enter", "Return: light again", "appearance: light")?;
    let discarded: i64 = saved.parse().unwrap();
    ui.key_logs(
        "cmd-shift-backspace",
        "⇧⌘⌫ asks first",
        &format!("asked about discarding draft {discarded}"),
    )?;
    ui.wait(ms(400));
    let pointed = ui.log_since("question points at the discard button");
    ui.check("in a bubble over the bin", pointed)?;
    ui.shot("discard-question");
    ui.key_logs(
        "escape",
        "Escape: no",
        &format!("cancelled discarding draft {discarded}"),
    )?;
    ui.type_text("!");
    ui.advance(ms(2000));
    let text = ui.sql(&format!(
        "select body like '%!%' from emails where id = {discarded}"
    ));
    ui.equals("the keyboard's back in the text", text.as_str(), "1")?;
    let bin = ui.at("band discard").expect("the bin");
    ui.log_mark();
    ui.click(bin);
    let asked = ui.log_since(&format!("asked about discarding draft {discarded}"));
    ui.check("a click on the bin asks too", asked)?;
    ui.key_logs(
        "enter",
        "Return discards it",
        &format!("discarded draft {discarded}"),
    )?;
    let back = ui.log_since("showed list");
    ui.check("back to the list", back)?;
    let deleted = ui.log_since(&format!("deleted draft {discarded} for good"));
    ui.check("deleted for good", deleted)?;
    let gone = ui.sql(&format!(
        "select count(*) from emails where id = {discarded}"
    ));
    ui.equals("not in the Trash, nor anywhere", gone.as_str(), "0")?;
    let count = ui.sql(&format!(
        "select count(*) from {MAIL} where mailbox = 'drafts'"
    ));
    let counted = ui.log_since(&format!("drawer drafts holds {count}"));
    ui.check(&format!("one fewer on Drafts' drawer: {count}"), counted)?;
    ui.key_logs(
        "cmd-z",
        "⌘Z brings it back",
        &format!("undid Deleted the draft of email {discarded}"),
    )?;
    let mailbox = ui.mailbox_of(discarded);
    ui.equals("in Drafts", mailbox.as_str(), "drafts")?;
    let subject = ui.sql(&format!(
        "select subject from emails where id = {discarded}"
    ));
    ui.equals("as it was", subject.as_str(), "Not this one")?;
    let selected = ui.selected();
    ui.equals("selected in the drafts' list", selected, Some(discarded))?;

    ui.step("A signature that's a sign-off (—Ja) goes without the `-- ` over it, shown and sent");
    ui.cx.update(|cx| {
        let store = cx.store();
        (store.set_signature(crate::spelling::Language::Slovak, "—Ja"))
            .expect("set my Slovak signature");
    });
    ui.key_logs("w", "w starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("nobody@example.com");
    ui.key("tab");
    ui.type_text("Signed off");
    ui.key("tab");
    ui.type_text("Hi.");
    ui.wait(ms(300));
    ui.shot("signed-off");
    ui.log_mark();
    ui.key("cmd-enter");
    ui.wait(ms(500));
    let signed = ui.sql(&format!(
        "select id from {MAIL} where subject = 'Signed off'"
    ));
    let sent = ui.log_since(&format!("sent email {signed}"));
    ui.check("⌘Return sends it", sent)?;
    let body = ui.sql(&format!("select body from emails where id = {signed}"));
    ui.equals(
        "the sign-off under what's written, a blank line apart, no `-- ` over it",
        body.as_str(),
        "Hi.\n\n—Ja",
    )?;

    ui.step(
        "A contact's page opened from a message being written goes back to it, still live, \
         another written meanwhile or not",
    );
    ui.key_logs("w", "w starts a message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("jana.novakova@zoznam.sk");
    ui.key("tab");
    ui.type_text("Away and back");
    ui.key("tab");
    ui.type_text("Hello.");
    ui.wait(ms(300));
    let pill = ui.at("picture on pill jana.novakova@zoznam.sk in to");
    ui.check("Jana's pill has her picture", pill.is_some())?;
    ui.mouse_to((40, 700));
    ui.wait(ms(500));
    ui.mouse_to(pill.unwrap());
    ui.wait(ms(900));
    let picture = ui.at("picture on the hover card");
    ui.check("the mouse resting on it shows her card", picture.is_some())?;
    ui.mouse_to(picture.unwrap());
    ui.wait(ms(100));
    ui.log_mark();
    ui.click(picture.unwrap());
    ui.wait(ms(100));
    let page = ui.log_since("showed contact ");
    ui.check("a click on its picture: her page", page)?;
    ui.key_logs("w", "w there: another message", "opened compose (New)")?;
    ui.wait(ms(300));
    ui.key_logs("escape", "Escape closes it", "closed compose")?;
    ui.wait(ms(100));
    ui.key_logs(
        "escape",
        "Escape from her page: the first one again",
        "went back from contact ",
    )?;
    ui.wait(ms(500));
    ui.shot("back-to-writing");
    ui.log_mark();
    ui.key("cmd-enter");
    ui.wait(ms(500));
    let sent = ui.sql(&format!(
        "select count(*) from {MAIL} where subject = 'Away and back' and mailbox = 'sent'"
    ));
    ui.equals("⌘Return sends it", sent.as_str(), "1")?;
    let left = ui.log_since("showed list") || ui.log_since("showed tab");
    ui.check("and its page closes", left)
}

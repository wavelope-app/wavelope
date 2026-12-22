//! Links written: ⌘K over words opens a popup under them, the keyboard in its field. What isn't
//! a URL shakes it and stays; a URL typed there (`example.com/plans`, made `https://…`) and
//! Return link the words, the cursor after them, typing going on unlinked. Escape leaves words
//! as they were, and the message open. A click on a link opens the popup with its URL, the
//! keyboard staying in the text; the X takes the link off, leaving the words, and ⌘Z puts it
//! back (⇧⌘Z taking it off again closes the popup). Sent, the link is in the HTML. Typing a URL
//! through macOS's text system, a real click, and the popup going as the keyboard leaves it (a
//! blur) are the VM's (`compose`).

use std::time::Duration;

use super::{Checked, Ui};

pub fn run(ui: &mut Ui) -> Checked {
    let ms = Duration::from_millis;

    ui.step("⌘K over words: a popup under them, the keyboard in its field; Return links them");
    ui.key_logs("cmd-n", "⌘N starts a new message", "opened compose (New)")?;
    ui.wait(ms(500));
    ui.type_text("maria@acme-design.com");
    // Past Cc and Bcc, hidden, to the subject.
    ui.key("tab");
    ui.type_text("Plans");
    ui.key("tab");
    ui.type_text("See our plans");
    ui.key("alt-shift-left");
    ui.key_logs("cmd-k", "⌘K over a word", "opened the link popup on 8..13")?;
    ui.wait(ms(100));
    let field = ui.at("link popup field");
    ui.check("its field drawn", field.is_some())?;
    ui.type_text("plans");
    ui.log_mark();
    ui.key("enter");
    let refused = ui.log_since("the link popup refused plans");
    ui.check("Return with what isn't a URL: refused", refused)?;
    let linked = ui.log_since("linked ");
    ui.check("nothing linked", !linked)?;
    let closed = ui.log_since("closed the link popup");
    ui.check("and the popup stays", !closed)?;
    ui.wait(ms(500));
    ui.key("cmd-a");
    ui.type_text("example.com/plans");
    ui.shot("link-popup");
    ui.log_mark();
    ui.key("enter");
    let linked = ui.log_since("linked 8..13 to https://example.com/plans");
    ui.check("Return links the word to it, https:// before it", linked)?;
    let closed = ui.log_since("closed the link popup");
    ui.check("and closes the popup", closed)?;
    ui.type_text(" today.");
    ui.wait(ms(100));
    ui.shot("linked");

    ui.step("Escape leaves the words as they were, and the message open");
    ui.key("cmd-left alt-shift-right");
    ui.key_logs(
        "cmd-k",
        "⌘K over another word",
        "opened the link popup on 0..3",
    )?;
    ui.type_text("a.example");
    ui.log_mark();
    ui.key("escape");
    let closed = ui.log_since("closed the link popup");
    ui.check("Escape closes it", closed)?;
    let linked = ui.log_since("linked ");
    ui.check("linking nothing", !linked)?;
    let left = ui.log_since("closed compose");
    ui.check("and leaves the message open", !left)?;
    // The keyboard back in the text, the word still selected: a line before it.
    ui.key("cmd-left");
    ui.type_text("Here's");
    ui.key("enter");

    ui.step(
        "A click on the link: its popup with its URL, the keyboard in the text; the X takes the link off, ⌘Z puts it back",
    );
    ui.wait(ms(100));
    let link = ui.at("link in compose").expect("the link drawn");
    ui.log_mark();
    ui.click(link);
    let opened = ui.log_since("opened the link popup on 15..20, a link");
    ui.check("a click on it opens its popup", opened)?;
    ui.wait(ms(100));
    ui.shot("link-popup-clicked");
    let remove = ui.at("link popup remove").expect("its X drawn");
    ui.log_mark();
    ui.click(remove);
    let removed = ui.log_since("took the link off 15..20");
    ui.check("its X takes the link off", removed)?;
    let closed = ui.log_since("closed the link popup");
    ui.check("and closes it", closed)?;
    ui.key("cmd-z");
    ui.log_mark();
    ui.click(link);
    let back = ui.log_since("opened the link popup on 15..20, a link");
    ui.check("⌘Z puts the link back: a click opens its popup again", back)?;
    ui.log_mark();
    ui.key("cmd-shift-z");
    let gone = ui.log_since("closed the link popup");
    ui.check("⇧⌘Z takes it off again, and the popup goes with it", gone)?;
    ui.key("cmd-z");
    ui.log_mark();
    ui.click(link);
    let back = ui.log_since("opened the link popup on 15..20, a link");
    ui.check("⌘Z again: a link again", back)?;
    ui.log_mark();
    ui.key("escape");
    let closed = ui.log_since("closed the link popup");
    ui.check("Escape in the text closes it", closed)?;
    let left = ui.log_since("closed compose");
    ui.check("not the message", !left)?;

    ui.step("⌘K over a link and the words around it, Return: all of them linked, to its URL");
    ui.key("cmd-a");
    ui.log_mark();
    ui.key("cmd-k");
    let lines = ui.lines_since();
    let opened = lines
        .iter()
        .find_map(|line| line.strip_prefix("opened the link popup on "))
        .unwrap_or_default();
    let range = opened.trim_end_matches(", a link").to_string();
    ui.check(
        "the popup, for all that's selected",
        range.starts_with("0.."),
    )?;
    let linked = format!("linked {range} to https://example.com/plans");
    ui.key_logs("enter", "Return links all of it", &linked)?;
    ui.key("cmd-z");
    ui.key("cmd-a");
    ui.key("right");

    ui.step("Sent: the link in its HTML");
    ui.key_logs("cmd-enter", "⌘Return sends it", "sent email")?;
    let html = ui.sql("select html from emails where subject = 'Plans'");
    let sent = html.contains(
        "<p>Here's<br>See our <a href=\"https://example.com/plans\">plans</a> today.</p>",
    );
    if !sent {
        println!("    {html}");
    }
    ui.check(
        "the word linked, nothing else; what was typed after Escape there",
        sent,
    )
}

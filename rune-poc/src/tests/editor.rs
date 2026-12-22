//! Writing a message: `compose.rs`, `writing.rs`, `pills.rs`, `recipients.rs`, `link_editor.rs`,
//! `diacritics.rs`, `drafts.rs`, `reply.rs` and `attachments.rs` of the Mac app's UI tests.

use std::path::PathBuf;

use rune::{Block, Mark};

use super::App;
use crate::compose::{Field, SAVE_DELAY};
use crate::recipients;
use crate::spelling::Language;
use crate::{Drawer, Page};

/// The words `field` marks as misspelled.
fn marked(app: &App, field: Field) -> Vec<String> {
    let c = app.compose();
    let text = &c.edit(field).unwrap().text;
    c.marked(field)
        .into_iter()
        .map(|word| text[word].to_string())
        .collect()
}

fn pills(app: &App, field: Field) -> Vec<String> {
    let edit = app.compose().edit(field).unwrap();
    recipients::of(edit)
        .into_iter()
        .map(|to| to.email)
        .collect()
}

fn slovak(app: &mut App) {
    app.press("cmd-l");
    assert_eq!(app.compose().language, Language::Slovak);
}

// ---- Recipients ----

#[test]
fn whats_typed_in_to_becomes_pills_and_picks_the_language() {
    let mut app = App::writing();
    assert_eq!(app.compose().focused, Some(Field::To));
    app.type_text("jana");
    assert!(app.shows("suggestions"));
    app.press("enter");
    assert_eq!(pills(&app, Field::To), ["jana.novakova@example.sk"]);
    assert!(!app.shows("suggestions"));
    // Their address is Slovak's, and so is the message.
    assert_eq!(app.compose().language, Language::Slovak);
    app.type_text("nobody@example.org,");
    app.type_text("jan");
    app.press("down");
    app.press("tab");
    assert_eq!(
        pills(&app, Field::To),
        [
            "jana.novakova@example.sk",
            "nobody@example.org",
            "jana@example.com"
        ]
    );
    // ⌫ selects the last pill, then takes it away; ⌘Z brings it back.
    app.press("backspace");
    assert_eq!(pills(&app, Field::To).len(), 3);
    app.press("backspace");
    assert_eq!(pills(&app, Field::To).len(), 2);
    app.press("cmd-z");
    assert_eq!(pills(&app, Field::To).len(), 3);
}

#[test]
fn tab_goes_from_field_to_field_past_the_hidden_ones() {
    let mut app = App::writing();
    app.type_text("emma@example.com");
    app.press("escape");
    app.press("tab");
    assert_eq!(pills(&app, Field::To), ["emma@example.com"]);
    assert_eq!(app.compose().focused, Some(Field::Subject));
    app.press("tab");
    assert_eq!(app.compose().focused, Some(Field::Body));
    // ⌥⌘C shows Cc with the cursor in it; left empty, it hides again.
    app.press("cmd-alt-c");
    app.wait(0.2);
    assert_eq!(app.compose().focused, Some(Field::Cc));
    app.click("subject");
    app.wait(0.2);
    assert!(!app.shows("cc-row"));
    app.click("show-bcc");
    app.wait(0.2);
    app.type_text("peter@example.sk\n");
    app.click("subject");
    assert!(app.shows("bcc-row"));
    assert_eq!(pills(&app, Field::Bcc), ["peter@example.sk"]);
}

#[test]
fn a_blocked_recipient_keeps_it_from_going() {
    let mut app = App::writing();
    app.type_text("deals@example.net,");
    app.press("cmd-enter");
    let error = app.compose().error.clone().unwrap();
    assert!(error.starts_with("You blocked Loud Deals"), "{error}");
    assert!(app.shows("error") && app.rt.state.sent.is_empty());
}

// ---- The text ----

#[test]
fn formatting_by_keys_lights_the_band_and_goes_out_as_html() {
    let mut app = App::in_text();
    app.press("cmd-b");
    app.type_text("Bold");
    app.press("cmd-b");
    app.type_text(" and ");
    app.press("cmd-i");
    app.type_text("slanted");
    app.press("cmd-i");
    let body = &app.compose().body;
    let bold = body.marks().iter().find(|m| m.mark == Mark::Bold).unwrap();
    assert_eq!((bold.start, bold.end), (0, 4));
    let html = body.to_html();
    assert!(
        html.contains("<b>Bold</b>") || html.contains("<strong>Bold</strong>"),
        "{html}"
    );
    app.press("cmd-shift-8");
    assert_eq!(app.compose().body.active_block(), Block::Bullet(0));
    app.press("tab");
    assert_eq!(app.compose().body.active_block(), Block::Bullet(1));
    app.press("cmd-shift-9");
    assert_eq!(app.compose().body.active_block(), Block::Quote);
    app.press("cmd-\\");
    assert_eq!(app.compose().body.active_block(), Block::Paragraph);
    app.press("cmd-alt-2");
    assert_eq!(app.compose().heading(), 2);
}

#[test]
fn the_bands_buttons_format_and_leave_the_cursor_in_the_text() {
    let mut app = App::in_text();
    app.type_text("A plan");
    app.press("cmd-a");
    app.click("bold");
    app.click("mono");
    assert_eq!(app.compose().focused, Some(Field::Body));
    let marks = app.compose().body.marks().to_vec();
    assert!(
        marks.iter().any(|m| m.mark == Mark::Bold && m.end == 6),
        "{marks:?}"
    );
    assert!(marks.iter().any(|m| m.mark == Mark::Code), "{marks:?}");
    app.click("heading");
    assert!(app.shows("band-menu"));
    app.click("heading-1");
    assert!(!app.shows("band-menu"));
    assert_eq!(app.compose().heading(), 1);
    // Out of the text, they do nothing.
    app.click("subject");
    app.click("bullets");
    assert_eq!(app.compose().body.active_block(), Block::Heading(1));
}

#[test]
fn dashes_and_numbers_typed_make_lists() {
    let mut app = App::in_text();
    app.type_text("- one\ntwo\n\n1. first");
    let body = &app.compose().body;
    assert_eq!(body.text, "one\ntwo\nfirst");
    assert_eq!(
        body.blocks(),
        [Block::Bullet(0), Block::Bullet(0), Block::Numbered(0)]
    );
    // ⌘Z takes the list off and leaves what was typed.
    app.press("enter");
    app.press("enter");
    app.type_text("> ");
    assert_eq!(app.compose().body.active_block(), Block::Quote);
    app.press("cmd-z");
    assert_eq!(app.compose().body.active_block(), Block::Paragraph);
    assert!(app.body().ends_with("> "));
}

#[test]
fn cmd_k_links_the_word_and_refuses_what_isnt_a_url() {
    let mut app = App::in_text();
    app.type_text("See the plans");
    app.press("cmd-k");
    app.wait(0.2);
    assert!(app.shows("link-popup"));
    app.type_text("some words\n");
    assert!(app.shows("refused"));
    app.press("cmd-a");
    app.type_text("example.com/plans\n");
    app.wait(0.2);
    assert!(!app.shows("link-popup"));
    let link = app.compose().body.marks()[0].clone();
    assert_eq!(link.mark, Mark::Link("https://example.com/plans".into()));
    assert_eq!((link.start, link.end), (8, 13));
    assert_eq!(app.compose().focused, Some(Field::Body));
    // Again, with nothing typed: the link comes off, the words stay.
    app.press("left");
    app.press("cmd-k");
    app.wait(0.2);
    app.press("cmd-a");
    app.press("backspace");
    app.press("enter");
    assert!(app.compose().body.marks().is_empty());
    assert_eq!(app.body(), "See the plans");
}

// ---- Spelling ----

#[test]
fn a_misspelled_word_is_marked_once_its_finished() {
    let mut app = App::in_text();
    app.type_text("a wrod");
    assert!(marked(&app, Field::Body).is_empty());
    app.type_text(" and");
    assert_eq!(marked(&app, Field::Body), ["wrod"]);
    // In the other language, other words are.
    app.type_text(" thing ");
    slovak(&mut app);
    assert_eq!(marked(&app, Field::Body), ["wrod", "thing"]);
}

#[test]
fn a_right_click_on_a_marked_word_opens_its_menu() {
    let mut app = App::in_text();
    app.type_text("teh cat ");
    let [x, y, _, _] = app.rect("body");
    app.rt.secondary_down(x + 12., y + 15.);
    app.rt.secondary_up(x + 12., y + 15.);
    app.wait(0.2);
    assert!(app.shows("spelling-menu"));
    let the = app
        .compose()
        .menu
        .as_ref()
        .unwrap()
        .suggestions
        .iter()
        .position(|w| w == "the");
    app.click(&format!("spelling-{}", the.unwrap()));
    assert_eq!(app.body(), "the cat ");
    assert!(!app.shows("spelling-menu"));
}

#[test]
fn cmd_s_walks_back_through_the_misspelled_words_and_returns() {
    let mut app = App::writing();
    app.click("subject");
    app.type_text("An anothr plan");
    app.click("body");
    app.type_text("a wrod and more");
    let end = app.body().len();
    app.press("cmd-s");
    app.wait(0.1);
    let menu = |app: &App| app.compose().menu.as_ref().map(|menu| menu.word.clone());
    assert_eq!(menu(&app).as_deref(), Some("wrod"));
    let word = app
        .compose()
        .menu
        .as_ref()
        .unwrap()
        .suggestions
        .iter()
        .position(|w| w == "word");
    app.press(&(word.unwrap() + 1).to_string());
    app.wait(0.1);
    assert_eq!(app.body(), "a word and more");
    // On to the subject's; ignored, there's none left, and the cursor's back where it was.
    assert_eq!(menu(&app).as_deref(), Some("anothr"));
    assert_eq!(app.compose().focused, Some(Field::Subject));
    app.press("i");
    app.wait(0.1);
    assert_eq!(menu(&app), None);
    assert_eq!(app.compose().focused, Some(Field::Body));
    assert_eq!(app.compose().body.range(), (end, end));
    app.press("cmd-s");
    assert!(app.shows("notice"));
}

#[test]
fn diacritics_go_on_as_words_are_finished_and_undo_takes_them_off() {
    let mut app = App::in_text();
    slovak(&mut app);
    app.type_text("Beriem aj sanky.");
    assert_eq!(app.body(), "Beriem aj sánky.");
    app.press("cmd-z");
    assert_eq!(app.body(), "Beriem aj sanky.");
    app.press("cmd-shift-z");
    assert_eq!(app.body(), "Beriem aj sánky.");
    app.type_text(" Uz nas, napriklad?");
    assert_eq!(app.body(), "Beriem aj sánky. Už nas, napríklad?");
    // Not in monospaced text.
    app.type_text(" ");
    app.press("cmd-e");
    app.type_text("sanky ");
    assert!(app.body().ends_with("sanky "));
}

// ---- A reply, files, drafts, sending ----

#[test]
fn a_replys_quote_is_hidden_until_its_asked_for() {
    let mut app = App::new();
    app.press("r");
    app.wait(0.4);
    let c = app.compose();
    assert_eq!(
        (c.subject.text.as_str(), c.language),
        ("Re: Chata na víkend", Language::Slovak)
    );
    assert!(app.shows("quote-button") && !app.shows("quote"));
    app.press("ctrl-q");
    app.wait(0.1);
    assert!(app.shows("quote"));
    app.type_text("Pridem.");
    app.press("cmd-enter");
    let sent = &app.rt.state.sent[0];
    assert!(
        sent.text
            .starts_with("Prídem.\n\nS pozdravom\nMe\n\n> Ahoj,"),
        "{}",
        sent.text
    );
    assert!(sent.html.contains("<blockquote>"), "{}", sent.html);
}

#[test]
fn files_dropped_are_attached_and_folders_refused() {
    let mut app = App::in_text();
    let file = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    let at = app.rt.find("body");
    app.rt.drop_files(vec![file], at);
    app.wait(0.1);
    assert_eq!(app.compose().files[0].name, "Cargo.toml");
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    app.rt.drop_files(vec![folder], at);
    app.wait(0.1);
    assert_eq!(app.compose().files.len(), 1);
    assert!(
        app.compose()
            .files_notice
            .as_ref()
            .unwrap()
            .contains("folder")
    );
    app.click("remove-file");
    assert!(app.compose().files.is_empty());
}

#[test]
fn a_draft_is_kept_a_moment_after_the_last_key() {
    let mut app = App::in_text();
    app.type_text("Half a thought");
    assert_eq!(app.compose().saved, None);
    app.wait(SAVE_DELAY + 0.1);
    assert!(
        app.compose()
            .saved
            .as_ref()
            .unwrap()
            .html
            .contains("Half a thought")
    );
    app.press("cmd-b");
    app.type_text(" more");
    app.press("escape");
    assert_eq!(app.rt.state.page, Page::List(Drawer::SortThrough));
    // `w` goes on with it, its formatting and all.
    app.press("w");
    app.wait(0.4);
    assert_eq!(app.body(), "Half a thought more");
    assert!(
        app.compose()
            .body
            .marks()
            .iter()
            .any(|m| m.mark == Mark::Bold)
    );
}

#[test]
fn discarding_asks_and_undo_brings_it_back() {
    let mut app = App::in_text();
    app.type_text("Never mind");
    app.press("cmd-shift-backspace");
    app.wait(0.1);
    assert!(app.shows("discard-question"));
    app.press("escape");
    app.wait(0.1);
    assert!(!app.compose().asking);
    app.press("cmd-shift-backspace");
    app.press("enter");
    assert!(app.rt.state.compose.is_none() && app.rt.state.draft.is_none());
    app.press("cmd-z");
    app.wait(0.4);
    assert_eq!(app.body(), "Never mind");
    // With nothing in it, it just goes.
    let mut app = App::writing();
    app.press("cmd-shift-backspace");
    assert!(app.rt.state.compose.is_none());
}

#[test]
fn the_band_stays_on_the_page_under_a_long_message() {
    let mut app = App::in_text();
    let [_, y, _, h] = app.rect("band");
    assert!(y + h < 820., "at rest under a short one: {y}");
    app.rt.update(|s, _| {
        let compose = s.compose.as_mut().unwrap();
        compose.body.insert(&"A line\n".repeat(60));
    });
    app.wait(0.5);
    let [_, y, _, h] = app.rect("band");
    assert!((y + h - 820.).abs() < 1., "{y} {h}");
}

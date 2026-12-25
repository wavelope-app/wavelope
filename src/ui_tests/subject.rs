//! A thread's subject going up into the toolbar as the page scrolls, smaller and smaller, and
//! back; the tabs in its place under the mouse; what a question about the thread points at; one
//! of two lines; and the find's field there instead. In a message's own window it's the VM's.

use std::time::Duration;

use super::attachments::select;
use super::{Checked, Ui};

const UP: &str = "the subject is in the toolbar";
const DOWN: &str = "the subject is on the page";
const FROM: &str = "maria@acme-design.com";

/// The mouse over the page, off its sheets, and the page scrolled `pixels` there (less than 0:
/// down).
fn scroll(ui: &mut Ui, pixels: i32) {
    let edge = (ui.width() - 30, ui.height() / 2);
    ui.scroll(edge, pixels, 1, 16);
    ui.wait(Duration::from_millis(100));
}

/// Asks with `keys`, checks what the question points at, and says no.
fn asks_at(ui: &mut Ui, keys: &str, asked: &str, at: &str, shot: &str) -> Checked {
    ui.key_logs(
        keys,
        &format!("{keys} asks first"),
        &format!("asked about {asked}"),
    )?;
    ui.wait(Duration::from_millis(300));
    let pointed = ui.log_since(&format!("question points at {at}"));
    ui.check(&format!("pointing at {at}"), pointed)?;
    ui.shot(shot);
    ui.key_logs("escape", "Escape: no", &format!("cancelled {asked}"))
}

pub fn run(ui: &mut Ui) -> Checked {
    let line = "<p>The boards for the lobby are ready, and the samples come on Thursday.</p>";
    let body = line.repeat(40);
    let (id, _) = ui.deliver_html(FROM, "The lobby", &body, &[]);
    let long = "The lobby: the boards, the samples that come on Thursday, and who is there to \
                sign for them";
    let (two_lines, _) = ui.deliver_html(FROM, long, &body, &[]);
    let (short, _) = ui.deliver_html(FROM, "The door", line, &[]);
    let trash = format!("moving email {id} to trash");

    ui.step("At rest, the subject's over the sheet, and a question about the thread points at it");
    let found = select(ui, id);
    ui.check("the message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {id}"))?;
    ui.wait(Duration::from_millis(300));
    ui.shot("at-rest");
    asks_at(ui, "backspace", &trash, "the subject", "asked-at-rest")?;
    let bubble = ui.at("question").expect("the question's place");
    ui.check("the question under it", bubble.1 > 130)?;

    ui.step("Scrolled, it gets smaller on its way up, and stays in the toolbar");
    ui.log_mark();
    scroll(ui, -30);
    let up = ui.log_since(UP);
    ui.check("30 down, it isn't there yet", !up)?;
    ui.shot("on-its-way");
    scroll(ui, -50);
    let up = ui.log_since(UP);
    ui.check("80 down, it's in the toolbar", up)?;
    let place = ui.at("subject in the toolbar");
    let middle = (ui.width() / 2, 28);
    ui.check(
        &format!("in its middle, {middle:?}: {place:?}"),
        place.is_some_and(|(x, y)| (x - middle.0).abs() <= 1 && (y - middle.1).abs() <= 1),
    )?;
    ui.shot("in-the-toolbar");

    ui.step("What's done to the thread points at it there; what's about the sender, at them");
    let beside = ui
        .at("subject in the toolbar")
        .expect("the subject's place");
    // Over its letters: the toolbar's own color.
    let beside = (beside.0, beside.1 - 12);
    let lit = ui.color_at(beside);
    ui.key("backspace");
    ui.wait(Duration::from_millis(300));
    let asked = ui.color_at(beside);
    ui.equals("under a question, the toolbar isn't dimmed", asked, lit)?;
    ui.key("escape");
    asks_at(
        ui,
        "backspace",
        &trash,
        "the subject",
        "asked-in-the-toolbar",
    )?;
    let bubble = ui.at("question").expect("the question's place");
    ui.check("the question's in the window's middle", {
        (bubble.0 - middle.0).abs() <= 1
    })?;
    ui.check("at the page's top", bubble.1 > 66 && bubble.1 < 200)?;
    let sender = format!("the sender of email {id}");
    ui.key("g");
    ui.wait(Duration::from_millis(600));
    let block = format!("blocking sender {FROM}");
    asks_at(ui, "e", &block, &sender, "sender-on-the-page")?;
    scroll(ui, -600);
    asks_at(ui, "e", &block, "the subject", "sender-off-the-page")?;

    ui.step("The mouse on the toolbar brings the tabs back; off it, they go again");
    let tab = ui.at("tab news").expect("News's tab");
    // On the open tab's pill, over its name: the paper's color, or the toolbar's with it gone.
    let pill = ui.at("tab inbox").expect("the Inbox's tab");
    let pill = (pill.0, pill.1 - 14);
    let gone = ui.color_at(pill);
    ui.mouse_to((middle.0, 6));
    ui.wait(Duration::from_millis(300));
    ui.shot("tabs-back");
    let tabs = ui.color_at(pill);
    ui.check(
        &format!("the open tab's pill is there: {tabs:?}, not {gone:?}"),
        tabs != gone,
    )?;
    asks_at(ui, "backspace", &trash, "the subject", "asked-over-tabs")?;
    ui.mouse_to((30, 400));
    ui.wait(Duration::from_millis(300));
    let again = ui.color_at(pill);
    ui.equals("off it, the pill is gone", again, gone)?;
    ui.log_mark();
    ui.click(tab);
    let news = ui.log_since("showed tab news");
    ui.check("a click on News goes there", news)?;
    ui.shot("news");
    ui.key_logs("!", "⇧1: the Inbox", "showed tab inbox")?;

    ui.step("Scrolled back to the top, it's on the page");
    let found = select(ui, id);
    ui.check("the message again", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {id}"))?;
    scroll(ui, -400);
    let up = ui.log_since(UP);
    ui.check("scrolled, it's up", up)?;
    ui.log_mark();
    scroll(ui, 2000);
    let down = ui.log_since(DOWN);
    ui.check("back at the top, it's down", down)?;

    ui.step("On a page with nothing to scroll, the wheel leaves the subject alone");
    ui.key("escape");
    let found = select(ui, short);
    ui.check("the short message, in the inbox", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {short}"))?;
    ui.wait(Duration::from_millis(300));
    let edge = (ui.width() - 30, ui.height() / 2);
    ui.log_mark();
    for _ in 0..3 {
        ui.wheel(edge, -3.);
        ui.wait(Duration::from_millis(60));
    }
    ui.wait(Duration::from_millis(300));
    scroll(ui, -200);
    let moved = ui.positions_since("subject on its way");
    ui.equals("it's never drawn on its way", moved, Vec::new())?;
    let up = ui.log_since(UP);
    ui.check("nor in the toolbar", !up)?;
    ui.shot("short");
    ui.key("escape");
    let found = select(ui, id);
    ui.check("the long one again", found)?;
    ui.key_logs("enter", "Return opens it", &format!("opened email {id}"))?;

    ui.step("Finding in the thread, the field's in the toolbar, and the subject isn't");
    scroll(ui, -400);
    ui.log_mark();
    ui.key("cmd-f");
    ui.wait(Duration::from_millis(100));
    let down = ui.log_since(DOWN);
    ui.check("⌘F: it's left the toolbar", down)?;
    ui.shot("finding");
    ui.log_mark();
    ui.key("escape");
    ui.wait(Duration::from_millis(100));
    let up = ui.log_since(UP);
    ui.check("Escape: it's back", up)?;
    ui.key("escape");

    ui.step("A subject of two lines: on one, cut off, in the toolbar");
    let found = select(ui, two_lines);
    ui.check("the message, in the inbox", found)?;
    ui.key_logs(
        "enter",
        "Return opens it",
        &format!("opened email {two_lines}"),
    )?;
    ui.wait(Duration::from_millis(300));
    ui.shot("two-lines");
    ui.log_mark();
    scroll(ui, -80);
    ui.shot("two-lines-on-their-way");
    let up = ui.log_since(UP);
    ui.check("80 down, it isn't up yet: its first line went first", !up)?;
    scroll(ui, -50);
    let up = ui.log_since(UP);
    ui.check("130 down, it is", up)?;
    ui.shot("two-lines-in-the-toolbar");
    let trash = format!("moving email {two_lines} to trash");
    asks_at(ui, "backspace", &trash, "the subject", "two-lines-asked")
}

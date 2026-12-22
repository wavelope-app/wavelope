//! Corners folding, messages flying: `paper.rs`, `flight.rs` and `news.rs` of the Mac app's UI
//! tests.

use super::App;
use crate::{Drawer, Page, READ_AFTER};

fn drawer_of(app: &App, id: u32) -> Drawer {
    app.rt.state.email(id).unwrap().drawer
}

fn folded(app: &App, id: u32) -> f32 {
    let email = app.rt.state.email(id).unwrap();
    let folding = app.rt.state.folds.of(id, email.unread, app.now);
    folding.map_or(0., |folding| folding.folded)
}

#[test]
fn a_message_read_unfolds_its_corners_and_unread_folds_them() {
    let mut app = App::new();
    assert_eq!(folded(&app, 1), 1.);
    app.press("enter");
    assert_eq!(app.rt.state.page, Page::Message(1));
    app.wait(READ_AFTER);
    assert!(!app.rt.state.email(1).unwrap().unread);
    app.wait(0.2);
    let midway = folded(&app, 1);
    assert!(midway > 0. && midway < 1., "{midway}");
    app.wait(0.5);
    assert_eq!(folded(&app, 1), 0.);
    app.press("m");
    app.wait(0.7);
    assert_eq!(folded(&app, 1), 1.);
}

#[test]
fn a_row_filed_flies_and_its_room_closes_up() {
    let mut app = App::new();
    let second = app.rect("row-2")[1];
    let first = app.rect("row-1")[1];
    app.press("x");
    assert_eq!(drawer_of(&app, 1), Drawer::Spam);
    app.wait(0.2);
    let rising = app.rect("row-2")[1];
    assert!(
        rising < second && rising > first,
        "{first} {rising} {second}"
    );
    assert!(app.shows("envelope"));
    // Counted once it's in.
    app.wait(0.4);
    assert!(app.rt.accessibility_json().to_string().contains("Spam, 0"));
    app.wait(0.7);
    assert!(app.rt.accessibility_json().to_string().contains("Spam, 1"));
    assert!(!app.shows("envelope") && app.rt.state.flight.is_none());
    assert!((app.rect("row-2")[1] - first).abs() < 1.);
}

#[test]
fn undo_flies_it_back_to_its_row() {
    let mut app = App::new();
    let first = app.rect("row-1");
    app.press("a");
    app.wait(1.3);
    assert!(!app.shows("row-1"));
    app.press("cmd-z");
    assert_eq!(drawer_of(&app, 1), Drawer::SortThrough);
    app.wait(0.3);
    assert!(app.shows("envelope"));
    app.wait(0.8);
    assert!(app.rt.state.flight.is_none());
    let back = app.rect("row-1");
    assert!((back[1] - first[1]).abs() < 1. && (back[3] - first[3]).abs() < 1.);
}

#[test]
fn a_message_open_goes_on_to_the_next_sliding_up() {
    let mut app = App::new();
    app.press("enter");
    app.wait(0.1);
    let there = app.rect("message-sheet")[1];
    app.press("d");
    assert_eq!(app.rt.state.page, Page::Message(2));
    app.wait(0.05);
    assert!(app.rect("message-sheet")[1] > there + 100.);
    assert!(app.shows("envelope"));
    app.wait(1.3);
    assert!((app.rect("message-sheet")[1] - there).abs() < 1.);
}

#[test]
fn a_message_sent_flies_to_sent() {
    let mut app = App::writing();
    app.type_text("emma@example.com,");
    app.click("body");
    app.type_text("Hello");
    app.press("cmd-enter");
    app.wait(0.1);
    assert!(app.shows("envelope"));
    let flight = app.rt.state.flight.as_ref().unwrap();
    assert_eq!(flight.to, Drawer::Sent);
    // From the sheet it was written on.
    assert!(flight.from.get().unwrap()[2] > 700.);
    app.wait(1.2);
    assert!(app.rt.state.flight.is_none());
}

#[test]
fn with_reduce_motion_nothing_flies_nor_folds() {
    let mut app = App::new();
    app.rt.set_system_reduced_motion(true);
    app.wait(0.1);
    assert!(app.rt.state.still);
    app.press("m");
    assert_eq!(folded(&app, 1), 0.);
    app.press("a");
    assert!(app.rt.state.flight.is_none() && !app.shows("row-1"));
}

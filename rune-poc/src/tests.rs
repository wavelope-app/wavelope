//! The app driven as someone would, through Rune's headless runtime: keys, clicks and a clock,
//! with no window.

mod editor;
mod motion;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::compose::Compose;
use crate::{Page, State};

/// The app with no window: what's on it, and the time.
struct App {
    rt: Runtime<State>,
    now: f64,
}

impl App {
    fn new() -> App {
        App::with(|_| {})
    }

    fn with(set: impl FnOnce(&mut State)) -> App {
        let mut rt = crate::app().headless_runtime((980., 820.), Env::new(false, 2.));
        set(&mut rt.state);
        rt.use_clipboard(&rune::clipboard::memory());
        let mut app = App { rt, now: 0. };
        app.wait(0.1);
        app
    }

    /// Writing a new message, the cursor in To.
    fn writing() -> App {
        let mut app = App::new();
        app.press("w");
        app.wait(0.4);
        assert_eq!(app.rt.state.page, Page::Compose);
        app
    }

    /// Writing, the cursor in the text.
    fn in_text() -> App {
        let mut app = App::writing();
        app.click("body");
        app
    }

    /// A frame at a time.
    fn wait(&mut self, seconds: f64) {
        const STEP: f64 = 1. / 60.;
        let end = self.now + seconds;
        while self.now < end {
            self.now += STEP;
            self.rt.frame(STEP);
        }
    }

    /// Keys as they're written: `cmd-shift-x`, `down`, `a`.
    fn press(&mut self, chord: &str) {
        let mut mods = Mods::default();
        let mut parts: Vec<&str> = chord.split('-').collect();
        let last = parts.pop().unwrap();
        for part in parts {
            match part {
                "cmd" => mods.cmd = true,
                "shift" => mods.shift = true,
                "alt" => mods.alt = true,
                "ctrl" => mods.ctrl = true,
                other => panic!("{other}?"),
            }
        }
        let key = match last {
            "enter" => Key::Enter,
            "tab" => Key::Tab,
            "escape" => Key::Escape,
            "backspace" => Key::Backspace,
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            c if mods.cmd => Key::Command(c.chars().next().unwrap()),
            c => Key::Text(c.into()),
        };
        self.rt.key(KeyEvent { key, mods });
        self.wait(0.03);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let key = match c {
                '\n' => Key::Enter,
                c => Key::Text(c.to_string()),
            };
            self.rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            self.wait(0.017);
        }
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("no {key} to click"));
        self.click_at(x, y);
    }

    fn click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.wait(0.05);
    }

    fn compose(&self) -> &Compose {
        self.rt
            .state
            .compose
            .as_ref()
            .expect("a message being written")
    }

    fn body(&self) -> &str {
        &self.compose().body.text
    }

    /// Where `key` is in the window, as drawn.
    fn rect(&self, key: &str) -> [f32; 4] {
        let all = self.rt.elements();
        let found = { all.iter() }.find(|each| each.key.as_deref() == Some(key) && !each.exiting);
        found.unwrap_or_else(|| panic!("no {key}")).rect
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }
}

/// How long a key takes with the frame after it, in a message of so many lines, and a frame of a
/// flight: the figures in `doc/rune-vs-gpui.md`.
/// `cargo test --release --lib measure -- --ignored --nocapture`
#[test]
#[ignore = "prints times, checks nothing"]
fn measure() {
    let print = |what: &str, mut took: Vec<std::time::Duration>| {
        took.sort();
        let at = |part: usize| took[(took.len() - 1) * part / 100];
        println!(
            "{what}: p50 {:?} p95 {:?} max {:?}",
            at(50),
            at(95),
            at(100)
        );
    };
    for lines in [3, 100, 300] {
        let mut app = App::in_text();
        let text = "The plans for the house are ready, and Jana sees them on Friday.\n";
        app.rt.update(|s, _| {
            let compose = s.compose.as_mut().unwrap();
            compose.body.insert(&text.repeat(lines));
        });
        app.wait(1.5);
        let typed = "and then we go to the lake with some tea ".repeat(5);
        let took = typed.chars().map(|letter| {
            let started = std::time::Instant::now();
            app.rt.key(KeyEvent {
                key: Key::Text(letter.to_string()),
                mods: Mods::default(),
            });
            app.rt.frame(1. / 60.);
            started.elapsed()
        });
        print(&format!("{lines} lines"), took.collect());
    }
    let mut app = App::new();
    app.press("x");
    let took = (0..60).map(|_| {
        let started = std::time::Instant::now();
        app.rt.frame(1. / 60.);
        started.elapsed()
    });
    print("a flight", took.collect());
}

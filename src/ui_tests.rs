//! The UI tested off screen, on this Mac (`script/ui-test [--list] [scenario…]`): the app's own
//! main window, opened at -10000,-10000 through gpui's `VisualTestAppContext`, which draws with
//! the real Metal renderer and runs gpui's tasks and timers on a clock of its own. Keys go
//! straight to gpui's dispatch, as the window would hand them on; nothing is posted, so nothing
//! is lost. The window never takes the keyboard, macOS lists the process as a background one (no
//! Dock icon), and what the app would do past itself (the pasteboard, the browser, Finder, the
//! keyboard's input source, the network) it doesn't (`crate::off_screen`).
//!
//! A test is scenarios (`SCENARIOS`), as the VM's is (`script/e2e/run`): each in a process of its
//! own, on a new database with the sample mail (and the preview's threads, for `preview`),
//! stopping at its first failed check; several at once. The checks read the same log lines as the
//! VM's (`crate::debug_log`), the database and the clipboard; each scenario's output is in
//! `target/ui-tests/<scenario>/` (its log, `app.log`, its database and pictures). What needs
//! macOS's own path for input (the text system, keyboard layouts, the input sources), real
//! windows or real time stays in the VM.

mod account;
mod archive;
mod attachments;
mod block;
mod blocked_recipients;
mod close_window;
mod compose;
mod contact_moves;
mod contacts;
mod copies;
mod delete;
mod diacritics;
mod dock;
mod drafts;
mod drawers;
mod edit_contact;
mod empty;
mod empty_spam;
mod find;
mod first_launch;
mod forged;
mod forward;
mod history;
mod hover_card;
mod image_menu;
mod later;
mod link_editor;
mod link_menu;
mod lists;
mod long_picture;
mod marks;
mod me;
mod memo;
mod menu;
mod merge;
mod new_sender;
mod news;
mod pills;
mod preview;
mod recipients;
mod reply;
mod search;
mod spam;
mod subject;
mod thread;
mod trash;
mod vacuum;
mod wheel;
mod writing;

use std::{
    collections::BTreeMap,
    io::Read as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use gpui::{
    Action, AnyWindowHandle, Bounds, ExternalPaths, FileDropEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, NavigationDirection, ScrollDelta, ScrollEvent, ScrollSource,
    TouchPhase, VisualTestAppContext, WindowBounds, point, px, size,
};

use crate::store::StoreContext as _;
use crate::{keys, sample, store::Store, theme, window_state};

/// A scenario: its checks, in order, stopping at the first that fails.
type Scenario = fn(&mut Ui) -> Checked;

/// Every scenario, in the order they're listed.
const SCENARIOS: &[(&str, Scenario)] = &[
    ("lists", lists::run),
    ("first-launch", first_launch::run),
    ("empty", empty::run),
    ("account", account::run),
    ("wheel", wheel::run),
    ("new-sender", new_sender::run),
    ("dock", dock::run),
    ("close-window", close_window::run),
    ("forward", forward::run),
    ("attachments", attachments::run),
    ("image-menu", image_menu::run),
    ("long-picture", long_picture::run),
    ("subject", subject::run),
    ("link-menu", link_menu::run),
    ("link-editor", link_editor::run),
    ("drawers", drawers::run),
    ("spam", spam::run),
    ("empty-spam", empty_spam::run),
    ("forged", forged::run),
    ("thread", thread::run),
    ("find", find::run),
    ("history", history::run),
    ("memo", memo::run),
    ("blocked-recipients", blocked_recipients::run),
    ("later", later::run),
    ("compose", compose::run),
    ("drafts", drafts::run),
    ("writing", writing::run),
    ("recipients", recipients::run),
    ("pills", pills::run),
    ("copies", copies::run),
    ("diacritics", diacritics::run),
    ("reply", reply::run),
    ("search", search::run),
    ("block", block::run),
    ("menu", menu::run),
    ("edit-contact", edit_contact::run),
    ("me", me::run),
    ("hover-card", hover_card::run),
    ("delete", delete::run),
    ("news", news::run),
    ("archive", archive::run),
    ("marks", marks::run),
    ("trash", trash::run),
    ("contacts", contacts::run),
    ("contact-moves", contact_moves::run),
    ("merge", merge::run),
    ("preview", preview::run),
    ("vacuum", vacuum::run),
    ("vacuum-quit", vacuum::quit),
];

/// What a scenario's database starts with.
#[derive(Clone, Copy, PartialEq)]
enum With {
    /// The sample mail and its signatures, as a database named with `--db` has.
    Sample,
    /// The preview's threads too (`sample::scenarios`), at the top of Sort through.
    Preview,
    /// Nothing: my own, as the app opens it with no arguments (`Args::mine`).
    Nothing,
    /// The sample, in a database a lot of which is free (`vacuum::free_space`): it's vacuumed as
    /// the app starts (`vacuuming.rs`), held on its screen till the scenario lets it go.
    Vacuum,
}

impl With {
    fn scenario(name: &str) -> Self {
        match name {
            "preview" => Self::Preview,
            "first-launch" | "empty" => Self::Nothing,
            "vacuum" | "vacuum-quit" => Self::Vacuum,
            _ => Self::Sample,
        }
    }
}

/// The messages, each with the mailbox it's in (its thread's, mine in Sent or Drafts or the Trash
/// with it: `store/rows.rs`'s `MAILBOX_OF`) and its thread's place, as the VM's `$MAIL` has them:
/// `select … from {MAIL}`.
pub const MAIL: &str =
    "(select e.*, case when e.role = 'received' then coalesce(t.mailbox, 'inbox')
    when t.mailbox is 'trash' then 'trash' when e.role = 'sent' then 'sent' else 'drafts' end
    as mailbox, t.mailbox as thread_mailbox, t.trashed_at
  from emails e join threads t on t.id = e.thread_id)";

/// A frame, as the window draws them while something moves.
const FRAME: Duration = Duration::from_millis(16);

/// How many scenarios run at once.
const AT_ONCE: usize = 6;
/// The longest a scenario may take before it's stopped.
const TIMEOUT: Duration = Duration::from_secs(60);

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The token the tests' server takes (`check_account`): it may do everything.
pub const GOOD_TOKEN: &str = "fmu1-good-token";
/// Tokens it takes that may do less: one made without Email submission, one read-only, and one
/// without Email (it has no account for mail, and is refused).
pub const UNSENDING_TOKEN: &str = "fmu1-no-submission";
pub const READ_ONLY_TOKEN: &str = "fmu1-read-only";
pub const NO_MAIL_TOKEN: &str = "fmu1-no-mail";

/// The tests' JMAP server, off screen, where nothing reaches the network (`account::check`): any
/// server it would sign in to, as me@example.com, with `GOOD_TOKEN` or one that may do less.
pub fn check_account(server: &str, token: &str) -> anyhow::Result<crate::jmap::Access> {
    crate::jmap::validate_server(server)?;
    let (can_send, read_only) = match token {
        GOOD_TOKEN => (true, false),
        UNSENDING_TOKEN => (false, false),
        READ_ONLY_TOKEN => (false, true),
        NO_MAIL_TOKEN => return Err(crate::jmap::NoMail.into()),
        _ => return Err(crate::jmap::Unauthorized.into()),
    };
    Ok(crate::jmap::Access {
        username: "me@example.com".to_string(),
        can_send,
        read_only,
        can_contacts: token == GOOD_TOKEN,
    })
}

/// Keeps a line of the app's log (`crate::debug_log`) for the checks.
pub fn log(message: std::fmt::Arguments) {
    LOG.lock().unwrap().push(message.to_string());
}

/// `waterway --ui-tests [--list] [scenario…]`: runs the scenarios named (every one, with none),
/// each in a process of its own (`--scenario NAME DIR`), and gives the exit code.
#[allow(clippy::disallowed_methods)] // How long the run took, on the real clock.
pub fn run(args: Vec<String>) -> i32 {
    match args.first().map(String::as_str) {
        Some("--scenario") if args.len() == 3 => return scenario(&args[1], Path::new(&args[2])),
        Some("--list") => {
            for (name, _) in SCENARIOS {
                println!("{name}");
            }
            return 0;
        }
        _ => {}
    }
    let mut names: Vec<&str> = if args.is_empty() {
        SCENARIOS.iter().map(|(name, _)| *name).collect()
    } else {
        args.iter().map(String::as_str).collect()
    };
    // Each once: two of one would share its folder, and its database.
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(*name));
    if let Some(unknown) = names.iter().find(|name| find(name).is_none()) {
        eprintln!("no scenario {unknown} (--list names them)");
        return 2;
    }
    let out = Path::new("target/ui-tests");
    std::fs::remove_dir_all(out).ok();
    std::fs::create_dir_all(out).expect("make target/ui-tests");

    let started = Instant::now();
    let queue = Mutex::new(names.iter().copied().enumerate().collect::<Vec<_>>());
    let (done, results) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(names.len()) {
            let (queue, done) = (&queue, done.clone());
            scope.spawn(move || {
                while let Some((index, name)) = {
                    let mut queue = queue.lock().unwrap();
                    (!queue.is_empty()).then(|| queue.remove(0))
                } {
                    done.send((index, run_one(name, &out.join(name)))).ok();
                }
            });
        }
        drop(done);
        // Each scenario's output once it's there, in the order they're listed.
        let mut finished = BTreeMap::new();
        let mut outcomes = Vec::new();
        for (index, outcome) in results {
            finished.insert(index, outcome);
            while let Some(outcome) = finished.remove(&outcomes.len()) {
                println!("━━ {}", names[outcomes.len()]);
                print!("{}", outcome.output);
                outcomes.push((names[outcomes.len()], outcome));
            }
        }
        summary(&outcomes, started.elapsed())
    })
}

/// What a scenario's process gave: its output, and how it ended.
struct Outcome {
    output: String,
    passed: usize,
    failed: Option<String>,
}

/// Runs scenario `name` in a process of its own, its output in `dir`.
#[allow(clippy::disallowed_methods)] // Its time out, on the real clock.
fn run_one(name: &str, dir: &Path) -> Outcome {
    let failed = |what: String| Outcome {
        output: format!("  ✗ {what}\n"),
        passed: 0,
        failed: Some(what),
    };
    std::fs::create_dir_all(dir).expect("make the scenario's folder");
    let log = std::fs::File::create(dir.join("app.log")).expect("make app.log");
    let child = Command::new(std::env::current_exe().expect("this program's path"))
        .args(["--ui-tests", "--scenario", name])
        .arg(dir)
        .env("WATERWAY_DEBUG", "1")
        .stdout(Stdio::piped())
        .stderr(log)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => return failed(format!("didn't start: {error}")),
    };
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut output = String::new();
        stdout.read_to_string(&mut output).ok();
        output
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok().flatten() {
            break Some(status);
        }
        if started.elapsed() > TIMEOUT {
            child.kill().ok();
            child.wait().ok();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut output = reader.join().unwrap_or_default();
    let passed = output
        .lines()
        .filter(|line| line.starts_with("  ✓"))
        .count();
    let mut failure = output
        .lines()
        .find_map(|line| line.strip_prefix("  ✗ "))
        .map(str::to_string);
    if failure.is_none() {
        let ended = match status {
            None => Some(format!("stopped after {} s", TIMEOUT.as_secs())),
            Some(status) if !status.success() => Some(format!("crashed ({status})")),
            Some(_) => None,
        };
        if let Some(ended) = ended {
            output.push_str(&format!("  ✗ {ended}\n"));
            // A panic's message is in the app's log, among its lines.
            let log = std::fs::read_to_string(dir.join("app.log")).unwrap_or_default();
            let lines: Vec<_> = log
                .lines()
                .filter(|l| !l.starts_with("[waterway]"))
                .collect();
            for line in &lines[lines.len().saturating_sub(6)..] {
                output.push_str(&format!("    | {line}\n"));
            }
            failure = Some(ended);
        }
    }
    Outcome {
        output,
        passed,
        failed: failure,
    }
}

/// The run's totals, as the VM's end: each scenario's checks passed and its failure.
fn summary(outcomes: &[(&str, Outcome)], took: Duration) -> i32 {
    let width = outcomes
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or(0);
    for (name, outcome) in outcomes {
        let failed = outcome
            .failed
            .as_ref()
            .map(|what| format!(", then ✗ {what}"))
            .unwrap_or_default();
        println!("  {name:width$}  {:3} passed{failed}", outcome.passed);
    }
    let passed: usize = outcomes.iter().map(|(_, outcome)| outcome.passed).sum();
    let failed = outcomes.iter().filter(|(_, o)| o.failed.is_some()).count();
    println!(
        "{passed} passed, {failed} failed, in {:.1} s (target/ui-tests/)",
        took.as_secs_f32()
    );
    i32::from(failed > 0)
}

fn find(name: &str) -> Option<Scenario> {
    SCENARIOS
        .iter()
        .find(|(scenario, _)| *scenario == name)
        .map(|(_, run)| *run)
}

/// This process runs scenario `name`, in `dir`: 0 if every check passed.
fn scenario(name: &str, dir: &Path) -> i32 {
    waterway_core::go_off_screen(log);
    // The app's lines reach the checks through the logger, and the scenario's log is its own.
    crate::app_log::start(&dir.join("Waterway.log"));
    let run = find(name).expect("a scenario");
    let mut ui = Ui::start(dir, With::scenario(name));
    match run(&mut ui) {
        Ok(()) => 0,
        Err(Failed) => 1,
    }
}

/// A check failed: the scenario stops (what failed, and where, is in its output already).
pub struct Failed;

/// What a check gives: `?` stops the scenario at the first that fails.
pub type Checked = Result<(), Failed>;

/// The app, off screen, as a scenario drives and checks it.
pub struct Ui {
    cx: VisualTestAppContext,
    window: AnyWindowHandle,
    dir: PathBuf,
    db: PathBuf,
    /// Where the log was at `log_mark`.
    mark: usize,
    /// The vacuum's go-ahead, while it's held (`vacuuming::hold`).
    vacuum: Option<mpsc::Sender<()>>,
}

impl Ui {
    /// The app on a new database with what the scenario starts `with`, its main window open on
    /// the inbox.
    fn start(dir: &Path, with: With) -> Self {
        let db = dir.join("mail.sqlite");
        let store = if with == With::Nothing {
            let mine = crate::Args::mine(db.clone());
            mine.open().expect("open a database of my own")
        } else {
            let store = Store::open(&db).expect("open the database");
            sample::seed_signatures(&store).expect("add the signatures");
            sample::seed(&store).expect("add the sample mail");
            if with == With::Preview {
                sample::scenarios::add(&store, chrono::Utc::now())
                    .expect("add the preview's threads");
            }
            store.set_setting("initialized", "1").unwrap();
            store
        };
        // Light, whatever the Mac's appearance (Auto turns it dark at sunset): the checks of
        // colors are of the light theme, and the menu's own scenario switches to dark.
        store.set_setting("theme", "light").unwrap();
        let (due, vacuum) = if with == With::Vacuum {
            vacuum::free_space(&db);
            let due = crate::recovery::vacuum_due(&store).expect("see whether to vacuum");
            assert!(due.is_some(), "a vacuum isn't due");
            (due, Some(crate::vacuuming::hold()))
        } else {
            (None, None)
        };

        let mut cx = VisualTestAppContext::with_asset_source(
            gpui_platform::current_platform(false),
            std::sync::Arc::new(theme::Assets),
        );
        cx.update(|cx| {
            crate::init(store, cx);
            keys::log_keystrokes(cx);
        });
        let (width, height) = window_state::DEFAULT_SIZE;
        let bounds = WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        });
        let options = crate::main_window_options(None, bounds);
        let window = cx.update(|cx| crate::launch(due, options, cx));
        let mut ui = Self {
            cx,
            window,
            dir: dir.to_path_buf(),
            db,
            mark: 0,
            vacuum,
        };
        ui.settle();
        let threads = match with {
            With::Sample => 10,
            With::Preview => 10 + sample::scenarios::THREADS,
            With::Nothing => 0,
            // Its list loads once it's vacuumed.
            With::Vacuum => return ui,
        };
        assert!(
            ui.log_has(&format!("loaded {threads} emails in inbox")),
            "the inbox didn't load its {threads} threads"
        );
        ui
    }

    /// Runs what's waiting, and draws the window, as its next frames would.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.frame();
        }
        self.cx.run_until_parked();
    }

    /// A frame, as the display's would be: what was asked of it first (`Window::on_next_frame`:
    /// the wheel's steps, `wheel.rs`), then the window drawn.
    /// With the main window closed (⌘W), nothing is drawn; opened again, the new one is.
    /// Before that, the window showing the vacuum (`vacuuming.rs`).
    fn frame(&mut self) {
        let main = self.cx.update(|cx| {
            let main = crate::root::main_window_open(cx).map(AnyWindowHandle::from);
            main.or_else(|| crate::vacuuming::window(cx))
        });
        let Some(main) = main else {
            return;
        };
        self.window = main;
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx)
            })
            .expect("draw the window");
    }

    /// Lets `duration` pass on gpui's clock, a frame drawn every `FRAME` as the window would, at
    /// once: its timers (the countdown that marks a message read, a draft saved) and the app's
    /// animations (`crate::now`) go by it. Before a check of something moving or a picture of
    /// it, as the VM's scenarios sleep.
    pub fn wait(&mut self, duration: Duration) {
        for _ in 0..duration.as_millis().div_ceil(FRAME.as_millis()) {
            self.cx.advance_clock(FRAME);
            self.cx.run_until_parked();
            self.frame();
        }
        self.settle();
    }

    /// Lets `duration` pass on gpui's clock alone (its timers: the countdown that marks a message
    /// read), at once, then draws the window.
    pub fn advance(&mut self, duration: Duration) {
        self.cx.advance_clock(duration);
        self.settle();
    }

    /// Prints the step that the checks after it are part of.
    pub fn step(&mut self, what: &str) {
        println!("▸ {what}");
    }

    /// A check: `ok`, or the scenario stops (a picture of the window, `failed.png`, and the end
    /// of the log say where it was).
    pub fn check(&mut self, what: &str, ok: bool) -> Checked {
        if ok {
            println!("  ✓ {what}");
            return Ok(());
        }
        println!("  ✗ {what}");
        let log = LOG.lock().unwrap().clone();
        let lines: Vec<_> = log.iter().filter(|line| !is_position(line)).collect();
        for line in &lines[lines.len().saturating_sub(12)..] {
            println!("    | {line}");
        }
        self.shot("failed");
        Err(Failed)
    }

    /// A check that `got` is `want`, saying what it was when it isn't.
    pub fn equals<T: PartialEq + std::fmt::Debug>(
        &mut self,
        what: &str,
        got: T,
        want: T,
    ) -> Checked {
        if got != want {
            println!("    got {got:?}, not {want:?}");
        }
        self.check(what, got == want)
    }

    /// Presses keys, as gpui writes them (`j`, `shift-g`, `cmd-5`, `alt-shift-tab`), one after
    /// another (separated by spaces), the window drawn after each.
    pub fn key(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            self.cx.simulate_keystrokes(self.window, key);
            self.settle();
        }
    }

    /// Presses `key` and draws `frames` frames with nothing in the background done meanwhile, as
    /// over a slow network: an image it shows is still loading in them. Then lets it be done.
    pub fn key_before_loading(&mut self, key: &'static str, frames: u32) {
        let key = gpui::Keystroke::parse(key).expect("a key");
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_keystroke(key, cx)
            })
            .expect("press a key");
        for _ in 0..frames {
            self.frame();
        }
        self.settle();
    }

    /// Presses `keys`, then checks that the log says `line` since.
    pub fn key_logs(&mut self, keys: &str, what: &str, line: &str) -> Checked {
        self.log_mark();
        self.key(keys);
        let logged = self.log_since(line);
        self.check(what, logged)
    }

    /// Presses `keys`, which asks first (`asked about ASKED`), then Return: checked that it asks,
    /// and that `what` is done then (`line` logged).
    pub fn key_asked(&mut self, keys: &str, asked: &str, what: &str, line: &str) -> Checked {
        let question = format!("asked about {asked}");
        self.key_logs(keys, &format!("{keys} asks first"), &question)?;
        self.key_logs("enter", &format!("Return: {what}"), line)
    }

    /// Picks a menu bar item, or presses a key that only it has (⌘Z with no binding to take it),
    /// as macOS does: only if it's enabled, which gpui answers by whether anything on the
    /// keyboard's path takes its action (`App::is_action_available`, for the active window: the
    /// main one here), then dispatched there. Whether it was enabled.
    pub fn menu(&mut self, action: &dyn Action) -> bool {
        let enabled = self.enabled(action);
        if enabled {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.dispatch_action(action.boxed_clone(), cx)
                })
                .expect("the main window");
            self.settle();
        }
        enabled
    }

    /// Picks a menu bar item, or presses its key, with no window open: the app's own (`App`'s)
    /// actions take it, if it's enabled, as for `menu`. Whether it was.
    pub fn menu_with_no_window(&mut self, action: &dyn Action) -> bool {
        let enabled = self.cx.update(|cx| cx.is_action_available(action));
        if enabled {
            // In an update of the app's, as the menu bar's dispatch is, for what the action
            // leaves to do (`App::defer`) to be done as it ends: the test context's own `update`
            // isn't one, and with no window, no frame drawn ends one.
            self.cx.update(|cx| {
                crate::mail::mail(cx).update(cx, |_, cx| cx.dispatch_action(action));
            });
            self.settle();
        }
        enabled
    }

    /// The Dock's icon clicked with no window on screen (`App::on_reopen`, which gpui's test
    /// platform never calls): what the app does then.
    pub fn click_in_dock(&mut self) {
        self.cx.update(crate::root::show_main_window);
        self.settle();
    }

    /// Starts what deletes the Trash's and Spam's old mail for good, as the app does on its own
    /// database (`crate::started`), which the tests leave out: once now, then every hour.
    pub fn purge_hourly(&mut self) {
        self.cx.update(crate::mail::purge_hourly);
        self.settle();
    }

    /// Whether a menu bar item is enabled, as `menu` asks.
    pub fn enabled(&mut self, action: &dyn Action) -> bool {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.is_action_available(action, cx)
            })
            .expect("the main window")
    }

    /// Clicks at `x`,`y` in the window (points from its top left, as the log has them).
    pub fn click(&mut self, at: (i32, i32)) {
        self.click_holding(at, Modifiers::default());
    }

    /// Clicks there with ⇧ down.
    pub fn shift_click(&mut self, at: (i32, i32)) {
        self.click_holding(at, Modifiers::shift());
    }

    fn click_holding(&mut self, (x, y): (i32, i32), modifiers: Modifiers) {
        let position = point(px(x as f32), px(y as f32));
        self.cx
            .simulate_mouse_move(self.window, position, None, modifiers);
        self.cx.simulate_click(self.window, position, modifiers);
        self.settle();
    }

    /// Right-clicks at `x`,`y` (a control-click is one too: gpui makes it so).
    pub fn right_click(&mut self, (x, y): (i32, i32)) {
        let position = point(px(x as f32), px(y as f32));
        let modifiers = Modifiers::default();
        self.cx
            .simulate_mouse_move(self.window, position, None, modifiers);
        self.cx
            .simulate_mouse_down(self.window, position, MouseButton::Right, modifiers);
        self.cx
            .simulate_mouse_up(self.window, position, MouseButton::Right, modifiers);
        self.settle();
    }

    /// Double-clicks at `x`,`y`, as a file is opened in Finder: the second click's count is 2.
    pub fn double_click(&mut self, (x, y): (i32, i32)) {
        let position = point(px(x as f32), px(y as f32));
        let modifiers = Modifiers::default();
        self.cx
            .simulate_mouse_move(self.window, position, None, modifiers);
        for click_count in 1..=2 {
            let button = MouseButton::Left;
            self.cx.simulate_event(
                self.window,
                MouseDownEvent {
                    position,
                    modifiers,
                    button,
                    click_count,
                    first_mouse: false,
                },
            );
            self.cx.simulate_event(
                self.window,
                MouseUpEvent {
                    position,
                    modifiers,
                    button,
                    click_count,
                },
            );
        }
        self.settle();
    }

    /// The mouse's back button (`forward`: its forward button), pressed and let go over the
    /// middle of the page, as a mouse's buttons 4 and 5 come (gpui's `MouseButton::Navigate`).
    /// The mouse isn't moved there: it would pick the row under it.
    pub fn side_button(&mut self, forward: bool) {
        let direction = match forward {
            true => NavigationDirection::Forward,
            false => NavigationDirection::Back,
        };
        let button = MouseButton::Navigate(direction);
        let middle = point(px(self.width() as f32 / 2.), px(self.height() as f32 / 2.));
        let modifiers = Modifiers::default();
        self.cx
            .simulate_mouse_down(self.window, middle, button, modifiers);
        self.cx
            .simulate_mouse_up(self.window, middle, button, modifiers);
        self.settle();
    }

    /// Drags with the mouse from `from` to `to`, its button down all the way, in a few moves.
    pub fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        self.hold_and_drag(from, to);
        self.release(to);
    }

    /// Presses the mouse's button at `from` and drags to `to` in a few moves, holding it there
    /// (`release` lets it go).
    pub fn hold_and_drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        let at = |(x, y): (i32, i32)| point(px(x as f32), px(y as f32));
        let modifiers = Modifiers::default();
        self.cx
            .simulate_mouse_move(self.window, at(from), None, modifiers);
        self.cx
            .simulate_mouse_down(self.window, at(from), MouseButton::Left, modifiers);
        self.settle();
        for step in 1..=4 {
            let x = from.0 + (to.0 - from.0) * step / 4;
            let y = from.1 + (to.1 - from.1) * step / 4;
            self.cx.simulate_mouse_move(
                self.window,
                at((x, y)),
                Some(MouseButton::Left),
                modifiers,
            );
            self.settle();
        }
    }

    /// Lets the mouse's button go at `at`, after `hold_and_drag`.
    pub fn release(&mut self, (x, y): (i32, i32)) {
        let at = point(px(x as f32), px(y as f32));
        self.cx
            .simulate_mouse_up(self.window, at, MouseButton::Left, Modifiers::default());
        self.settle();
    }

    /// A file of the scenario's own, in its folder (`target/ui-tests/<scenario>/`).
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Drops the file at `path` at `x`,`y` in the window, as from the Finder: the mouse over the
    /// window first (gpui hovers nothing after a keystroke until the mouse moves, and a drag's
    /// events aren't moves), then dragged in, over it, let go.
    pub fn drop_file(&mut self, (x, y): (i32, i32), path: &Path) {
        let position = point(px(x as f32), px(y as f32));
        self.cx
            .simulate_mouse_move(self.window, position, None, Modifiers::default());
        let paths = ExternalPaths(vec![path.to_path_buf()].into());
        self.cx
            .simulate_event(self.window, FileDropEvent::Entered { position, paths });
        self.settle();
        self.cx
            .simulate_event(self.window, FileDropEvent::Pending { position });
        self.settle();
        self.cx
            .simulate_event(self.window, FileDropEvent::Submit { position });
        self.settle();
    }

    /// Loads the spelling dictionaries, as the app does as it starts (only the scenarios that
    /// write need them).
    #[allow(clippy::disallowed_methods)] // They load in a thread of their own, on the real clock.
    pub fn load_spelling(&mut self) {
        let started = Instant::now();
        self.cx
            .update(crate::spelling::Spelling::load_in_background);
        while !self
            .cx
            .update(|cx| cx.has_global::<crate::spelling::Spelling>())
        {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "spelling never loaded"
            );
            std::thread::sleep(FRAME);
            self.settle();
        }
    }

    /// Types `text` into what has the keyboard: each character a keystroke that no binding takes,
    /// given to the window's input handler (macOS's text system, and the keyboard's layout, are
    /// the VM's).
    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.settle();
    }

    /// How many windows the app has open.
    pub fn windows(&mut self) -> usize {
        self.cx.update(|cx| cx.windows().len())
    }

    /// Moves the mouse to `x`,`y` in the window.
    pub fn mouse_to(&mut self, (x, y): (i32, i32)) {
        let position = point(px(x as f32), px(y as f32));
        self.cx
            .simulate_mouse_move(self.window, position, None, Modifiers::default());
        self.settle();
    }

    /// Scrolls with the mouse at `x`,`y`: `times` scroll-wheel events of `pixels` each (less than
    /// 0: down the page), `ms` apart, frames drawn between them (as the VM's `scroll`).
    pub fn scroll(&mut self, (x, y): (i32, i32), pixels: i32, times: u32, ms: u64) {
        for _ in 0..times {
            let event = ScrollEvent {
                position: point(px(x as f32), px(y as f32)),
                delta: ScrollDelta::Pixels(point(px(0.), px(pixels as f32))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: ScrollSource::Pointer,
            };
            self.cx.simulate_event(self.window, event);
            self.wait(Duration::from_millis(ms));
        }
    }

    /// Turns the mouse's wheel a notch with the mouse at `x`,`y`: `lines` (less than 0: down the
    /// page), as macOS hands on a wheel's notch, not a trackpad's pixels. Nothing drawn yet.
    pub fn wheel(&mut self, (x, y): (i32, i32), lines: f32) {
        let event = ScrollEvent {
            position: point(px(x as f32), px(y as f32)),
            delta: ScrollDelta::Lines(point(0., lines)),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        };
        self.cx.simulate_event(self.window, event);
    }

    /// Turns macOS's Reduce Motion on or off, as the app sees it.
    pub fn reduce_motion(&mut self, on: bool) {
        self.cx.update(|cx| cx.set_reduce_motion(on));
    }

    /// The window's height, in points.
    pub fn height(&mut self) -> i32 {
        let height = self
            .cx
            .update_window(self.window, |_, window, _| window.viewport_size().height)
            .expect("the window's size");
        f32::from(height) as i32
    }

    /// The log's lines since `log_mark`.
    pub fn lines_since(&self) -> Vec<String> {
        LOG.lock().unwrap()[self.mark..].to_vec()
    }

    /// Where `what` was drawn since `log_mark`, frame by frame.
    pub fn positions_since(&self, what: &str) -> Vec<(i32, i32)> {
        let prefix = format!("{what} at ");
        let lines = self.lines_since();
        lines
            .iter()
            .filter_map(|line| {
                let (x, y) = line.strip_prefix(&prefix)?.split_once(',')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            })
            .collect()
    }

    /// Where `what` was drawn last since `log_mark`.
    pub fn at_since(&self, what: &str) -> Option<(i32, i32)> {
        self.positions_since(what).last().copied()
    }

    /// How far apart, up or down, `other` was from `lead` since `log_mark`, frame by frame, `lead`
    /// drawn first in each: what gathers into what's flying, or splits from it.
    pub fn apart(&self, lead: &str, other: &str) -> Vec<i32> {
        let y_of = |line: &str, what: &str| -> Option<i32> {
            let at = line.strip_prefix(what)?.strip_prefix(" at ")?;
            at.split_once(',')?.1.parse().ok()
        };
        let mut leads = None;
        let mut apart = Vec::new();
        for line in self.lines_since() {
            leads = y_of(&line, lead).or(leads);
            apart.extend(
                leads
                    .zip(y_of(&line, other))
                    .map(|(a, b): (i32, i32)| (a - b).abs()),
            );
        }
        apart
    }

    /// Whether, since `log_mark`, `what` was drawn in two frames or more well away (40 points)
    /// from where it ended up, up or down: on its way there, not there at once (as the VM's
    /// `moved_smoothly`).
    pub fn moved_smoothly(&self, what: &str) -> bool {
        let ys: Vec<i32> = self.positions_since(what).iter().map(|&(_, y)| y).collect();
        let Some(&end) = ys.last() else {
            return false;
        };
        ys.iter().filter(|&&y| (y - end).abs() > 40).count() >= 2
    }

    /// Whether, since `log_mark`, `what` was drawn in three places or more: it moved there, frame
    /// by frame (as the VM's `on_its_way`).
    pub fn on_its_way(&self, what: &str) -> bool {
        let mut places = self.positions_since(what);
        places.sort_unstable();
        places.dedup();
        places.len() >= 3
    }

    /// Whether, since `log_mark`, `what` was drawn in two frames or more well below (40 points)
    /// where it ended up: it rose into place, not there at once (as the VM's `glided` and
    /// `rose_into_place`).
    pub fn rose(&self, what: &str) -> bool {
        let ys: Vec<i32> = self.positions_since(what).iter().map(|&(_, y)| y).collect();
        let Some(&end) = ys.last() else {
            return false;
        };
        let rose = ys.iter().filter(|&&y| y > end + 40).count() >= 2;
        if !rose {
            println!("    drawn at {ys:?}");
        }
        rose
    }

    /// Whether, since `log_mark`, `what` was drawn last at least 20 points from where it was drawn
    /// first, up or down, and in five places or more between them: frame by frame, not there at
    /// once (as the VM's `glided_away`; a glide's shortest, 200 ms over 33 points, is 12 frames,
    /// 8 places between its ends).
    pub fn glided_away(&self, what: &str) -> bool {
        let ys: Vec<i32> = self.positions_since(what).iter().map(|&(_, y)| y).collect();
        let (Some(&first), Some(&last)) = (ys.first(), ys.last()) else {
            return false;
        };
        let (low, high) = (first.min(last), first.max(last));
        let mut between: Vec<i32> = ys.into_iter().filter(|&y| low < y && y < high).collect();
        between.sort_unstable();
        between.dedup();
        let glided = high - low >= 20 && between.len() >= 5;
        if !glided {
            println!("    drawn at {first}, {between:?} between, and {last}");
        }
        glided
    }

    /// Where the sheet of message `id` in a thread was drawn last (the top margin of its sheet),
    /// y in the window, less than 0 above it.
    pub fn sheet_at(&self, id: i64) -> Option<i32> {
        self.at(&format!("email {id} in its thread"))
            .map(|(_, y)| y)
    }

    /// Whether messages `a` and `b` are in one thread.
    pub fn same_thread(&self, a: i64, b: i64) -> bool {
        let threads = self.sql(&format!(
            "select count(distinct thread_id) from emails where id in ({a}, {b})"
        ));
        threads == "1"
    }

    /// The drawer message `id`'s thread is in, as its page has it (`none`: News, or a thread of
    /// only mine).
    pub fn drawer_of(&self, id: i64) -> String {
        self.sql(&format!(
            "select coalesce((select thread_mailbox from {MAIL} where id = {id}
               and thread_mailbox in ('archive', 'inbox', 'later', 'junk', 'blocked', 'trash')),
               'none')"
        ))
    }

    /// Whether message `id` is read (`1`) or not (`0`), as the database has it.
    pub fn seen_of(&self, id: i64) -> String {
        self.sql(&format!("select seen from emails where id = {id}"))
    }

    /// Where `what` was drawn last, as the log says (`… at X,Y`: `layout::log_position`).
    pub fn at(&self, what: &str) -> Option<(i32, i32)> {
        let prefix = format!("{what} at ");
        let log = LOG.lock().unwrap();
        let at = log
            .iter()
            .rev()
            .find_map(|line| line.strip_prefix(&prefix))?;
        let (x, y) = at.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    }

    /// Where `what` was drawn first, as the log says: a list's name, where it is at the list's
    /// top.
    pub fn first_at(&self, what: &str) -> Option<(i32, i32)> {
        let prefix = format!("{what} at ");
        let log = LOG.lock().unwrap();
        let at = log.iter().find_map(|line| line.strip_prefix(&prefix))?;
        let (x, y) = at.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    }

    /// The window's width, in points.
    pub fn width(&mut self) -> i32 {
        let width = self
            .cx
            .update_window(self.window, |_, window, _| window.viewport_size().width)
            .expect("the window's size");
        f32::from(width) as i32
    }

    /// Whether `what` was drawn in the middle of the window, under `over` (as the VM's
    /// `centered_under`): saying where they were when it wasn't.
    pub fn centered_under(&mut self, what: &str, over: &str) -> bool {
        let middle = self.width() / 2;
        let (thing, above) = (self.at(what), self.at(over));
        let centered = matches!((thing, above), (Some((x, y)), Some((_, over_y)))
            if (x - middle).abs() <= 1 && y > over_y);
        if !centered {
            println!("    {what} at {thing:?}, {over} at {above:?}");
        }
        centered
    }

    /// The drawer pulled out last, as the log says (`drawer MAILBOX pulled out`), or `none`.
    pub fn pulled_out(&self) -> String {
        let log = LOG.lock().unwrap();
        let last = log.iter().rev().find_map(|line| {
            if line == "no drawer pulled out" {
                return Some("none");
            }
            line.strip_prefix("drawer ")?.strip_suffix(" pulled out")
        });
        last.unwrap_or_default().to_string()
    }

    /// Whether `what` was drawn above the text of message `id` (as the VM's `above`).
    pub fn above(&self, what: &str, id: i64) -> bool {
        let (at, text) = (self.at(what), self.at(&format!("text of email {id}")));
        let above = matches!((at, text), (Some((_, y)), Some((_, text_y))) if y < text_y);
        if !above {
            println!("    {what} at {at:?}, text at {text:?}");
        }
        above
    }

    /// Whether message `id`'s date was drawn in the margin on the left of its sheet, by its top
    /// (as the VM's `in_left_margin`).
    pub fn in_left_margin(&self, id: i64) -> bool {
        let date = self.at(&format!("date of email {id}"));
        let text = self.at(&format!("text of email {id}"));
        let beside = matches!((date, text), (Some((x, y)), Some((text_x, text_y)))
            if x < text_x - 60 && y < text_y + 200);
        if !beside {
            println!("    date at {date:?}, text at {text:?}");
        }
        beside
    }

    /// Whether message `id`'s countdown was drawn on its sheet's bottom edge, centred: its middle
    /// on the edge, below its text and well to the right of its start (its sheet's middle).
    pub fn on_bottom_edge(&self, id: i64) -> bool {
        let countdown = self.at(&format!("countdown of email {id}"));
        let text = self.at(&format!("text of email {id}"));
        let corner = self.at(&format!("bottom left corner of email {id}"));
        let edge = matches!((countdown, text, corner),
            (Some((x, y)), Some((text_x, text_y)), Some((_, bottom)))
            if y > text_y && (y - bottom).abs() <= 1 && x > text_x + 200);
        if !edge {
            println!("    countdown at {countdown:?}, text at {text:?}, corner at {corner:?}");
        }
        edge
    }

    /// Whether a line of the log has `text` in it.
    pub fn log_has(&self, text: &str) -> bool {
        LOG.lock().unwrap().iter().any(|line| line.contains(text))
    }

    /// From here, for `log_since`.
    pub fn log_mark(&mut self) {
        self.mark = LOG.lock().unwrap().len();
    }

    /// Whether a line of the log since `log_mark` has `text` in it.
    pub fn log_since(&self, text: &str) -> bool {
        LOG.lock().unwrap()[self.mark..]
            .iter()
            .any(|line| line.contains(text))
    }

    /// Runs `statement` on the database, behind the app's back: for a state the sample lacks,
    /// set up before what shows it is opened.
    pub fn execute(&self, statement: &str) {
        let connection = rusqlite::Connection::open(&self.db).expect("open the database");
        connection.execute_batch(statement).expect("a statement");
    }

    /// What `query` gives from the database, as `sqlite3` prints it: a row a line, its columns
    /// between `|`.
    pub fn sql(&self, query: &str) -> String {
        use rusqlite::types::ValueRef;
        let connection = rusqlite::Connection::open(&self.db).expect("open the database");
        let mut statement = connection.prepare(query).expect("a query");
        let columns = statement.column_count();
        let rows = statement
            .query_map([], |row| {
                (0..columns)
                    .map(|column| {
                        Ok(match row.get_ref(column)? {
                            ValueRef::Null => String::new(),
                            ValueRef::Integer(value) => value.to_string(),
                            ValueRef::Real(value) => value.to_string(),
                            ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                            ValueRef::Blob(_) => "(blob)".to_string(),
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .expect("run the query");
        let rows: Vec<String> = rows.map(|row| row.unwrap().join("|")).collect();
        rows.join("\n")
    }

    /// A message from `from` with `subject` comes in to the inbox, as the sync brings one in
    /// (`Store::insert_incoming`, then `mail::changed_on_server`). Returns its id.
    pub fn deliver(&mut self, from: &str, subject: &str) -> i64 {
        self.deliver_to(crate::store::Mailbox::Inbox, from, subject)
    }

    /// A message from `from` with `subject` comes in to `mailbox`, as the sync brings in one the
    /// server has there (Junk: its spam filter's). Returns its id.
    pub fn deliver_to(&mut self, mailbox: crate::store::Mailbox, from: &str, subject: &str) -> i64 {
        self.deliver_written(mailbox, from, subject, "Delivered while it runs.")
    }

    /// `deliver_to`, the message saying `text`.
    pub fn deliver_written(
        &mut self,
        mailbox: crate::store::Mailbox,
        from: &str,
        subject: &str,
        text: &str,
    ) -> i64 {
        self.deliver_in(None, mailbox, from, subject, text)
    }

    /// A reply from `from` saying `text` comes in to the inbox, in message `to`'s thread.
    pub fn deliver_reply(&mut self, to: i64, from: &str, subject: &str, text: &str) -> i64 {
        let thread = self.cx.update(|cx| {
            let store = cx.store();
            store
                .thread_of(crate::store::EmailId(to))
                .expect("its thread")
        });
        self.deliver_in(thread, crate::store::Mailbox::Inbox, from, subject, text)
    }

    /// A message comes in, in `thread` (none: one of its own).
    fn deliver_in(
        &mut self,
        thread: Option<crate::store::ThreadId>,
        mailbox: crate::store::Mailbox,
        from: &str,
        subject: &str,
        text: &str,
    ) -> i64 {
        let id = self.cx.update(|cx| {
            let id = cx
                .store()
                .insert_incoming(&crate::store::Incoming {
                    mailbox,
                    thread,
                    seen: false,
                    from: crate::address::Address::new("", from),
                    reply_to: "",
                    to: "me@example.com",
                    cc: "",
                    subject,
                    text,
                    html: "",
                    format: Default::default(),
                    remote_images: 0,
                    received_at: chrono::Utc::now(),
                    jmap_id: None,
                    bcc: "",
                    message_id: None,
                    references: "",
                })
                .expect("deliver a message");
            crate::mail::changed_on_server(cx);
            id
        });
        self.settle();
        id.0
    }

    /// A message in HTML from `from` with `subject` comes in to the inbox, with `files` (a name,
    /// a type, its bytes in the sample's blob store, and the content id of an inline image the
    /// HTML draws). Returns its id and its attachments' ids, in order.
    pub fn deliver_html(
        &mut self,
        from: &str,
        subject: &str,
        html: &str,
        files: &[(&str, &str, &[u8], Option<&str>)],
    ) -> (i64, Vec<i64>) {
        let (id, attachments) = self.cx.update(|cx| {
            let store = cx.store();
            let id = store
                .insert_incoming(&crate::store::Incoming {
                    mailbox: crate::store::Mailbox::Inbox,
                    thread: None,
                    seen: false,
                    from: crate::address::Address::new("", from),
                    reply_to: "",
                    to: "me@example.com",
                    cc: "",
                    subject,
                    text: "",
                    html,
                    format: Default::default(),
                    remote_images: 0,
                    received_at: chrono::Utc::now(),
                    jmap_id: None,
                    bcc: "",
                    message_id: None,
                    references: "",
                })
                .expect("deliver a message");
            let mut attachments = Vec::new();
            for (index, (name, mime_type, data, content_id)) in files.iter().enumerate() {
                let blob = format!("delivered-{}-{index}", id.0);
                store.add_mock_blob(&blob, data).expect("keep its blob");
                let attachment = store
                    .add_attachment(id, name, mime_type, data.len() as u64, Some(&blob))
                    .expect("attach a file");
                if let Some(content_id) = content_id {
                    store.set_content_id(attachment, content_id).unwrap();
                }
                attachments.push(attachment);
            }
            crate::mail::changed_on_server(cx);
            (id, attachments)
        });
        self.settle();
        (id.0, attachments)
    }

    /// The sample's message with `subject` (the first, if there are more).
    pub fn id_of(&self, subject: &str) -> i64 {
        let subject = subject.replace('\'', "''");
        let id = self.sql(&format!(
            "select id from emails where subject = '{subject}' order by id limit 1"
        ));
        id.parse()
            .unwrap_or_else(|_| panic!("no message {subject:?}"))
    }

    /// The mailbox message `id` is in (`MAIL`'s).
    pub fn mailbox_of(&self, id: i64) -> String {
        self.sql(&format!("select mailbox from {MAIL} where id = {id}"))
    }

    /// The message selected last, as the log says (`selected email N`).
    pub fn selected(&self) -> Option<i64> {
        let log = LOG.lock().unwrap();
        log.iter()
            .rev()
            .find_map(|line| line.strip_prefix("selected email "))
            .and_then(|id| id.parse().ok())
    }

    /// The contact selected last on the contacts' index (`selected contact N`).
    pub fn selected_contact(&self) -> Option<String> {
        let log = LOG.lock().unwrap();
        log.iter()
            .rev()
            .find_map(|line| line.strip_prefix("selected contact "))
            .map(str::to_string)
    }

    /// The subject of the message selected last.
    pub fn selected_subject(&self) -> String {
        match self.selected() {
            Some(id) => self.sql(&format!("select subject from emails where id = {id}")),
            None => String::new(),
        }
    }

    /// The text on the clipboard (the test platform's own: the Mac's isn't touched).
    pub fn clipboard(&self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }

    /// The color the window has at `at` (in points), as the renderer draws it: Display P3's
    /// values, as `Oklch::p3` gives them.
    pub fn color_at(&mut self, at: (i32, i32)) -> [u8; 3] {
        self.settle();
        let scale = self
            .cx
            .update_window(self.window, |_, window, _| window.scale_factor())
            .expect("the window");
        let image = self
            .cx
            .capture_screenshot(self.window)
            .expect("capture the window");
        let pixel = image.get_pixel((at.0 as f32 * scale) as u32, (at.1 as f32 * scale) as u32);
        [pixel[0], pixel[1], pixel[2]]
    }

    /// Whether the picture whose middle is at `at` (`picture of email N`), `size` across, is a
    /// face (`faces.rs`): its head's cream above its middle.
    pub fn is_face(&mut self, at: (i32, i32), size: f32) -> bool {
        let head = crate::faces::HEAD
            .p3()
            .map(|value| (value * 255.).round() as u8);
        let above = (size * 0.11).round() as i32;
        let color = self.color_at((at.0, at.1 - above));
        (0..3).all(|i| color[i].abs_diff(head[i]) <= 6)
    }

    /// Saves a picture of the window as the renderer draws it (`<name>.png` in the scenario's
    /// folder; no title bar's buttons, which are AppKit's). Its pixels are Display P3, as the
    /// window's are (`use_display_p3`), and the file says so: without the profile, a viewer reads
    /// them as sRGB, the colors off.
    pub fn shot(&mut self, name: &str) {
        use image::ImageEncoder as _;
        self.settle();
        let image = self
            .cx
            .capture_screenshot(self.window)
            .expect("capture the window");
        let file = std::fs::File::create(self.dir.join(format!("{name}.png")));
        let mut file = std::io::BufWriter::new(file.expect("make the picture's file"));
        let mut png = image::codecs::png::PngEncoder::new(&mut file);
        if let Ok(profile) = std::fs::read("/System/Library/ColorSync/Profiles/Display P3.icc") {
            png.set_icc_profile(profile).ok();
        }
        let (width, height) = image.dimensions();
        png.write_image(&image, width, height, image::ExtendedColorType::Rgba8)
            .expect("save the picture");
    }
}

/// A line of the log that says where something was drawn (`… at X,Y`), which a failure's end of
/// the log leaves out.
fn is_position(line: &str) -> bool {
    line.rsplit_once(" at ").is_some_and(|(_, at)| {
        at.split_once(',').is_some_and(|(x, y)| {
            [x, y].iter().all(|n| {
                let digits = n.trim_start_matches('-');
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            })
        })
    })
}

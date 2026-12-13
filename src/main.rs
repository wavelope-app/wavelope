//! Waterway: a JMAP email client for macOS. Everything works against the local SQLite database,
//! which starts with sample mail; syncing with a JMAP server comes in Phase 6.

mod address;
mod attachments;
mod avatars;
mod color;
mod compose;
mod confirm;
mod contact_card;
mod contact_editor;
mod contact_list;
mod contact_picture;
mod contacts;
mod email_view;
mod email_window;
mod empty;
mod faces;
mod flight;
mod fold;
mod fonts;
mod format;
mod glide;
mod help;
mod hover_card;
mod images;
mod input_log;
mod input_source;
mod keys;
mod labels;
mod languages;
mod layout;
mod list_scroll;
mod mail;
mod mail_file;
mod mail_list;
mod margin;
mod marks;
mod memo;
mod navigation;
mod original;
mod pasteboard;
mod picture_crop;
mod pills;
mod rich;
mod root;
mod sample;
mod settings_page;
mod shake;
mod spelling;
mod spelling_walk;
mod store;
mod tab_pill;
mod text_field;
mod theme;
mod ui;
#[cfg(feature = "ui-tests")]
mod ui_tests;
mod underline;
mod window_state;

use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    App, AppContext, DisplayId, Menu, MenuItem, OsAction, TitlebarOptions, WindowBounds,
    WindowHandle, WindowOptions, point, px, size,
};

use keys::{CloseWindow, Minimize, Quit, Zoom};
use root::Root;
use spelling::Spelling;
use store::Store;

struct Args {
    database: PathBuf,
    /// Start a new database without the sample mail.
    empty: bool,
    /// Fill a new database from this JSON file instead of the sample mail.
    mail: Option<PathBuf>,
    /// Fill a new database for the preview: threads that show who a message went to, at the top
    /// of Sort through (`sample::scenarios`), and pictures for some contacts (`sample::pictures`).
    preview: bool,
}

impl Args {
    /// `--db PATH` picks the database (default: Application Support); `--empty` leaves a new
    /// one without sample mail; `--mail FILE` fills a new one from a JSON file instead
    /// (`mail_file.rs`); `--preview` adds the preview's threads to it and gives some of its
    /// contacts macOS's account pictures.
    fn parse() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let value = |flag: &str| {
            args.iter()
                .position(|arg| arg == flag)
                .and_then(|index| args.get(index + 1))
        };
        Self {
            database: value("--db")
                .map(PathBuf::from)
                .unwrap_or_else(Store::default_path),
            empty: args.iter().any(|arg| arg == "--empty"),
            mail: value("--mail").map(PathBuf::from),
            preview: args.iter().any(|arg| arg == "--preview"),
        }
    }
}

/// Whether the UI runs off screen, under its tests (`ui_tests.rs`): then nothing reaches past the
/// app on the Mac they run on (the pasteboard, the browser, Finder, the keyboard's input source,
/// the network), and its windows open off screen, not taking the keyboard (`place_window`).
#[cfg(feature = "ui-tests")]
pub use ui_tests::running as off_screen;

/// Whether the UI runs off screen, under its tests: never without the `ui-tests` feature.
#[cfg(not(feature = "ui-tests"))]
pub fn off_screen() -> bool {
    false
}

/// A window's options, as it opens: off screen while the UI's tested (`off_screen`), where it
/// doesn't take the keyboard either.
pub fn place_window(mut options: WindowOptions) -> WindowOptions {
    if off_screen() {
        if let Some(WindowBounds::Windowed(bounds)) = &mut options.window_bounds {
            bounds.origin = point(px(-10000.), px(-10000.));
        }
        options.focus = false;
    }
    options
}

/// Now, for what moves on screen (an animation, a countdown): gpui's clock, which is the real one
/// in the app, and the test's off screen, where `Ui::wait` draws them frame by frame without
/// waiting (`ui_tests.rs`). Never `Instant::now` for those (clippy.toml disallows it).
pub fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

/// Whether `WATERWAY_DEBUG` is set: the log goes to stderr.
pub fn debugging() -> bool {
    std::env::var_os("WATERWAY_DEBUG").is_some()
}

/// A failure there's nothing to do about but go on: `result.log_err("save the draft")` prints
/// `failed to save the draft: …` (with what caused it) to stderr, and gives `None`.
pub trait LogErr<T> {
    fn log_err(self, what: impl std::fmt::Display) -> Option<T>;
}

impl<T, E: std::fmt::Display> LogErr<T> for Result<T, E> {
    fn log_err(self, what: impl std::fmt::Display) -> Option<T> {
        self.map_err(|error| eprintln!("failed to {what}: {error:#}"))
            .ok()
    }
}

/// Set `WATERWAY_DEBUG=1` to see what the app does in the terminal (the end-to-end test checks
/// these lines).
pub fn debug_log(message: std::fmt::Arguments) {
    #[cfg(feature = "ui-tests")]
    ui_tests::log(message);
    if debugging() {
        eprintln!("[waterway] {message}");
    }
}

fn main() {
    #[cfg(feature = "ui-tests")]
    if std::env::args().nth(1).as_deref() == Some("--ui-tests") {
        std::process::exit(ui_tests::run(std::env::args().skip(2).collect()));
    }
    let args = Args::parse();
    let store = match Store::open(&args.database) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("Waterway can't open its database: {error:#}");
            std::process::exit(1);
        }
    };
    // A new database: signatures to start with, and (until there's a server) sample mail.
    let initialized = match store.setting("initialized") {
        Ok(initialized) => initialized.is_some(),
        Err(error) => {
            eprintln!("Waterway can't read its database: {error:#}");
            std::process::exit(1);
        }
    };
    if !initialized {
        sample::seed_signatures(&store).log_err("add the signatures");
        if !args.empty && store.is_empty().unwrap_or(false) {
            match &args.mail {
                Some(path) => {
                    if let Some(count) = mail_file::load(&store, path).log_err("add the mail") {
                        debug_log(format_args!("added {count} emails from {}", path.display()))
                    }
                }
                None => {
                    if sample::seed(&store).log_err("add sample mail").is_some() {
                        debug_log(format_args!("added sample mail"))
                    }
                }
            }
            if args.preview {
                let people = sample::scenarios::add(&store, chrono::Utc::now())
                    .log_err("add the preview's threads")
                    .unwrap_or_default();
                let pictures = sample::pictures::macos();
                if let Some(given) = sample::pictures::give(&store, &pictures, &people)
                    .log_err("give contacts pictures")
                {
                    debug_log(format_args!("gave {given} contacts pictures"))
                }
            }
        }
        store
            .set_setting("initialized", "1")
            .log_err("note that the database is set up");
    } else {
        if args.mail.is_some() {
            eprintln!("--mail fills only a new database: this one has mail already");
        }
        if args.preview {
            eprintln!("--preview fills only a new database");
        }
    }

    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx: &mut App| {
            init(store, cx);
            keys::let_shift_option_tab_through();
            input_log::start(cx);
            keys::log_keystrokes(cx);
            cx.on_action(|_: &Quit, cx| {
                quit(cx);
            });
            // ⌘W in the main window (other windows close themselves).
            cx.on_action(|_: &CloseWindow, cx| {
                quit(cx);
            });
            cx.set_menus([
                Menu::new("Waterway").items([
                    MenuItem::action("Settings…", keys::ShowSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit Waterway", Quit),
                ]),
                Menu::new("File").items([
                    MenuItem::action("New Message", keys::NewMessage),
                    MenuItem::separator(),
                    MenuItem::action("Close Window", CloseWindow),
                ]),
                Menu::new("Edit").items([
                    MenuItem::os_action("Undo", text_field::Undo, OsAction::Undo),
                    MenuItem::os_action("Redo", text_field::Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("Cut", text_field::Cut, OsAction::Cut),
                    MenuItem::os_action("Copy", text_field::Copy, OsAction::Copy),
                    MenuItem::os_action("Paste", text_field::Paste, OsAction::Paste),
                    MenuItem::os_action("Select All", text_field::SelectAll, OsAction::SelectAll),
                    MenuItem::separator(),
                    MenuItem::action("Find…", keys::Find),
                ]),
                // The tabs, ⌘1…⌘5. Not the drawers: their keys are ⇧ and a letter, which a menu
                // would take from every text field.
                Menu::new("View").items([
                    MenuItem::action("Inbox", keys::ShowInbox),
                    MenuItem::action("Sent", keys::ShowSent),
                    MenuItem::action("News", keys::ShowNews),
                    MenuItem::action("Drafts", keys::ShowDrafts),
                    MenuItem::action("Contacts", keys::ShowContacts),
                ]),
                Menu::new("Window").items([
                    MenuItem::action("Minimize", Minimize),
                    MenuItem::action("Zoom", Zoom),
                ]),
                Menu::new("Help").items([MenuItem::action("Keyboard Shortcuts", keys::ToggleHelp)]),
            ]);

            Spelling::load_in_background(cx);

            let (display_id, window_bounds) = window_state::restore(cx);
            open_main_window(main_window_options(display_id, window_bounds), cx);
            cx.activate(true);
        });
}

/// What the app sets up before its first window, the off-screen tests too (`ui_tests.rs`): the
/// database, the fonts and theme, and the key bindings.
fn init(store: Store, cx: &mut App) {
    cx.set_global(store);
    fonts::load(cx);
    theme::init(cx);
    avatars::init(cx);
    spelling::init(cx);
    mail::init(cx);
    email_view::init(cx);
    marks::init(cx);
    text_field::bind_keys(cx);
    mail_list::bind_keys(cx);
    contact_list::bind_keys(cx);
    contact_editor::bind_keys(cx);
    picture_crop::bind_keys(cx);
    compose::bind_keys(cx);
    confirm::bind_keys(cx);
    keys::bind_keys(cx);
}

/// The main window, at `bounds` on the display `display_id`.
fn main_window_options(display_id: Option<DisplayId>, bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        titlebar: Some(TitlebarOptions {
            title: Some("Waterway".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(20.), px(21.))),
        }),
        window_min_size: Some(size(px(900.), px(480.))),
        // The theme's colors are converted to Display P3. Without this the window isn't
        // color-matched, and the values go to the display as they are.
        use_display_p3: true,
        // The toolbar moves the window itself (`ui::TitleBar`): AppKit doesn't drag it from the
        // title bar's strip, or hold clicks there back to tell a double-click (macOS 27).
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

fn quit(cx: &mut App) -> bool {
    if !compose::save_before_leaving(None, cx) {
        return false;
    }
    cx.quit();
    true
}

/// Opens the main window, with what acts on it: ⌘N writes there, Minimize and Zoom act on the
/// window in front.
fn open_main_window(options: WindowOptions, cx: &mut App) -> WindowHandle<Root> {
    let window = cx
        .open_window(place_window(options), |window, cx| {
            theme::scale_window(window);
            window.on_window_should_close(cx, |_, cx| quit(cx));
            cx.new(|cx| {
                window_state::remember(window, cx);
                Root::new(window, cx)
            })
        })
        .expect("failed to open the window");
    cx.set_global(root::MainWindow(window));
    cx.on_action(|_: &keys::NewMessage, cx| {
        cx.defer(|cx| root::write_in_main_window(compose::ComposeKind::New, cx))
    });
    cx.on_action(move |_: &Minimize, cx| {
        let front = cx.active_window().unwrap_or(window.into());
        front
            .update(cx, |_, window, _| window.minimize_window())
            .ok();
    });
    cx.on_action(move |_: &Zoom, cx| {
        let front = cx.active_window().unwrap_or(window.into());
        front.update(cx, |_, window, _| window.zoom_window()).ok();
    });
    window
}

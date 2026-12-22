//! Waterway: a JMAP email client for macOS. Everything works against the local SQLite database;
//! syncing with a JMAP server is optional. My database, in Application Support, starts empty and
//! is never given anything I didn't put there, and only the installed app opens it
//! (`installed`): a build run from the checkout has to name another. One named with `--db` is
//! for trying the app and for its tests, and starts with sample mail.

mod account;
mod address;
mod app_log;
mod attachments;
mod avatars;
mod color;
mod compose;
mod config;
mod confirm;
mod contact_card;
mod contact_editor;
mod contact_list;
mod contact_picture;
mod contacts;
mod dmarc;
mod dock;
mod downloads;
mod email_view;
mod email_window;
mod empty;
mod faces;
mod feather;
mod find;
mod flight;
mod fold;
mod fonts;
mod format;
mod glide;
mod headers;
mod help;
mod hover_card;
mod images;
mod import;
mod input_log;
mod input_source;
mod jmap;
mod keys;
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
mod opening;
mod original;
mod pasteboard;
mod picture_crop;
mod pills;
mod quarantine;
mod query;
mod quote_button;
mod recovery;
mod rich;
mod root;
mod sample;
mod secret_field;
mod settings_page;
mod shake;
mod spelling;
mod spelling_walk;
mod store;
mod sync;
mod tab_pill;
mod text_field;
mod theme;
mod ui;
#[cfg(feature = "ui-tests")]
mod ui_tests;
mod underline;
mod uploads;
mod vacuuming;
mod wheel;
mod window_state;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use gpui::{
    AnyWindowHandle, App, AppContext, Context, DisplayId, Menu, MenuItem, OsAction, Render,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, point, px, size,
};

use keys::{CloseWindow, Minimize, Quit, Zoom};
use root::Root;
use spelling::Spelling;
use store::Store;

struct Args {
    database: PathBuf,
    /// The database was named with `--db`, somewhere other than my own's folder: one for trying
    /// the app and for its tests. A new one is given the sample's signatures and, unless it's
    /// `empty` or syncs, the sample mail. Otherwise it's mine, in Application Support: a new
    /// one starts with nothing in it, no mail and no signatures, only what I do fills it (an
    /// account, or `--mail`), and only the installed app opens it (`only_installed_opens_mine`).
    scratch: bool,
    /// Start a new database named with `--db` without the sample mail.
    empty: bool,
    /// Fill a new database from this JSON file instead of the sample mail.
    mail: Option<PathBuf>,
    /// Fill a new database for the preview: threads that show who a message went to, at the top
    /// of Sort through (`sample::scenarios`), and pictures for some contacts (`sample::pictures`).
    preview: bool,
    /// Give me this picture in a new database (`sample::pictures::give_me`): the preview's.
    my_picture: Option<PathBuf>,
    /// Give me the signatures in this JSON file in a new database (`sample::give_signatures`):
    /// the preview's.
    my_signatures: Option<PathBuf>,
    /// Sync with this JMAP server (`sync.rs`), as `user`: a new database, without sample mail.
    server: Option<String>,
    user: Option<String>,
    /// The account the environment names (`account::Overrides`): a new database syncs with it,
    /// as with `server` and `user`; one with mail or another account is left as it is (Settings
    /// says so).
    env_account: Option<store::SyncAccount>,
    /// Something done to the database from the command line instead of opening the app on it
    /// (`recovery.rs`).
    command: Option<Command>,
    /// Where `--restore-to` writes a copy, instead of restoring the database in place.
    into: Option<PathBuf>,
}

/// What the command line can do to the database instead of opening the app on it, with
/// Waterway quit (`recovery.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    /// `--restore-points`: what it can be restored to.
    RestorePoints,
    /// `--restore-to TIME`: put back as it was then (or a copy written, `--into`).
    RestoreTo(String),
    /// `--vacuum`: vacuumed now.
    Vacuum,
    /// `--records`: Waterway's records as the server has them (`store/records.rs`), as JSON.
    Records,
    /// `--import FILE`: the mail in an mbox file, another service's export (HEY's), put on the
    /// database's account (`import.rs`, `sync/import.rs`); with `--dry-run`, what it would do.
    Import { file: PathBuf, dry_run: bool },
}

impl Args {
    /// My own database at `database`, as the app opens it with no arguments.
    fn mine(database: PathBuf) -> Self {
        Self {
            database,
            scratch: false,
            empty: false,
            mail: None,
            preview: false,
            my_picture: None,
            my_signatures: None,
            server: None,
            user: None,
            env_account: None,
            command: None,
            into: None,
        }
    }

    /// Without `--db` the database is mine, in Application Support: a new one starts empty.
    /// `--db PATH` names another, which starts with the sample mail and its signatures;
    /// `--empty` leaves a new one without the mail; `--mail FILE` fills a new one from a JSON
    /// file instead (`mail_file.rs`), mine too; `--preview` adds the preview's threads to one
    /// named with `--db` and gives some of its contacts macOS's account pictures;
    /// `--my-picture FILE` gives me that one, and `--my-signatures FILE` those. `--server URL
    /// --user NAME` syncs it with a JMAP server, its token in the Keychain (`account::token`).
    fn parse(args: impl Iterator<Item = std::ffi::OsString>) -> anyhow::Result<Self> {
        let mut options = Self::mine(Store::default_path());
        let mut named = false;
        let mut dry_run = false;
        let mut args = args;
        while let Some(arg) = args.next() {
            let mut path = || -> anyhow::Result<PathBuf> {
                let value = args
                    .next()
                    .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                    .ok_or_else(|| anyhow::anyhow!("{} needs a path", arg.to_string_lossy()))?;
                Ok(value.into())
            };
            match arg.to_str() {
                Some("--db") => {
                    options.database = path()?;
                    named = true;
                }
                Some("--mail") => options.mail = Some(path()?),
                Some("--empty") => options.empty = true,
                Some("--preview") => options.preview = true,
                Some("--my-picture") => options.my_picture = Some(path()?),
                Some("--my-signatures") => options.my_signatures = Some(path()?),
                Some("--server") => options.server = Some(path()?.to_string_lossy().into()),
                Some("--user") => options.user = Some(path()?.to_string_lossy().into()),
                Some("--into") => options.into = Some(path()?),
                Some("--import") => {
                    anyhow::ensure!(options.command.is_none(), "one of --import and the others");
                    let file = path()?;
                    options.command = Some(Command::Import {
                        file,
                        dry_run: false,
                    });
                }
                Some("--dry-run") => dry_run = true,
                Some(flag @ ("--restore-points" | "--restore-to" | "--vacuum" | "--records")) => {
                    anyhow::ensure!(options.command.is_none(), "one of {flag} and the others");
                    options.command = Some(match flag {
                        "--restore-points" => Command::RestorePoints,
                        "--vacuum" => Command::Vacuum,
                        "--records" => Command::Records,
                        _ => Command::RestoreTo(path()?.to_string_lossy().into()),
                    });
                }
                _ => anyhow::bail!("unknown argument {}", arg.to_string_lossy()),
            }
        }
        anyhow::ensure!(
            options.into.is_none() || matches!(options.command, Some(Command::RestoreTo(_))),
            "--into goes with --restore-to"
        );
        if dry_run {
            match &mut options.command {
                Some(Command::Import { dry_run, .. }) => *dry_run = true,
                _ => anyhow::bail!("--dry-run goes with --import"),
            }
        }
        let import = matches!(options.command, Some(Command::Import { .. }));
        anyhow::ensure!(
            !import || !(options.empty || options.preview || options.mail.is_some()),
            "--import puts mail on the account's server: not --empty, --mail or --preview"
        );
        anyhow::ensure!(
            options.command.is_none()
                || import
                || !(options.empty
                    || options.preview
                    || options.mail.is_some()
                    || options.server.is_some()
                    || options.my_picture.is_some()
                    || options.my_signatures.is_some()),
            "--restore-points, --restore-to, --vacuum and --records take only --db (and --into)"
        );
        anyhow::ensure!(
            !options.empty || options.mail.is_none(),
            "choose --empty or --mail"
        );
        anyhow::ensure!(
            options.server.is_some() == options.user.is_some(),
            "--server and --user go together"
        );
        anyhow::ensure!(
            options.server.is_none() || (options.mail.is_none() && !options.preview),
            "a database that syncs has the server's mail: not --mail or --preview"
        );
        // Mine named is mine all the same, however its path is written: never the sample's,
        // and logged where mine is.
        let mine = Store::default_path();
        options.scratch = named && !within_folder_of(&options.database, &mine);
        if resolved(&options.database) == resolved(&mine) {
            options.database = mine;
        }
        anyhow::ensure!(
            options.scratch || !options.preview,
            "--preview fills a database named with --db: your own starts empty"
        );
        Ok(options)
    }

    /// Only the installed app opens my own database, or anything in its folder (its
    /// attachments are beside it). A build run from the checkout, `cargo run` or the bundle in
    /// `target/`, is refused before it opens or logs anything, and told to name another: what's
    /// being worked on, a migration half written, never touches my mail.
    fn only_installed_opens_mine(self, installed: bool) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.scratch || installed,
            "only the installed app (script/install puts it in /Applications) opens your own \
             database, {}. Name another to run this build on: --db PATH",
            self.database.display()
        );
        Ok(self)
    }

    /// What the command line asked for done, and what to say of it.
    fn run(&self, command: &Command) -> anyhow::Result<String> {
        match command {
            Command::RestorePoints => recovery::restore_points(&self.database),
            Command::Vacuum => recovery::vacuum_now(&self.database),
            Command::Records => {
                anyhow::ensure!(
                    self.database.exists(),
                    "there's no database at {}",
                    self.database.display()
                );
                let store = Store::open_read_only(&self.database)?;
                let records: Vec<serde_json::Value> = (store.record_files()?.into_iter())
                    .map(|(record, message)| serde_json::json!({"message": message, "record": record}))
                    .collect();
                Ok(serde_json::to_string_pretty(&records)?)
            }
            Command::RestoreTo(time) => {
                let at = recovery::parse_time(time)?;
                let Some(into) = &self.into else {
                    return recovery::restore_to(&self.database, at, recovery::system_clock());
                };
                // A copy is never mine, nor beside it.
                anyhow::ensure!(
                    !within_folder_of(into, &Store::default_path()),
                    "write the copy somewhere other than your own database's folder"
                );
                recovery::restore_copy(&self.database, at, into)
            }
            Command::Import { file, dry_run } => self.import(file, *dry_run),
        }
    }

    /// `--import FILE`: the mail in an mbox file put on the database's account, with Waterway
    /// quit, and the senders new here made contacts (`sync/import.rs`). A new database is made
    /// first, to sync with the account `--server` and `--user` name. With `--dry-run`, what it
    /// would do, nothing imported or made (Waterway may be open): without a database, what the
    /// export alone says.
    fn import(&self, file: &Path, dry_run: bool) -> anyhow::Result<String> {
        let progress = &mut |line: &str| eprintln!("{line}");
        let account = |store: &Store| -> anyhow::Result<_> {
            let Some(account) = store.sync_account()? else {
                return Ok(None);
            };
            let token = account::token_for(&account, &account::Overrides::from_env())?;
            Ok(Some((account, token)))
        };
        if dry_run {
            // Only read: the database's account, as it is.
            let account = match self.database.exists() {
                true => account(&Store::open_read_only(&self.database)?)?,
                false => None,
            };
            let report = sync::import_mbox(&self.database, file, account, true, progress)?;
            return Ok(report.to_string());
        }
        // A new database made first, as `open` makes one, for the archive to take over.
        let made = !self.database.exists();
        if made {
            drop(self.open()?);
        }
        recovery::with_app_quit(&self.database, || {
            let store = if made {
                Store::open(&self.database)?
            } else {
                self.open()?
            };
            let account = anyhow::Context::context(
                account(&store)?,
                "the database doesn't sync with an account: mail is imported into one \
                 (connect it in Settings, or name it with --server and --user)",
            )?;
            let report = sync::import_mbox(&self.database, file, Some(account), false, progress)?;
            Ok(report.to_string())
        })
    }

    fn open(&self) -> anyhow::Result<Store> {
        let store = Store::open(&self.database)?;
        store.in_transaction(|store| {
            let new = store.setting("initialized")?.is_none();
            if let Some((server, username)) = self.server.clone().zip(self.user.clone()) {
                store.set_sync_account(&store::SyncAccount { server, username })?;
            } else if let Some(account) = &self.env_account
                && new
                && store.sync_account()?.is_none()
                && store.mail_here()?.is_empty()
            {
                // A server the account can't have leaves the database as it is: Settings says.
                let set = store.set_sync_account(account);
                set.log_err(format_args!(
                    "sync with {} at {}",
                    account.username, account.server
                ));
            }
            if !new {
                if self.mail.is_some() {
                    eprintln!("--mail fills only a new database: this one has mail already");
                }
                if self.preview {
                    eprintln!("--preview fills only a new database");
                }
                if self.my_picture.is_some() {
                    eprintln!("--my-picture is only for a new database");
                }
                if self.my_signatures.is_some() {
                    eprintln!("--my-signatures is only for a new database");
                }
                return Ok(());
            }
            // The sample's signatures and mail are only for a database named with `--db`: mine
            // starts with nothing in it.
            if self.scratch {
                sample::seed_signatures(store)?;
            }
            if !self.empty && store.sync_account()?.is_none() && store.is_empty()? {
                if let Some(path) = &self.mail {
                    let count = mail_file::load(store, path)?;
                    log::info!("added {count} emails from {}", path.display());
                } else if self.scratch {
                    sample::seed(store)?;
                    log::info!("added sample mail");
                }
                if self.preview {
                    let people = sample::scenarios::add(store, chrono::Utc::now())?;
                    let given = sample::pictures::give(store, &sample::pictures::macos(), &people)?;
                    log::info!("gave {given} contacts pictures");
                }
            }
            // A picture that can't be read leaves me without: the database opens anyway.
            if let Some(path) = &self.my_picture
                && sample::pictures::give_me(store, path)
                    .log_err(format_args!("give me {}", path.display()))
                    .is_some()
            {
                log::info!("gave me my picture");
            }
            // Signatures that can't be read leave the sample's: the database opens anyway.
            if let Some(path) = &self.my_signatures
                && let Some(count) = sample::give_signatures(store, path)
                    .log_err(format_args!("give me {}", path.display()))
            {
                log::info!("gave me {count} signatures");
            }
            store.set_setting("initialized", "1")
        })?;
        Ok(store)
    }
}

/// `path` as the file system has it, whether or not it's there yet: absolute, and through what
/// there is of it (its symbolic links, each name's own capitals), `..` taken out.
fn resolved(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            // What's before it is real by now, or isn't there: either way its parent is this.
            std::path::Component::ParentDir => {
                real.pop();
            }
            part => {
                real.push(part);
                if let Ok(there) = real.canonicalize() {
                    real = there;
                }
            }
        }
    }
    real
}

/// Whether `database` is in the folder `mine` is in, or under it, however its path is written.
/// Capitals don't tell two apart (they don't on a Mac's disk, usually): when in doubt, it is.
fn within_folder_of(database: &Path, mine: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let mine = resolved(mine);
    let folder = mine.parent().unwrap_or(&mine);
    lower(&resolved(database)).starts_with(lower(folder))
}

/// Whether the app at `exe` is the installed one: in an app bundle that's in an Applications
/// folder, the Mac's (where `script/install` puts it) or mine, in `home`.
fn installed_at(exe: &Path, home: &Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    let named = |folder: Option<&Path>, name: &str| {
        folder
            .and_then(Path::file_name)
            .is_some_and(|its| its == name)
    };
    named(up.next(), "MacOS")
        && named(up.next(), "Contents")
        && up
            .next()
            .is_some_and(|bundle| bundle.extension().is_some_and(|its| its == "app"))
        && up.next().is_some_and(|folder| {
            folder == Path::new("/Applications") || folder == home.join("Applications")
        })
}

/// Whether this is the installed app running. One that can't tell isn't.
fn installed() -> bool {
    let Ok(exe) = std::env::current_exe().and_then(|exe| exe.canonicalize()) else {
        return false;
    };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    installed_at(&exe, &home.canonicalize().unwrap_or(home))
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

/// Whether `WATERWAY_DEBUG` is set, as the app starts: the log goes to stderr.
pub fn debugging() -> bool {
    static SET: LazyLock<bool> = LazyLock::new(|| std::env::var_os("WATERWAY_DEBUG").is_some());
    *SET
}

/// A failure there's nothing to do about but go on: `result.log_err("save the draft")` prints
/// `failed to save the draft: …` (with what caused it) to stderr, and the log (`app_log`) has
/// it, of the caller's module; it gives `None`.
pub trait LogErr<T> {
    #[track_caller]
    fn log_err(self, what: impl std::fmt::Display) -> Option<T>;
}

impl<T, E: std::fmt::Display> LogErr<T> for Result<T, E> {
    #[track_caller]
    fn log_err(self, what: impl std::fmt::Display) -> Option<T> {
        let caller = std::panic::Location::caller();
        self.map_err(|error| {
            eprintln!("failed to {what}: {error:#}");
            app_log::write(
                log::Level::Error,
                app_log::area_of_file(caller.file()),
                &format_args!("failed to {what}: {error:#}"),
            );
        })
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
    let overrides = account::Overrides::from_env();
    let (store, archiving, vacuum, config) = Args::parse(std::env::args_os().skip(1))
        .and_then(|args| args.only_installed_opens_mine(installed()))
        .and_then(|mut args| {
            app_log::start(&app_log::path_for(&args.database));
            if let Some(command) = &args.command {
                log::info!(
                    "Waterway {} ({}) asked for {command:?} on {}",
                    env!("CARGO_PKG_VERSION"),
                    option_env!("WATERWAY_BUILD").unwrap_or("dev"),
                    args.database.display(),
                );
                std::process::exit(match args.run(command) {
                    Ok(said) => {
                        println!("{said}");
                        0
                    }
                    Err(error) => {
                        eprintln!("{error:#}");
                        log::error!("{command:?} failed: {error:#}");
                        1
                    }
                });
            }
            log::info!(
                "Waterway {} ({}) started on {}, pid {}",
                env!("CARGO_PKG_VERSION"),
                option_env!("WATERWAY_BUILD").unwrap_or("dev"),
                args.database.display(),
                std::process::id()
            );
            args.env_account = overrides.account();
            // The archive ready before anything is written, so it has every commit; and only if
            // no other Waterway has the database open.
            let archiving = recovery::prepare(&args.database)?;
            let store = args.open()?;
            // Vacuumed as it starts, if that gives back enough, and the archive has what it was.
            let vacuum = archiving.as_ref().and_then(|_| {
                recovery::vacuum_due(&store)
                    .log_err("see whether to vacuum")
                    .flatten()
            });
            // My own database's account, as my file names it (`config.rs`): never one named
            // with --db, nor with the environment naming one.
            let config = (!args.scratch && overrides.account().is_none()).then(|| {
                let file = config::read(&config::path());
                if let Some(error) = &file.error {
                    log::warn!("config: {error}");
                }
                file
            });
            Ok((store, archiving, vacuum, config))
        })
        .unwrap_or_else(|error| {
            eprintln!("Waterway can't start: {error:#}");
            app_log::write(
                log::Level::Error,
                "app",
                &format_args!("can't start: {error:#}"),
            );
            std::process::exit(1);
        });

    if let Some(archiving) = archiving {
        recovery::start(archiving);
    }

    let app = gpui_platform::application().with_assets(theme::Assets);
    // The Dock's icon clicked (or the app opened again) with no window on screen: the main
    // window, again, as Mail's viewer comes back.
    app.on_reopen(root::show_main_window);
    app.run(move |cx: &mut App| {
        cx.set_global(overrides);
        if let Some(config) = config {
            cx.set_global(config);
        }
        init(store, cx);
        keys::let_shift_option_tab_through();
        input_log::start(cx);
        keys::log_keystrokes(cx);
        cx.on_action(|_: &Quit, cx| {
            quit(cx);
        });
        // However the app quits (⌘Q, the Dock, logging out): a vacuum stopped (rolled back) and
        // everything archived first.
        cx.on_app_quit(|cx| {
            vacuuming::stop(cx);
            recovery::stop();
            async {}
        })
        .detach();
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
                // ⌘F: on a thread, find in it; elsewhere, Search (`Root::find_here`). Not
                // `Find`, whose key, `/`, a menu would take from every text field.
                MenuItem::action("Find…", keys::FindHere),
            ]),
            // The tabs, with no key: theirs are ⇧ and a digit (`Root::number_row`), and the
            // drawers' ⇧ and a letter, which a menu would take from every text field.
            Menu::new("View").items([
                MenuItem::action("Inbox", keys::ShowInbox),
                MenuItem::action("Writings", keys::ShowWritings),
                MenuItem::action("News", keys::ShowNews),
                MenuItem::action("Contacts", keys::ShowContacts),
            ]),
            Menu::new("Window").items([
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ]),
            Menu::new("Help").items([MenuItem::action("Keyboard Shortcuts", keys::ToggleHelp)]),
        ]);

        Spelling::load_in_background(cx);
        launch(vacuum, main_window_now(cx), cx);
        cx.activate(true);
    });
}

/// The main window opened, and what runs on as the app does started (`started`). With a vacuum
/// due, the window shows it first (`vacuuming.rs`), and the rest waits till it's done. The
/// off-screen tests start so too (`ui_tests.rs`).
fn launch(vacuum: Option<recovery::Due>, options: WindowOptions, cx: &mut App) -> AnyWindowHandle {
    let path = cx.global::<Store>().path().map(Path::to_path_buf);
    if let (Some(due), Some(path)) = (vacuum, path) {
        return vacuuming::start(due, path, options, cx);
    }
    started(cx);
    open_main_window(options, cx).into()
}

/// What runs on once the database is the app's: the account my file names taken up (or the
/// database's written there, `config::on_start`), what's left in `Attachments/` that no message
/// names cleared, the sync, and the Trash's purge.
pub fn started(cx: &mut App) {
    if let Some(file) = cx.try_global::<config::ConfigFile>() {
        let done = config::on_start(file, cx.global::<Store>());
        if let Some(said) = done
            .log_err("take up the account in the config file")
            .flatten()
        {
            log::info!("config: {said}");
        }
        config::reload(cx);
    }
    // Before the sync downloads anything, or anything's attached.
    (cx.global::<Store>().sweep_attachments()).log_err("clear the attachments no message names");
    if let Some(path) = cx.global::<Store>().path().map(Path::to_path_buf) {
        sync::start(path, cx);
    }
    mail::purge_hourly(cx);
}

/// What the app sets up before its first window, the off-screen tests too (`ui_tests.rs`): the
/// database, the fonts and theme, and the key bindings.
fn init(store: Store, cx: &mut App) {
    cx.set_global(store);
    fonts::load(cx);
    theme::init(cx);
    avatars::init(cx);
    spelling::init(cx);
    images::init(cx);
    mail::init(cx);
    dock::init(cx);
    bind_app_actions(cx);
    email_view::init(cx);
    marks::init(cx);
    text_field::bind_keys(cx);
    mail_list::bind_keys(cx);
    contact_list::bind_keys(cx);
    contact_editor::bind_keys(cx);
    settings_page::bind_keys(cx);
    picture_crop::bind_keys(cx);
    compose::bind_keys(cx);
    confirm::bind_keys(cx);
    keys::bind_keys(cx);
}

/// Where the window's buttons (close, minimize, zoom) start, from its top left: the close
/// button's, AppKit's own, at least 14 points square.
const TRAFFIC_LIGHTS: (f32, f32) = (20., 21.);

/// The main window, at `bounds` on the display `display_id`.
fn main_window_options(display_id: Option<DisplayId>, bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        titlebar: Some(TitlebarOptions {
            title: Some("Waterway".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(TRAFFIC_LIGHTS.0), px(TRAFFIC_LIGHTS.1))),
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

/// ⌘Q: what's being written saved, the app quits.
fn quit(cx: &mut App) -> bool {
    if !compose::save_before_leaving(None, cx) {
        return false;
    }
    log::info!("quit");
    cx.quit();
    true
}

/// What the app does whichever window is in front, or with none: ⌘W in the main window (which
/// `Root` takes, the page having the keyboard) closes it, ⌘N writes in the main window, Minimize
/// and Zoom act on the window in front, and the menu bar's items open the main window again
/// (`root::bind_menu_items`).
fn bind_app_actions(cx: &mut App) {
    // ⌘W with nothing in the main window to take it (other windows close themselves).
    cx.on_action(|_: &CloseWindow, cx| {
        let (Some(front), Some(main)) = (cx.active_window(), root::main_window_open(cx)) else {
            return;
        };
        if front == main.into() {
            cx.defer(move |cx| {
                main.update(cx, |root, window, cx| root.close_window(window, cx))
                    .ok();
            });
        }
    });
    cx.on_action(|_: &keys::NewMessage, cx| {
        cx.defer(|cx| root::write_in_main_window(compose::ComposeKind::New, cx))
    });
    cx.on_action(|_: &Minimize, cx| {
        if let Some(front) = cx.active_window() {
            front
                .update(cx, |_, window, _| window.minimize_window())
                .ok();
        }
    });
    cx.on_action(|_: &Zoom, cx| {
        if let Some(front) = cx.active_window() {
            front.update(cx, |_, window, _| window.zoom_window()).ok();
        }
    });
    root::bind_menu_items(cx);
}

/// Closes the main window (⌘W, its close button), once what's being written in it is saved:
/// `false` if it couldn't be, and it stays. The app runs on without it, as Mail does, syncing,
/// the Dock's badge counting what comes in; the Dock's icon brings it back (`reopen_main_window`),
/// and ⌘Q quits.
pub fn closing_main_window(window: &mut Window, cx: &mut App) -> bool {
    if !compose::save_before_leaving(Some(window), cx) {
        return false;
    }
    log::info!("closed the main window");
    true
}

/// Opens the main window again, closed: where it was put last, a new page on Sort through.
pub fn reopen_main_window(cx: &mut App) -> WindowHandle<Root> {
    let window = open_main_window(main_window_now(cx), cx);
    log::info!("opened the main window again");
    window
}

/// The main window where it was put last (`window_state.rs`).
pub fn main_window_now(cx: &mut App) -> WindowOptions {
    let (display_id, window_bounds) = window_state::restore(cx);
    main_window_options(display_id, window_bounds)
}

/// Opens the main window.
fn open_main_window(options: WindowOptions, cx: &mut App) -> WindowHandle<Root> {
    let window = open_as_main_window(options, cx, main_root);
    become_main_window(window.into(), cx);
    window
}

/// The main window's `Root`, its place remembered as it moves (not before: saving it is a
/// write, which a vacuum would hold up).
pub fn main_root(window: &mut Window, cx: &mut Context<Root>) -> Root {
    window_state::remember(window, cx);
    Root::new(window, cx)
}

/// Opens a window as the main window opens, on `view`: its place, its scale, closing as it
/// closes (the app running on). The vacuum's screen opens so (`vacuuming.rs`).
pub fn open_as_main_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> WindowHandle<V> {
    cx.open_window(place_window(options), |window, cx| {
        theme::scale_window(window);
        window.on_window_should_close(cx, closing_main_window);
        cx.new(|cx| view(window, cx))
    })
    .expect("failed to open the window")
}

/// `window`, its root a `Root` (`main_root`: opened on it, or put in the vacuum's screen's
/// place), is the main window: the menu bar's items and the Dock's icon go to it.
pub fn become_main_window(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(root::MainWindow(WindowHandle::new(window.window_id())));
    // For the VM's test to click it (`relaunch`): its middle.
    let (x, y) = TRAFFIC_LIGHTS;
    layout::log_position("close button".into(), point(px(x + 7.), px(y + 7.)));
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn missing_paths_never_fall_back_to_the_default_database() {
        for args in [
            vec!["--db"],
            vec!["--db", "--empty"],
            vec!["--mail"],
            vec!["--db", ""],
            vec!["--my-picture"],
            vec!["--my-signatures"],
            vec!["--server", "http://127.0.0.1:18080"],
            vec!["--user", "me@example.com"],
            vec!["--server", "--user", "me@example.com"],
        ] {
            assert!(Args::parse(args.into_iter().map(Into::into)).is_err());
        }
    }

    #[test]
    fn an_import_takes_a_file_and_a_dry_run_and_what_makes_its_database_new() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(Into::into));
        let import = parse(&["--db", "/tmp/x.sqlite", "--import", "/tmp/hey.mbox"]).unwrap();
        assert_eq!(
            import.command,
            Some(Command::Import {
                file: "/tmp/hey.mbox".into(),
                dry_run: false
            })
        );
        let dry = parse(&[
            "--dry-run",
            "--db",
            "/tmp/x.sqlite",
            "--import",
            "/tmp/hey.mbox",
        ]);
        assert!(matches!(
            dry.unwrap().command,
            Some(Command::Import { dry_run: true, .. })
        ));
        // A new database syncing with an account, given my picture and signatures, as the
        // preview's is.
        let preview = [
            "--db",
            "/tmp/x.sqlite",
            "--server",
            "http://127.0.0.1:18080",
            "--user",
            "me@example.com",
            "--my-picture",
            "/tmp/me.jpg",
            "--my-signatures",
            "/tmp/s.json",
            "--import",
            "/tmp/hey.mbox",
        ];
        assert!(parse(&preview).is_ok());
        for args in [
            &["--import"][..],
            &["--dry-run"],
            &["--vacuum", "--dry-run"],
            &["--import", "/tmp/hey.mbox", "--vacuum"],
            &["--vacuum", "--import", "/tmp/hey.mbox"],
            &["--import", "/tmp/hey.mbox", "--mail", "/tmp/mail.json"],
            &[
                "--db",
                "/tmp/x.sqlite",
                "--import",
                "/tmp/hey.mbox",
                "--preview",
            ],
            &["--import", "/tmp/hey.mbox", "--empty"],
            &[
                "--vacuum",
                "--server",
                "http://127.0.0.1:18080",
                "--user",
                "me@example.com",
            ],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn my_own_database_starts_empty_and_only_one_named_gets_the_sample() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(Into::into));
        let dir = tempfile::tempdir().unwrap();
        let named = dir.path().join("scratch.sqlite");

        // With no arguments, as the installed app starts: mine, in Application Support.
        let mine = parse(&[]).unwrap();
        assert_eq!(mine.database, Store::default_path());
        assert!(!mine.scratch, "the sample is never for it");
        assert!(parse(&["--db", named.to_str().unwrap()]).unwrap().scratch);
        // Whatever else is asked for, only --db makes a database the sample's.
        for args in [&["--empty"][..], &["--my-signatures", "/none.json"]] {
            assert!(!parse(args).unwrap().scratch, "{args:?}");
        }
        assert!(parse(&["--preview"]).is_err(), "the preview's threads");
        assert!(parse(&["--db", named.to_str().unwrap(), "--preview"]).is_ok());

        // Mine, at a path of the test's: nothing in it. No mail, no one, no signature.
        let args = Args::mine(dir.path().join("mine.sqlite"));
        let store = args.open().unwrap();
        assert!(store.is_empty().unwrap(), "no sample mail");
        assert!(store.mail_here().unwrap().is_empty(), "nor its contacts");
        for (language, signature) in store.signatures().unwrap() {
            assert_eq!(signature, "", "no sample signature ({language:?})");
        }
        assert_eq!(store.setting("initialized").unwrap().as_deref(), Some("1"));

        // What I put there is there for the next build that opens it, and nothing's added:
        // not if it has mail, and not if I've emptied it again.
        store
            .set_signature(spelling::Language::EnglishUs, "Mine")
            .unwrap();
        let file = dir.path().join("mail.json");
        std::fs::write(
            &file,
            r#"{"format":1,"messages":[{"mailbox":"inbox",
            "from":"a@example.com","received_at":"2026-01-01T10:00:00Z"}]}"#,
        )
        .unwrap();
        mail_file::load(&store, &file).unwrap();
        drop(store);
        let store = args.open().unwrap();
        assert_eq!(store.count(store::Mailbox::Inbox).unwrap(), 1);
        assert_eq!(
            store.signature(spelling::Language::EnglishUs).unwrap(),
            "Mine"
        );
        assert_eq!(
            store.signature(spelling::Language::Slovak).unwrap(),
            "",
            "none is given later either"
        );

        // The one named has the sample's mail and signatures, as before.
        let scratch = parse(&["--db", named.to_str().unwrap()]).unwrap();
        let store = scratch.open().unwrap();
        assert!(!store.is_empty().unwrap());
        assert_eq!(
            store.signature(spelling::Language::EnglishUs).unwrap(),
            "Best regards,\nMe"
        );
    }

    #[test]
    fn only_the_installed_app_opens_my_own_database() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(Into::into));
        let home = Path::new("/Users/me");
        for (exe, installed) in [
            ("/Applications/Waterway.app/Contents/MacOS/Waterway", true),
            (
                "/Users/me/Applications/Waterway.app/Contents/MacOS/Waterway",
                true,
            ),
            ("/Applications/Waterway 2.app/Contents/MacOS/Waterway", true),
            // What cargo builds, and the bundle made of it.
            ("/Users/me/projects/waterway/target/debug/waterway", false),
            ("/Users/me/projects/waterway/target/release/waterway", false),
            (
                "/Users/me/projects/waterway/target/release/bundle.noindex/Waterway.app/Contents/MacOS/Waterway",
                false,
            ),
            // Not an app in an Applications folder itself.
            ("/Applications/waterway", false),
            ("/Applications/MacOS/Waterway", false),
            (
                "/Applications/Waterway.app/Contents/Helpers/Waterway",
                false,
            ),
            (
                "/tmp/Applications/Waterway.app/Contents/MacOS/Waterway",
                false,
            ),
            (
                "/Users/other/Applications/Waterway.app/Contents/MacOS/Waterway",
                false,
            ),
            (
                "/Users/me/Desktop/Waterway.app/Contents/MacOS/Waterway",
                false,
            ),
        ] {
            assert_eq!(installed_at(Path::new(exe), home), installed, "{exe}");
        }
        assert!(!installed(), "the tests aren't: they're cargo's");

        // With no --db, as `cargo run` starts: refused, unless it's the installed app.
        let refused = parse(&[]).unwrap().only_installed_opens_mine(false);
        let error = format!("{:#}", refused.err().expect("refused"));
        assert!(error.contains("only the installed app"), "{error}");
        assert!(error.contains("--db PATH"), "{error}");
        assert!(parse(&[]).unwrap().only_installed_opens_mine(true).is_ok());

        // Mine named is mine all the same, however it's written, and so is what's beside it.
        let mine = Store::default_path();
        let folder = mine.parent().unwrap();
        let beside = folder.join("other.sqlite");
        let around = folder.join("Attachments/../mail.sqlite");
        let capitals = PathBuf::from(mine.to_str().unwrap().to_uppercase());
        for named in [&mine, &beside, &around, &capitals] {
            let args = parse(&["--db", named.to_str().unwrap()]).unwrap();
            assert!(!args.scratch, "never the sample's: {}", named.display());
            let refused = args.only_installed_opens_mine(false);
            assert!(refused.is_err(), "{}", named.display());
        }
        let args = parse(&["--db", around.to_str().unwrap()]).unwrap();
        assert_eq!(args.database, mine, "and logged where mine is");

        // Another is any build's.
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join("mail.sqlite");
        let args = parse(&["--db", scratch.to_str().unwrap()]).unwrap();
        assert!(args.scratch);
        assert!(args.only_installed_opens_mine(false).is_ok());
    }

    #[test]
    fn a_database_in_a_folder_is_told_however_its_path_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Mine");
        std::fs::create_dir(&folder).unwrap();
        let mine = folder.join("mail.sqlite");
        std::os::unix::fs::symlink(&folder, dir.path().join("link")).unwrap();
        let elsewhere = dir.path().join("Elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        for (path, within) in [
            ("Mine/mail.sqlite", true),
            ("Mine/other.sqlite", true),
            ("Mine/Attachments/7/file.pdf", true),
            ("Mine/../Mine/mail.sqlite", true),
            ("Elsewhere/../Mine/mail.sqlite", true),
            ("none/../Mine/mail.sqlite", true),
            ("link/mail.sqlite", true),
            ("link/new/mail.sqlite", true),
            ("MINE/MAIL.SQLITE", true),
            ("mine/new/mail.sqlite", true),
            ("Elsewhere/mail.sqlite", false),
            ("Mine2/mail.sqlite", false),
            ("mail.sqlite", false),
            ("Mine/../mail.sqlite", false),
        ] {
            let path = dir.path().join(path);
            assert_eq!(within_folder_of(&path, &mine), within, "{}", path.display());
        }
        // A folder that isn't there yet, as mine isn't before the first launch.
        let later = dir.path().join("Later/mail.sqlite");
        assert!(within_folder_of(&dir.path().join("later/x.sqlite"), &later));
        assert!(!within_folder_of(&elsewhere.join("x.sqlite"), &later));
        // A relative path is from where the app runs.
        assert!(!within_folder_of(Path::new("target/mail.sqlite"), &mine));
    }

    #[test]
    fn a_database_that_syncs_is_new_without_sample_mail_and_keeps_its_account() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("mail.sqlite");
        let args = |server: &str, user: &str, extra: &[&str]| {
            let mut args = vec!["--db", database.to_str().unwrap(), "--server", server];
            args.extend(["--user", user]);
            args.extend(extra);
            Args::parse(args.into_iter().map(Into::into))
        };
        assert!(args("http://127.0.0.1:18080", "me@example.com", &["--preview"]).is_err());
        let store = args("http://127.0.0.1:18080/", "me@example.com", &[])
            .unwrap()
            .open()
            .unwrap();
        assert!(store.is_empty().unwrap(), "no sample mail");
        let account = store::SyncAccount {
            server: "http://127.0.0.1:18080".into(),
            username: "me@example.com".into(),
        };
        assert_eq!(store.sync_account().unwrap(), Some(account));
        drop(store);
        let again = args("http://127.0.0.1:18080", "me@example.com", &[]).unwrap();
        again.open().expect("the same account opens it again");
        let other = args("http://127.0.0.1:18080", "friend@example.com", &[]).unwrap();
        let error = other.open().err().expect("another account is refused");
        assert!(format!("{error:#}").contains("syncs with me@example.com"));

        let sample = dir.path().join("sample.sqlite");
        let open = |extra: &[&str]| {
            let mut args = vec!["--db", sample.to_str().unwrap()];
            args.extend(extra);
            Args::parse(args.into_iter().map(Into::into))
                .unwrap()
                .open()
        };
        open(&[]).unwrap();
        let error = open(&[
            "--server",
            "http://127.0.0.1:18080",
            "--user",
            "me@example.com",
        ])
        .err()
        .expect("a database with sample mail doesn't sync");
        assert!(format!("{error:#}").contains("mail of its own"));
    }

    #[test]
    fn the_environments_account_syncs_a_new_database_and_leaves_others_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let account = store::SyncAccount::new("http://127.0.0.1:18080", "e2e@example.com");
        let open = |name: &str, env_account: Option<&store::SyncAccount>| {
            let mut args = Args::parse(
                ["--db", dir.path().join(name).to_str().unwrap()]
                    .into_iter()
                    .map(Into::into),
            )
            .unwrap();
            args.env_account = env_account.cloned();
            args.open().unwrap()
        };
        let synced = open("new.sqlite", Some(&account));
        assert_eq!(synced.sync_account().unwrap(), Some(account.clone()));
        assert!(synced.is_empty().unwrap(), "no sample mail");
        drop(synced);
        let again = open("new.sqlite", Some(&account));
        assert_eq!(again.sync_account().unwrap(), Some(account.clone()));

        drop(open("sample.sqlite", None));
        let sample = open("sample.sqlite", Some(&account));
        assert_eq!(sample.sync_account().unwrap(), None, "its mail stays");
        assert!(!sample.is_empty().unwrap());

        let bad = store::SyncAccount::new("ftp://example.com", "e2e@example.com");
        let refused = open("bad.sqlite", Some(&bad));
        assert_eq!(refused.sync_account().unwrap(), None, "opened anyway");
    }

    #[test]
    fn my_picture_and_signatures_are_given_with_the_sample_mail_or_a_files() {
        let dir = tempfile::tempdir().unwrap();
        let picture = dir.path().join("avatar.jpg");
        image::RgbImage::from_pixel(400, 300, image::Rgb([30, 120, 200]))
            .save_with_format(&picture, image::ImageFormat::Jpeg)
            .unwrap();
        let signatures = dir.path().join("signatures.json");
        std::fs::write(&signatures, r#"{"en_US": "--\nMe"}"#).unwrap();
        let file = dir.path().join("mail.json");
        std::fs::write(
            &file,
            r#"{"format":1,"messages":[{"mailbox":"inbox",
            "from":"a@example.com","received_at":"2026-01-01T10:00:00Z"}]}"#,
        )
        .unwrap();
        // Whether I have a picture, and my English signature.
        let open = |name: &str, mail: Option<&PathBuf>, mine: (&PathBuf, &PathBuf)| {
            let args = Args {
                scratch: true,
                mail: mail.cloned(),
                my_picture: Some(mine.0.clone()),
                my_signatures: Some(mine.1.clone()),
                ..Args::mine(dir.path().join(name))
            };
            let store = args.open().unwrap();
            let pictured = store.me().unwrap().unwrap().has_picture;
            (
                pictured,
                store.signature(spelling::Language::EnglishUs).unwrap(),
            )
        };
        let given = (true, "--\nMe".to_string());
        let mine = (&picture, &signatures);
        assert_eq!(
            open("sample.sqlite", None, mine),
            given,
            "with the sample mail"
        );
        assert_eq!(
            open("file.sqlite", Some(&file), mine),
            given,
            "with a file's"
        );
        let none = (&dir.path().join("none.jpg"), &dir.path().join("none.json"));
        assert_eq!(
            open("none.sqlite", None, none),
            (false, "Best regards,\nMe".to_string()),
            "none read: the sample's, opened anyway"
        );
    }

    #[test]
    fn a_failed_import_can_be_retried_on_the_same_database() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mail.json");
        let args = Args {
            scratch: true,
            mail: Some(file.clone()),
            ..Args::mine(dir.path().join("mail.sqlite"))
        };
        assert!(args.open().is_err());
        let store = Store::open(&args.database).unwrap();
        assert_eq!(store.setting("initialized").unwrap(), None);
        std::fs::write(
            file,
            r#"{"format":1,"messages":[{"mailbox":"inbox",
            "from":"a@example.com","received_at":"2026-01-01T10:00:00Z"}]}"#,
        )
        .unwrap();
        args.open().unwrap();
        assert_eq!(store.count(store::Mailbox::Inbox).unwrap(), 1);
        assert_eq!(store.setting("initialized").unwrap().as_deref(), Some("1"));
    }
}

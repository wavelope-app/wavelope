//! The database vacuumed as the app starts (`vacuuming.rs`), once a lot of it is free. Its screen
//! in the main window, held there (`vacuuming::hold`) to see that the keys and the menu bar's
//! items do nothing meanwhile, that ⌘W closes it and the Dock's icon brings it back, in the
//! light and the dark (`vacuuming.png`, `vacuuming-dark.png`). Let go, the space is given back,
//! and Sort through is in its place, the keys going to it. `vacuum-quit`: quitting while it
//! vacuums stops it, nothing changed, and it's due again. A VACUUM interrupted as it runs is
//! tested by cargo test (`recovery/tests.rs`), and the VM's `vacuum` takes a real one's time.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::Action;

use super::{Checked, FRAME, Ui};
use crate::keys::{ShowContacts, ShowSettings};
use crate::store::StoreContext as _;
use crate::theme::{self, ThemeMode};

/// Makes a lot of the database free, as a lot of mail deleted at once leaves it: 80 MiB written
/// and dropped, beside 120 MiB that stay, for the screen to say what it would of a database
/// that has grown over the years.
pub fn free_space(db: &Path) {
    let connection = crate::store::connect(db).expect("open the database");
    connection
        .execute_batch(
            "CREATE TABLE kept (b BLOB);
             CREATE TABLE gone (b BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 120)
               INSERT INTO kept SELECT zeroblob(1048576) FROM n;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 80)
               INSERT INTO gone SELECT zeroblob(1048576) FROM n;
             DROP TABLE gone;",
        )
        .expect("make space free");
}

/// The database's free pages.
fn free(ui: &Ui) -> String {
    ui.sql("select freelist_count from pragma_freelist_count()")
}

/// Whether a vacuum is due, as the app asks as it starts.
fn due(ui: &mut Ui) -> bool {
    ui.cx.update(|cx| {
        let due = crate::recovery::vacuum_due(cx.store());
        due.expect("see whether to vacuum").is_some()
    })
}

/// Waits on the real clock (the vacuum runs on a thread of its own) till `done`, the window
/// drawn as it goes: whether it was, within `within`.
#[allow(clippy::disallowed_methods)] // A thread of the app's, on the real clock.
fn until(ui: &mut Ui, within: Duration, done: impl Fn(&Ui) -> bool) -> bool {
    let started = Instant::now();
    while !done(ui) {
        if started.elapsed() > within {
            return false;
        }
        std::thread::sleep(FRAME);
        ui.settle();
    }
    true
}

/// Picks a menu bar item with the vacuum's window in front, as macOS does: it's enabled, the
/// app's own actions taking it (`App::is_action_available`: the window has nothing that does,
/// where the main window's `Root` would), and dispatched there. Whether it was.
fn menu(ui: &mut Ui, action: &dyn Action) -> bool {
    let enabled = ui.cx.update(|cx| cx.is_action_available(action));
    if enabled {
        ui.cx
            .update_window(ui.window, |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx)
            })
            .expect("the window");
        ui.settle();
    }
    enabled
}

fn set_theme(ui: &mut Ui, mode: ThemeMode) {
    ui.cx
        .update_window(ui.window, |_, window, cx| theme::set_mode(mode, window, cx))
        .expect("the window");
    ui.settle();
}

pub fn run(ui: &mut Ui) -> Checked {
    ui.step("A database a lot of which is free opens on the vacuum's screen, and no list");
    let showed = ui.log_has("showed vacuuming");
    ui.check("it shows it's vacuuming", showed)?;
    let main = ui
        .cx
        .update(|cx| crate::root::main_window_open(cx).is_some());
    ui.check("not the main window's page yet", !main)?;
    let listed = ui.log_has("emails in inbox");
    ui.check("no list loaded", !listed)?;
    let windows = ui.windows();
    ui.equals("one window", windows, 1)?;
    ui.wait(Duration::from_millis(500));
    ui.shot("vacuuming");

    ui.step("The keys and the menu bar's items do nothing to the mail meanwhile");
    let inbox = ui.sql("select count(*) from threads where mailbox = 'inbox'");
    ui.log_mark();
    ui.key("j a shift-g 0 / cmd-n cmd-,");
    let settings = menu(ui, &ShowSettings);
    ui.check("Settings… is there", settings)?;
    let contacts = menu(ui, &ShowContacts);
    ui.check("and Contacts", contacts)?;
    for (line, what) in [
        ("archived email", "nothing archived"),
        ("selected email", "nothing selected"),
        ("more menu", "no ⋮ menu"),
        ("opened compose", "nothing to write in"),
        ("showed settings", "no Settings"),
        ("showed tab", "no tab"),
        ("opened the main window again", "no other window"),
    ] {
        let logged = ui.log_since(line);
        ui.check(what, !logged)?;
    }
    let windows = ui.windows();
    ui.equals("still the one window", windows, 1)?;
    let still = ui.sql("select count(*) from threads where mailbox = 'inbox'");
    ui.equals("the mail as it was", still, inbox)?;

    ui.step("⌘W closes its window, and it goes on; the Dock's icon brings the screen back");
    ui.key_logs("cmd-w", "⌘W closes it", "closed the main window")?;
    let windows = ui.windows();
    ui.equals("no window open", windows, 0)?;
    ui.log_mark();
    ui.click_in_dock();
    let opened = ui.log_since("opened the main window again");
    ui.check("the Dock's icon opens it again", opened)?;
    let showed = ui.log_since("showed vacuuming");
    ui.check("on the vacuum's screen", showed)?;
    let windows = ui.windows();
    ui.equals("one window", windows, 1)?;

    ui.step("In the dark");
    set_theme(ui, ThemeMode::Dark);
    ui.wait(Duration::from_millis(700));
    ui.shot("vacuuming-dark");
    set_theme(ui, ThemeMode::Light);

    ui.step("Let go, it's done: the space given back, and Sort through in its place");
    let before = free(ui);
    ui.check(
        "a lot of it free till then",
        before.parse::<u64>().unwrap_or(0) > 10_000,
    )?;
    ui.log_mark();
    if let Some(go) = ui.vacuum.take() {
        go.send(()).ok();
    }
    let done = until(ui, Duration::from_secs(30), |ui| {
        ui.log_since("vacuumed the database: ")
    });
    ui.check("vacuumed, saying how much it gave back", done)?;
    let loaded = ui.log_since("loaded 10 emails in inbox");
    ui.check("then Sort through's list loads", loaded)?;
    let main = ui
        .cx
        .update(|cx| crate::root::main_window_open(cx).is_some());
    ui.check("in the same window, the main window now", main)?;
    let windows = ui.windows();
    ui.equals("one window", windows, 1)?;
    let after = free(ui);
    ui.equals("nothing free", after.as_str(), "0")?;
    let due = due(ui);
    ui.check("not due any more", !due)?;
    ui.log_mark();
    ui.key("j");
    let moved = ui.log_since("selected email ");
    ui.check("j moves down the list: the keys go to it", moved)?;
    ui.shot("vacuumed");
    Ok(())
}

pub fn quit(ui: &mut Ui) -> Checked {
    ui.step("Quitting while it vacuums stops it: nothing changed, and it's due again");
    let showed = ui.log_has("showed vacuuming");
    ui.check("it shows it's vacuuming", showed)?;
    let before = free(ui);
    // What quitting does first (`main`'s `on_app_quit`).
    ui.cx.update(crate::vacuuming::stop);
    ui.settle();
    let stopped = ui.log_has("stopped vacuuming as the app quit: nothing changed");
    ui.check("stopped, saying so", stopped)?;
    let vacuumed = ui.log_has("vacuumed the database");
    ui.check("not vacuumed", !vacuumed)?;
    let after = free(ui);
    ui.equals("as much free as before", after, before)?;
    let due = due(ui);
    ui.check("due again at the next launch", due)
}

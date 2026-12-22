//! The database vacuumed as the app starts, when that gives back enough of it
//! (`recovery::vacuum_due`: a quarter of the file free, and at least 64 MiB, which a lot of mail
//! deleted at once leaves), on a screen of its own. A VACUUM rewrites the whole file and has the
//! write lock till it's done, so nothing that writes runs meanwhile. The main window opens on
//! this screen, with no list, no tabs and no keys: its `Root` is made once it's done
//! (`crate::main_root`), and the sync and the Trash's purge wait for it (`crate::started`).
//!
//! The screen is a drawing in `empty.rs`'s manner (a broom sweeping the dust away from a
//! database, `assets/vacuum.svg`), moving while it runs, over what it's doing and what it gives
//! back. VACUUM says nothing of how far it's got, so nothing here claims to.
//!
//! ⌘W and the close button close the window, and it goes on. The Dock's icon and the menu bar's
//! items bring the screen back till it's done (`show`), and do nothing else. Done with the window
//! closed, the app runs on without one, as after ⌘W. ⌘Q interrupts it (`stop`): SQLite rolls it
//! back, nothing has changed, and it's due again at the next launch.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, FocusHandle, FontWeight, Global, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, WindowOptions, div, px,
    svg,
};

use crate::empty;
use crate::keys::CloseWindow;
use crate::recovery::{self, Due};
use crate::theme::{self, Theme, theme, ui_px};
use crate::ui;

/// What the screen says it's doing.
pub const HEADING: &str = "Tidying up the database";

/// What the screen says it gives back, and then, on a line of its own, that the mail is coming
/// (`COMING`).
pub fn words(due: Due) -> String {
    format!(
        "Giving back {} of the {} it takes.",
        recovery::size(due.free),
        recovery::size(due.size)
    )
}

pub const COMING: &str = "Your mail will be here in a moment.";

/// The vacuum running: the window showing it, and what `stop` interrupts.
struct Running {
    /// The window showing it (closed since, maybe: ⌘W).
    window: AnyWindowHandle,
    due: Due,
    /// Its connection's, to interrupt it, once it has one.
    interrupt: Arc<Mutex<Option<recovery::InterruptHandle>>>,
    /// Asked to stop: the thread doesn't begin the VACUUM if it hasn't yet.
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<Vacuumed>>>,
}

impl Global for Running {}

/// What a vacuum did: the database's size before and after it, and how long it took.
struct Vacuumed {
    before: u64,
    after: u64,
    took: chrono::Duration,
}

impl Vacuumed {
    fn log(&self) {
        log::info!(
            "vacuumed the database: {} to {} in {:.1} s",
            recovery::size(self.before),
            recovery::size(self.after),
            self.took.num_milliseconds() as f64 / 1000.
        );
    }
}

/// Vacuums the database at `path` on a thread of its own, and opens the main window on its
/// screen: once it's done, the window is the main window, on Sort through, and the sync starts.
pub fn start(due: Due, path: PathBuf, options: WindowOptions, cx: &mut App) -> AnyWindowHandle {
    let interrupt = Arc::new(Mutex::new(None));
    let stopping = Arc::new(AtomicBool::new(false));
    let (done, finished) = async_channel::bounded::<()>(1);
    let thread = {
        let (interrupt, stopping) = (interrupt.clone(), stopping.clone());
        std::thread::Builder::new()
            .name("vacuum".into())
            .spawn(move || {
                let result = vacuum(&path, due, &interrupt, &stopping);
                done.send_blocking(()).ok();
                result
            })
            .expect("failed to start the vacuum")
    };
    let window = open(due, options, cx);
    cx.set_global(Running {
        window,
        due,
        interrupt,
        stopping,
        thread: Some(thread),
    });
    cx.spawn(async move |cx| {
        finished.recv().await.ok();
        cx.update(finish);
    })
    .detach();
    window
}

/// The vacuum, on its thread: on a connection of its own (`store::connect`'s, so the archive
/// has the database it rewrites).
fn vacuum(
    path: &Path,
    due: Due,
    interrupt: &Mutex<Option<recovery::InterruptHandle>>,
    stopping: &AtomicBool,
) -> Result<Vacuumed> {
    let connection = crate::store::connect(path)?;
    *interrupt.lock().unwrap() = Some(connection.get_interrupt_handle());
    #[cfg(feature = "ui-tests")]
    held(stopping);
    if stopping.load(Ordering::Acquire) {
        bail!("stopped before it began");
    }
    let began = chrono::Utc::now();
    let after = recovery::vacuum(&connection, path)?;
    Ok(Vacuumed {
        before: due.size,
        after,
        took: chrono::Utc::now() - began,
    })
}

/// Opens a window on the vacuum's screen, where the main window would open.
fn open(due: Due, options: WindowOptions, cx: &mut App) -> AnyWindowHandle {
    crate::open_as_main_window(options, cx, |window, cx| Vacuuming::new(due, window, cx)).into()
}

/// Whether `window` is still open.
fn is_open(window: AnyWindowHandle, cx: &App) -> bool {
    (cx.windows().iter()).any(|open| open.window_id() == window.window_id())
}

/// The vacuum done: its window, if it's open, is the main window now, on Sort through, and what
/// runs on as the app does starts.
fn finish(cx: &mut App) {
    if !cx.has_global::<Running>() {
        return;
    }
    let mut running = cx.remove_global::<Running>();
    match running.thread.take().map(JoinHandle::join) {
        Some(Ok(Ok(vacuumed))) => vacuumed.log(),
        Some(Ok(Err(error))) => log::error!("failed to vacuum the database: {error:#}"),
        Some(Err(_)) | None => log::error!("failed to vacuum the database: its thread panicked"),
    }
    let window = running.window;
    if is_open(window, cx) {
        window
            .update(cx, |_, window, cx| {
                window.replace_root(cx, crate::main_root);
            })
            .ok();
        crate::become_main_window(window, cx);
    }
    crate::started(cx);
}

/// While the database is being vacuumed, its screen in front, opened again if it was closed (the
/// Dock's icon, the menu bar's items for the main window): whether it is.
pub fn show(cx: &mut App) -> bool {
    let Some(running) = cx.try_global::<Running>() else {
        return false;
    };
    let (window, due) = (running.window, running.due);
    let window = if is_open(window, cx) {
        window
    } else {
        let window = open(due, crate::main_window_now(cx), cx);
        cx.global_mut::<Running>().window = window;
        log::info!("opened the main window again");
        window
    };
    if !crate::off_screen() {
        window
            .update(cx, |_, window, _| window.activate_window())
            .ok();
    }
    true
}

/// The window showing the vacuum, while it runs and it's open (the off-screen tests draw it).
#[cfg(feature = "ui-tests")]
pub fn window(cx: &App) -> Option<AnyWindowHandle> {
    let window = cx.try_global::<Running>()?.window;
    is_open(window, cx).then_some(window)
}

/// As the app quits: the vacuum interrupted, and waited for. SQLite rolls it back, and it's due
/// again at the next launch.
pub fn stop(cx: &mut App) {
    if !cx.has_global::<Running>() {
        return;
    }
    let mut running = cx.remove_global::<Running>();
    running.stopping.store(true, Ordering::Release);
    let Some(thread) = running.thread.take() else {
        return;
    };
    // An interrupt stops what's running then, not a statement begun just after it: again, till
    // the thread is done.
    while !thread.is_finished() {
        if let Some(interrupt) = running.interrupt.lock().unwrap().as_ref() {
            interrupt.interrupt();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    match thread.join() {
        // Done before it was stopped.
        Ok(Ok(vacuumed)) => vacuumed.log(),
        // Interrupted, or stopped before it began: rolled back either way.
        Ok(Err(error)) => {
            log::debug!("the vacuum stopped: {error:#}");
            log::info!("stopped vacuuming as the app quit: nothing changed");
        }
        Err(_) => log::error!("failed to vacuum the database: its thread panicked"),
    }
}

/// Off screen, the next vacuum waits, once it has its connection, till what this returns is sent
/// to (or dropped), for a scenario to see its screen first (`ui_tests/vacuum.rs`).
#[cfg(feature = "ui-tests")]
pub fn hold() -> std::sync::mpsc::Sender<()> {
    let (go, wait) = std::sync::mpsc::channel();
    *HOLD.lock().unwrap() = Some(wait);
    go
}

#[cfg(feature = "ui-tests")]
static HOLD: Mutex<Option<std::sync::mpsc::Receiver<()>>> = Mutex::new(None);

/// Held (`hold`): waits for the go-ahead, or to be stopped.
#[cfg(feature = "ui-tests")]
fn held(stopping: &AtomicBool) {
    let Some(wait) = HOLD.lock().unwrap().take() else {
        return;
    };
    while !stopping.load(Ordering::Acquire) {
        match wait.recv_timeout(Duration::from_millis(10)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            _ => return,
        }
    }
}

// MARK: The screen

/// The main window's view while the database is vacuumed.
pub struct Vacuuming {
    due: Due,
    focus: FocusHandle,
    title_bar: ui::TitleBar,
    /// When it showed: the drawing moves from then.
    began: Instant,
}

impl Vacuuming {
    fn new(due: Due, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        log::info!("showed vacuuming");
        Self {
            due,
            focus,
            title_bar: ui::TitleBar::default(),
            began: crate::now(cx),
        }
    }

    /// ⌘W: the window closes (as the main window does), and the vacuum goes on.
    fn close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if crate::closing_main_window(window, cx) {
            window.remove_window();
        }
    }
}

impl Render for Vacuuming {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let since = crate::now(cx).saturating_duration_since(self.began);
        window.request_animation_frame();
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .font_family(theme::SANS)
            // Its toolbar, with nothing on it: it moves the window, as the main window's does.
            .child(
                self.title_bar.on(div()
                    .id("toolbar")
                    .flex_none()
                    .w_full()
                    .h(px(ui::TOOLBAR_HEIGHT))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    // A little above the window's middle, as the toolbar's height is.
                    .pb(px(ui::TOOLBAR_HEIGHT))
                    .child(drawing(since.as_secs_f32(), &theme))
                    .child(
                        div()
                            .mt(px(18.))
                            .text_size(ui_px(22.))
                            .line_height(ui_px(30.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(HEADING),
                    )
                    .child(
                        div()
                            .mt(px(6.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .text_size(ui_px(15.))
                            .line_height(ui_px(22.))
                            .text_color(theme.secondary_text)
                            .child(words(self.due))
                            .child(COMING),
                    ),
            )
    }
}

// MARK: The drawing

/// How long a stroke of the broom takes, there and back, in seconds.
const STROKE: f32 = 1.4;
/// How far the broom goes each way, and the dust it sweeps away, in pixels.
const SWEEP: f32 = 3.;
const DUST_GOES: f32 = 12.;

/// The drawing's inks: what's paper, its color (Sort through's: the in-tray swept clean is its
/// drawing too), faint behind it, and its lines.
#[derive(Clone, Copy)]
enum Ink {
    Tint,
    Paper,
    Accent,
    Line,
}

impl Ink {
    fn color(self, theme: &Theme) -> Hsla {
        match self {
            Ink::Paper => theme.sheet,
            Ink::Tint | Ink::Accent => theme.sort_through.stroke,
            Ink::Line => theme.icon,
        }
    }
}

/// The drawing split into its groups: what stays, the dust (each speck a layer of its own,
/// swept away in turn), and the broom.
struct Layers {
    still: Vec<(Ink, String)>,
    dust: Vec<String>,
    broom: Vec<(Ink, String)>,
}

static LAYERS: LazyLock<Layers> = LazyLock::new(|| {
    let source = include_str!("../assets/vacuum.svg");
    let inked = |prefix: &str| {
        [
            (Ink::Tint, "tint"),
            (Ink::Paper, "paper"),
            (Ink::Accent, "accent"),
            (Ink::Line, "line"),
        ]
        .into_iter()
        .filter_map(|(ink, id)| empty::groups(source, &format!("{prefix}{id}")).map(|l| (ink, l)))
        .collect()
    };
    Layers {
        still: inked(""),
        dust: (1..)
            .map_while(|speck| empty::groups(source, &format!("dust-{speck}")))
            .collect(),
        broom: inked("broom-"),
    }
});

/// The drawing, `seconds` after the screen showed: the broom going to and fro, and a speck of
/// dust swept off with each stroke, fading as it goes.
fn drawing(seconds: f32, theme: &Theme) -> AnyElement {
    let layers = &*LAYERS;
    let stroke = (seconds / STROKE).fract();
    let layer = |source: &'static str, color: Hsla, x: f32, y: f32| {
        svg()
            .data(source.as_bytes())
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(empty::WIDTH))
            .h(px(empty::HEIGHT))
            .text_color(color)
    };
    let specks = layers.dust.len().max(1) as f32;
    div()
        .relative()
        .flex_none()
        .w(px(empty::WIDTH))
        .h(px(empty::HEIGHT))
        .children(
            (layers.still.iter()).map(|(ink, source)| layer(source, ink.color(theme), 0., 0.)),
        )
        .children(layers.dust.iter().enumerate().map(|(speck, source)| {
            let gone = (stroke + speck as f32 / specks).fract();
            // In quickly, then fading as it goes.
            let opacity = (1. - gone) * (gone * 6.).min(1.);
            let color = Ink::Line.color(theme).opacity(opacity);
            layer(source, color, DUST_GOES * gone, -3. * gone)
        }))
        .children((layers.broom.iter()).map(|(ink, source)| {
            let x = SWEEP * (stroke * TAU).sin();
            layer(source, ink.color(theme), x, 0.)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawing_has_what_stays_a_broom_and_dust_and_nothing_else() {
        let layers = &*LAYERS;
        assert_eq!(layers.still.len(), 4);
        assert_eq!(layers.broom.len(), 3);
        assert_eq!(layers.dust.len(), 3);
        let source = include_str!("../assets/vacuum.svg");
        let groups = source.matches("<g ").count();
        let drawn = (layers.still.iter().chain(&layers.broom))
            .map(|(_, layer)| layer)
            .chain(&layers.dust)
            .map(|layer| layer.matches("<g ").count())
            .sum::<usize>();
        assert_eq!(groups, drawn);
    }

    #[test]
    fn it_says_what_it_gives_back_of_how_much() {
        let due = Due {
            size: 1_200_000_000,
            free: 480_000_000,
        };
        assert_eq!(words(due), "Giving back 480 MB of the 1.2 GB it takes.");
    }
}

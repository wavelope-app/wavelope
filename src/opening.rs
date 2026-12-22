//! What's opened outside Waterway, by macOS's `open`: a link in the browser, a file in its app.
//! Off screen, under the tests, nothing is. The e2e test sets `WATERWAY_OPEN_IN_BACKGROUND`, so
//! what opens doesn't take the keyboard from Waterway.

use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result};

/// Opens `url`, one `rich::external_link` allows, in its default app.
pub fn url(url: &str) -> Result<()> {
    anyhow::ensure!(crate::rich::external_link(url), "not a link to open");
    let mut command = command();
    command.arg(url);
    run(command)
}

/// Opens the file at `path` (absolute) in the app at `app`, or in its own.
pub fn file(path: &Path, app: Option<&Path>) -> Result<()> {
    let mut command = command();
    if let Some(app) = app {
        command.arg("-a").arg(app);
    }
    command.arg(path);
    run(command)
}

fn command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    if std::env::var_os("WATERWAY_OPEN_IN_BACKGROUND").is_some() {
        command.arg("-g");
    }
    command
}

/// Runs `command`, and waits for it on a thread of its own: not waited for, it would stay a
/// zombie for as long as the app runs.
fn run(mut command: Command) -> Result<()> {
    if crate::off_screen() {
        return Ok(());
    }
    let mut child = command.spawn().context("running open")?;
    std::thread::spawn(move || match child.wait() {
        Ok(status) if !status.success() => log::warn!("open failed ({status})"),
        Ok(_) => {}
        Err(error) => log::warn!("failed to wait for open: {error}"),
    });
    Ok(())
}

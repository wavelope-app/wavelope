//! What's opened outside Wavelope, by macOS's `open`: a link in the browser, a file in its app.
//! Off screen, under the tests, nothing is. The e2e test sets `WAVELOPE_OPEN_IN_BACKGROUND`, so
//! what opens doesn't take the keyboard from Wavelope.

use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, ensure};
use gpui::{App, Task};

use crate::LogErr;

/// Opens `url`, one `rich::external_link` allows, in its default app. `open` is waited for on a
/// thread of its own (not waited for, it would stay a zombie for as long as the app runs), and
/// what it couldn't open is logged.
pub fn url(url: &str) -> Result<()> {
    ensure!(crate::rich::external_link(url), "not a link to open");
    if crate::off_screen() {
        return Ok(());
    }
    let mut command = command();
    command.arg(url);
    std::thread::spawn(move || run(command).log_err("open a link"));
    Ok(())
}

/// Opens the file at `path` (absolute) in the app at `app`, or in its own: what came of it once
/// `open` is done.
pub fn file(path: &Path, app: Option<&Path>, cx: &App) -> Task<Result<()>> {
    if crate::off_screen() {
        return Task::ready(Ok(()));
    }
    let mut command = command();
    if let Some(app) = app {
        command.arg("-a").arg(app);
    }
    command.arg(path);
    cx.background_executor().spawn(async move { run(command) })
}

fn command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    if std::env::var_os("WAVELOPE_OPEN_IN_BACKGROUND").is_some() {
        command.arg("-g");
    }
    command
}

/// Runs `command` to its end. Failed, why, as `open` says it (`No application knows how to open
/// …`), without the error's details after it.
fn run(mut command: Command) -> Result<()> {
    let output = command.output().context("running open")?;
    let said = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "{}", reason(&said));
    Ok(())
}

/// The first sentence of what `open` said.
fn reason(said: &str) -> &str {
    let line = said.trim().lines().next().unwrap_or_default();
    let line = line.split(" (Error").next().unwrap_or(line);
    match line.trim() {
        "" => "macOS couldn't open it",
        line => line.trim_end_matches('.'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_out_is_opened() {
        assert!(url("file:///etc/passwd").is_err());
        assert!(url("javascript:alert(1)").is_err());
        assert!(url("-a Terminal").is_err());
    }

    #[test]
    fn a_failure_says_why_in_a_sentence() {
        let said = "No application knows how to open /tmp/a.xyz (Error Domain=NSOSStatusErrorDomain \
                    Code=-10814 \"kLSApplicationNotFoundErr\").\n";
        assert_eq!(reason(said), "No application knows how to open /tmp/a.xyz");
        assert_eq!(
            reason("The file /tmp/a does not exist.\n"),
            "The file /tmp/a does not exist"
        );
        assert_eq!(reason("\n"), "macOS couldn't open it");
    }
}

---
name: wavelope-ui-tests
description: Write, run or debug Wavelope off-screen gpui tests and macOS VM scenarios, including sample mail, screenshots and debug log assertions.
---

# Test Wavelope's UI

For a UI change or a phase, load the shared `macos-vm-e2e` skill and run `script/vm/start` at the start of the work. Another project uses the same VM. Let the kit wait for its lock and leave the VM up.

## Choose where the check belongs

- Test pure logic with `cargo test`, in `core/` beside the code (`cargo test -p wavelope-core`). Use a scratch `Store` for actions and undo. What the app's own tests need of the core's test helpers is behind its `test-support` feature.
- Default to `src/ui_tests/` for UI behavior. See `src/ui_tests.rs` for the harness. Run `script/ui-test --list` or `script/ui-test <scenario>` locally. Look in `target/ui-tests/<scenario>/` for the log and pictures.
- Use the VM for macOS text input, keyboard layouts, real double-clicks, window activation, blur, Preview, the system pasteboard and real-clock checks. Read `scenarios=` and `core=` in `script/e2e/run`. Never execute that script locally, even to list scenarios, unless asked. Run `script/vm/e2e <scenario>` while fixing a failure.
- Before finishing a UI change run the entire `script/ui-test` suite, then `script/vm/e2e core` and affected non-core scenarios. Before merging a phase run `script/vm/e2e full`. Inspect screenshots in `target/e2e-vm/<timestamp>/` even on success. Use `--record` only for one or two failing scenarios that need preceding frames. Recording fills the VM's memory.

## Write a reproducible scenario

Each scenario gets a new database with the sample mail. Extend the relevant scenario and check the steps that reach the starting state. Only add a scenario to core for essential behavior or something only macOS can exercise.

- Set `WAVELOPE_DEBUG=1` for logs on stderr. Search both suites before changing `core/src/sample.rs` or log output. Keep the wording stable and update dependent checks together. Tests rely on mailbox counts and order, archive pagination, sender flags, recipients and thread membership, including the held-out invoice.
- Log what helps in real use with `log::info!`, `debug!`, `warn!` or `error!` (`core/src/app_log.rs`). Those lines reach `debug_log` word for word, so tests read them, and they go to the log file too. Keep positions, keystrokes, animations and anything typed, linked or secret in `debug_log` alone. Off screen, each scenario's file is `target/ui-tests/<scenario>/Wavelope.log`. In the VM it's beside the scenario's database (`file_log_has`).
- For a click, use `layout::log_position` (`WHAT at X,Y`, logged when the position changes). For a lost key, distinguish arrival (`input N KIND` in `src/input_log.rs`) from dispatch (`keys::log_keystrokes`, e.g. `key enter: mail_list::OpenSelected` or `nothing` in `app.log`). The driver relies on arrival to decide whether to retry. VM keys use physical key codes. Check that composing restores the U.S. layout after a switch, especially from Slovak.
- Off screen, use `Ui::wait` to draw frames every 16 ms before asserting or capturing motion. Use `Ui::advance` to jump a timer. Never run AppKit's run loop or drain the main queue. That can put the window on the operator's screen. Focus and blur callbacks need the VM.

## Keep the shared kit in sync

Wavelope owns `script/e2e/config.sh`, scenarios and helpers in `script/e2e/run`, and the app side in `src/input_log.rs`. Follow the shared skill's `references/app-contract.md`. Never edit `script/e2e/kit/` in place. Resolve the shared skill's symlink and edit its `kit/` in the dotfiles repo. Mention those edits and leave them uncommitted unless asked. From the skill, run `bin/vendor <root>` for Wavelope and each other project that vendors it (`--check` compares copies). Run both suites before committing the vendored changes in each project.

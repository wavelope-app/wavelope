# Working on Wavelope

[README.md](README.md) describes the app, keyboard shortcuts and [source tree](README.md#code). [TASK.md](TASK.md) is the brief. Keep [WORK.md](WORK.md) current as you go. Move completed items from Pending to Done, record decisions and test results, and commit and push it with the work. Put ad hoc write-ups (findings, plans, notes on a tool) in `doc/`.

## Start here

Read the skills that apply. Claude Code uses `.claude/skills/` and Codex links to the same files from `.agents/skills/`. Keep feature descriptions in the README and exact log strings in the tests.

- [wavelope-store](.claude/skills/wavelope-store/SKILL.md) covers SQLite migrations, filing, contacts, drafts, undo and the sync queue.
- [wavelope-ui](.claude/skills/wavelope-ui/SKILL.md) covers gpui, keyboard and mouse input, navigation, drawing and animations.
- [wavelope-ui-tests](.claude/skills/wavelope-ui-tests/SKILL.md) covers off-screen and VM scenarios, fixtures and debug logs. For UI changes or a phase, load `macos-vm-e2e` too and run `script/vm/start` **when work begins**. Leave the shared VM running unless asked to stop it.

## Keep the core apart from the screens

- Two crates: `core/` (`wavelope-core`) is the store, sync, parsing, rich text, spelling, addresses and what's done to mail, and `src/` is the Mac app in gpui. An iPhone app, or a move to Rune, would be built on the same core, so it stays free of any UI framework.
- Put logic in the core, with its tests, and only drawing, input, windows and macOS's own services in `src/`. If a rule would hold on an iPhone too (what an action does, what asks first, how something is parsed, counted or named), it's the core's. Split a feature that has both: a module of the same name in each crate.
- The core never takes a context, a window or a callback into the UI. It takes `&Store` and plain values and returns what happened, and the app emits events, animates and redraws from that. Long work is a plain function the app runs in the background, or a thread that reports through a channel (`sync::start`).
- Keep what only macOS has behind `cfg(target_os = "macos")` in the core, with an answer for elsewhere. Make public only what a front end calls.

## Protect the operator

- Use `--db <scratch path>` for manual runs. Never use the real database. Keep personal details and `references/mail/` out of Git. Use `Me <me@example.com>` in code, samples and tests.
- Gate images and the original web view through `Store::remote_content`. Only outgoing mail and approved, unblocked senders may load remote content. Fail closed on errors.
- Never run `script/e2e/run` on this Mac, even with `--list`, unless explicitly asked. Use `script/vm/e2e`. Never drive the operator's preview with synthetic input.
- Make design mockups as standalone HTML files in `references/`, like `frame.html`. Avoid design canvases, artifacts and published pages.

## Commit and verify

- Work on `main`, commit and push there unless asked otherwise. For a phase from TASK.md, create `phase-<number>` from `main` and push that branch. Commit each independent feature with its tests, e2e checks and README updates. Commit WORK.md separately at the end of the phase.
- Before **each commit**, run `cargo fmt`, `cargo fmt --check`, `cargo clippy --all-targets` and `cargo clippy --all-targets --features ui-tests`. After a change in `core/`, run `script/check-core` too. Fix warnings. Keep Rust comments within 100 columns. Never edit or reformat `SCHEMA` or shipped migrations.
- Write Markdown without a fixed line width. Put each paragraph, list item and table row on one line and let the editor wrap it. This covers every `.md` file, including README.md, WORK.md, TASK.md and the skills.
- Run `cargo test`. After UI changes run `script/ui-test`, then `script/vm/e2e core` and any affected scenarios outside core. Inspect screenshots. Run `script/vm/e2e full` before merging a phase.
- Once the feature or whole phase is finished and tests pass, open the preview **once** with `script/preview --mail references/mail/mail.json` or `script/preview` if the file is absent. It quits the previous preview and opens a fresh scratch database. Tell the operator what to try.

# Notes for agents

See README.md for what the app is and the layout of `src/`, and TASK.md for the brief and its
phases.

## Work log

- `WORK.md` holds the history of the work: what's done, what's pending, and the decisions
  made on the way. Update it as you go (move items from Pending to Done, add what you learn),
  and commit and push it with the work.

## Git

- Work on `main`: commit there and push. Don't make a branch unless you're told to.

## Build and test

- After implementing a new feature or a phase, once its tests pass, open the preview build for
  the operator to check: `script/preview`. It builds `Mail.app` and opens it on this Mac on a
  fresh scratch database with the sample mail (`target/preview/mail.sqlite`; `--keep` keeps the
  last one), quitting a preview that's already open. Then tell the operator what to try in it.
  This is for the person to look at, not testing: don't drive it with synthetic input (that's
  the VM's job, below).
- `cargo test` runs the unit tests. Most logic sits in plain functions over a `Store`
  (`mail::apply`/`revert`, `store.rs`, `languages.rs`, `format.rs`) so it's tested without gpui.
- End-to-end tests run in the `mail-macos` Lima VM, never right on this Mac unless the user
  asks: `script/vm/e2e [--no-build]`. It builds `Mail.app` here, runs `script/e2e/run` in the
  VM and copies the output to `target/e2e-vm/<timestamp>/`. Run it after UI changes and look
  at the screenshots: checks can pass while something looks wrong.
- `script/vm/e2e` starts the VM when it's stopped. Stop it when your work is done (not between
  runs): `limactl stop mail-macos`. It holds 4 GiB of memory and doesn't fit next to the
  `other-project` VM: if `limactl list` shows `other-project` running, ask the user first.
- The VM now and then drops a posted key or click, and the checks after it fail in a cascade.
  Find the first failed check, look in `app.log` for what that input should have logged, and
  run again before blaming the change. If keys go nowhere from the start, macOS may be showing
  a permission dialog in the VM's window: ask the user to click Allow there. (Self's AGENTS.md
  has more on the VM's quirks.)
- Never point a manual run at the real database: `--db <scratch path>` (a new one gets the
  sample mail). `MAIL_DEBUG=1` logs to stderr.
- gpui comes from zed's git and has no stable docs. Read the source of the pinned revision
  (`Cargo.lock`) in `~/.cargo/git/checkouts/zed-*/<rev>/crates/gpui` (and `gpui_macos`).

## Invariants

- The e2e script asserts on `MAIL_DEBUG` log lines (`crate::debug_log`). Keep their wording:
  `loaded N emails in MAILBOX`, `loaded N emails for search "Q"`, `selected email N`
  (`mail_list.rs`); `opened email N`, `showed list`, `showed tab MAILBOX`, `showed search`,
  `showed settings`, `copied sender address A`, `power through: email N (I of T)`, `power
  through: stopped`, `flew email N to MAILBOX` (`root.rs`); `archived email N`, `marked email
  N read`, `moved email N to spam`, `moved email N to trash`, `restored email N to MAILBOX`,
  `approved sender A`, `undid LABEL of email N` (`mail.rs`); `opened email N in a new window`,
  `closed the window of email N` (`email_window.rs`); `opened compose window (KIND)`, `compose
  language: CODE`, `saved draft N`, `discarded draft N`, `sent email N` (`compose.rs`); `left a
  spellchecked field: N misspelled` (`text_field.rs`); `downloaded attachment N`, `opened
  attachment N` (`attachments.rs`); `attachment N at X,Y` (`email_view.rs`, where the test
  clicks); `added sample mail` (`main.rs`).
- The e2e script relies on the sample mail (`sample.rs`): subjects, senders, which are new and
  unread, and how many each mailbox holds (the archive has more than two pages of `PAGE`).
  Change them together.
- The tabs and their digits: `Mailbox::TABS` (Inbox, Sent, News, Drafts, Archive) are `1`–`5`,
  Spam and Trash (in the ⋮ menu) `6` and `7`. The e2e script presses them by key code and
  clicks the ⋮ menu's rows by position.
- Plain-letter shortcuts are bound in `Mail && !TextField`, their `⌘` versions in `Mail`; a
  text field's own `⌘A`/`⌘C`/`⌘Z` win there because its context is deeper. The ⌘ binding is
  registered first: a menu shows an action's first binding. No mail action goes in a menu (a
  plain-letter key equivalent would fire while typing).
- Mail from a sender who isn't approved never loads remote content. Attachments download only
  when opened.
- Every change to a message goes through `Store::set_email_state` or `send_draft`, which also
  queue it in `pending_changes` for the sync. Undo (`mail::revert`) does the same. Moving to
  the Trash records `trashed_from`; Delete in the Trash puts the message back there.
- An action that moves a message out of sight says where it went (`mail::Done::to`), and the
  main window flies an envelope there (`flight.rs`); with Reduce Motion on, it doesn't.
- Schema: `SCHEMA` is version 1 and runs only on a new database. A later change is a step at
  the end of `MIGRATIONS`; never edit `SCHEMA` or a step that has shipped.
- The user's personal details (name, address) stay out of the code, sample data and tests:
  the sample identity is `Me <me@example.com>`.

## Colors

- The window renders in Display P3 (`use_display_p3`). `theme.rs` gives every color in OKLCH
  through `color::oklch`. Don't use `rgb(0x…)`: those values are read as P3, not sRGB.

## gpui gotchas

- Mouse-down handlers bubble from the innermost element out. `TextField` focuses itself and
  stops propagation. Toolbar handlers call `prevent_default` to keep focus where it is.
- `Not` in a key context predicate checks the whole context stack: `Mail && !TextField` is
  false anywhere inside a text field.
- Escape: `TextField` binds it to `DismissMenu` and passes it on when no spelling menu is
  open; `Root`, `EmailWindow` and `ComposeView` handle it next.
- The e2e script presses keys by key code. The compose window switches the keyboard to the
  message's language (Slovak is QWERTZ-ish: `Z`/`Y` and the number row differ), so the script
  switches back to U.S. after writing.

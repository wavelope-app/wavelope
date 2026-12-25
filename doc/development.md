# Working on Wavelope's code

[Running](#running) a build from the checkout, where the [code](#code) is, how mail is [stored](#storage), and the [tests](#tests).

## Running

A build run from the checkout needs `--db`. One Wavelope at a time has a database open: a second one waits 5 seconds for the first to quit, then says so and exits. My own database, in Application Support, is opened only by the app installed in `/Applications` or `~/Applications`. Any other build is refused it, however its path is written, before it opens or logs anything.

```sh
cargo run -- --db /tmp/mail.db                 # a new database starts with sample mail
cargo run -- --db /tmp/mail.db --empty         # a new one without it
cargo run -- --db /tmp/mail.db --mail FILE.json  # a new one with a JSON file's mail (core/src/mail_file.rs)
cargo run -- --db /tmp/mail.db --preview       # a new one, with the preview's threads and pictures
cargo run -- --db /tmp/mail.db --my-picture FILE --my-signatures FILE.json  # a new one, with mine
cargo run -- --db /tmp/mail.db --server URL --user NAME  # a new one, syncing with a JMAP account
WAVELOPE_DEBUG=1 cargo run -- --db /tmp/mail.db  # logs what it does to stderr, as the tests read it

script/preview                    # build Wavelope.app and open it on a fresh scratch database
script/preview --keep             # on the last preview's database (--no-build: the build there is)
script/preview --mail FILE.json   # with a JSON file's mail
script/preview --server URL --user NAME [--import FILE.mbox]  # syncing; an import goes to the local Stalwart only
script/stalwart up                # a local JMAP server to sync with, in Docker (its header has the rest)
script/converse start             # the preview syncing with it, for the /converse skill's made-up people
script/bundle                     # Wavelope.app in target/release/bundle.noindex/
script/install                    # build and install in /Applications
script/watch-log                  # follow the installed app's log
```

`--my-signatures` takes language codes to signatures: `{"en_US": "--\nMe", "sk_SK": "--\nJa"}`. `script/preview` uses `avatar.jpg` and `signatures.json` from `references/mail/` (outside Git) if they're there. Attachments in a `--mail` file must be relative to it and inside its folder. A failed import leaves the database ready to try again.

`script/cargo-link` uses `~/.config/bin/cargo-link-clean` when it's installed, which removes obsolete incremental object files after a link. Without it, it runs `cc`.

`ios/` is a proof of concept of Wavelope for iPhone, on sample mail only: see [ios/README.md](../ios/README.md).

`rune-poc/` is the message editor and the message animations built in Rune, to compare with gpui: see [rune-poc/README.md](../rune-poc/README.md) and [doc/rune-vs-gpui.md](rune-vs-gpui.md).

### The app icon

`assets/app-icon/icon.svg` is the icon's master, and every size is drawn from it. After a change to it, run `script/make-icon` and commit what it makes with it: the Mac's `AppIcon.icns` and `Wavelope-1024.png`, in the frame of `macos.svg`, the iPhone's `AppIcon-1024.png`, and the two pictures GitHub shows, which are uploaded there by hand: `design/org-avatar.png` (the organization's) and `design/social-preview.png` (for links to the repository, its text in `design/social-preview.svg`). It needs `brew install librsvg imagemagick`.

## Code

Two crates. Each file's own header says more.

- **`core/`** (`wavelope-core`) is everything but the screens. It has no gpui in it, so an iPhone app or another framework could be built on it. `script/check-core` makes sure of that, and that it builds for an iPhone.
- **`src/`** (`wavelope`) is the Mac app, in gpui. It draws what the core has and passes on what's done.

A module in both, like `mail.rs`, is the core's logic there, and what gpui needs of it here: a global, events, a background task. The app calls the core's modules as its own (`crate::rich`), and the open database is `cx.store()`. What the core has to say comes back as a value, or through a channel the app drains on its main thread (`sync::start`).

### The core

Paths are under `core/src/`.

| File | |
|---|---|
| `lib.rs` | `LogErr`, the debug log, and the switch that keeps the front end's tests off the network |
| `mail.rs` | what the keys do to mail and contacts, what asks first, undo and redo (`Actions`) |
| `navigation.rs` | the tabs, their drawers and keys |
| `store.rs` | the database: opening it, mail coming in, senders, remote content, search |
| `store/schema.rs` | the tables and their migrations |
| `store/model.rs`, `store/mailbox.rs`, `store/rows.rs` | what the app reads and writes, the mailboxes, rows read into structs |
| `store/changes.rs` | moves, read state, deleting for good, the queue's changes |
| `store/drafts.rs`, `store/attaching.rs` | drafts, and their files |
| `store/cache.rs` | downloaded attachments |
| `store/contacts.rs`, `store/merge.rs`, `store/held.rs` | contacts, merging them, messages held out of a thread |
| `store/settings.rs` | signatures, language rules, words, settings |
| `store/sync.rs`, `store/records.rs`, `store/cards.rs` | the sync's side of the database, the records, the address book |
| `sync.rs`, `sync/push.rs` | the sync: changes followed, status; the server's push stream |
| `sync/outgoing.rs` | the queue sent: moves, drafts, mail |
| `sync/backfill.rs` | all of the server's mail brought in |
| `sync/records.rs`, `sync/cards.rs` | the records and the address book, read and written |
| `sync/import.rs`, `import.rs` | an mbox imported into the account; read and planned |
| `recovery.rs` | point-in-time recovery: the hook, the archiving thread, the command line |
| `recovery/wal.rs`, `recovery/archive.rs`, `recovery/archiver.rs` | SQLite's log read, the archive's files, commits copied into it |
| `recovery/restore.rs`, `recovery/maintain.rs` | restoring, and keeping the archive to 30 days |
| `jmap.rs` | the JMAP client |
| `account.rs`, `config.rs` | the account, its token in the Keychain, connecting; `config.toml` |
| `headers.rs`, `dmarc.rs` | a message's header section; whether it's from who it says |
| `address.rs`, `query.rs` | addresses parsed and written, a search's words parsed |
| `contacts.rs` | contacts in order, found and suggested |
| `contact_picture.rs` | a contact's picture read, cropped and kept |
| `faces.rs` | the faces drawn for contacts with no picture |
| `memo.rs` | who a message went to, and a forward's header |
| `rich.rs` | rich text, and our subset of HTML and plain text written from it |
| `rich/from_html.rs`, `rich/from_text.rs` | an HTML part, a text part, read as rich text |
| `rich/edit.rs` | rich text kept in step with edits |
| `rich/forward.rs` | forwards found in a message's text |
| `rich/headers.rs` | header names, forward markers and subject prefixes, by language |
| `format.rs` | dates, sizes, quoting and forwarding |
| `find.rs` | words found in a text |
| `images.rs` | images in mail: fetched, checked, made pixels |
| `spelling.rs` | spellchecking, suggestions and diacritics |
| `languages.rs` | language rules |
| `quarantine.rs` | files from mail marked as downloaded |
| `uploads.rs` | how far each file being sent has got |
| `color.rs` | colors in OKLCH, in Display P3's values |
| `app_log.rs` | the log file |
| `sample.rs`, `sample/scenarios.rs`, `sample/pictures.rs`, `mail_file.rs` | sample mail, the preview's threads and pictures, mail from a JSON file |

### The Mac app

Paths are under `src/`.

| File | |
|---|---|
| `main.rs` | arguments, globals, menus, the main window closing and opening again, `place_window` |
| `keys.rs` | the mail actions, their bindings, the number row by position |
| `mail.rs` | the core's `mail.rs` for every window: the one `Mail`, the events windows listen to, what shakes |
| `root.rs` | the main window: the page shown, search, actions on mail |
| `root/toolbar.rs` | the toolbar: tabs, the search field, its menus |
| `root/pages.rs` | Contacts and a contact's page, the editor, Settings, writing, and the ways back |
| `root/flights.rs` | what flies over the pages |
| `root/more_menu.rs` | the ⋮ menu |
| `root/history.rs` | back and forward through the pages shown |
| `root/contact_moves.rs` | contacts moved between drawers |
| `root/drawers.rs` | the drawers along the bottom, and one coming up for a flight |
| `root/find.rs` | the find field in the toolbar |
| `tab_pill.rs` | the open tab's pill, sliding |
| `email_window.rs` | a message in its own window |
| `mail_list.rs` | the list of messages: a mailbox's, a search's, a contact's |
| `list_scroll.rs` | a list's scroll position, and half pages |
| `marks.rs` | counts and marked rows |
| `email_view.rs` | a thread open: its messages, its sheets, a reply at its bottom |
| `email_view/texts.rs` | a message's text, its forwards and its images |
| `email_view/files.rs` | a message's attachments: their rows, opening and saving them |
| `email_view/reading.rs` | marking as read, and the pill that counts down |
| `email_view/scrolling.rs` | the column gliding from message to message |
| `email_view/subject.rs` | the subject going up into the toolbar as the page scrolls |
| `email_view/band.rs` | the band over a new or blocked sender's mail, and in Spam |
| `email_view/image_menu.rs` | the menu on an image |
| `email_view/finding.rs` | finding in the open thread |
| `memo.rs` | who a message went to, and a forward's header, drawn |
| `margin.rs` | who wrote a message, beside its sheet |
| `quote_button.rs` | the button that shows and hides a quote |
| `original.rs` | the original in a private web view |
| `opening.rs` | links and files opened with macOS's `open`; nothing off screen |
| `images.rs` | images in mail as gpui draws them: loaded in the background, kept while they're shown |
| `attachments.rs` | attachments opened, and saved to Downloads |
| `downloads.rs` | attachments downloaded in the background |
| `compose.rs` | writing a message: fields, recipients, draft, sending |
| `compose/band.rs` | the band under it: language, formatting, Discard, Send |
| `compose/files.rs` | the files it carries |
| `pills.rs` | a recipient's pill |
| `text_field.rs` | the text field, and its parts in `text_field/`: |
| `text_field/{editing,input,movement,keys}.rs` | changes and undo, macOS's text input, the cursor and the selection, key bindings |
| `text_field/{formatting,links,words,menu}.rs` | styles and lists, the link popup, spelling and diacritics, the right-click menus |
| `text_field/{layout,element,pictures}.rs` | lines shaped and wrapped, drawing them, images in text |
| `spelling.rs`, `spelling_walk.rs` | the dictionaries loaded in the background, `⌘S` through the misspellings |
| `input_source.rs` | the keyboard following the language |
| `contact_list.rs` | the contacts' index |
| `contact_card.rs`, `hover_card.rs` | a contact's card, on their page and over any page |
| `contact_editor.rs` | editing and adding a contact |
| `avatars.rs`, `feather.rs` | pictures as drawn, soft edges |
| `confirm.rs`, `confirm/bubble.rs`, `confirm/choices.rs` | questions, where their bubble goes, and what's picked in one |
| `picture_crop.rs` | cropping a contact's picture |
| `settings_page.rs`, `settings_page/account.rs`, `secret_field.rs` | Settings, its Account, and the token's field |
| `help.rs`, `empty.rs` | the shortcuts panel, empty lists' drawings |
| `flight.rs`, `glide.rs`, `shake.rs`, `wheel.rs` | motion: envelopes, gliding columns, a refused move, a smooth mouse wheel |
| `fold.rs`, `fold/paper.rs`, `underline.rs` | the folded corner, its outline and shadow, the line under a name |
| `theme.rs`, `color.rs`, `ui.rs`, `fonts.rs`, `layout.rs` | colors, shared pieces and buttons, fonts, the columns |
| `window_state.rs`, `dock.rs`, `pasteboard.rs` | the window's place, the Dock's badge, HTML on the pasteboard |
| `store.rs`, `sync.rs`, `account.rs`, `config.rs` | what gpui needs of the core's: the database open, the sync running, the account being connected |
| `vacuuming.rs` | the vacuum's screen as the app starts |
| `input_log.rs` | the input events the VM's driver waits for |
| `ui_tests.rs`, `ui_tests/` | the UI tested off screen |

## Storage

`~/Library/Application Support/Wavelope/` has `mail.sqlite` (WAL), `Attachments/` (downloads and drafts' files, a private folder each) and `Recovery/`. What no message names any more is cleared from `Attachments/` as the app starts.

- **Threads.** Every message is in a thread, and `threads.mailbox` is where it is, one place only. It's empty for a thread of only mine. A message's role (`received`, `sent`, `draft`) and its thread's place give its mailbox (`Role::mailbox_in`). `trashed_from`, `blocked_from` and `spam_from` remember where a thread was. Triggers keep `latest_at` and `arrived_at`.
- **Messages** keep their HTML as it came, their header section, what the sheet shows (`rich`, JSON), plain text for search and a preview. `emails_search` is an FTS5 index kept by triggers.
- **Contacts** have one address or more, in order, and an address belongs to one contact, ignoring case. A message names the address it came from, so its sender is whoever has that address.
- **Writes.** Every change queues what the server must be told (`pending_changes`) in the same transaction. A newer change to the same field replaces the pending one under a new id, so acknowledging the old one leaves it pending. Transactions take the write lock at once, and nested ones are savepoints.
- **Ids** of messages, threads, attachments and queued changes are never reused.
- **Checkpoints** are the archive's alone. Open a database only with `Store::open` or `store::connect`.
- **Schema.** `SCHEMA` is version 1, and `MIGRATIONS` has every step since. A database from a newer version isn't opened.

## Tests

```sh
cargo fmt --check
cargo clippy --all-targets        # and again with --features ui-tests
cargo test                        # both crates: storage, actions, undo and redo, sync logic, recovery, parsing, formatting
script/check-core                 # the core on its own: no UI framework, and it builds for an iPhone
script/ui-test [scenario...]      # the UI off screen on this Mac (--list names the scenarios)
script/stalwart test              # the sync against the local Stalwart
script/vm/e2e core                # the app in a macOS VM, its core tier
script/vm/e2e full                # every scenario
script/cargo-link-test            # script/cargo-link, on fixtures and real builds
script/prune-e2e-runs-test        # script/prune-e2e-runs, on fixtures
```

Before each commit: formatting, both Clippy runs, `cargo test`, and after a change in `core/` `script/check-core`. From the root, Cargo goes over both crates. `cargo test -p wavelope-core` runs the core's tests alone. After a UI change: `script/ui-test`, `script/vm/e2e core` and the scenarios it touches. After a change to the sync: `script/stalwart test`. Before merging a phase: `script/vm/e2e full`.

**Off screen.** `script/ui-test` runs each scenario (`src/ui_tests/`) in a process of its own, on a new database, in the app's own window at -10000,-10000. Keys go straight to gpui, time is gpui's test clock, and checks read the log, the database and the test clipboard. Nothing shows on screen or reaches past the app. macOS makes the window no taller than the display allows: 1050 points on most, 959 on GitHub's runner, so a scenario has to pass at both. The window is never active, so focus and blur, macOS's text system, keyboard layouts and real windows are the VM's to test. Logs, databases and pictures are in `target/ui-tests/<scenario>/`.

**In the VM.** `script/vm/e2e` builds the app and the test's driver, copies them into the `macos-dev` [Lima](https://lima-vm.io) VM and drives the app there with real input. The output is in `target/e2e-vm/<timestamp>/`: look at the screenshots even when it passes. Each scenario starts from a new database and stops at its first failed check. `script/e2e/run` has the scenarios and their two tiers. Don't run it on the Mac itself: it takes over the mouse and keyboard. The `jmap` scenario starts Stalwart on this Mac and reaches it through a tunnel.

The VM is shared with another project and its runs take turns, so leave it running. `script/vm/start` starts it: do that when work begins, as it's busy for its first minutes. `script/prune-e2e-runs` lists the runs that can go, all but the newest 10 and those a tracked file names (`e2e-vm/<run>`), and `--delete` removes them. The driver and helpers in `script/e2e/kit/` are vendored from the `macos-vm-e2e` skill: edit them there.

**On GitHub.** `.github/workflows/ci.yml` runs formatting, Clippy, `cargo test`, `script/check-core` and `script/ui-test` for each pull request and push to `main` that changes more than Markdown, and lints the workflows and shell scripts. It runs on macOS 26 on Intel only, as GitHub often has no Apple silicon runner free, so the runs on the Mac are the one check on Apple silicon. The VM's scenarios and the sync against Stalwart aren't run there. When `script/ui-test` fails, its logs and pictures are in the run's `ui-tests` artifact.

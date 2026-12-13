# Notes for agents

See README.md for what the app is and the layout of `src/`, and TASK.md for the brief and its
phases.

## Work log

- `WORK.md` holds the history of the work: what's done, what's pending, and the decisions
  made on the way. Update it as you go (move items from Pending to Done, add what you learn),
  and commit and push it with the work.

## Git

- Work on `main`: commit there and push. Don't make a branch unless you're told to.
- A phase from TASK.md (Phase 2.7, say) is the exception: work on it in a new branch, named
  after it (`phase-2.7`), made from `main`, and push that. Each feature in the phase's spec
  (a bullet, or a sub-bullet that stands on its own) is a separate commit, with its tests, its
  e2e checks and its README lines in the same commit; `WORK.md` gets a commit of its own at
  the end.

## Build and test

- When the work you were asked for is done (a feature, or a whole phase: not after each of its
  commits while you're still working), once its tests pass, open the preview build for the
  operator to check: `script/preview --mail references/mail/mail.json`. It builds `Waterway.app`
  and opens it on this Mac on a fresh scratch database (`target/preview/mail.sqlite`) filled
  with the operator's mail from that file (`mail_file.rs`; git ignores the folder, through
  `.git/info/exclude`), quitting a preview that's already open. If the file isn't there,
  `script/preview` alone opens it with the sample mail; `--keep` keeps the last database. Then
  tell the operator what to try in it. Don't open it while you're
  still working: it comes up over what the operator is doing, and quits the one they're
  looking at.
  This is for the person to look at, not testing: don't drive it with synthetic input (that's
  the VM's job, below).
- `cargo test` runs the unit tests. Most logic sits in plain functions over a `Store`
  (`mail::apply`/`revert`, `store.rs` and `store/`, `languages.rs`, `format.rs`) so it's tested
  without gpui.
- Before each commit: `cargo fmt` (rustfmt, set up in `rustfmt.toml`: the 2024 edition and
  style, its defaults otherwise), so `cargo fmt --check` passes; and `cargo clippy
  --all-targets` with no warnings, and again with `--features ui-tests` (the off-screen tests'
  code builds only with it). rustfmt doesn't rewrap comments: keep them within 100
  columns yourself. Never format `SCHEMA` or a migration by hand (rustfmt leaves strings
  alone).
- `script/ui-test [scenario...]` tests the UI off screen, here on this Mac (`src/ui_tests.rs`,
  `src/ui_tests/`, the `ui-tests` feature): the app's main window at -10000,-10000 in gpui's
  `VisualTestAppContext`, keys given to gpui's dispatch, checks against the same log lines as
  the VM's, the database and the clipboard, in 10 seconds or so. Nothing shows, nothing takes the
  keyboard (macOS lists it as a background process), and nothing reaches past the app: whatever
  would (the pasteboard, `open`, the browser, the keyboard's input source, the network) checks
  `crate::off_screen()` and doesn't, and every window opens through `crate::place_window`. A new
  call of that kind needs the same. Never run macOS's run loop there (`CFRunLoopRunInMode`, `[NSApp
  run]`, draining the main queue): AppKit then hands the window to the window server, which puts
  part of it on the screen. So the window is never active, and gpui's focus and blur listeners
  don't run (leaving a field is the VM's). Run it after UI changes, before the VM. A check goes
  there unless it needs macOS's own path for input (the text system: keys with no character of
  their own, keyboard layouts, input sources; a double-click as macOS counts it), real windows, a
  blur, Preview or the pasteboard, which stay in the VM's scenarios; its `core` tier sees a few
  of the rest once more in a real window and on the real clock (dark mode, a newsletter's
  picture, the flights and glides). What moves on screen (an animation, the countdown) goes by
  gpui's clock, `crate::now(cx)`, never `Instant::now` (clippy.toml disallows it): the real one
  in the app, the test's off screen, where `Ui::wait` draws a frame every 16 ms of it at once,
  before a check of something moving or a picture of it (`Ui::advance` jumps it, for a timer), so
  the same run draws the same frames every time. Each scenario is a process of its own on a new
  database with the sample mail; its output, pictures included, is in
  `target/ui-tests/<scenario>/`.
- End-to-end tests run in the shared `macos-dev` Lima VM, never right on this Mac unless the user
  asks (nor `script/e2e/run --list`: read the `scenarios=` and `core=` lines instead). Load the
  `macos-vm-e2e` skill first: it has the VM's rules (taking turns with Self, its memory, the
  dialogs that take the keyboard), how to read a run, and how to write scenarios.
  `script/vm/e2e [--no-build] [core | full | scenario...]` builds `Waterway.app` here, runs
  `script/e2e/run` in the VM and copies the output to `target/e2e-vm/<timestamp>/`. Look at the
  screenshots: checks can pass while something looks wrong. The test is scenarios
  (`scenario_<name>` in the script), each on a new database with the sample mail: a new check goes
  in the scenario it belongs to, starting from that state (a few keys to get there, checked),
  never from what another scenario left. Two tiers: `core` (`core=` in the script), about a
  minute, after UI changes and before you're done, with any of the rest the change touches, by
  name; `full`, every scenario (as with no names), before a phase is merged. A new scenario goes in
  `core` only if the app can't do without it, or only macOS's own input, windows or clock can show
  it. While you fix something, run the scenarios it touches by name. No screen recording unless a
  failure needs the frames that led up to it (`--record`, a scenario or two): it fills the VM's
  memory.
- The VM is kept up all day, for Waterway's sessions and Self's. Start it as soon as work begins on
  something that will need an e2e run (a UI change, a phase), not when the first run is due:
  `script/vm/start`, which returns at once if it's up. Don't stop it, between runs or when you're
  done, unless the user asks. A run waits for another project's to end (the kit's lock), and says
  whose it is.
- The test's machinery (the driver, the checks, launching, the VM scripts) is the skill's kit,
  vendored in `script/e2e/kit/`: never edit it there. Change it in the skill
  (`~/.claude/skills/macos-vm-e2e/kit/`, in the dotfiles repo: say so, don't commit there unless
  asked), vendor it into Waterway and Self (`bin/vendor <root>`; `--check` says whether a copy is
  the skill's), and run both projects' suites before committing it in each. What's Waterway's:
  `script/e2e/config.sh`, the scenarios and their helpers in `script/e2e/run`, and the app's side,
  `input_log.rs` (the skill's `app-contract.md`). Every keystroke that reaches gpui is in `app.log`
  too, with what it ran (`key enter: mail_list::OpenSelected`, or `nothing`;
  `keys::log_keystrokes`).
- Never point a manual run at the real database: `--db <scratch path>` (a new one gets the
  sample mail). `WATERWAY_DEBUG=1` logs to stderr.
- gpui comes from zed's git and has no stable docs. Read the source of the pinned revision
  (`Cargo.lock`) in `~/.cargo/git/checkouts/zed-*/<rev>/crates/gpui` (and `gpui_macos`).

## Invariants

- The e2e script and the off-screen tests (`src/ui_tests/`) assert on `WATERWAY_DEBUG` log lines
  (`crate::debug_log`), and the VM's driver reads `input N KIND …` (`input_log.rs`) as an event's
  arrival. Keep their wording:
  `loaded N emails in MAILBOX`, `loaded N emails for search "Q"`, `selected email N`
  (`mail_list.rs`); `count N`, `count ended` (`marks.rs`), `marking from email N`, `stopped
  marking`, `marked emails: N, M` (or `none`; as they change: `mail_list.rs`), `marking from
  contact N`, `marked contacts: N, M`, `nothing to merge contact N with` (`contact_list.rs`);
  `asked about merging N contacts`, `cancelled merging N contacts` (`confirm::ask`), `merged
  contacts N, M into K` (`mail.rs`); `asked about moving N emails to spam`,
  `asked about moving the senders of N emails to news`, `asked about blocking the senders of N
  emails` (and `cancelled …`: `Ask::what_of_many`); `loaded N contacts in GROUP` (one of
  Contacts' drawers: `approved`, `new senders`, `blocked senders`), `loaded N contacts for search
  "Q"` (in Contacts, the search's), `selected
  contact N` (`contact_list.rs`); `showed tab
  contacts`, `showed drawer GROUP` (one of Contacts' drawers picked), `showed contact N`, `showed
  contacts` (back to the index), `went back from contact N`
  (to where it was opened from) (`root.rs`); `loaded N emails for contact N` (`mail_list.rs`);
  `moved contact N to news` (or `sort through`: `mail.rs`, the card's switch); `saved contact N`,
  `added contact N` (`mail.rs`), `couldn't save the contact: WHY`, `took a picture: W×H`,
  `couldn't take the picture: WHY`, `took the picture off`, `would choose a picture` (off screen,
  no panel), `cancelled cropping the picture` (`contact_editor.rs`), `cropping a picture: W×H`
  (the picture as it's cropped), `cropped the picture at zoom Z: S×S at X,Y` (the square kept,
  in its pixels), `picture crop at X,Y`, `zoom slider at X,Y`, `crop done button at X,Y`, `crop
  cancel button at X,Y` (`picture_crop.rs`), `loaded the picture of contact N` (`avatars.rs`),
  `showed the card of contact N`, `hid the card of contact N` (`hover_card.rs`, the card over a
  page),
  `editing contact N`, `adding a contact`, `cancelled editing contact N`, `cancelled adding a contact`
  (`root.rs`); `opened email N`, `showed list`, `showed tab MAILBOX` (a tab's first list, or a
  drawer's), `open tab: TAB` (the pill drawn on another: `inbox`, `writings`, `news`, `contacts`),
  `showed search`, `showed compose`, `cleared the search`, `showed settings`, `flew email N to
  MAILBOX`, `flew email N back from MAILBOX`, `opened the more menu`, `closed the menu`, `appearance: MODE` (`root.rs`); `more
  menu: ROW` (`root/more_menu.rs`);
  `archived email N`, `moved email N to later` (`d`; from News, `moved email N to later, still in
  news`), `moved email N to inbox` (`s`), `marked email N read` (or `unread`), `moved email N to
  spam`, `moved email N to trash`, `restored email N to MAILBOX` (out of the Trash), `approved
  sender A`, `moved sender A to news`, `moved sender A to inbox` (`s` in News), `unblocked
  sender A` (`s` on a blocked sender's), `blocked sender A`,
  `held email N out of its thread into MAILBOX`, `put email N back in its thread, in MAILBOX`,
  `undid LABEL of email N`, `refused CODE of email N` (a move that does nothing:
  `MailAction::code`), `copied sender address A` (`mail.rs`); `shook email N` (`shake.rs`, as a
  view first draws it shaking); `opened link URL` (`email_view.rs`, a link clicked in a message); `drew image SOURCE` (the
first time a field draws it), `skipped image SOURCE: W×H, too small to show` (loaded, a tracking
pixel: `pictures::is_tiny`), `image SOURCE at X,Y` (`text_field.rs`); `loaded image URL: W×H` (or the
attachment's path: `images.rs`);
  `folded the corner of email N`,
  `unfolded the corner of email N` (`fold.rs`, as a view draws the change);
  `asked about moving sender A to news`, `cancelled moving sender A to news`, `asked about moving
  email N to spam`, `cancelled moving email N to spam`, `asked about blocking sender A`, `cancelled
  blocking sender A` (`confirm::ask`, from `mail::Ask::what`);
  `showed dates in full`, `showed dates as time ago`, `showed thread of email N:
  K messages`, `showed email N in its thread` (the current message of a thread changed), `showed
  the quote of email N`, `hid the quote of email N`, `marking email N as read`, `email N seen after
  3 s`, `replying at the bottom of the thread of email N`, `scrolled half a page down`, `scrolled
  half a page up` (`email_view.rs`; `mail_list.rs` too), `labels of email N: LABELS` (the thread's,
  as they change: `Spam, New sender`, or `none`; `email_view.rs`); `memo of email N: WHAT` (who
  it went to, as it shows and changes: `Memo::describe`, `reply to A (elsewhere); to you, Jana
  Nováková; cc …`; none for most mail), `recipient A of email N at X,Y` (a name in it with a
  contact, their card on a hover: `memo.rs`); `opened the original of email N
  (remote content allowed)` (or `blocked`), `loaded the original of email N`, `closed the original
  of email N` (`original.rs`);
  `opened email N in a new window`, `closed the window of email N` (`email_window.rs`); `opened
  compose (KIND)`, `closed compose`, `compose language: CODE`, `compose quote: shown`, `compose
  quote: hidden`, `saved draft N`, `discarded draft N`, `sent email N`, `suggested for "Q": A, B`
  (the addresses, in order), `suggested nothing for "Q"`, `picked suggestion A`, `dismissed the
  suggestions`, `suggestion N at X,Y` (its place, from 0), `added A to FIELD` (a pill, FIELD `to`,
  `cc` or `bcc`), `selected pill A in FIELD`, `removed A from FIELD`, `editing A in FIELD`, `took
  back A from FIELD`, `put back A in FIELD` (⌘Z), `showed the cc row`, `hid the cc row` (or
  `bcc`: Cc and Bcc hidden till asked for, as that changes), `shook the cc row` (its key in it,
  someone in it), `cc button at X,Y`, `bcc button at X,Y` (their words at the end of To)
  (`compose.rs`), `pill A in FIELD at X,Y`,
  `remove A from FIELD at X,Y` (its ×), `picture on pill A in FIELD at X,Y` (`pills.rs`); `next
  misspelling: WORD`, `next misspelling: none` (`spelling_walk.rs`); `left a spellchecked field: N
  misspelled`, `added diacritics: WORD → FIXED` (`text_field.rs`); `diacritics as you type on` (or
  `off`), `diacritics switch at X,Y` (`settings_page.rs`); `downloaded attachment N`, `opened attachment N`
  (`attachments.rs`); `attachment N at X,Y`, `text of email N at X,Y`, `date of email N at X,Y`,
  `link of email N at X,Y`, `quote of email N at X,Y`, `email N in its thread at X,Y`, `email N in
  the list at X,Y` (the selected one), `reply in its thread at X,Y`, `countdown of email N at X,Y`,
  `band of email N at X,Y`, `written in link of email N at X,Y`, `approve button at X,Y`, `block
  button at X,Y`, `delete thread button of email N at X,Y` (under a thread in the Trash), `label NAME at X,Y`
  (`labels.rs`: `label New sender`), `drawer MAILBOX at X,Y` and its sides, `drawer MAILBOX's
  left at X,Y` and `drawer MAILBOX's right at X,Y` (`root/drawers.rs`), `tab MAILBOX at X,Y`
  (`root.rs`), `drawer CODE pulled out` (a mailbox's, or a group's) and `no drawer pulled out`
  (as that changes: `root/drawers.rs`), `drawer MAILBOX came up`, `drawer MAILBOX went back down`
  (a drawer the page doesn't show, for a flight: `drawers::Visit`), `drawer MAILBOX gone` (another
  section shown while it's up), `drawer CODE holds N` (a count on a drawer, as it changes:
  `Root::refresh_counts`), `drawing of empty MAILBOX at
  X,Y` (`empty.rs`), `title MAILBOX at X,Y`, `empty
  trash button at X,Y` (`mail_list.rs`: "Permanently delete all"; `title GROUP at X,Y` too, a
  group of Contacts', or `title contacts at X,Y`, its search),
  `contact N in the list at X,Y` (the selected one), `new contact button at X,Y`
  (`contact_list.rs`), `news switch at X,Y`,
  `sort through switch at X,Y`, `approve contact button at X,Y`, `block contact button at X,Y`,
  `edit contact button at X,Y`, `name on the card at X,Y`, `company on the card at X,Y`, `address N
  on the card at X,Y` (where their text starts), and over a page `name on the hover card at X,Y`,
  `company on the hover card at X,Y`, `address N on the hover card at X,Y`, `news switch on the
  hover card at X,Y`, `sort through switch on the hover card at X,Y`, `edit button on the hover
  card at X,Y`, `picture on the hover card at X,Y` (`contact_card.rs`), `make primary N at X,Y`, `remove address N at X,Y`, `save
  contact button at X,Y`, `cancel contact button at X,Y`, `contact picture at X,Y`,
  `choose picture at X,Y`, `remove picture at X,Y` (`contact_editor.rs`, N the address's place,
  from 0), `name of email N at X,Y`, `picture of email N at X,Y` (`margin.rs`: theirs,
  a click shows their contact's page), `address of email N at X,Y` (the band's, a link to it),
  `sender of email N in the list at X,Y` (the selected row's), `clear search button at X,Y`
  (`email_view.rs`,
  `mail_list.rs`, `root.rs`, where the test clicks, through `layout::log_position`); `added
  sample mail` (`main.rs`); `asked about emptying the trash`, `cancelled emptying the trash`,
  `asked about deleting the thread of email N`, `cancelled deleting the thread of email N`
  (`confirm::ask`); `emptied the trash: N emails`, `deleted the thread of email N for good: K
  emails`, `deleted N emails after 30 days in the trash`, `deleted draft N for good` (`mail.rs`).
- The e2e script relies on the sample mail (`sample.rs`): subjects, senders, which are new and
  unread, who's blocked, how many each mailbox holds (the archive has more than two pages of
  `PAGE`), and its threads (the contract follows the proposal and the reply to it; the
  lookalike's invoice, written in that thread, is held out of it in Spam), and who some went to
  (`HEADERS`: the moodboard's Cc and Reply-To at Maria's domain, the invoice's Reply-To at
  Gmail; the cottage's To of three). Change them together.
- The tabs and their digits: `navigation::Tab::ALL` are on the toolbar, the Inbox, Writings, News
  and Contacts (no mailbox's: `Root::in_contacts`, the index `Page::Contacts`, its drawers its
  groups, `ContactStatus::DRAWERS`, `navigation::Drawer::Contacts`, each the index of its own),
  each opening on its first list (`Tab::mailbox`: Sort through, Sent, News). A tab's drawers
  (`Tab::drawers`) are along the bottom of its pages (`root/drawers.rs`,
  `Root::drawers_shown`; not while a reply's written in a thread): the inbox's,
  `Mailbox::DRAWERS` (Archive, Sort through, which is the inbox, and Get back to, by name,
  `Mailbox::named_drawer`; Spam, Blocked and Trash, each an icon), over its pages and search
  results; Writings', `Mailbox::WRITINGS` (Sent and Drafts), over theirs and a message being
  written on a page of its own (`Page::Compose`, under Writings: `Root::open_tab`); Contacts'
  (`Tab::drawer_row`), over its index, a contact's page and a message opened from it, the
  contact's pulled out; News has none. The
  tab open is `Tab::of` the list's mailbox; the pill slides to another as it's drawn (`open tab:
  CODE`). The ⌘ digits are the tabs alone, in `Tab::ALL`'s order (`keys::DIGITS`,
  `keys::tab_binding`; `Tab::numbered`): Inbox, Writings, News, Contacts `⌘1`–`⌘4`; the inbox's
  drawers open with `⇧` and their keys, Writings' with `⌥S` and `⌥D`, and the View menu has only
  the tabs. ⌥Tab and
  ⇧⌥Tab go from tab to tab, around (`Tab::step`), Tab and ⇧Tab from drawer to drawer of the tab's
  (`Mailbox::step_drawer`, `ContactStatus::step_drawer`). `0` with no
  count before it, and `⌘0`, open
  the ⋮ menu (`MoreItem::GROUPS` are its rows, which the keys go through; while it's open it has the
  keyboard, in the `MoreMenu` context). The e2e script presses them by key code and clicks the ⋮
  menu's rows by position. The ⌘ bindings match the digit characters; on a layout where the number
  row types letters (Slovak: + ľ š č…), `Root::number_row` reads the keys by position
  (`keys::number_row_digit`). The ⋮ menu's rows and keys are in `root/more_menu.rs`.
- The digits alone have no binding: `Root::number_row` reads them (by position, any layout), on a
  list (`Page::List`, `Page::Contacts`) as a count (`marks::Count`, a global: `count N`), which the
  next key's action takes (`marks::take`: j, k, g, G in a list, and `Root::act`, which does a mail
  key to as many rows from the selected one down, `MailList::targets`) and any other key ends
  (`count ended`: a keystroke observer, which gpui doesn't tell of a digit `number_row` stopped).
  `v` marks rows (`marks::Marks`, by thread in `MailList`, by contact in `ContactList`; their own
  `v` and Escape, which passes on with none marked); a mail key acts on every row marked
  (`confirm::act_all`, asked once: `Words::about_many`), unmarking those it was done to (refused
  for all, the marks stay as they were: `MailList::keep_marked`), in one transaction
  (`Mail::perform_all`) that ⌘Z undoes whole (`Mail::undo_stack` holds a group a key). Marks are
  only on lists, never in a thread.
- Plain-letter shortcuts are bound in `Mail && !TextField && !Compose && !Modal`, their `⌘` versions
  in `Mail && !Compose && !Modal` (not while writing, nor while a question is open over the page:
  `confirm.rs`, which has its own Return and Escape). A key no binding takes goes on to the menu
  bar: so neither window takes `text_field::Undo` while a question is open, and Edit → Undo is
  greyed out (macOS asks `is_action_available`; `Ui::menu` off screen). A text field's own
  `⌘A`/`⌘C`/`⌘X`/`⌘Z` win there because its context is deeper. The ⌘ binding is registered
  first: a menu shows an action's first binding. The keys that sort a message into a drawer
  (`a` `s` `d` `x` `e` `⌫`, in the drawers' order, as its keycap shows: `root/drawers.rs`) open
  it with `⇧`, in `MainWindow && !TextField && !Modal`. No mail action goes in a menu (a
  plain-letter key equivalent would fire while typing).
  The main window and a message's own window take the mail actions through `keys::on_mail_actions`:
  a new `MailAction` gets its key there, once. `MailAction::Archive` takes a message's whole thread,
  from any of its messages (in a list too).
- A message's text (subject, the band's address, body) is in read-only `TextField`s
  (`TextField::read_only`). Their key context is `SelectableText`, not `TextField`, so the
  plain-letter shortcuts work while one has the keyboard. `⌘C` there copies the selection;
  with nothing selected, the handler calls `cx.propagate()` and gpui tries the next binding
  (`CopySenderAddress`).
- Mail from a sender who isn't approved never loads remote content: the sheet loads its images
  only when `Store::remote_content` says so (`email_view::images_load`; otherwise they're chips,
  `TextField::set_pictures` given none), and the original's web view the same, which fails
  closed. Attachments download only when opened, or, an inline image's, when a message whose
  images load shows it.
- A message is marked read only by being the current one in an `EmailView` for `MARK_READ_AFTER` (3
  s) from when the bottom of its sheet is on the page, its countdown in the corner all of it, above
  the drawers where they're over the page (`EmailView::end_shown`, from the countdown's canvas as
  it's drawn), in any window; opening it
  doesn't. `marking email N as read` is logged when that starts. That isn't an action to undo
  (`Mail::mark_seen`).
- A thread shows every message in full, each a direct child of the scrolling column (so
  `ScrollHandle::scroll_to_top_of_item` finds it). The keys act on the current one
  (`EmailView::id`); a button in the band over a new or blocked sender's makes theirs the current
  one first.
- A thread is in one place (`threads.mailbox`: a drawer or News), or in none (a thread of only
  mine); in Get back to, in News too (`ThreadState::also_in`, news put there: `Done::stayed`, which
  no list drops; anywhere else, `set_thread_state` refuses it). A message's place is its thread's:
  mail that came in is where its thread is, mine (`emails.role`: sent, a draft) in Sent or Drafts,
  or in the Trash with it (`Role::mailbox_in`; `rows::MAILBOX_OF` in SQL). Every action that moves
  mail moves a whole thread, from any of its messages; new mail takes its thread where it goes
  (`store::file_new_mail`: not out of Get back to, nor out of Spam but for an approved sender's).
  Spam and Blocked are about who sent a message: a sender's bound there (`x`, `e`, mail that comes
  in) out of someone else's thread (another sender's mail came in it) is held out of it, on a
  thread of its own (`threads.held_out_of`, `store/held.rs`), the thread staying where it is
  (`Done::held_out`: the page stays on it); `s`, and letting a blocked sender in, put it back
  (`Store::put_back`), and ⌘Z holds it out again on the thread it was on (its id given again).
  A blocked sender's mail is all in Blocked, but the Trash's: blocking (`Store::set_sender_blocked`)
  takes their threads there from every drawer and News (`Mailbox::BLOCKED_FROM`), each keeping
  where it goes back to as they're let in (`ThreadState::blocked_from`, `threads.blocked_from`: Get
  back to, the archive or Spam; `None`, Sort through), and holds theirs out of anyone else's
  there (the held thread keeping that one's place: put back, it stays where it is). Their mail
  coming in goes there wherever it was filed (`store::unblocked_place`: where it would have gone,
  new mail in a thread to Sort through). `a`, `d` and `x` on it are refused (`mail::change`, by
  `Store::blocked_sender_in`); `q`, `n` and `s` let them in, `q` from mine in their thread too.
- Every change goes through `Store::set_thread_state`, `set_seen` or `send_draft`, which also queue
  each message's in `pending_changes` (a `store::Change`, which reads back from its code:
  `FromStr`) for the sync, in the same transaction: a message's `mailbox=` where its mailbox
  changed as its thread moved. Only the Trash deletes for good (`Store::destroy_trash`, by a
  `Purge`: a thread, its button under it; all of it, emptied; or after `TRASH_DAYS` there, from its
  `trashed_at`), but not what's waiting to be sent (a `send` still queued), queuing
  `destroy=<jmap id>` in place of anything else noted about it (nothing, if the server never had
  it), and `Mail` drops its ⌘Z entries; and a draft, which never goes to the Trash: `⌫` on it, or
  discarding it, deletes it for good with its thread (`Store::delete_draft`, the same
  `destroy=`), and ⌘Z puts it back under its own id (`Store::restore_draft`, the `destroy=`
  withdrawn if it's still queued). A message's id
  (`EmailId`, not a bare `i64`) and a thread's (`ThreadId`) are never given to another
  (AUTOINCREMENT): changes, undo and `in_reply_to` (which a foreign key empties when its message
  goes) name them. Sending gives a message its Message-ID and a reply the References of what it
  answers (`Store::send_draft`). Undo (`mail::revert`) does the same, and `mail::apply` runs an
  action in one transaction: all of it or nothing. `Store::in_transaction` nests (savepoints
  inside); the outermost is `BEGIN IMMEDIATE`. Moving a thread to the Trash records
  `trashed_from`: `s` puts a thread of only mine back there.
- A move goes one way (`mail::MailAction`): to where a thread is already (or where it can't go),
  `mail::apply` changes nothing and returns `None`, which `Mail::perform` logs (`refused CODE of
  email N`) and shakes the message for (`shake::start`), in either window; never a toggle back out.
  Out of a place is into another: `s` takes a thread out of the archive, Spam, Blocked and the
  Trash (from News and Blocked, the sender's too: `mail::let_in`), and `q` is the way out of being
  blocked, and of Spam (approving the sender, approved already or not: `mail::out_of_spam`).
- Windows listen to `Mail`'s events: `MailEvent::Changed` reads lists, counts and threads
  again; `DraftChanged` (a draft saved as it's written, or emptied) only the drafts' list; `Sent`
  is a change too. Emit `Changed` for anything a list or a thread shows.
- An unread message's folded corner is drawn with `fold::folding` (how far it's folded now) and
  `fold::corner`, in every view: `fold::Folds`, a global, keeps how far each has got, so a change
  of read state turns it over once, wherever it's drawn first, and not again in another view. Its
  sheet's background and shadow go through `fold::sheet`, which draws them itself while the corner
  isn't flat: the corner cut away (the page shows there, nothing painted in its color) and the
  shadow following the cut (`fold/paper.rs`).
- An action that moves a message out of sight says where it went (`mail::Done::to`), and the
  main window flies an envelope there (`flight.rs`); undoing it flies the envelope back out
  of that tab, to the message's row or sheet (hidden until it lands: `flight::Landing`).
  A drawer the page doesn't show comes up for it, alone, at its place in its tab's row, the
  page's drawers sinking first (`drawers::Visit`, `Root::keep_visit`, from the flight on each
  frame), and goes back down `VISIT_STAY` after the flight; a flight back out of it starts once
  it's up (`Visit::up_at`). It's its section's (the tab, and the drawers the page showed): another
  shown, it's gone at once.
  Sorting the message open in the main window (an action that moves it, `Done::to`) goes on to
  the one under it in the list it was opened from, or the list's first, or the list, emptied
  (`Root::go_on`, `mail_list::next_after_sorting`); ⌘Z goes back to its page while the page is
  still where it went (`MovedOn`). A message's own window closes instead.
  Writing stopped without sending, the draft kept (closed, or left for another page:
  `ComposeView::finish`), its sheet folds into an envelope that flies to the Drafts drawer
  (`MailEvent::DraftKept`), in the main window; closed on a page of its own, the page lands on
  the drafts' list (`ComposeEvent::Closed`'s `kept`, `Root::show_kept_draft`).
  Sending a message written on a page of its own folds its sheet into an envelope that flies to
  the Sent drawer, from where `MailEvent::Sent` says the sheet was (`flight::Origin`). A reply
  stays in its thread (`from` is `None`): the message sent shows at once in its place, with no
  animation, and the thread keeps the room the reply took below it (`EmailView::room_below`), so
  the page doesn't jump; once it's drawn, the column glides to it as j and k go to a message, a
  little above the middle of the page (`EmailView::follow_sent`). With Reduce Motion on, nothing
  flies.
- Writing happens in the main window: a new message, a forward or a draft on a page of its own
  (`Page::Compose`, under Writings, which goes back to the page before, sent or closed with
  nothing kept), a reply at the bottom of the thread it
  answers (`EmailView::reply`; a draft of one too), in a message's own window as well. Its
  buttons are along the bottom of its sheet (`ComposeView::render_buttons`). A `ComposeView` keeps
  its draft however it goes (`on_release`), and not before something's written in it. The ⌘
  mail keys don't reach the message answered while writing (`Mail && !Compose`).
- A list has a row for each thread (`Store::emails_after`; Drafts, one for each draft; search, a
  thread by its best match): its oldest message unread, or all of it read, its newest
  (`rows::thread_row_select`), so a row's folded corner is its own message's. The list keeps its
  selection on a thread, whichever message its row shows (`MailList::row_for`), and an undo's
  envelope lands on its thread's row. `m` on a row is the thread's (`ToggleThreadRead`).
- Sort through lists everything in the inbox, read or not, in one list, newest first
  (`mail_list::whole_list`, Get back to too): a thread read stays where it is. A new sender's
  mail is no different there but for its badge. Only archiving or moving a thread takes it out.
  Every mailbox's list starts with its name (`Row::Title`, underlined by `underline.rs`). Every
  list the drawers are over leaves `ui::DRAWERS_HEIGHT` under its last row for them, and a thread
  as much under its last sheet.
- Threads: the `threads` table (`emails.thread_id`, a `ThreadId`; `threads.jmap_id` is the
  server's thread id in Phase 6). Every message is in one: on its own, a thread of one. A reply
  joins the thread of what it answers when it's sent (`Store::send_draft`); a draft is a thread of
  its own until then (found at the bottom of what it answers through `in_reply_to`). A thread shows
  everything in it (`Store::thread`, `thread_emails`). A thread's sender, whose flags move it
  (blocking, News), is whoever sent all the mail that came in it, from any of their contact's
  addresses. Which thread a message is in
  isn't a pending change: the server works it out from the headers.
- Contacts (`store/contacts.rs`): everyone who has written is one (`upsert_sender`, as their first
  message comes), and their flags (approved, news, blocked) are the contact's, for all of its
  addresses. They're related by keys, never by matching text: an address is a row of
  `contact_addresses` (`AddressId`; the address `UNIQUE`, ignoring case), one contact's, and a
  message that came in names the one it came from (`emails.from_address_id`; mine, none), so its
  sender is that address's contact (`Store::sender_of`, a `Sender`). The store's sender actions
  take a `ContactId`; an address from outside (a file, the sample) is looked up (`contact_of`).
  A name edited stays: mail fills in only an empty one, and it's the name their mail goes by
  (`rows::FROM_NAME`). A thread's sender is a contact: all the mail that came in it is from their
  addresses (`store::contacts::theirs`, in every query that asks whose a thread is). An address
  is one contact's: saving a contact (`Store::save_contact`) refuses one that's someone else's
  (`contacts::someone_elses` says whose), and the database refuses it too. Merging and splitting
  move an address's row to another contact, its mail with it; one mail came from can't be
  deleted (the key refuses it), so one taken off that has written is a contact of its own
  again. Merging (`m` on the index, contacts marked: `Store::merge_contacts`, asked first,
  no ⌘Z) makes them the first of them, its name, flags and primary staying, the others' addresses
  after it, their mail refiled as its is (`Store::refile_contact`). A contact's picture is a PNG in
  `contacts.picture`, what was in its circle (`picture_crop.rs`, `contact_picture::cropped`),
  drawn through `avatars::of` (read once; `avatars::forget` as it's saved). A contact's page is
  the main list in `ListMode::Contact` (their card a row of it, `Row::Card`: a `ContactCard`, its
  name and addresses read-only `TextField`s), in the Contacts tab; opened from
  anywhere but the index it remembers where from (`Root::back`), which Escape goes back to, and
  picking a tab forgets. Showing it from a click in a window goes through
  `root::show_contact_in_main_window`, deferred (the main window can't update inside its own
  update). Their card shows over any page too, narrower (`contact_card::Kind::Hover`), as the
  mouse rests on their name on a row (not in their own list), beside their message or the band's
  address (`hover_card::over`, `over_address`): a `HoverCard` for each window (`Root`'s and
  `EmailWindow`'s, by window id), in a layer of its own (`ui::layer::MENUS`, occluding). It goes
  a moment after the mouse has left both (its own `on_hover` ignoring keys:
  `HoverListenerMode::InputModalityIndependent`, so ⌘C on it keeps it), at once on a key that
  isn't ⌘ (`observe_keystrokes`), a click beside it, a scroll, or another page: the root says what
  its page shows as it draws it (`HoverCard::on_page`, `Root`'s `Shows`), since what the card is
  for can go with no word that the mouse has left it. A click before it shows cancels it
  (`HoverCard::dismiss`). Its Edit edits in the main window (`root::edit_contact_in_main_window`),
  its picture shows their page there.
- Lists and a message share a column (`layout::Layout`). Beside a message's sheet, in the
  margins, is who wrote it (`margin::beside`): theirs on the left, mine on the right (a message
  being written too); no address there and no buttons beside a message. A new or blocked sender's
  address, with Approve and Block, is in a band under the subject (`EmailView::render_band`).
  Who a message went to, and a Reply-To that isn't its sender, are its memo, at the top of its
  sheet (`memo.rs`): every message has one, to me alone too (only mine naming nobody, unsent,
  none). Where a thread is (its one place) and who sent it (all of its messages') are its labels
  (`labels::of`), stamped
  in the top right of the page by the sheets, not scrolling (`labels.rs`); nothing of it under a
  name. A newsletter (in News, or a news sender's anywhere) has the Newsletter sticker, last.
- Schema: `SCHEMA` is version 1 and runs only on a new database. A later change is a step at
  the end of `MIGRATIONS`, with a test that upgrades a database from the version before; never
  edit `SCHEMA` (its comments included) or a step that has shipped. A database newer than the
  code isn't opened. The steps run with foreign keys off (one may build a table again, as 8
  does `emails`), each committed only if every key still finds its row (`store::schema::migrate`).
- Addresses: what the app shows is `Address::display`, `Name · email` (the dot faint where it can
  be: `ui::name_dot`, `TextField::addresses`), never with angle brackets; what's stored, sent and
  written into a message (the "wrote:" line of a quote) is `Address::header`, `Name <email>`. The
  To, Cc and Bcc fields hold their recipients as pills (`ComposeView::pills`, `pills.rs`), what's
  typed after them in the field, and save the other (`ComposeView::draft`, both); `parse_list`
  reads both.
- Errors: the `Store` returns a `Result` from everything that reads or writes; a view that can
  only go on logs it with `LogErr::log_err` (`failed to …`, with its causes, on stderr).
- The user's personal details (name, address) stay out of the code, sample data and tests:
  the sample identity is `Me <me@example.com>`.

## Colors and type

- The text is Atkinson Hyperlegible Next (`fonts.rs`, the OFL files in `assets/fonts/`), loaded
  before the theme; `theme::SANS` names it. It has no ⌘ glyph (nor ⇧, ↩, arrows), which falls
  back to the system font.
- Sizes: a message's text (and one being written) is `email_view::BODY_SIZE`/`BODY_LINE_HEIGHT`
  (20/31). Everything else is in the interface's scale, `theme::UI_SCALE` (105%): a text size, a
  line height or the height of what holds a line goes through `theme::ui_px(n)` (a constant: `n *
  UI_SCALE`), and a window's rem too (`theme::scale_window`, as it opens). The room around them (padding, gaps) stays in plain `px`.
- E-mail addresses are in `theme::MONO` (`.AppleSystemUIFontMonospaced`, the system's SF Mono,
  there on every Mac), wherever they show: `TextField::addresses` (in text) or `address_list`
  (a field where they're typed), `ui::text_with_addresses` in a label, `font_family(theme::MONO)`
  on an element that holds just one.
- The window renders in Display P3 (`use_display_p3`). `theme.rs` gives every color in OKLCH
  through `color::oklch`. Don't use `rgb(0x…)`: those values are read as P3, not sRGB.

## Design mockups

- An HTML mockup or preview (ideas for a design, variations to pick from) is a plain HTML file
  made for the purpose, in `references/` as `frame.html`, `fonts.html` and `dark.html` are, that
  opens in a browser on its own. Don't make it with Claude's design tools or as a Claude artifact
  (no design canvases, artifact types or published pages), even when the session offers them.

## gpui gotchas

- Mouse-down handlers bubble from the innermost element out. `TextField` focuses itself and
  stops propagation. Toolbar handlers call `prevent_default` to keep focus where it is.
- A div's `on_mouse_move` runs only while the mouse is over it. A drag that has to go on past an
  element's edges (a selection, the cropper's) listens to the window (`window.on_mouse_event`,
  from its paint), as `TextField` does while it's selecting.
- `on_hover` (by default) takes the mouse off an element as a key is pressed, until it moves
  again: a hover that has to last through a key says `HoverListenerMode::InputModalityIndependent`.
  A key listener registered from an element's paint (`window.on_key_event`) hears only keys whose
  focus is inside it; one for any key in the window is `cx.observe_keystrokes`.
- Key bindings only match when something in the window has focus: with the focused element
  gone from the tree, dispatch starts at the root, which has no key context. `Root` refocuses
  its page when that happens (`on_focus_lost`).
- `Not` in a key context predicate checks the whole context stack: `Mail && !TextField` is
  false anywhere inside a text field.
- Escape: `TextField` binds it to `DismissMenu` and passes it on when no spelling menu is
  open; `Root`, `EmailWindow` and `ComposeView` handle it next.
- A binding as deep as a text field's own (`Suggesting > TextField`, the row of a field with
  contacts suggested under it: `compose::bind_keys`) wins over the field's only if it's
  registered later: `compose::bind_keys` runs after `text_field::bind_keys`. Its handler can
  call `cx.propagate()` to pass the key on to the next binding, the field's own (the pills' ⌫,
  ←, ⌘Z: `Addresses > TextField`, when there's no pill for them).
- A key with no character of its own (⇧Tab's backtab counts as none) and neither ⌘ nor ⌃ goes to
  macOS's text system first, and gpui dispatches it only when that answers with a command
  (`doCommandBySelector:`, from the standard key bindings). ⇧⌥Tab has none, so no binding ever saw
  it: `keys::let_shift_option_tab_through` gives it Tab's character. A new binding of that kind
  may need the same.
- The e2e script presses keys by key code. Writing switches the keyboard to the message's
  language (Slovak is QWERTZ-ish: `Z`/`Y` and the number row differ) and back to the one there
  was when it ends (`input_source::restore`); the script checks that it's U.S. again.

# Work

Waterway from Phase 5.4 onward. See [TASK.md](TASK.md) for the brief and Git history for older entries.

## Pending

### Phase 6 — JMAP

- [ ] Set up Stalwart locally for integration tests. Discover the Fastmail session via `/.well-known/jmap` and keep the API token in Keychain.
- [ ] Fetch mailboxes by role, recent mail (`Email/query` and `Email/get`), threads and senders' first-seen dates. Follow `Email/changes` and `Mailbox/changes` with push while running. Store account, session, identity, state strings and push cursor in `sync_state`. Commit each cursor with the changes it covers so a crash can't skip mail.
- [ ] Use a separate `Store::open` connection and thread. Commit small batches to limit UI write stalls and send one `MailEvent::Changed` per batch via a channel drained by `cx.spawn`.
- [ ] Extend the typed `jmap_id` import to upsert. Store the message, attachments, raw blob ID and sent time together. Map server threads to `threads.jmap_id` and pass the local thread to `Incoming`. Test merging a local thread into an existing server thread. Keep held-out messages associated with their original server thread.
- [ ] Map the actual plain text and HTML parts into `insert_incoming`, including `format=flowed`. Handle HTML-only mail and inline content IDs. Replace `mock_blobs` with background downloads for attachments and inline images. Show download progress and preserve the log checks.
- [ ] Keep the server's full mailbox set per message so a move preserves unrelated labels. Map News, Get back to and Blocked by name. Show unknown folders in the archive and leave them alone until sorted. Preserve News membership for news in Get back to.
- [ ] Reconcile moves from another client with `threads.mailbox` using the newest incoming message and the Spam and Blocked exceptions. Apply the same filing differences on updates that insertion already queues on arrival.
- [ ] Extend draft revision coalescing to other changes per message. Test send ordering, undo and protection of locally changed fields during import. Track attempts and errors so one failed message can't stall the queue. Retry offline work and clear acknowledged changes.
- [ ] Use `Email/set` and `EmailSubmission/set`. Check Message-ID after a timeout before retrying a send. Preserve reply headers. Sync drafts and test undo after the server deletes a draft.
- [ ] Preserve keywords including `$seen`, `$answered`, `$forwarded`, `$flagged`, `$junk` and `$notjunk`. Decide how to sync contact flags and whether Sent recipients start approved.
- [ ] Bound `MailList::reload` around the selection. Page Sort through and Get back to or show when the drawer count exceeds `INBOX_LIMIT`.

## Done

### 2026-12-13 — White and dark green drawers, Drafts saying 0

- [x] The drawers that were the page's off-white (the archive, Spam, Blocked, the Trash, Drafts, Contacts' Blocked, and Sort through and Get back to when empty) are white in the light theme. In the dark theme they stay the page's colour, since nothing there was off-white.
- [x] Sent's and Approved's drawers are dark green with white letters, like New senders' purple and Get back to's red. The dark theme has a darker green with light letters. The field is renamed `Theme::green` from `light_green`.
- [x] An empty Drafts drawer says 0. The rule is `Drawer::tally`: a counted drawer shows its count, 0 included, except that empty Sort through and Get back to show their check. Contacts' groups count the same way, so an empty Blocked says 0 too.
- [x] A new unit test covers `Drawer::tally`, and the theme test checks white. The `drawers` scenario deletes the only draft, checks `drawer drafts holds 0`, takes a screenshot (`drafts-empty`) and undoes it. All 320 unit tests and 1,072 off-screen checks passed; the screenshots of the archive, Contacts, Writings and dark Sent look right. The VM's `core contacts` passed 197 checks (`target/e2e-vm/20261213-153817/`), its Sent, Inbox and dark screenshots showing the new colors.

### 2026-12-13 — OR in search

- [x] Mail and contacts search take `OR` (in capitals only; `or` is a word), brackets to group and quoted phrases, as Gmail does without its curly braces. One parser, `src/query.rs`, reads what's typed; the store renders it as an FTS5 query with every term quoted, so FTS5's own syntax (`NOT`, `column:`) stays plain words, and contacts match it by substring as before. Straight, curly and Slovak `„…“` quotes all make a phrase. A query still being typed searches as far as it goes: a dangling `OR` is dropped, an open bracket or quote closes at the end, and an open phrase's last word is a prefix.
- [x] 9 new unit tests cover the parser, FTS5 queries and contact matching. All 319 unit tests and 1,068 off-screen checks passed, including `OR`, lowercase `or`, a phrase and brackets in both searches. The VM's `core search contacts` passed 219 checks (`target/e2e-vm/20261213-152429/`), with `"website redesign" OR (faktura november)` typed through macOS's text system finding both threads.

### 2026-12-13 — Markdown without a fixed line width

- [x] Unwrapped every tracked Markdown file so each paragraph, list item and table row is one line. Front matter, code fences, tables and HTML are unchanged. Pandoc's GFM syntax tree, with soft breaks read as spaces, is the same for every file before and after. A copy with one word changed was reported as different. AGENTS.md now asks for Markdown without a fixed line width. `references/mail/README.md` is outside Git and was left alone.

### 2026-12-13 — Search selection

- [x] Triggering search leaves nothing selected and no gold dot. The dot had stayed on the mouse's last pick, such as a result opened with a click. Whenever the field takes the keyboard, the results are deselected and the mouse's pick is cleared. A search no longer selects its first row by itself, so ⌘D in the field can't move a hidden message. Return or ↓ selects the first result. The list logs `gold dot on email N` and `no gold dot on an email`.
- [x] The same applies to the contacts search. The index drew its dot on whichever card was selected and reselected the first found on every keystroke. `/`, a click in the field and coming back from a contact's page now deselect it, and Return or ↓ selects the first. Root calls `deselect_results` where the field takes the keyboard: gpui's focus listener only fires for an active window, which the off-screen window isn't. The index logs `gold dot on contact N` and `no gold dot on a contact`.
- [x] The new off-screen checks failed without the fixes and passed with them. All 310 unit tests and 1,061 off-screen checks passed. All 218 checks across `core`, `search` and `contacts` passed in the VM. Reviewed the screenshots in `target/e2e-vm/20261213-150544/` and `target/e2e-vm/20261213-151536/`.

### 2026-12-13 — Code review

- [x] Startup parses explicit paths and commits the seed, preview and initialized marker together. Mail imports require regular files within the import folder. The identity address no longer approves incoming mail automatically. Startup and import tests passed.
- [x] Migration 17 keeps attachments and queue IDs from being reassigned. Transactions and nested savepoints roll back on unwind. Typed server Email IDs are distinct from Message-ID. Queue filing decisions on arrival and replace a pending draft revision on each save.
- [x] Moved drafts into `store/drafts.rs`. Undo restores imported drafts including nullable language, headers, HTML, attachments and pending edits. Purging other mail keeps the undo. The 68 store tests and 92 off-screen Trash and compose checks passed.
- [x] Downloads use a private, unique folder per attachment. A purge removes only the verified file. Pre-upgrade downloads are left alone and fetched again on demand. Tests cover two databases side by side, a replaced file and stale IDs. The 51 thread UI checks passed.
- [x] Bound HTML nesting and image decoding. Disable nested SVG resources, isolate original HTML browsing data, restrict external links and validate cached text ranges.
- [x] Tab and ⇧Tab stay on News. A drawer sinks before the next rises on rapid moves. All 1,044 off-screen checks passed. Updated the VM window test to check both IDs in the undo log and reran all 24 window checks successfully.
- [x] A reply or an unblock keeps other senders' blocked mail separate. Preserve the Trash expiry and compare new messages with the server mailbox when queuing changes. Both regressions reproduced before the fix and all 70 store tests passed afterward.
- [x] Check To, Cc and Bcc in both the editor and store. A saved reply keeps References after the original is purged. The final Rust run passed all 310 tests outside the sandbox with macOS image decoding available. Formatting and both Clippy runs passed. All 1,044 off-screen checks passed again. Reviewed the reply, recipients, draft and interrupted drawer screenshots.
- [x] All 286 checks across 18 macOS VM scenarios passed. Reviewed attachment, reply, Bcc, newsletter, original, News, dark mode and recipient screenshots in `target/e2e-vm/20261213-145008/`. Opened the preview once on its scratch database and confirmed version 17, mail present and no foreign key errors.

### 2026-12-13 — Project instructions

- [x] Split storage, gpui and UI testing guidance into project skills shared by Claude Code and Codex. Removed older history and follow-ups, keeping Phase 5.4 and the JMAP plan.
- [x] Validated all three skills through both paths. Formatting and both Clippy runs passed. All 293 unit tests passed outside the sandbox after a macOS TIFF conversion failed inside it.

### 2026-12-13: Phase 5.4: Inbox, Writings, News, Contacts; drawers that come up (branch `phase-5.4`)

- [x] The toolbar's tabs are the Inbox, Writings, News and Contacts (`navigation::Tab`, `⌘1`–`⌘4`, the View menu, ⌥Tab around them). Writings holds Sent and Drafts as drawers along the bottom of its pages, white like the archive, sharing the row, with neither counts nor keys (nothing moves mail into them); it opens on Sent, Tab and ⇧Tab go between them. A message written on a page of its own is under Writings (`Root::open_tab`), its drawers under the sheet, none pulled out; closed with a draft kept, the envelope flies into the Drafts drawer and the page lands on the drafts' list, the draft selected (`ComposeEvent::Closed`'s `kept`, `Root::show_kept_draft`); the back button says Drafts once something's written. The pill slides to whichever tab is open as it's drawn (`open tab: CODE`), not from each place that changes it.
- [x] News has no drawers: none over its list nor a message from it (`no drawer pulled out`).
- [x] Contacts split into drawers, its groups (`ContactStatus::DRAWERS`, `navigation::Drawer`): Approved (where it opens, New contact on its index), New senders and Blocked, each an index of its own (`ContactList::group`, `loaded N contacts in GROUP`, `showed drawer GROUP`). The search finds anyone, none pulled out, "Contacts" over it. A contact's page and a message opened from it have the drawers too, theirs pulled out (approved on the card, it moves to Approved); back from their page lands on their drawer as they are now.
- [x] A drawer comes up for mail moved into it from a page that doesn't show it (`drawers::Visit`, `Root::keep_visit`): the page's drawers sink (200 ms), it rises alone at its place in its own row (260 ms; its mist with it where the page has none), takes the envelope in, stays up 3 s after the flight (`VISIT_STAY`), sinks, and the page's drawers rise back. Undone, it comes up first and the flight back starts once it's up (`Visit::up_at`). Logged as `drawer CODE came up` and `went back down`.
- Decision: Writings opens on Sent, its first drawer, as the Inbox opens on Sort through.
- Decision: closing a draft lands on Drafts (the spec); closing with nothing written goes back to the page before, and sending still goes back to the page it was written from (the operator's earlier pick), the Sent drawer coming up there for the envelope if that page doesn't show it.
- Decision: whether a drawer comes up is decided as the flight's first frame is drawn (the page as it is after going on from what was sorted, or back from writing), never later: a page changed mid-flight (⌘, to Settings, say) brought one up over the new page, under a click.
- Decision: a drawer come up lets clicks through its mist (only the drawer itself takes them): on News the list's bottom stays clickable for the 3-odd seconds it's up.
- Decision: on Contacts' indexes, a card says New sender or Blocked only in a search's results, where the groups mix; in a group's every card would say the same. News stays on the card.
- Decision (taken back after the operator's look, below): Contacts' drawers had no counts, as Writings' hadn't.
- [x] The operator's look: a drawer come up is its section's (the tab, and the drawers the page showed): another tab shown while it's up, or a page with other drawers, it's gone at once (`drawer MAILBOX gone`), theirs in place, not rising. Drafts' drawer counts the drafts (nothing with none: no check, `Mailbox::checked_when_empty` is only Sort through's and Get back to's), and each of Contacts' its contacts (`Store::contacts_in`), `drawer CODE holds N` as a count changes (`Root::refresh_counts`, on a draft saved too). `⌥S` and `⌥D` open Sent and Drafts from anywhere. Sent's and Approved's drawers are light green (`Theme::light_green`), New senders' purple, its letters white (`Theme::purple`); Blocked stays white (no color given for it).
- Tests: unit 292; off screen 1008 (`drawers`: Writings' drawers, Tab between them, the Trash's coming up from Sent and again for ⌘Z, none coming up on a page gone to mid-flight; `news`: no drawers, Get back to's coming up; `contacts`: the three drawers, Tab, a click, a contact's pulled out, the search; `compose`: landing on Drafts). The VM's full suite 282 (`target/e2e-vm/20261213-134737/`: `news` with Get back to's drawer coming up on the real clock and going back down after 3 s, `contacts` Tab and ⇧Tab between its drawers, `compose` landing on Drafts). After the operator's look: unit 293 (each group's count); off screen 1035 (`drawers`: ⌥S, ⌥D, a drawer come up gone at once on ⌘4 and ⌘2; `compose`: Drafts' count up and down; `contacts`: each drawer's count, again as Emma's approved; `menu`: the drawers in the dark); the VM's core and `contacts`, 197 (`target/e2e-vm/20261213-140043/`: ⌥D and ⌥S through macOS's text system, Sent's drawer light green); before merging, the VM's full suite 284 (`target/e2e-vm/20261213-141201/`).

# Work

The history of the work on Mail: what's pending, what's done, and decisions worth keeping.
Newest first within each section. See TASK.md for the brief.

## Pending

### Phase 3: JMAP (Fastmail)

- [ ] Account setup: Fastmail API token (Keychain), session discovery (`/.well-known/jmap`).
- [ ] Initial sync: mailboxes by role (`mailboxes.jmap_id`), `Email/query` + `Email/get` for
      the recent mail, threads, senders' first-seen dates.
- [ ] Incremental sync with `Email/changes` and `Mailbox/changes` (state strings in
      `settings`), and push (EventSource) while the app runs.
- [ ] Send `pending_changes` (`mailbox=…`, `seen=…`, `send`) with `Email/set` and
      `EmailSubmission/set`, then clear them; retry while offline.
- [ ] Bodies: fetch the text and HTML parts; render HTML safely, with remote content blocked
      for senders who aren't approved (the model is in place: `remote_images`).
- [ ] Attachments from the blob download URL instead of `mock_blobs`.
- [ ] Approved senders and News: decide where they live on the server (contacts group or
      a Sieve rule), so other clients agree.
- [ ] Drafts synced to the server's Drafts mailbox.

### Later

- [ ] Selectable message text (copy part of a body).
- [ ] Threads: show a conversation together.
- [ ] Spelling page (learned and ignored words), as in Self.
- [ ] Rich text when writing (the text field supports markdown already).
- [ ] The reply's "On …, X wrote:" line in the message's language (it's English now, and a
      Slovak reply marks its words as misspelled).

## Done

### 2026-12-05: Digits for the tabs

- `1`…`6` show Inbox, News, Sent, Drafts, Archive, Spam (as `⌘1`…`⌘6` do), bound in
  `MainWindow && !TextField`, so a digit in the search or a settings field types. Bound after
  the ⌘ versions, so the View menu still shows `⌘1`…`⌘6` (gpui's macOS menus take the earliest
  binding). `7`–`9` do nothing until there are more tabs.
- e2e: `1` goes back to the inbox; `2` in the search field types instead of showing News
  (79 checks pass in the VM).

### 2026-12-05: Phase 2, the app on a local database

- Rust + gpui app, pinned to the same zed revision as Self (`9fa23a0`). Reused from Self:
  `text_field.rs`, `spelling.rs` (en_US, sk_SK Hunspell via spellbook), `input_source.rs`,
  `markdown.rs`, `color.rs`, `window_state.rs`, the icons and `script/e2e/uihelper.swift`.
- SQLite store (`store.rs`): mailboxes, senders (approved, news), emails, FTS5 search with
  BM25 (subject 10, sender 4+4, recipients 2, body 1; diacritics removed), attachments with
  on-demand download, drafts, sending (signature appended, language remembered per
  recipient), language rules, signatures per language, settings, and `pending_changes` for
  the coming sync. Nested transactions via SAVEPOINTs.
- Sample mail for a new database (`sample.rs`), in English and Slovak, with attachments
  (small real PDFs).
- Main window following `references/mail-mockup.jpg`: pill tabs (Inbox, News, Sent, Drafts,
  Archive, Spam) with counts; rows of "• Subject <address>" and a two-line preview.
  The inbox has sections: New senders (explained), New (with Power through), Seen; at inbox
  zero, "Inbox zero" and the latest news under it.
- Message view: sender card with the whole address and a Copy button, the sender's history
  (messages since, domain), a red Reply-To when it differs, badges (New sender, News, Spam),
  blocked remote content for senders not approved, attachments with name and size, opened
  (downloaded) on demand.
- Actions with one-key shortcuts and ⌘ versions, each undoable with ⌘Z: archive, read/unread,
  spam, approve sender, sender to News; copy the sender's address; open in a new window (also
  ⌘-click); reply, reply all, forward.
- Power through: the oldest new message first; m/a/s go on to the next, j skips, k goes back,
  ⌘Z brings the last one back; "All caught up" at the end.
- Compose window: To, Cc, Subject, text; spellchecked in the message's language, which follows
  the first recipient (rules for the address, domain, top-level domain; `.sk` is Slovak by
  default) until picked by hand (⌘L); the keyboard follows; the language's signature under the
  text; saved as a draft as you type; ⌘Return sends, ⇧⌘⌫ discards, closing keeps the draft.
- Settings (⌘,): name and address to send as, a signature per language, language rules.
- Keyboard shortcuts panel (⌘/), menus without mail actions (so letters never fire there).
- Theme in OKLCH (Display P3), light and dark, blue from the logo.
- Scripts: `script/bundle` (Mail.app, `sk.klevo.mail`), `script/make-icon` (icon from the
  logo), `script/e2e/run` and `script/vm/{e2e,sync}` for the end-to-end test in the
  `mail-macos` VM (cloned from Self's `self-macos`).
- Decisions:
  - No Screener: unapproved senders land in the inbox in their own section; remote content
    blocked until approved (`y`).
  - Plain-letter shortcuts in `Mail && !TextField`; ⌘ versions in `Mail`; a text field's own
    ⌘A/⌘C/⌘Z win inside it. `m`, `n` and `f` have no ⌘ version (⌘M, ⌘N and ⌘F are taken).
  - Opening a message marks it read; powering through doesn't (`m` does), so skipping leaves
    it new.
  - Archiving marks read. Archive in Archive moves back to the inbox.
  - The body is plain text for now (HTML comes with JMAP).
  - List previews leave out quoted text, the "… wrote:" line and the signature.
- Tests: 53 unit tests; the e2e test (77 checks) passes in the `mail-macos` VM.

### 2026-12: Phase 1, the logo

- `references/logo.png`; `script/make-icon` makes `assets/app-icon/` from it.

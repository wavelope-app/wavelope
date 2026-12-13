# Work

The history of the work on Waterway: what's pending, what's done, and decisions worth keeping.
Newest first within each section. See TASK.md for the brief.

## Pending

### The drawers (branch `inbox-drawers`)

- [ ] Drawers in a message's own window (`email_window.rs`): it has no tabs, so what moves a
      message out of it has nowhere to fly; drawers along its bottom would give it somewhere,
      a click on one opening it in the main window.

### Phase 4.12 follow-ups

- [ ] After a word with an emoji of its own (`ok`, `Hi`), ⌃⌘Space shows macOS's compact
      suggestion (👍 👌 ✅ ⌄) instead of the picker, and picking from it inserts nothing: the
      field is asked for the text around the cursor, but nothing comes back to replace the word
      (no `replace_text_in_range`). Self does the same (gpui's, the same revision), seen in the
      VM on 2026-12-11. The chevron in it opens the full picker, which works.
- [ ] A click on a new message's sheet between the body's text and the signature (not on a field)
      took the keyboard out of the body: what was typed next went nowhere (`key space:
      nothing`). Seen once in the VM, from an emoji probe; a click there could put the cursor at
      the end of the body.

### Phase 3 follow-ups

- [ ] `⌘K` with nothing usable on the clipboard (or selected) does nothing: it should ask for the
      address, in a small field over the selection (the plan's way).
- [ ] The signature goes after a reply's quote (as before Phase 3, and the e2e checks it there):
      above "On …, … wrote:" is where mail programs put it.
- [ ] A reply quotes all its message shows, a newsletter's images and tables too; a long quote
      might be cut, as Gmail cuts it ("…").

### Phase 4.11 follow-ups

- [ ] An inline image's attachment is downloaded on the main thread as the message is shown
      (`email_view::pictures`): instant from the mock blob store, but in Phase 6 it's the
      server, and it should go off the main thread (an asset that downloads, then decodes).
- [ ] A transparent image drawn on the dark sheet: a logo in dark letters with no background
      (common) is unreadable in dark mode. Mail programs put a light backing under images, or
      leave them; try a backing in the sheet's light color, only in dark mode.
- [ ] An image among text is at most 1.4 em high: a newsletter's logo in its header row (next to
      "View in the browser") shows at 28 px. Fine for icons; a row of only a logo and a link
      might let the logo be as big as it is. A signature's logo in a table's row beside its
      contact details too (a 114×144 `data:` PNG in the operator's mail): a row is never a
      figure (`is_figure`), so it's line-high.
- [ ] Images from the web are fetched again each launch (gpui's asset cache is in memory): a
      cache on disk, by URL, would save it (and say less to the sender about when it's read).

### Phase 5.4 follow-ups

- [ ] Tab and ⇧Tab from News, which has no drawers now, still go to Sort through.
- [ ] A move into another drawer while one's up for the last (`x`, then `a` at once, on News)
      swaps it for the new one at once, without its sinking.

### Phase 5.3 follow-ups

- [ ] Merging can't be undone (it asks first): an address taken off again in the editor is a
      contact of its own, its mail with it, but the name, picture and flags stay the first's.
- [ ] A draft deleted, undone after the sync took its `destroy=`, is a new draft to the server
      (its jmap id gone): fine for Phase 6's sync, which hasn't been written; check it then.

### Phase 5.2 follow-ups

- [ ] In a message's own window (the narrow margin) the picture is as it was, 36 across beside the
      line with the name over the sheet, not level with the sheet's top: there's no room in that
      margin for a bigger one.
- [ ] The preview's pictures are macOS's account pictures (animals, flowers), not photos of
      faces: they show where a picture goes and how big, not how a photo of someone reads at 52.
      The faces drawn for those without one (`faces.rs`) are in the preview too.

### Phase 5.1 follow-ups

- [ ] A pill selected still shows the caret after it, in what's typed; macOS's Mail hides it.
- [ ] A thread of fourteen: the memo lists every name, wrapping (as picked); if it's too much on
      every sheet, the mockup's "and N others" past six is there to go back to.

### Vim's combos follow-ups

- [ ] Rows marked and sorted: one envelope flies (from the selected row, or the first that went);
      the others shrink into theirs where they were and go. A flock of envelopes might say "all
      of these" better.
- [ ] The mouse moving over the list moves the selection, so while marking it marks the rows it
      passes, as j and k do. If that surprises, marking could ignore the mouse.

### Phase 5 follow-ups (contacts)

- [ ] Contacts live only here: a name, an address or a picture edited isn't queued for the
      server. Phase 6 decides where they go (JMAP Contacts, or CardDAV), with approved, News
      and blocked (see the next section's "Approved senders and News").
- [ ] The people I've written to who never wrote aren't contacts, so they're never suggested
      in To, Cc and Bcc. The first sync could make them known contacts from my Sent mail
      (below, "Senders").
- [ ] Suggestions go by name and alphabet: those I write to most could come first (a count of
      sent mail by address).
- [ ] A contact can't be deleted (merged, since Phase 5.3: `m` on the index); a contact added by
      hand and never written to stays until it is.
- [ ] I have no picture beside what I write and what I sent (`compose::me`: none, since Phase
      5.2 drops the silhouette): an identity picture in Settings.

### Phase 6: JMAP (Fastmail)

TASK.md numbers it Phase 6 now (Phase 5 is contacts); entries in Done before 2026-12-12's
Phase 5 call it Phase 5.


- [ ] Account setup: Fastmail API token (Keychain), session discovery (`/.well-known/jmap`).
- [ ] Initial sync: mailboxes by role (`mailboxes.jmap_id`), `Email/query` + `Email/get` for
      the recent mail, threads, senders' first-seen dates.
- [ ] Incremental sync with `Email/changes` and `Mailbox/changes` (state strings in
      `settings`), and push (EventSource) while the app runs.
- [ ] Send `pending_changes` (`store::Change`: `mailbox=…`, `seen=…`, `send`, `destroy=<jmap
      id>`, read back with `FromStr`) with `Email/set` and `EmailSubmission/set`, then clear
      them; retry while offline. Before the sync is written (review finding 5): a migration
      adding `attempts` and `error` to `pending_changes`, so a `notFound` or `invalidProperties`
      doesn't stop the queue; and a pure, tested `coalesce` of a message's changes into one
      patch (the last `mailbox=` and `seen=` win, `send` first: archive then ⌘Z is nothing), its
      keys being what's dirty here, which an incoming change mustn't overwrite.
- [ ] Sending twice after a timeout: `send_draft` gives the message its Message-ID; before
      creating it again, look it up on the server (`Email/query` by its header). A reply sends
      `inReplyTo` and `references` from `message_id` and `references_header`, and queues
      `$answered` on what it answers.
- [ ] Bodies: the text part (`textBody`, `fetchTextBodyValues`) and the HTML part
      (`htmlBody`, `fetchHTMLBodyValues`) go to `insert_incoming`, which picks Phase 3's route
      (`phase3-plan.md`). `textBody` falls back to the `text/html` part in HTML-only mail (RFC
      8621): that's no text part. `format=flowed` comes from the part's Content-Type (its
      `headers`). Inline images need `cid` and `disposition` on `attachments`.
- [ ] Attachments from the blob download URL instead of `mock_blobs`, off the UI thread:
      split `attachments::download` into a fetch (on `background_executor`) and storing the
      file (main thread), with a "Downloading…" state on the row. The log lines stay.
- [ ] Approved senders and News: decide where they live on the server (contacts group or
      a Sieve rule), so other clients agree. `insert_incoming` files a news or blocked sender's
      mail there by writing `mailbox` directly, with no pending change: once the row has a
      `jmap_id` and that isn't the server's mailbox, record a `Change::Mailbox` in the same
      transaction (review finding 4), or the next sync puts it back.
- [ ] Senders: my own mail (and mail without an address) makes none now (Phase 4's review).
      The people I've written to could start approved, from my Sent mail on the first sync, as
      contacts (`store/contacts.rs`: one per person, their addresses, the flags theirs).
- [ ] Drafts synced to the server's Drafts mailbox.
- [ ] The sync on its own connection (`Store::open`) and thread, committing in small batches
      (an `Email/get` page per transaction): the UI's writes wait up to rusqlite's 5 s busy
      timeout behind a long one. One `MailEvent::Changed` per batch, through a channel that a
      `cx.spawn` task drains (as `Spelling::load_in_background` does).
- [ ] Ingest what the server sends: `Incoming` has its Message-ID and References now
      (`message_id`, `references_header`, migration 8), but no `jmap_id`, `thread_id` or
      attachments: one `insert_incoming` should store all of a message, in one transaction (the
      caller adds attachments and joins threads on its own now). Columns still to add:
      `sent_at` (`received_at` is also when a draft was saved; JMAP has both) and `blob_id` (the
      raw message). `Store::upsert_from_server` keyed on `jmap_id`, keeping `mailbox` and `seen`
      of rows with pending changes.
- [ ] Sync state (review finding 8): a `sync_state (key, value)` table for the account id, the
      session and each type's state string, the `identityId` sending needs, and push's cursor,
      written in the transaction of the rows a `/changes` response made (or a crash replays or
      skips them). Drop `mock_blobs` in the migration where blobs download for real.
- [ ] Mailboxes (review finding 6, decide before the sync): a message is in a set of mailboxes
      in JMAP, here in one, or two since Phase 4.7: in Get back to, news is in News too
      (`emails.also_in`, queued as `also=news` / `also=none`, so the patch adds News rather than
      taking it away). Keep the server's set as last seen in an `email_mailboxes (email_id,
      mailbox_jmap_id)` table, `emails.mailbox` the one shown, by priority (trash > junk >
      drafts > blocked > later > news > inbox > sent > archive), so a move patches
      `mailboxIds/<old>: null, mailboxIds/<new>: true` and keeps labels. News, Get back to and
      Blocked have no JMAP role: create them by name (`Mailbox/set`), their ids in
      `mailboxes.jmap_id`. Mail in a folder Waterway doesn't know: shown in the archive, never
      moved unless sorted. The database refuses a mailbox code it doesn't know now (a foreign
      key, migration 8), and reading one is an error: the mapping must never write one.
- [ ] Keywords (review finding 7): only `$seen` has a column. `emails.keywords` (the server's
      object), `Change::Keyword { name, set }` with `seen=` as one of them: `$answered` and
      `$forwarded` on what's answered or forwarded (a forward needs a `forward_of`), `$flagged`,
      and `$junk`/`$notjunk` with Spam and Not spam, which the server's filter learns from.
- [ ] Threads (review finding 9; Phase 4.9's table): the server's `threadId` goes in
      `threads.jmap_id`. When a message first gets its `jmap_id`, its thread takes the server's
      `threadId`, merging into the thread that has it already, if one does
      (`Store::adopt_server_thread`, tested), or a second reply not yet sent stays in a thread
      of its own. A held-out thread (`threads.held_out_of`) has none: its messages' `threadId`
      is the thread they're held out of, and mail coming in to that one from a sender bound for
      Spam or Blocked is held out as `thread_for_incoming` does now.
- [ ] A thread's place from the server (Phase 4.9): the server has a mailbox for each message,
      here a thread has one. When another client moves one message, the thread goes where its
      newest message that came in is (migration 10's rule), or is held out, if it's in Spam or
      Blocked out of someone else's thread; a change for the others queued so the server agrees.
      What's sent stays per message (`mailbox=` for each one that moved, `coalesce` unchanged).
- [ ] Ids from the server get types of their own as the sync adds them (`JmapId`, `BlobId`,
      the server's thread id, and `AttachmentId`), as a message's id here is an `EmailId` and a
      thread's a `ThreadId`: never one for another.
- [ ] Reloads after a change: `MailList::reload` re-reads as many rows as are loaded (all of
      them after `G` in the archive). Cap it near the selection (5 × `PAGE`) before real
      mailboxes come in. Sort through and Get back to are loaded whole, up to `INBOX_LIMIT`
      (2000), while their drawers count all of it: with a real inbox, page them too, or say
      there's more (review finding 16).

### Phase 2.1 follow-ups

- [ ] Selected text: a right-click menu (Copy, Look Up), selecting with the keyboard (⇧ and
      the arrows), and one selection across the header and the body (each is a field of
      its own now).
- [ ] The flight for actions from a message's own window: it has no tabs, so nothing flies
      there now (the main window's tab doesn't gulp either).

### Later

- [ ] The mist only fades the list: gpui has no backdrop blur for the frosted glass the mockup
      has (`backdrop-filter`).
- [ ] Threads: acting on a whole thread at once (archiving a conversation); a draft reply
      shown in its thread.
- [ ] Spelling page (learned and ignored words), as in Self.
- [ ] Rich text when writing (the text field supports markdown already).
- [ ] The reply's "On …, X wrote:" line in the message's language (it's English now, and a
      Slovak reply marks its words as misspelled).

## Done

### 2026-12-13: Phase 5.4: Inbox, Writings, News, Contacts; drawers that come up (branch `phase-5.4`)

- [x] The toolbar's tabs are the Inbox, Writings, News and Contacts (`navigation::Tab`, `⌘1`–`⌘4`,
      the View menu, ⌥Tab around them). Writings holds Sent and Drafts as drawers along the
      bottom of its pages, white like the archive, sharing the row, with neither counts nor keys
      (nothing moves mail into them); it opens on Sent, Tab and ⇧Tab go between them. A message
      written on a page of its own is under Writings (`Root::open_tab`), its drawers under the
      sheet, none pulled out; closed with a draft kept, the envelope flies into the Drafts drawer
      and the page lands on the drafts' list, the draft selected (`ComposeEvent::Closed`'s
      `kept`, `Root::show_kept_draft`); the back button says Drafts once something's written.
      The pill slides to whichever tab is open as it's drawn (`open tab: CODE`), not from each
      place that changes it.
- [x] News has no drawers: none over its list nor a message from it (`no drawer pulled out`).
- [x] Contacts split into drawers, its groups (`ContactStatus::DRAWERS`, `navigation::Drawer`):
      Approved (where it opens, New contact on its index), New senders and Blocked, each an index
      of its own (`ContactList::group`, `loaded N contacts in GROUP`, `showed drawer GROUP`). The
      search finds anyone, none pulled out, "Contacts" over it. A contact's page and a message
      opened from it have the drawers too, theirs pulled out (approved on the card, it moves to
      Approved); back from their page lands on their drawer as they are now.
- [x] A drawer comes up for mail moved into it from a page that doesn't show it
      (`drawers::Visit`, `Root::keep_visit`): the page's drawers sink (200 ms), it rises alone
      at its place in its own row (260 ms; its mist with it where the page has none), takes the
      envelope in, stays up 3 s after the flight (`VISIT_STAY`), sinks, and the page's drawers
      rise back. Undone, it comes up first and the flight back starts once it's up
      (`Visit::up_at`). Logged as `drawer CODE came up` and `went back down`.
- Decision: Writings opens on Sent, its first drawer, as the Inbox opens on Sort through.
- Decision: closing a draft lands on Drafts (the spec); closing with nothing written goes back to
  the page before, and sending still goes back to the page it was written from (the operator's
  earlier pick), the Sent drawer coming up there for the envelope if that page doesn't show it.
- Decision: whether a drawer comes up is decided as the flight's first frame is drawn (the page
  as it is after going on from what was sorted, or back from writing), never later: a page
  changed mid-flight (⌘, to Settings, say) brought one up over the new page, under a click.
- Decision: a drawer come up lets clicks through its mist (only the drawer itself takes them):
  on News the list's bottom stays clickable for the 3-odd seconds it's up.
- Decision: on Contacts' indexes, a card says New sender or Blocked only in a search's results,
  where the groups mix; in a group's every card would say the same. News stays on the card.
- Decision (taken back after the operator's look, below): Contacts' drawers had no counts, as
  Writings' hadn't.
- [x] The operator's look: a drawer come up is its section's (the tab, and the drawers the page
      showed): another tab shown while it's up, or a page with other drawers, it's gone at once
      (`drawer MAILBOX gone`), theirs in place, not rising. Drafts' drawer counts the drafts
      (nothing with none: no check, `Mailbox::checked_when_empty` is only Sort through's and Get
      back to's), and each of Contacts' its contacts (`Store::contacts_in`), `drawer CODE holds
      N` as a count changes (`Root::refresh_counts`, on a draft saved too). `⌥S` and `⌥D` open
      Sent and Drafts from anywhere. Sent's and Approved's drawers are light green
      (`Theme::light_green`), New senders' purple, its letters white (`Theme::purple`); Blocked
      stays white (no color given for it).
- Tests: unit 292; off screen 1008 (`drawers`: Writings' drawers, Tab between them, the Trash's
  coming up from Sent and again for ⌘Z, none coming up on a page gone to mid-flight; `news`: no
  drawers, Get back to's coming up; `contacts`: the three drawers, Tab, a click, a contact's
  pulled out, the search; `compose`: landing on Drafts). The VM's full suite 282
  (`target/e2e-vm/20261213-134737/`: `news` with Get back to's drawer coming up on the real clock
  and going back down after 3 s, `contacts` Tab and ⇧Tab between its drawers, `compose` landing
  on Drafts). After the operator's look: unit 293 (each group's count); off screen 1035
  (`drawers`: ⌥S, ⌥D, a drawer come up gone at once on ⌘4 and ⌘2; `compose`: Drafts' count up
  and down; `contacts`: each drawer's count, again as Emma's approved; `menu`: the drawers in the
  dark); the VM's core and `contacts`, 197 (`target/e2e-vm/20261213-140043/`: ⌥D and ⌥S through
  macOS's text system, Sent's drawer light green); before merging, the VM's full suite 284
  (`target/e2e-vm/20261213-141201/`).

### 2026-12-13: Phase 5.3: merging contacts, an address one contact's, one reply, drafts deleted for good (branch `phase-5.3`)

- [x] Merging contacts: `m` on the index merges the contacts marked with `v` (or a count's, `3m`)
      into the first, once asked: its name, primary address, flags and picture stay (where it
      has none, the first of the others'), the others' addresses join it after its primary,
      their mail with them, filed as its is (`Store::merge_contacts`, `refile_contact`). The
      chip over the page says `M merge` while contacts are marked. Not an action to undo.
- [x] An address is one contact's: saving one with another contact's address is refused
      (`contacts::someone_elses`: "… is Rust Digest's already. To make them one, merge them on
      the index."), said under the field as it's typed. It used to move the address over.
- [x] The contacts and their mail related by keys, not text (the operator's ask): migration 16
      gives every address a row id (`AddressId`, `UNIQUE COLLATE NOCASE`) and every message
      that came in `emails.from_address_id`; the `senders` view is gone. A message's sender is
      its address's contact (`Store::sender_of`); the store's sender actions take a `ContactId`;
      merging and splitting move an address's row, its mail with it, and the key refuses
      deleting one mail came from.
- [x] Approving a sender in Spam takes their message out of it (the operator's ask): `q` there
      approves them (if they aren't already) and moves the thread to Sort through, or News for
      a newsletter's sender, or puts it back in the thread it was held out of
      (`mail::out_of_spam`); its envelope flies, ⌘Z undoes both.
- [x] Cc and Bcc hidden till asked for: seven ways in `references/cc-bcc.html`, for the operator
      to pick from.
- [x] One reply, to everyone: `r`/`⌘R` reply to all (`compose::reply_recipients`: the Reply-To
      or sender in To, everyone else it went to in Cc, me aside, each once); ⇧R and ⇧⌘R are
      gone. A follow-up to mine goes to its To and Cc, never its Bcc. Narrowing is taking
      someone out of To or Cc.
- [x] A draft deleted is deleted for good: `⌫` on one, or discarding one being written, deletes
      it with its thread (`Store::delete_draft`, `destroy=` queued if the server has it),
      nothing flying; ⌘Z puts it back under its own id (`Store::restore_draft`). A draft in the
      Trash from before stays there. The sample's Trash holds a sent message of mine instead of
      a discarded draft.
- [x] ⌃D and ⌃U on the contacts' index (the operator's ask), as on a list of mail: what both
      share is `list_scroll.rs`.
- [x] The memo always shows (the operator's ask, after the preview): "To you" on a message to me
      alone, "To Jana" on mine to her. A reply to one person in a group thread, or to a
      Reply-To, showed nothing before, as if it had gone to everyone. One of theirs naming nobody
      says "Bcc you"; only mine naming nobody (unsent) has none. The preview's last thread is "To
      you alone: the memo says so".
- [x] A Reply-To plain (the operator's ask): the memo's "Reply to" row has no red or gray and no
      ↩, as plain as To and Cc (its tooltip still says where the message came from, and to
      check one at another domain); writing a reply, its address in To is a pill as any other,
      with no ↩ to swap it for the sender's (`pills::ReplyToCue`, `swap_reply_to` gone).
- [x] The memo's line fades into the sheet at its ends (the operator's ask): solid in the
      middle, fading over the outer fifth each side (`memo::hairline`, two gradient halves).
      Off screen 933, the VM's `core` 143 (`target/e2e-vm/20261213-110733/`, the dark thread).
- [x] Cc and Bcc hidden till they're asked for, the operator's pick from the mockup (way 1, Cc Bcc
      on To's row; ⌥⌘C ⌥⌘B; left empty, it hides again): quiet words at the right end of To, a
      click on one showing its row with the cursor in it, its word gone; ⌥⌘C and ⌥⌘B from any
      field (`ComposeView::toggle_copy`), in their row, empty, hiding it again, the cursor back
      where it was, and with anyone in it shaking it (`shake::at`'s curve). A row with anyone in it
      always shows (`ComposeView::shows`: a reply's Cc, a draft's Bcc); one asked for stays while
      the cursor's in Cc or Bcc, and hides as it goes anywhere else. Tab, ⇧Tab and the arrows out
      of a field skip what's hidden (`step_shown`). Off screen, `copies` (22 checks) and 960 in
      all; in the VM, ⌥⌘B and ⌥⌘C by key code on the Slovak keyboard (`compose`, `contacts`):
      `core` and `contacts` 186 (`target/e2e-vm/20261213-113044/`).
- Decision: an address someone else has is refused, not moved: moving it took their mail
  without a word. Merging is the way to make two contacts one, and the refusal says so.
- Decision: a Cc or Bcc asked for and left empty hides as soon as the cursor is in neither (To,
  the subject, the text, or off the sheet), as the mockup's "Hides again" says; going between
  Cc and Bcc keeps both.
- Decision: a sender approved already isn't refused `q` in Spam: there's still the move to do.
- Decision: no Reply and Reply all: the one reply is to everyone, and Cc is where the others
  go, so taking them out is one × each.
- Decision: the memo on every message, not only where it says something unusual: a reply
  narrowed to one person in a group thread looked the same as one to everyone. (A thread
  query to show it only then was the first idea; the operator chose always.)
- Tests, before the memo and the Reply-To: unit 290; off screen 938 (a new scenario, `merge`; `edit-contact`'s refusal; `spam`'s
  `q` on the prize; `pills`' reply to all; `compose`'s ⌫ on a draft and discard, both undone;
  `contacts`' ⌃D and ⌃U). The VM's full suite 270 (`target/e2e-vm/20261213-103433/`). The memo
  always: unit 290, off screen 937 (`memo`, Jana's dinner to you; `archive`'s ⌃D down the
  roadmap's thread, taller now, may stop on my short reply), the VM's full suite 270
  (`target/e2e-vm/20261213-110021/`). The Reply-To plain: off screen 933, the VM's `core` 143
  (`target/e2e-vm/20261213-110429/`).

### 2026-12-13: No counts on the tabs

- [x] The toolbar's tabs have no counts (the operator's ask): the Inbox tab's, Sort through's in
      its yellow, and Drafts' are gone. Sort through and Get back to keep theirs on their drawers.
      The drafts aren't counted at all now, so a draft saved as it's written reloads only the
      drafts' list (`Root::mail_changed`).
- Tests: unit 282, off screen 882; the VM's `core` 143 (`target/e2e-vm/20261213-085938/`).

### 2026-12-13: Phase 5.2, after the operator's look: faces, pictures on pills and in the memo, the preview's threads (branch `phase-5.2`)

- [x] A face for every contact without a picture (`faces.rs`), in the mockups' style: a cream head
      and dark shoulders on a gradient, light at the top left, deeper at the bottom right. Two
      hues are the contact's alone: the background's and the shoulders' (90° to 270° round from
      it), kept in `contacts.face_background` and `face_shirt` (migration 15, a UNIQUE index on
      the pair), picked as a contact is added (`Store::give_face`) from a sequence that spreads
      them (the background by the golden angle, the shoulders by R2's second step, the id its
      place in it; one taken, the next tried further on): 65,160 of them. Contacts from before
      get theirs as the store opens (`give_faces`). Drawn as a 192 px PNG in Display P3's values
      (`color::p3` of a Lab color), cached by `avatars`.
- [x] `avatars::of` gives the picture or the face: it's back beside a message in a thread (so
      Phase 5.2's "no picture without one" is gone: the margin draws none only for mine), on
      the index, the cards and the suggestions in the silhouette's place, and in the editor until
      a picture is chosen.
- [x] A contact's pill in To, Cc and Bcc has their picture or face at its left end
      (`pills::PICTURE`, as round as the pill, the room around it the same); an address no contact
      has, and what isn't one, none.
- [x] The memo had it before each contact's name (`memo::PICTURE`, 20); the operator found it
      too busy, a picture by every name in three rows, and it's out again (reverted): the memo is
      names alone, as before.
- [x] `--preview` (in `--pictures`' place, which `script/preview` gives a new database) adds ten
      threads at the top of Sort through (`sample/scenarios.rs`), each subject what it shows of
      who a message went to: a group thread of three replying to all, Zuzana in Cc, my reply's
      Bcc; only in Cc; a mailing list; a Reply-To at another domain and at the sender's own;
      fourteen people; people no contact has; addresses with no names; a new sender writing to a
      group; to me alone. Made-up people at `.example`, written to the database's identity, with
      the sample mail or the operator's alike. Then the pictures: every other one of their people
      first, then every other known contact, so a group's thread has pictures and faces.
- Decision: the subjects in Sort through that say what they show are the preview's own threads,
  not the sample mail's renamed (the tests go by those subjects) nor the operator's mail.
- A face's colors stay the contact's while they have a picture: removed, the same face comes
  back. A contact split off (an address taken off that has written) gets a face of its own.
- Decision: my own messages still have no picture beside them (there's no picture of me yet).
- Decision: pictures beside a message, on the index, the cards, the suggestions and the pills; not
  in the memo (the operator: too busy).
- Tests: unit 282 (the sequence: thousands unique, the shoulders away from the background, the
  first twelve backgrounds 10° apart; a face's pixels; every contact a face of their own, the
  database refusing a second, a taken one going to the next, a version 14 database getting them;
  the scenarios on top with their memos; those given pictures first). Off screen 882
  (`Ui::is_face` reads the head's cream in the window: `thread`, Maria's face; `edit-contact`,
  Jana's own picture not a face and, removed, her face; `contacts`, Emma's face clicked; `pills`,
  Jana's pill's face, none on Marek's or jozef@firma; a new scenario, `preview`, with the
  preview's threads: their memos, the fourteen wrapping, a stranger's name no card's). The VM's `core`, `contacts`, `window`,
  `sent-thread` and `new-sender` 231 (`target/e2e-vm/20261213-083419/`: faces in a real window,
  light and dark, in the narrow one and on the pills). The memo's pictures out: the VM's
  `core` 143; before the merge, the VM's full suite 270 (`target/e2e-vm/20261213-085447/`).

### 2026-12-13: The archive's ⌃D and ⌃U checks, whatever the date

- [x] The off-screen `archive` failed on 2026-12-13 (on `main`), the app right: ⌃D selects the
      message nearest half a page down, and that day November's heading was where the selected row
      had been, so the nearest was 65 px from it, past the 50 the check allowed. The sample mail's
      dates are from now, so where the headings fall changes with the day. The checks now allow
      half the room between two messages' middles with a heading between (77); `j` is checked
      against where the row it left is once the list has moved to show the next one whole; and
      after ⌃U, the message nearest where the selection was on the page, which is the one selected
      before ⌃D, back where it was, unless ⌃D's was more than half a row from it (a heading in the
      way: then the one beside it can be nearer, and the scenario takes a picture of it).
- Off screen 857 pass (`archive` 59).

### 2026-12-13: Phase 5.2, who wrote a message beside it; the preview's pictures; the card sooner (branch `phase-5.2`)

- [x] Beside a message in a thread, the picture is 52 across (was 44) and level with the top of
      its sheet (was 16 down), the name and when under it (`margin::beside`, no `top` any more):
      beside a message being written too, in its thread or on a page of its own.
- [x] A contact without a picture has none beside their message, not a silhouette: the name and
      when start at the sheet's top in its place; in the narrow margin of a message's own window,
      nothing. Mine have none either. The index, the cards and the suggestions keep it.
- [x] `script/preview` gives a new database `--pictures`: every other known contact (approved,
      neither News nor blocked), those whose mail came most first
      (`Store::known_contacts_by_mail`), gets one of macOS's account pictures from
      `/Library/User Pictures` (`sample/pictures.rs`; read from the Mac, not kept in the repo),
      kept as the editor keeps one. In the operator's mail one sender has one and another none;
      in the sample mail Maria and Jana, not Sarah, Tomáš or Peter. The tests' sample mail has
      none: the off-screen tests give Jana hers in the editor.
- [x] The card over a page shows 125 ms after the mouse comes onto a name (was 250) and goes
      150 ms after it has left (was 300); the off-screen test waits by the constants.
- Decision: the narrow margin keeps its 36 px picture beside the name's line (Pending).
- Tests: unit 274 (the known contacts by mail; every other given a picture, a file that isn't one
  passed over; macOS's pictures read); off screen, `thread` (Maria with none: her name at the
  sheet's top), `edit-contact` (Jana's picture level with the sheet's top in her photos' thread,
  a click on it her page; removed, her name in its place) and `contacts` (Emma's picture no
  longer clicked: she has none); 858 pass, and `archive`'s "to where the one selected before
  was" fails, on `main` too (65 px off where 50 is allowed: the sample's date headings as of
  today; fixed on `main` after this and merged in: all 865 pass). The VM's `core`, `contacts`,
  `window`, `sent-thread` and `new-sender` 231 (`target/e2e-vm/20261213-075415/`).

### 2026-12-12: Vim's combos: a count before a key, rows marked with `v`; the tabs on ⌘1–⌘5

- [x] The tabs are on `⌘1`…`⌘5` alone (`keys::DIGITS`); the View menu shows them. The digits
      alone have no binding: `Root::number_row`, which reads the number row by position (so on
      Slovak too), makes them a count on a list (`marks::Count`, a global), and `0` with no count
      before it opens the ⋮ menu, as `⌘0` does.
- [x] A count goes as far: `3j`, `2k`, `5G` and `5g` to the fifth row (loading a paged mailbox
      as far), in a mail list and on the contacts' index. Before a mail key it does it to as many
      rows from the selected one down (`4a`: this one and the three under it;
      `MailList::targets`). Any other key ends it (`count ended`): a keystroke observer, which
      gpui doesn't tell of a key a listener stopped, so the count's own digits don't end it; nor
      does ⇧ alone before `G`. While one waits, a chip over the drawers says so (`3×`, Esc).
- [x] `v` marks rows (`marks::Marks`): from the selected one, every row between it and the
      selection as that moves (j, k, a count, the mouse), gold (`Theme::marked_sheet`, drawn by
      `fold::paper`); `v` again stops, keeping them, and another stretch can follow elsewhere;
      Escape unmarks them (and with none marked, goes on to the page's Escape). In a mailbox's
      list, a search's, a contact's page and the contacts' index, not in a thread. The chip says
      `Marking 3` (V to stop) or `3 marked` (Esc to clear).
- [x] A mail key on rows marked (or a count's) does it to all of them (`confirm::act_all`), in one
      transaction (`mail::apply_all`, `Mail::perform_all`), and ⌘Z undoes all of it: the undo
      stack holds what each key did (`Vec<Vec<Done>>`). It asks once if any of them would ask
      (`Words::about_many`: "Move 2 messages to Spam?"); Escape keeps them marked. `m` leaves them
      alike: all read if any had something unread, all unread if none had. The rows that leave
      shrink together, and one envelope flies; ⌘Z selects the first of them again and flies the
      envelope back to it.
- [x] After the operator's look: one row marked and archived shrank as two (the row the envelope
      flew from was named twice to `send_off`, which now takes each row once). Refused for all
      the rows marked (`a` in the archive), they shake and stay marked, `v` still on; refused for
      some, those stay marked (`MailList::keep_marked`, `Marks::narrow`).
- [x] The memo's Reply-To at another domain no longer has a line under it ("Not the address it
      came from…: check before you answer"): the row says it, red, and its tooltip where the
      message came from.
- [x] Nor does the memo say "Not to you by name: through a list, or a Bcc." A list's message
      shows its To (the list); one naming nobody (a Bcc) has no memo (`Memo::of`).
- Unit 270, off screen 844 (`marks` 66, new: counts, `4a` and its ⌘Z, marking and its stretches,
  acting on rows marked, `m` alike, the question once, contacts, a search; the tests that showed
  tabs with plain digits now press ⌘); the VM's `core`, `sent-thread`, `contacts`,
  `window` and `search` 238 (on the Slovak keyboard the key of 3 a count, ⌘ and the key of 2
  Sent: `target/e2e-vm/20261212-174303/`). After the fixes: unit 271, off screen 858 (`marks`
  80: one row marked leaving alone, the row under it never pushed down; `a` refused in the
  archive, the rows staying marked), the VM's `core` 143 (`target/e2e-vm/20261212-175330/`).


### 2026-12-12: Phase 5.1, the operator's picks built (branch `phase-5.1`)

- [x] The memo (`references/recipients.html`, Memo; say nothing for mail to me alone; contacts'
      pictures; addresses on a hover): To and Cc (Bcc on mine) in rows at the top of each sheet
      of a thread, a hairline under them; "you" first, in bold; a contact's name shows their card
      as the mouse rests on it, someone else's their address in a tooltip; "Not to you by name"
      for a list's or a Bcc. A Reply-To that isn't the sender is a row over them, red at another
      domain with a note to check it, gray at the sender's own: the red line under the name in
      the margin, and the band's, are gone (`memo.rs`). Nothing for a message to me alone, or
      mine to one person.
- [x] The sample mail has the cases: the cottage to three (Jana, Lucia, me), the moodboard Cc'd to
      Sarah with a Reply-To at Maria's domain, the Q3 numbers to a list, the lookalike's invoice
      with a Reply-To at Gmail (`sample::HEADERS`).
- [x] Pills in To, Cc and Bcc (`references/address-pills.html`: Outlined, no pictures, the cue on
      the pill alone, long lists wrapping), `pills.rs` and `ComposeView::pills`: a comma, Tab,
      Return or leaving the field finishes one; ⌫, ←, →, ⌦; a double-click to edit, Escape
      putting it back as it was, done going back in its place; ⌘Z; gray for an address no
      contact has, red and wavy for what isn't one. The keys are `Addresses > TextField`
      bindings that pass the key on to the field (`cx.propagate()`) when there's no pill for
      them.
- [x] A reply to a Reply-To that isn't the sender: its pill has the ↩ (red and ringed at another
      domain), its tip says where the message came from, and a click swaps in the sender's
      address (⌘Z, back).
- Tests: 267 unit tests (the memo's description, `address::finished`, a pill's label and tip);
  off screen, `memo` (15) and `pills` (29) new, all 775 passing; in the VM, core, contacts, spam
  and new-sender (191), then contacts and compose again with the double-click to edit, Escape
  and its place (72), all passing.

### 2026-12-12: Phase 5.1, the mockups (branch `phase-5.1`)

- [x] `references/recipients.html`: who a message went to, on each message of a thread, so a
      group thread shows who's in it and who's only copied. Six ways: as now (the red Reply-To
      line under the name, to compare), memo rows at the top of the sheet, a line above it,
      faces in the margin, read-only pills, and the thread's cast under the subject with only
      what's news on each sheet (someone added or left out, only copied to me, not to me by name,
      Bcc on mine). You first, in bold; "and N others" past six; the address on a hover or with
      every name; pictures or none (TASK.md's "No profile photos?"); the main window or a
      message's own; light and dark; seven threads (a group, copied, a list, Reply-To elsewhere
      and on the same domain, just to me, fourteen people).
- [x] The Reply-To cue, in place of the red line under the name: in each way, red where the
      Reply-To's domain isn't the sender's (a row or pill marked with ↩, a badge on their
      picture), gray where it is (a company's hello@ or support@).
- [x] `references/address-pills.html`: To, Cc and Bcc as blue pills with an ×, in five styles
      (tinted, solid, outlined, with addresses, a picture at the left end), live: compose's
      suggestions; Return, Tab or a comma making a pill; ⌫ selecting the last, again removing
      it; ← and → through them; a double-click to edit (back in its place; Escape keeps it as it
      was). An address no contact has is a gray pill in mono; what isn't an address a red one,
      wavy, to fix before sending. A selected pill shows its address, so which of a contact's it
      is shows before sending.
- [x] The same cue on a reply's To: the Reply-To's pill with a red ↩ and a ring, and a note
      under To saying where the message came from, with a button to reply there instead (and
      Undo); or the pill alone, its ↩ doing the same.
- Checked in headless Chrome: screenshots of every way and case, and a script through the fields
      (typing, picking, ⌫, ←/→, editing, ×, leaving a field, the swap and its Undo, folding).

### 2026-12-12: ⌃D and ⌃U take the selection along; the card over a page sooner

- [x] ⌃D and ⌃U move the selection as far as the page, as Neovim's cursor, so j and k go on from
      what's on the page instead of jumping back to where the selection was left. In a list it
      keeps its place on the page (`mail_list::selected_after_half_page`: the message nearest half
      a page from the selected row's middle, the headings between taking their share). In a
      thread the current message is the one at the reading line, `ROOM_ABOVE` of the page down,
      where j and k put one (`email_view::current_after_half_page`): through a long message it
      stays, and a short one under it can go by above the line, never current (Neovim's cursor
      skips lines the same way). At the top or the end, where the page can't go as far, it goes
      on to the first or the last; off the page (scrolled away with the trackpad), it goes from
      the page's nearest edge. Being made current this way starts its countdown to read as j does.
- [x] A contact's card over a page shows after 250 ms (`hover_card::SHOW_AFTER`, was 500).
- Unit 261, off screen 732 (`archive` 60: ⌃D past the roadmap making the answer current, k to the
  reply just above it; in the list the selection where the one before was, j to the one under
  it); the VM's `core` and `contacts` 170 (`target/e2e-vm/20261212-161614/`).

### 2026-12-12: All of a blocked sender's mail in Blocked

The operator's ask: a blocked sender's mail shouldn't show in the archive; all of it is in
Blocked, and letting them in takes each back where it goes.

- [x] Blocking takes their threads to Blocked from every drawer and News, not only Sort through
      and News (`Mailbox::BLOCKED_FROM`; the Trash keeps what's deleted), and holds their
      messages out of anyone else's threads wherever those are. Each remembers where it goes back
      to (migration 14, `threads.blocked_from`, `ThreadState::blocked_from`: Get back to, the
      archive or Spam; none, Sort through), so undo puts it back exactly. Let in, each goes back;
      a thread new mail came in while they were blocked, to Sort through (`unblocked_place`). Held
      out of a thread they were read in, put back, that thread stays where it is.
- [x] Their mail coming in goes to Blocked wherever it was filed (the archive, Get back to, Spam
      too), out of a thread of theirs in Get back to or Spam as well.
- [x] While they're blocked: `a`, `d` and `x` on their mail are refused (it shakes); `s` lets them
      in (`unblocked sender A`, a new sender again, the thread to Sort through), as `s` in News
      takes a sender out of the news; `q` on my reply in their thread lets them in too (a row
      whose newest message is mine was refused).
- Not done: a database where a sender was blocked before this keeps what of theirs is outside
  Blocked until they're blocked or let in again (no data migration: nothing's synced yet).
- Unit 259, off screen 724 (`block` 35); the VM's `new-sender` and `spam` 18
  (`target/e2e-vm/20261212-144415/`), `core` 138 (`target/e2e-vm/20261212-144425/`).

### 2026-12-12: Phase 5, contacts (branch `phase-5`)

On the branch `phase-5`, from `main`. A commit for each feature in TASK.md's Phase 5, with its
tests, its e2e checks and its README lines.

- [x] Contacts: everyone who has written is one (migration 11: `contacts` and
      `contact_addresses`, each sender a contact of its own, `senders` a view of them), in the
      toolbar's last tab (5, ⌥Tab, View → Contacts), the index alphabetical under its letters
      (case and diacritics aside: `contacts.rs`), each a card with their picture, name, primary
      address and a badge for a new sender, News or Blocked. j/k, l/h by letter, g/G.
- [x] A page for each: their card (Known or New sender or Blocked, what that means; where their
      mail goes, Sort through or News, a switch; a new sender's Approve and Block) and all of
      their mail under it, paged, a thread a row (`ListMode::Contact`). Opened from the index,
      or from a message: a click on the name or picture beside it, or the band's address (a link,
      `contact:`); Escape goes back to where it was opened from (`Root::back`), picking a tab
      forgets.
- [x] Editing (`i`, Edit on the card): the name, the addresses (the primary first, Make
      primary, ×, another field as the last is typed in), checked and saved in one transaction
      (`Store::save_contact`). An address that was someone else's moves here with its mail
      (`refile_contact`: out of Blocked, into News or the inbox as this contact's flags say);
      one taken off that has written is a contact of its own again. A name edited stays: mail
      fills in only an empty one, and it's the name their mail goes by (`rows::FROM_NAME`). A
      thread's sender is a contact now: all the mail that came in it from their addresses
      (`store::contacts::theirs`, in every query asking whose a thread is).
- [x] A picture: Choose… (macOS's open panel) or a file dropped on the circle, cropped square,
      256 px at most, upright (EXIF), a PNG in `contacts.picture` (`contact_picture.rs`: the
      image crate, or NSImage for what it can't read, HEIC). Drawn on the index, the card,
      beside their messages and in the suggestions (`avatars.rs`, read once).
- [x] New contact, on the index (or `n`): known from the start, their page shown once saved.
      The index scrolls to a contact by its rows' heights (gpui's list knows only those drawn).
- [x] In Contacts, the search searches contacts (by name and address, every word, case and
      diacritics aside); back from one's page goes back to what was found.
- [x] Bcc, under Cc (migration 12, `emails.bcc_addresses`), kept with the draft and the message
      sent.
- [x] To, Cc and Bcc suggest known contacts as a name or address is typed (`contacts::suggest`):
      their primary address first, their other addresses that match under it; no new or blocked
      sender (nor the lookalike of a known one, who's new). ↓ ↑ through them (bound in
      `Suggesting > TextField`, after the field's own keys: as deep, the later binding wins),
      Return or a click puts one in, Tab too and goes on, Escape closes them, ⌘Z takes a pick
      back (`TextField::replace`). An address typed whole is the one picked, not the primary.
- Decisions: Contacts is a tab, not a ⋮ menu row (TASK.md: "in the main top menu"), with no
  drawers. A contact's page is the main list in a mode of its own, their card its first row, so
  paging, j/k and opening a message are the list's. Suggestions only for known contacts, as the
  brief says; the people I write to who never wrote aren't contacts yet (Pending).

### 2026-12-12: Phase 5, after the operator's look (branch `phase-5`)

The operator's asks, each a commit on `phase-5`, with its tests and README lines.

- [x] No underline on a sender's name beside a message as the mouse is over it: its color alone.
- [x] A picture chosen goes under a circle over the editor (`picture_crop.rs`), dragged, zoomed
      (a slider to 5×, the scroll wheel, `=` `-`, the arrow keys move it); Done keeps what's in
      the circle (`contact_picture::Crop`, `cropped`), Escape or Cancel takes nothing. Off screen,
      a 900×600 picture in three bands, zoomed all the way onto the red, its PNG's pixels checked.
      In the VM, macOS's open panel picks a file (⇧⌘G, a path), and its keys go through `drive
      session key|type`: the driver posts a key again when it never shows up in the app's input
      log, and the panel's never do (its Escape, posted again, closed the editor too).
- [x] A contact's card has rounded corners: a card, not a sheet of paper.
- [x] Their name and addresses on their card are text to select and copy (read-only
      `TextField`s; the card is a view, `ContactCard`, the list keeps). A drag across a field
      now goes on past its edges (`TextField` listens to the window while selecting: a div's
      `on_mouse_move` runs only while the mouse is over it).
- [x] A company (migration 13, `contacts.company`): in the editor under the name, on the card
      under the name by a building (Lucide's `building-2`), none if it's empty; the search finds
      it.
- [x] Their card over any page (`hover_card.rs`, `contact_card::Kind::Hover`), narrower: half a
      second after the mouse comes onto their name on a row, their name or picture beside their
      message, or the band's address. Name, company and addresses to select and copy, what they
      are, the switch (Sort through or News), and Edit, which opens the editor over their page
      in the main window (`root::edit_contact_in_main_window`). It stays while the mouse is on
      it, and goes 300 ms after it has left both, at once on a key (not ⌘: ⌘C copies from it), a
      click beside it or a scroll. One for each window. Off screen `hover-card` (23 checks); in
      the VM, `contacts` moves the mouse onto a row's name (32 checks).
- [x] The card stayed open over a contact's page sometimes: a click on their name within half a
      second of the mouse coming onto it opened the page, and the card showed over it then, the
      name gone with no word that the mouse had left it. A mouse-down anywhere now cancels a card
      about to show (`HoverCard::dismiss`), and the main window's root says what its page shows
      as it draws it (`HoverCard::on_page`, `Root`'s `Shows`): another page takes the card with
      it, however it came (View → Contacts, a message's own window). Off screen, each check fails
      with its fix taken out.
- [x] A click on the picture on the card over a page opens their page.
- Learned: gpui's `on_hover` takes the mouse off an element as a key is pressed, until it moves
  again (`HoverListenerMode::InputModalityAware`): ⌘C on the card hid it, so the card's says
  `InputModalityIndependent`. A key listener from an element's paint hears only keys whose focus
  is inside it; the card hears its window's through `observe_keystrokes`.
- Not asked, left: the editor's sheet isn't rounded (it's a sheet, as a message's is).
- Unit 256, off screen 706 (`hover-card` 35), the VM's `contacts` 32
  (`target/e2e-vm/20261212-130158/`) and `core` 138 (`target/e2e-vm/20261212-130219/`); both
  Clippy runs clean.

### 2026-12-12 Review fixes for recipients, drafts and Trash

- [x] To and Cc keep the address after a quoted name containing angle brackets. The parser
      and the field's highlighting skip delimiters inside quotes, including escaped quotes.
- [x] Closing, discarding, changing pages and quitting check for unsaved edits while the
      editor can still show an error and retry. The off-screen compose scenario forces SQLite
      to reject writes, checks the draft stays open and then retries with the same text.
- [x] Reply and Reply All skip drafts. Composition and sending both guard against a draft
      being the message answered, including a draft in the Trash.
- [x] Undoing a move out of the Trash restores the thread's original mailbox and deletion
      time, even when the thread was held out of another.
- [x] 232 unit tests, 525 off-screen checks and all 222 checks in the full VM suite passed
      (`target/e2e-vm/20261212-093453/`). Both Clippy runs passed with warnings denied.

### 2026-12-11: Phase 4.12, Tab out of a field finishes its last word (branch `phase-4.12`)

- The operator's ask, after the preview: Tab out of the subject should put the diacritics on its
  last word, as a space does (Self leaves the title's last word: ⌘Z in the body can't take it
  back). Tab, ⇧Tab and Return leaving a field (compose's `next_field`, `previous_field`) call
  `TextField::finish_word`: only a word being typed at the cursor (`typing_offset`), so tabbing
  through a draft opened again, or after ⌘Z took the marks off, changes nothing. ⌘Z there takes
  them off (⇧Tab back to the subject first). Off screen, `diacritics` checks it (20 checks); unit
  230, off screen 521, the VM's core 138.

### 2026-12-11: Phase 4.12, diacritics as you type; the emoji picker checked (branch `phase-4.12`)

- **The emoji picker (⌃⌘Space)**: nothing to change. In the VM it opens at the cursor and puts
  the emoji in, by Return after a search or a click, in a new message's body and subject, a reply
  in a thread, a reply in a message's own window and the search field, as in Self (the same text
  field code, the same gpui, no binding of ours for ⌃⌘Space). The operator found it working too:
  an older build's. What isn't Self's either is in the follow-ups (the compact suggestion after a
  word).
- **Diacritics as you type**, from Self (its commits `1577a6b` and `15b57cc`): in a Slovak
  message, a misspelled word typed without its diacritics gets them when a space, a mark that ends
  a word or Return (in the body) finishes it, if it's clearly one word (`Spelling::diacritics_fix`,
  Self's, with its frequency list, `dictionaries/sk_SK_frequencies.txt`, and
  `script/fetch-word-frequencies`). ⌘Z takes them off, ⇧⌘Z puts them back. Waterway's own: no
  `*` ending a word (no Markdown here); monospaced text and links left alone (Self leaves code);
  the word keeps its own styles (bold); the word read before the edit and checked again after it
  (a list's autoformatting can change what's before the cursor); learned and ignored words count
  through `is_correct` (Waterway has no per-message ignored words). Settings has a Writing section
  with its switch (`add_diacritics`, on unless off). Log lines: `added diacritics: WORD → FIXED`,
  `diacritics as you type on|off`, `diacritics switch at X,Y` (AGENTS.md).
- Tests: unit tests for the fix (Self's, with the words the tests type: `sanky`, `Dakujem`,
  `chatee` left alone), what finishes a word, and what ends one; off screen, the `diacritics`
  scenario (17 checks: a space, a period, a comma, a question mark and Return; ⌘Z, ⇧⌘Z; `nas`
  left alone; the switch clicked off, saved, and nothing changing then); in the VM, `compose`
  types `Beriem aj sanky.` through the Slovak keyboard and checks it's `sánky.` (its log line and
  the saved body, as before). Unit 230; off screen 518 checks; the VM's core and settings, 139
  checks; the full tier, 222 checks in 17 scenarios, all passed.

### 2026-12-11: ⌘Z under a question undoes nothing (Edit → Undo greyed out)

- Under a question (`confirm.rs`, the `Modal` context) ⌘Z has no binding, and macOS gives it to
  the menu bar: Edit → Undo was enabled, since Root (and a message's window) took
  `text_field::Undo` on the question's path, and undid the last move behind it (the VM showed it:
  `key cmd-z: nothing`, then `undid Marked as read of email 5`, the question still open). Neither
  window takes it while a question is open now, so the item is greyed out. Off screen, `Ui::menu`
  picks a menu item as macOS does (only if `is_action_available`), and `delete.rs` checks it under
  ⇧N's question; the VM's `window` scenario presses ⌘Z under `x`'s question in a message's window
  (it failed there without the fix).

### 2026-12-11: Three things the e2e watched for, closed

- The ⋮ menu opened by a click after the toolbar's drag step, which didn't close with Escape in 5
  of 15 runs on 2026-12-10: it passed in all 10 runs since the driver (every one with the
  scenario), the drag now the driver's. A mouse-up cliclick lost (a helper's last event, as the
  driver's measurements found) had left the button held.
- "Discarding a message being written…", whose typing after the draft's first save went missing
  in about half the runs: it passed in every run with the driver, which sees each character
  arrive (the VM lost them), and it's off screen now, where the first save comes in the middle of
  the subject and what's typed after it stays there (`src/ui_tests/compose.rs`).
- "The page didn't jump" after a reply is sent (once 14 px off, and the message sent 5–6 px higher
  after a few frames, on 2026-12-07 and 12-08): in all 61 VM runs measured on 2026-12-11 the
  message sent was drawn first exactly where the reply was, and off screen its first step (7 px)
  is the glide's first 16 ms of ease-out, nothing of its own.

### 2026-12-11: The VM unlocks its own screen (the macos-vm-e2e kit)

- The VM, idle 50 minutes between runs, locked its screen: its screen lock had come back to
  "immediate" and its screen saver's idle time was gone. A run then failed everything after
  launch (every click to Terminal, every picture "could not create image from rect"). Each run
  now turns both off again (`vm-e2e`), and if the screen is locked (`CGSSessionScreenIsLocked`)
  opens the kit's `unlock.command` in Terminal there, which types `~/password` by key code (the
  U.S. layout's), nothing of it logged, up to 3 tries; nobody is asked. Under the lock screen the
  display may sleep, and the helper's events don't wake it (they went nowhere): `caffeinate -u`
  turns it on first. Tested from a screen locked on purpose, its display asleep: unlocked at the
  first try, then Waterway's `full` passed (209 checks). Vendored into Waterway and Self.

### 2026-12-11: The glide after a reply is sent: every frame drawn (branch `e2e-input`)

- Measured up to the next key across 61 VM runs, the glide after sending goes 33 px in 8 places
  between its ends, every frame of a 200 ms ease-out, in every run since the driver (6–8) and the
  last 15 (8); off screen, on gpui's clock, the same path to within a pixel. The runs with 1 to 3
  were all this morning (10:13–11:34), at a load of 2.5–8 under the old driver: the VM's, not the
  app's. The checks ask for it now: 5 places between off screen, 3 in the VM (they asked for 1).
  (An earlier look said 75 px with none between: it counted k's glide after it.)

### 2026-12-11: What moves on screen goes by gpui's clock (branch `e2e-input`)

- The animations (flights, folds, shakes, glides, the tab pill, rows closing up, the underline)
  and the read countdown read `crate::now(cx)`, `cx.background_executor().now()`: the real clock
  in the app, the test's off screen. clippy.toml disallows `Instant::now` and `Instant::elapsed`
  (the unit tests' modules and the runner's own timing allow them). About 20 places in 6 files.
- Off screen, `Ui::wait` draws a frame every 16 ms of gpui's clock, at once: the suite takes about
  6 s (from 22), and draws the same frames every run (a scenario's log the same, run after run).
- The window still never gets active off screen: gpui keeps the callback that would make it so in
  gpui_macos's own window state, and calls it only from macOS's main queue, which only the run
  loop drains. Leaving a field stays the VM's.

### 2026-12-11: The VM's suite in two tiers, `core` and `full` (branch `e2e-input`)

- e2e-plan.md's step 5 (`main` fast-forwarded to the branch first, at step 4's end).
  `script/vm/e2e core` runs `core=` in `script/e2e/run`, on every UI change: launch, drawers
  (⇧Tab, ⇧⌥Tab and ⇧⌫ through macOS's text system), thread (reading through on the real clock,
  the column gliding, archiving from a page and ⌘Z, the envelope flying), reply (Slovak, the
  keyboard switched and back, the number row), later, compose, news (the newsletter's picture in
  a real window, its original's web view), dark and relaunch: 9 scenarios, 137 checks. `full`,
  or no names, runs all 17 (209 checks) before a phase is merged. The tiers are Waterway's
  (`script/e2e/run` turns `core` and `full` into names for the kit's `e2e_run`); the kit is as
  it was.
- The scenarios that mixed the tiers are split: `attachment` (opened in Preview, Waterway still in
  front), `sent-thread` (the real mouse over a message in the sample's sent reply to Maria's
  proposal, the contract under them not moving, and a click), `window` (a news message in a window
  of its own, archived there). The thread scenario now archives the invoice right after opening
  it, its read state left to its countdown and unchecked there.
- Dark mode is `core`'s again (`dark`): a list and a thread in dark in a real window, its title
  bar macOS's. The new sender's band stays off screen (the VM opens one only in `full`, for the
  double-click).
- The plan's "done when": `core` passed 10 runs in a row, 137 of 137 each, nothing posted again
  or lost, 55 s a run from the Mac with copying in and out (the slowest event to reach the app
  133 ms); `full` 86 s; off screen, 15 scenarios in about 22 s.
- AGENTS.md says which tier runs when and what goes in `core` (what the app can't do without, or
  only macOS's own input, windows or clock can show); the Invariants' log lines are the off-screen
  tests' too. README's VM paragraph goes by tier.

### 2026-12-11: The UI tested off screen on this Mac, `script/ui-test` (branch `e2e-input`)

- e2e-plan.md's step 4. The app's own main window opens in gpui's `VisualTestAppContext` on the
  real Mac platform (the `ui-tests` feature, `src/ui_tests.rs`), at -10000,-10000 and not focused
  (`place_window`), drawn by the real Metal renderer; keys go to gpui's dispatch, text through
  the window's input handler, clicks, mouse moves and scrolls as gpui events. Its tasks and timers
  are on gpui's test clock (`Ui::advance`: the read countdown's 3 s at once); the app's animations
  read `Instant::now`, so a check of something moving lets real time pass, frames drawn
  (`Ui::wait`). Whatever would reach past the app checks `off_screen()` (the pasteboard, `open`,
  the browser, the input source, the network). Each scenario is a process on a new database with
  the sample mail, six at once, and checks the same log lines as the VM's, the database and the
  test platform's clipboard; pictures in Display P3, as the window draws them.
- 15 scenarios, 497 checks, in about 22 s: the lists, the drawers and tabs by key, a new sender
  (band, label, read after 3 s, approved, x), Spam and a message held out of a thread, reading
  through a thread (quote, j/k, the mouse over a message, m, h, an attachment, archiving from a
  page), Get back to (d, s, going on after sorting), writing (language, ⌘S, rich text, the drawers
  over the drafts, discarding), a reply (Slovak, its signature, sent in place, a on my reply, l/h,
  Sent's thread), search, blocking, the ⋮ menu and dark mode, deleting and the Trash's questions,
  the Trash's buttons, News (images, sticker, links, Get back to) and the archive (pages, long
  messages, ⌃U/⌃D in a thread and a list). The motion checks, on the real clock, held in every
  repeat (archive 4 of 4, thread 3 of 3, reply 2 of 2).
- The VM's suite is what needs macOS (its text system and keyboards, real windows, a real
  double-click, Preview, the pasteboard, launching) and the plan's `core`: 13 scenarios, 201
  checks, all passing, nothing posted again (555 checks before). One new check there: Waterway
  stays in front as Preview opens an attachment in the background (`app_in_front`).
- Made active (AppKit told its window was key, then the run loop run a moment so gpui's macOS
  window would hear it), the off-screen window showed: the window server got it and put about
  100 points of it on the screen, which the operator saw. Without the run loop the window server
  never has it at all (a watcher of `CGWindowListCopyWindowInfo` through a full run saw only the
  process's 0×0 window). AGENTS.md: never run the run loop off screen.
- Off screen, a scenario named twice runs once (two would share a folder and a database).

### 2026-12-11: The e2e's machinery a skill's kit, shared with Self; one VM, `macos-dev` (branch `e2e-input`)

- The driver, the checks, launching, the scenarios' runner, the input analysis and the VM scripts
  are the `macos-vm-e2e` skill's kit (`~/.claude/skills/macos-vm-e2e/`, in the dotfiles repo),
  vendored into `script/e2e/kit/` by its `bin/vendor` (a copy, not a link, so a change for one
  project can't break the other's runs mid-work; `--check` says whether a copy is the skill's).
  `script/e2e/config.sh` says what the kit needs of Waterway; `script/e2e/run` keeps the scenarios
  and their helpers (2224 lines to 1903), with `start_app`, `scenario_start`, `after_scenario`.
  The skill also has the app's side (`app-contract.md`, `input_log.rs` as the reference), the
  VM's setup (`setup.md`, Self's README steps and the quieter settings) and its rules.
- The driver's tags are under a marker (0x7E2E in the top 16 bits of `eventSourceUserData`):
  under `WATERWAY_DEBUG`, the app took any tag once, so another tool marking its events with a
  fixed value would have had all but its first dropped. Now a field without the marker is no tag.
  The driver answers `hello <version>` (a helper built from another kit stops the run), takes
  `rightclick`, and `session <command>` for another process's window (Self's password dialog):
  seen to arrive at the session tap, the keyboard not checked, what's typed kept out of the logs.
  `--one-shot` and `--post-to-pid` are gone (what they measured is in the entry below).
- One VM for Waterway and Self, `macos-dev` (a clone of `waterway-macos`, made in no time: APFS
  shares the disk), kept up all day for both. A run holds a lock on it (`lockf`, in
  `~/Library/Caches/macos-vm-e2e/`) from copying the project in to copying its output out; one
  that finds it held says whose it is and waits: Self's first run waited for Waterway's. Each
  project has its files there (`~/waterway/`, `~/e2e-waterway.*`), and a test app left by a run
  cut short is killed first. `vm-start` won't start beside another VM.
- Self took the driver and the input log (`SELF_DEBUG`, `SELF_TICKS`), and its one long run is
  ten scenarios now: 134 of 134 in `macos-dev`. Its password dialog taught the kit two things.
  On screen, the dialog isn't ready for the keyboard at once: typed into right away, the password
  went to Self (`app_in_front`, from `lsappinfo`, says when it has the keyboard). And a password
  field's secure input hides keys even from the session tap: `drive session` posts once, at a
  hand's pace, and takes it as arrived (posted again as lost, it typed the password five times).
- The helper is built again whenever its source isn't the one it was built from
  (`uihelper.source`, a hash): by date, a helper built from Self's old source (newer than the
  vendored one) was kept, and the run stopped at `hello`.
- Terminal in the VM came back with every window it had, killed before each run as after a crash:
  185 login shells by today, 1.5–1.8 GB, a load of 25 and the VM in swap as a run started, 60 MB
  free all through it. `ApplePersistenceIgnoreState` for Terminal (vm-e2e sets it each run; the
  skill's `setup.md` step 12) has it start with none: 2.9 GB free, a load of 1.2–2.1, 95% of
  events in the app within 17 ms (262 ms before), launches in 1.7 s (7.0), and the suite in 158 s
  (391), 555 of 555, nothing posted again. Much of what the recording was blamed for may have
  been this; the recording still doubled the load.
- `self-macos` and `waterway-macos` deleted.

### 2026-12-11: The e2e in scenarios, each on a new database; the recording opt-in (branch `e2e-input`)

- e2e-plan.md, step 3. `script/e2e/run` is 17 scenarios (`--list`), each a function that starts
  on a new database with the sample mail, the app launched on it, in a folder of its own
  (`01-launch/`: the database and its app log; the driver follows each, `app <pid> <log>`). None
  starts from what another left: the steps that leaned on an earlier one (the recruiter's mail
  in Spam, Jana's thread the newest after the reply, a draft discarded) start from the sample, a
  few keys to get there, checked, and their counts are the sample's (Spam's four, the Trash's
  three). A scenario runs in a subshell, and its first failed check ends it (`fail`: a
  screenshot, `failed-<name>.png`, and the end of its app log); the summary gives each one's
  checks and where it stopped. `script/e2e/run thread reply` (and `script/vm/e2e`) runs only
  those. The checks that read a position once after a glide wait for it now; one that raced the
  3-second countdown went (the countdown's own check is in thread).
- The recording made the VM slow: with it, the load ran 5–17, the memory filled from the second
  scenario on (60 MB free, 600–800 MB swapped), and each launch was slower than the one before,
  its window in 5 s at first and 22–26 s by the end; now and then one showed none in 15 s, its
  app idle and ticking (the stall, saved by `sample` and `lsappinfo`: nothing stuck), and the
  run took 600–800 s. Without it: a load of 2–3.7, swap flat, a window in 1–4 s (a launch, its
  click included, 3–8 s), and 233–256 s for all of it, about what the one long scenario took
  with the recording. So it's opt-in now (`--record`), at 15 fps with x264's fastest preset;
  screenshots are taken either way. (Self found the recording about 600 MB.)
- Each scenario's heading says what the VM is like as it starts (`vm_state`: load, swap, free
  memory, the biggest processes), and how long its launch took. A window that hasn't shown in
  15 s is noted, with `sample` and `lsappinfo` saved, and the app launched once more after 40 s.
- Runs: 535 of 537 (a just-booted VM, the two stalls), 517 of 519, 519 of 520, 554 of 555 with
  the recording (timing checks after glides, fixed), 515 of 516 and 555 of 555 without it, in
  233 and 256 s. The driver posted nothing again in the last.

### 2026-12-11: The e2e's input: where the VM lost it, and a driver that sees it arrive (branch `e2e-input`)

- e2e-plan.md, steps 1 and 2. Every event the test posts carries a tag (its `eventSourceUserData`),
  and is logged where it gets to: by the helper as it's posted (`input.log`), by a session event
  tap once it's through the HID system (`session.log`), and by the app as it takes it off its
  queue, before gpui sees it (`input 17 key-down 36 t=…`, `input_log.rs`, an `NSEvent` local
  monitor, with `WATERWAY_DEBUG`). `script/e2e/inputs` joins them in the run's `inputs.txt`.
- What three runs with a helper process for each input found: 83 events lost on a VM just booted
  (a load of 55 falling to 6), 52 with keys posted straight to the app (`CGEventPostToPid`), 45
  on a settled, quieter VM. Every one was lost before the session tap (the HID system or the
  window server); none between it and the app, but ⌘Q's key-up as the app quit. And 90% and more
  were the tail end of one helper's events: a key's down and up, or its up alone, never its down
  alone; the last nine characters of a typed string; a click's down and up after its move. None
  was followed by an event of its helper's that arrived. A helper that exits with its events
  still on their way loses them, at times (some arrived after it exited: a race), more under load,
  when they took up to 1.5 s to get through. Posting to the app lost as much. Events arrived in
  the order they were posted, and the tag got to the app; ⇧⌥Tab's key-down came without it (the
  event `keys::let_shift_option_tab_through` makes in its place: that monitor now hands the input
  log the one that came).
- The driver: `uihelper serve`, one process for the whole run, the script writing it a command
  a line (`drive` in `script/e2e/run`, through FIFOs: the VM's bash is 3.2). It posts each event
  once the one before is in the app (its `input N` line), with no fixed delays, and posts one
  again with the same tag if it hasn't got through the HID system in 2 s, or the app has ticked
  10 times since without taking it (`tick N` every 50 ms, from the main thread, to
  `WATERWAY_TICKS`). The app takes a tag once (`again, dropped`), so a key posted again is never
  pressed twice. Before keys it waits for the app to have the keyboard (or says what has: a
  dialog). A drag keeps a hand's pace, the app seeing its first move (gpui's
  `start_window_move`): all at once, the button was let go before the window server had the
  drag. `key_sure` is gone; `--one-shot` keeps the old way, for comparing.
- Its runs: 553 of 554 (the drag, then fixed); 554 of 554, in 246 s; 553 of 554 (a 3-second
  countdown the check missed: `wait_for` gave up after as little as 4 s of 5, and now waits at
  least as long as it's asked). The runs before took 600–760 s, cascading. In the first, the 10
  events posted again after 3 ticks had all arrived, late (the app dropped the second ones):
  hence 10. Nothing was lost before the session tap in any of them.
- The VM: a VM just started is busy for minutes (a load of 40–80 in its first minute), so
  `script/vm/start` boots it ahead of a feature's runs, its window hidden, and `script/vm/e2e`
  waits for the load to fall under 3. Spotlight's indexing is off (each run wrote a build,
  databases, screenshots and a video to index), Siri too (its app, `com.apple.campo`, still
  starts: SIP keeps `launchctl disable` from stopping it; it's idle), and the desktop widgets. The
  link the test clicks opened Safari after the script had killed it, and it stayed, reopened at
  the next boot: the script waits for it to start before quitting it. An `osascript` to System
  Events over SSH put a permission prompt up in the VM's window (AGENTS.md now says don't). The
  helper is built on the Mac and copied in.
- The sleeps before checks of the selection (after j, k, g, G, h, l) are waits for it: the
  selection is logged as the key is dispatched, so it's there when the driver has the key's
  arrival. Most of the rest wait for an animation, or for nothing to happen, and stay.

### 2026-12-11: A reply glides into place as j and k put a message (on `main`)

- `r` put the reply's top at the top of the page at once (`scroll_to_top_of_item`): with one
  message in the thread, the reply was right at the top. The operator wanted it as j and k put a
  message. The column now glides to it, a little above the middle of the page (`offset_to_show`,
  `Destination::Reply`), or puts it there at once while a thread opening with it settles (`r`
  in a list). It waits a frame for the reply to be laid out (`ToReply`): before, the column's
  child after the messages is the room under them. The reply having the keyboard stops any other
  glide, but not this one.
- Tests: 224 unit tests. e2e: a new check that the reply's top is a little above the middle of
  the page, not at its top, and the reply's step passed whole ("the page didn't jump" as it's
  sent too). The run cascaded later, after an `l` the VM lost (no `key l` in the log).

### 2026-12-11: Sorting shrinks a message into its envelope where it is (branch `shrink-into-envelope`)

- The operator wanted the fold into an envelope more real: the message shrinking where it is into
  the small envelope, and what's around it moving in to fill the room, as in a list. On a
  thread's page, "next slides into place": the page goes on to the next message, which rises
  from below into the place of the one sorted, as its sheet shrinks over it.
- One clock for each flight (`flight.rs`): the sheet shrinks in 340 ms (narrower faster than
  shorter, ending as the envelope, its text fading as the envelope's icon comes in, the shadow
  going from a sheet's to a card's), the room closes in 640 ms (never tighter than the sheet),
  the envelope flies from 340 to 820 ms, and the drawer gulps it. Undo plays it backwards, the
  sheet's text fading in over the last 100 ms. Spam turns it red on the way, as before. The old
  fold (fake lines of text, a crease) is gone.
- In a list, a row leaving is a row of its own (`Row::Leaving`), drawn as the real row with every
  size scaled (gpui has transforms only on SVGs: `render_face(scale)`, `ui::badge(scale)`), its
  room closing up. It writes where its envelope is (`Lift`), and the flight in the air starts
  there. A leaving row's place is by the rows that were around it (`Leaving::below`, `above`:
  what they are, a thread, a heading, a list's drawing), not an index: the Drafts' last draft
  stayed under its title as the empty drawing came in under it, where an index had it jump below
  the drawing (seen in the recording). A list scrolled down closes up from above (gpui keeps the
  anchor row where it is).
- On a page, the page that's gone on from stays over the next one as an opaque layer, its text
  fading in 140 ms (`EmailView::leave`: no reading, no hover), while the next one slides up from
  45% of the page's height (560 ms), and blank paper shrinks into the envelope between them. Undo
  goes back to the page at once and grows the paper under it, the sheet's text fading in.
  Writing kept as a draft and a new message sent shrink blank paper the same way.
- An undo whose message has gone back to another list than the one on the page (⌘Z in Spam's
  list, the message to the inbox) has nowhere to land: its envelope opens in the middle of the
  page, its paper fading as it grows (`Flight::nowhere`). Before, it grew under the list and only
  the envelope showed, in a gap between rows, then went.
- Tests: 224 unit tests. e2e, three runs: 551 of 553 (a `j` lost, and a check that a scrolled list
  closes up from below, fixed to accept either), then two cascades, each after input the VM lost:
  a click on a date and an `s` in Spam; a `g` after Escape, then a `4`. Every check of the
  animation passed in each: "its row shrinks into its envelope, the rows closing up into its
  room" (D), "its page slides up into the place of the one archived", the flights to and from
  the drawers. Frames from the recording (`shots.txt` now says when each screenshot was taken)
  showed the sheet shrinking over the rising page, the envelope lifting off, and a draft's row
  shrinking under the Drafts' title.

### 2026-12-11: Images written into the HTML, `data:` URLs, drawn too (on `main`)

- The operator's mail had an approved sender's logo as `<img src="data:image/png;base64,…">`,
  shown as a chip: the HTML reader kept only `http(s)` and `cid:` sources (`from_html::image`,
  the rest emptied, and a test said so), so there was nothing to load. A `data:` source is kept
  now and loads like any other (`ImageRequest::Data`), decoded off the main thread with the
  `data-url` crate (the WHATWG fetch rules: base64 with white space in it, or percent-encoded;
  the version gpui's usvg already builds), the same 25 MB limit as the web's. Still only for an
  approved sender (or mine), as a `cid:` image is, though nothing is fetched: Phase 4.11's rule.
  A chip with a `data:` source opens nothing (`Picture::link`): a browser has nowhere to show it,
  and opening a `data:` URL from mail is a phishing trick. The log cuts one short
  (`images::short`: its first 40 characters, `…`, its length), in `drew image`, `image … at`,
  `skipped image` and `loaded image`, which would have been the whole image.
- Rich text is parsed as mail is added: a database filled before keeps an empty source for these
  (the preview's fresh one has them; nothing real is stored before Phase 5's sync).
- Tests: 220 unit tests. No e2e run: nothing drawn changed, only where an image's bytes come from;
  the sample has no `data:` image.

### 2026-12-10: Phase 4.11, images drawn for approved senders; no tracking pixels; the Newsletter sticker (branch `phase-4.11`)

On the branch `phase-4.11`, from `main`. A commit for each point:

- An approved sender's images (and mine) are drawn in the text, `Store::remote_content` deciding
  as it does for the original (`email_view::images_load`); anyone else's stay chips, with their
  decoration left out (`Rich::without_decoration`: an image with no alt text, its space and a line
  it emptied with it), so their mail looks as it did. The rich text keeps an image's source and
  the size its HTML gives (`rich::Picture`, read back from the old form, a bare source: the
  stored JSON of mail already in a database still reads), and decoration is kept now (it was
  dropped at parse) so it can be drawn. The images are drawn inside the read-only `TextField`,
  not as blocks between pieces of text (`text_field/pictures.rs`): a paragraph of images alone
  is a figure, its line as high as they are, the images as big as their HTML says (or as they
  are), no wider than the field, side by side as many as fit (`flow`); its text isn't drawn, and
  a click, a selection and a position in it go by the images' boxes. An image among text is no
  taller than a line (1.4 em), in room its text makes for it: the shaped string has, in place of
  its character and alt text (as many bytes, so every offset stays), `M`s (a byte each, about an
  em wide; a row doesn't break between them), what takes no room (a grapheme joiner, word
  joiners) and an em space, after which a row may break (`pictures::room`), drawn transparent in
  the system's font. The first try used figure spaces, three bytes for half an em: a logo with
  short alt text got a room half its width and was drawn half its size (The Weekly Byte's, in its
  header row); and rounding the letters down then took one off for a byte left over, so the room
  is at least as wide as the image now. A click on a drawn image opens only a link its HTML puts
  it in, never the image (`TextField::link_at`); a chip still opens its source, as before.
  Loading is gpui's assets (`images.rs`): from the web with `ureq` (macOS's TLS, platform roots,
  20 s, at most 25 MB) on the background executor, or an inline image (`cid:`) from its
  attachment, downloaded as the message is shown (`email_view::pictures`), and not listed again
  under the text. Each image stays loaded while a field shows it, and the last 48 after that
  (`images::hold`, `release`). One that fails to load is a chip again (decoration, nothing).
  While one loads, a figure's box is a placeholder in the chip's color. A reply's quote, a
  forward and HTML pasted leave decoration out. The sample's newsletter's images are inline
  attachments now (PNGs in `assets/sample/`, drawn from SVG), and Emma's message (a new sender)
  has an HTML part with a logo: a chip until `q` approves her, drawn after (`drew image SOURCE`,
  `image SOURCE at X,Y`). Nothing in the sample loads from the web.
- Tracking pixels: an image smaller than 8 px either way (`rich::TINY_IMAGE`) is no picture. One
  whose HTML says so is left out at parse (it was ≤ 3 px: the operator's mail has nothing
  declared between 4 and 7, 412 at 0–3, the smallest icons 8); one whose HTML gives no size is
  loaded (its sender's approved: their remote content loads anyway) and not drawn once it turns
  out that small (`pictures::is_tiny`, `skipped image SOURCE: W×H, too small to show`). The
  sample's newsletter has one of each.
- The Newsletter sticker (`Label::Newsletter`): on a thread in News or from a news sender,
  wherever it is (archived, in Get back to), after the other labels. A sticker, not a stamp
  (`stamp::sticker`): the stamp's shape and letters, no frame line and no rough edge, filled in
  News's blue (a little deeper, oklch 0.56, for white letters), the letters and Lucide's newspaper
  light on it, a soft shadow under it (the fill blurred and dropped 1.5 px, in the drawers'
  shadow color). In a message's own window, the newspaper alone in a blue square. An SVG filter
  with nothing in it hides what it's on, so the sticker's layers have none.
- Tests: 218 unit tests. E2E in the VM, four runs: in every one, all the new checks passed (the
  logo a chip before approval and drawn after; the newsletter's images drawn, the pixel skipped,
  the picture's click opening its link; the sticker by the sheet); 346, 372 and 376 of 551 passed
  in the last three (the first never started: `limactl start` timed out waiting for the boot
  scripts, the VM up all the same). Every failure is a key or click the VM lost, then the steps
  after it: the Tab from Sort through to Get back to (twice; 4.10's runs at 16:13 and 16:24 lost
  the same one), the `g` after Escape on the invoice's list (twice: in the 25 runs before today's
  it never did), the click on the invoice's attachment, and an Escape after `m`. None got to the
  app (`app.log`'s keystrokes).

### 2026-12-10: Phase 4.10, the Trash's buttons: "Permanently delete all" and "this thread" (branch `phase-4.10`)

On the branch `phase-4.10`, from `main` once Phase 4.9 was merged into it. A commit for each
point:

- The Trash's Empty, on the right of its name, filled red, is "Permanently delete all" now, the
  last row of its list (`Row::DeleteAll`), in the middle under its mail (under "Loading more…"
  too: it's for all of it, loaded or not), 28 under the last row. `ui::danger_button` (Empty was
  its only use) is outlined: a 1.5 px red line (gpui's widths go from 1 to 2, so it's set on the
  style), its label red, nothing filled in, a faint red behind it under the mouse; 36 high. The
  question says the same: "Permanently delete all?", yes "Delete all" (it said "Empty the
  Trash?", "Empty"); the log lines didn't change.
- "Permanently delete this thread", the same button under a thread open in the Trash (its
  `thread_mailbox`), in the middle, 36 under its last sheet, in either window, not while a reply's
  written there. It dispatches `DeleteThread` (`keys.rs`, no key), which the window asks about
  (`confirm::delete_thread`: how many of its messages go, which stay because they're waiting to be
  sent, as the Trash's question says), then `Mail::delete_thread`. `Store::destroy_trash` takes a
  `Purge` for that (`All`, `Before`, `Thread`; a thread not in the Trash isn't touched); it queues
  `destroy=` and drops ⌘Z entries as emptying does. The main window's page goes back to the list
  it was opened from, the Trash's, the row that took its place selected (or the last): the
  operator asked for that once it was done (it first went on to the next message, as sorting
  does). A message's own window closes as it reloads. Its logged position names the message
  (`delete thread button of email N`).
- Tests: 210 unit tests. E2E in the VM: the first three runs (15:26, 15:39, and 15:52 on a VM
  just started; 391, 385 and 371 of 529) lost the keyboard after the toolbar's drag step (see
  Pending: the ⋮ menu after it), which cascaded over both Trash steps; the first found the
  buttons' logged middle 18 points right of it (the marker in a button started after its padding:
  `top_0`, `left_0` now). So two runs had the drag step taken out of a copy of the script, not
  committed. At 16:05 (485 of 525) "Permanently delete all" passed whole; the thread's Return came
  after the check's 3 s, and the click then went where the Delete step's button had been logged
  (a position's logged once per name), so the thread's button names its message now (`delete
  thread button of email N`). At 16:13 (472 of 525) both Trash steps passed whole
  (16bc-delete-thread.png, 16bd-delete-thread-question.png, 16c-trash.png); the other failures
  are in steps this phase doesn't touch, each from a key the VM lost (a Tab, an `l`, a `j` read
  before its selection was logged), and the steps after it. Going back to the Trash's list after
  deleting a thread, again without the drag step: 16:39, 511 of 536, both Trash steps whole; the
  rest from a `q`, an `e` and a typed character the VM lost (not in the keystroke log).
- The drawers are over the Drafts too, asked for after the two points above: `⌫` on a draft
  flew its envelope to the Inbox tab, `Root::anchor_for` falling back from the Trash's drawer,
  not drawn there, to the tab it's under (`toolbar_tab`). `Mailbox::has_drawers` is gone (Drafts
  was its only exception): `Root::shows_drawers` has them over every list and every message's
  page in the main window, not while a reply's written in a thread, as before, nor over a page
  being written. Every list leaves `ui::DRAWERS_HEIGHT` under its last row (`LIST_BOTTOM`).
  The keys didn't change: `a`, `s`, `d`, `x` and `e` on a draft shake it, only `⌫` moves it. The
  e2e test deletes a draft from the drafts' list (08g-draft-flying-to-trash.png: into the
  Trash's drawer), puts it back with ⌘Z (08h-drafts-drawers.png) and opens the Trash with a click
  on its drawer there. Its run at 16:24 (375 of 540) passed that step whole; the first failure is
  an Escape the VM lost in the Spam step (none in `app.log` after the thread opened, the `⇧G`
  after it reaching the thread), then the drag step's ⋮ kept the keyboard (Pending).

### 2026-12-10: Phase 4.9, threads, each in one place (branch `phase-4.9`)

On the branch `phase-4.9`, from `main`, after the plan (`phase4.9-plan.md`) and the operator's
answers: a list has a row for each thread; new mail takes its thread out of everything but Get
back to (and Spam, for a sender not approved); Sent lists threads, and ⌫ takes mine to the Trash
with them; a thread of only mine can go in any drawer. Then, from the operator's question about a
blocked sender's reply in a real thread, the held-out messages. A commit for each point:

- Threads, each in one place (migration 10): a `threads` table (`mailbox`, `also_in`,
  `trashed_from`, `trashed_at`, `latest_at` kept by triggers, `jmap_id` for Phase 5, an emptied
  thread deleted by a trigger), `emails.thread_id` a `ThreadId` and `emails.role` (received,
  sent, draft). A message's mailbox is its thread's (`Role::mailbox_in`; `rows::MAILBOX_OF` in
  SQL): mine in Sent or Drafts wherever its thread is, but for the Trash. `set_thread_state` is
  the only writer of a place, queueing `mailbox=` (and `also=`) for each message that moved. A
  draft is its own thread until it's sent; sending joins the thread it answers (out of the Trash,
  back where it was). The migration puts a thread where its newest message that came in was, or
  in the Trash if all of it was, and tells the server of the messages that moved.
- A list has a row for each thread (`rows::thread_row_select`): its oldest unread message that
  came in, or all of it read, its newest, so a row's folded corner is its own message's; the
  thread's subject (its first message's), ordered and paged by `latest_at`. Sent: my newest sent
  in each thread; Drafts, a row each; search, a thread by its best match. Counts are threads. `m`
  on a row is the thread's (`ToggleThreadRead`). A list keeps its selection on a thread
  (`MailList::row_for`), and an undo's envelope lands on its row.
- New mail takes its thread along (`store::file_new_mail`, tested case by case): an answer brings
  an archived, deleted or only-mine thread to Sort through (or News, or Blocked, as its sender's
  mail goes); Get back to keeps it, and Spam keeps it for a sender not approved.
- Spam and Blocked hold a sender's messages out of others' threads (`store/held.rs`): bound there
  (`x`, `e`, mail that comes in, spam as it came) from someone in a thread where another sender's
  mail came in, a message goes on a thread of its own (`threads.held_out_of`, the thread it was
  written in), a sender's out of one thread together, and that thread stays where it is (the page
  stays on it: `Done::held_out`). The band over it says "Wrote in *subject*", a click opening
  that thread in the main window after the message it came after (`Store::written_in`). `s` puts
  it back (`Store::put_back`: the thread comes to Sort through, as new mail would, but from Get
  back to), and so does `q` for a blocked sender's; ⌘Z holds it out again on the thread it was on
  (its id given again: `Revert::HoldOut`). `e` holds a sender's mail out of others' threads in
  Sort through and News. The sample's Spam invoice is a lookalike of Maria's address, written in
  her thread and held out of it.
- Two changes from the plan: `held_out_of` is the thread's, not each message's (`s` puts a held
  thread back whole, and a sender's are held out of a thread together), and it's in migration 10,
  not an 11th: 10 hasn't shipped, and it's what decides where a thread goes (by its newest
  message that came in, it would have taken Maria's thread to Spam with the lookalike's). It holds
  out a message in Spam or Blocked from a thread where another sender's mail is elsewhere, and a
  message trashed alone (into the Trash: `s` puts it back).
- My reply makes a thread the newest in Sort through (`latest_at` is any message's), so Jana's
  thread is first after the e2e answers it: three of its checks follow it there.
- Tests: 207 unit tests. E2E in the VM, run after each feature and on the whole phase: the best,
  at 14:46, 507 of 512 checks, its 5 failures a click on the Trash's Empty that never got to the
  app (and the 4 checks after it) and the message aged 30 days in the Trash being Jana's thread,
  whose reply waits to be sent and stays (the script takes the build now: 3ba88c6). The held-out
  step passed whole in every run that got to it (04c-held-out.png: the band says "Wrote in
  Proposal: website redesign"; 04d-written-in.png, Maria's thread at my reply). The other runs
  lost more of the VM's input, each failure the first of a cascade: the Return before the
  contract's thread in four runs in a row (pressed again now when it never got there), the click
  on Get back to's drawer, `peter@horvath.sk` typed short (no Slovak), the search's × click, a `k`
  in Get back to's list, and `j` read 0.3 s before its selection was logged (the last run, at
  14:52: 364 of 513, with the Mac's load at 6).

### 2026-12-10: A move goes one way, and a refused one shakes the message (on `main`)

Asked for after Phase 4.8 was merged: `a` on an archived message and ⌫ on one in the Trash did
the opposite (back to the inbox, back where it was), as `x` in Spam, `e` on a blocked sender's and
⇧N in News did. Now a move's key where the message is already, or where it can't go (a draft to
the archive, approving someone approved), does nothing: `mail::apply` returns `None`, which
`Mail::perform` logs (`refused CODE of email N`) and shakes the message for (`shake.rs`), in
either window. The toggles' names went with them: `MailAction::Spam`, `News`, `Block`.

- Out of a place is into another: `s` takes mail out of the archive, Spam, Blocked and the Trash
  (`file_thread` moves the message itself from those). From the Trash it goes alone, not with its
  thread (it was deleted alone; a discarded draft archived the thread it answered before that),
  and mine goes back where it was (`trashed_from`: Sent, Drafts) with `s`, refused with `a`, `d`
  and `x`. `x` moves a message from the Trash to Spam now (it did nothing there).
- Picked by the operator: `s` on mail in News takes the sender out of the news too (their mail
  there back in the inbox, from now on), as ⇧N did, without asking; ⇧N there does nothing (it
  still moves a news sender's mail from the inbox to News, without asking). And the band over a
  blocked sender's message has Approve alone: `q` lets them in; there's no unblocking any more
  (`e` does nothing), and `s` moves one of their messages to Sort through, still blocked.
- `e` and ⇧N refuse only with nothing of the sender's to move: blocked already, `e` still sends
  what of theirs is in the inbox or News to Blocked.
- The shake (`shake.rs`): 450 ms, 10 px to the right first, three times there and back, less far
  each time (linearly: the last swing left under a pixel, settling), the sheet's or row's `left`
  while it's relative. `Shakes`, a global, keeps when each started, so whichever view draws it
  shakes it (`cx.refresh_windows()` starts it; each frame asks for the next); `shook email N` is
  logged as it's first drawn shaking. With Reduce Motion, nothing moves (and nothing else shows
  the refusal).
- The e2e: ⌫ in the Trash refused, the row shaking, `s` taking it out (where ⌫ put it back);
  `a` on the archived Roadmap thread refused, its sheet shaking, the page staying. In the first
  run (11:33, 471 passed, 19 failed) the VM lost `q` (the approval came from the later click on
  Approve), the click on the search's × (the next step's "faktura" went to the list: its `a`s
  archived one result and shook the next, its row logged going 645, 649, 648, 644, 638 and back)
  and the archive's `h`, which kept the Roadmap thread from opening. In the second (11:40, 431
  passed, 58 failed) the Roadmap's checks passed, the sheet shaking; the 58 are three inputs that
  never got to the app (none in its keystroke log): the Return before the contract's thread (38
  checks; as in the Phase 3 follow-up), the `e` that blocks the new sender (6; the same, the
  step's ⌘Z undoing the `S` before it instead) and the click on the Trash's drawer (14: the list
  stayed on the inbox, and ⌫ trashed what was selected there). Every new check passed in one
  run or the other.

### 2026-12-10: Phase 4.8, a message's labels stamped in the top right; its drawer pulled out (branch `phase-4.8`)

On the branch `phase-4.8`, from `main`. A mockup first, `references/labels.html`: five styles
(tinted, drawer fronts, ink, dots, stamps), in the page's corner or by the sheet, a thread's
current message's labels or all of its messages', the band with its title or without. Picked:
Stamps, by the sheet, the whole thread's, the band as it was. Then a commit for each point:

- The labels (`labels.rs`): Spam, Get back to, Archived (where a message is), New sender, Blocked
  (who sent it: not approved, as a list has it, not in Blocked; or blocked), a thread's all of its
  messages', each once, in that order. Sort through, Sent, News and the Trash say nothing. They're
  stamped on the right of the sheets (where my name is beside mine), the first one's middle level
  with the subject's first line, over the column and out of its scrolling, so they stay as it
  scrolls; my name and picture go under them. In a window without names in the margins (a
  message's own), each is its icon alone, its name in a tooltip. The badges under the name are
  gone (News, Spam, Trash): `margin::Who` has none. News has no label now; the tab says it.
- A stamp (`labels/stamp.rs`): the mockup's, 32 high outside its 2 px line (the mockup's CSS was
  `content-box`: 28 inside), the name in capitals at 12 (in the interface's scale), 0.1 em apart,
  turned −3° and 2° down the column, roughed up by the mockup's filter (`feTurbulence`,
  `feDisplacementMap`). gpui can't turn text or filter it, so a stamp is SVG through `svg().data`,
  which resvg draws in one color: the ink (frame, icon, letters), and under it the frame filled in
  the page's color at 75 %, all at 92 %. resvg's fonts are the system's (and two of gpui's), not
  Atkinson, so the letters are the font's own outlines, read with `ttf-parser` (already in the
  lock file) and written as a path, their line centered as a browser has it (the font's ascent and
  descent). No kerning (the capitals are spaced out anyway). Each stamp's SVG is made once
  (`STAMPS`). Its colors are the theme's (`LabelColors`): New sender the band's purple, Get back to
  red, Spam a darker brown than its list's line, Archived and Blocked the headings' gray (Blocked's
  list's purple is New sender's). The tests draw the stamps with resvg (a dev-dependency, the
  version gpui builds) to see that nothing turned is cut off and that the edge is rough. Two new
  Lucide icons, alarm-clock and archive.
- The drawer a message is in is pulled out over its page, wherever it was opened from: a
  thread's, the drawer its newest message in one is in (`labels::drawer`, as the labels are the
  whole thread's), so a thread opened from a search pulls out Sort through for its newest in the
  inbox. News, Sent and a search's results pull none out. `drawer MAILBOX pulled out` and `no
  drawer pulled out` are logged as that changes; `labels of email N: …` and `label NAME at X,Y`
  for the labels.
- Asked for after: a message in the Trash stamped Deleted, the Trash's bin in the headings' gray
  (Archived's and Blocked's; the Trash's drawer is white, no ink). A thread has what's in the
  Trash only when that's what was opened from there (`Store::thread`), so only then: a thread
  opened elsewhere isn't stamped for a message deleted from it. The e2e opens the message deleted
  from the Trash's list, finds the stamp and the Trash pulled out, and leaves within 3 s (read as
  it was). Its run (11:12, 472 passed, 11 failed) lost a `k`, characters of the discarded draft's
  subject, the Escape at the ⇧N question and a `j` in dark mode's Sent, and failed only after them.
- Asked for along the way: the drawers' keycaps without the arrow, the key alone in a square one
  (22, in the interface's scale), so an icon drawer is about 73 wide and the archive about 235
  (89 and 283 before); Sort through and Get back to share the rest. `arrow-down.svg` is gone.
- The e2e: in the first run (10:48) the newsletter's link check failed: its place is known once
  the text is drawn, and nothing drew the page again until the next key (before, something
  always had). The body asks for the frame after now while it has a link it can't place yet.
  Both runs (10:48: 454 passed, 22 failed; 10:58: 437 passed, 38 failed) lost input in the VM and
  failed only in what followed it: "chlieb" typed as "chl", an `h` in the archive's dates, the
  Escape after the search (also lost in 4.7's 09:39 run, so the `1` of the next step went into the
  search field), and the Return before the contract's thread (as below). Every check of this
  phase's passed in one run or the other.

### 2026-12-10: Phase 4.7, the drawers in the keys' order; the digits for the tabs (branch `phase-4.7`)

On the branch `phase-4.7`, from `main`. A commit for each of the brief's points:

- A newsletter put in Get back to stays in News. A message is in one mailbox, but in Get back to
  it can be in News too: `emails.also_in` (migration 9), part of `EmailState`, so ⌘Z puts it
  back and the server is told (`also=news`, `also=none`). `set_email_state` refuses it anywhere
  but Get back to, so every other move (archive, Sort through, spam, the Trash) takes it out of
  both (`mail::moved_to`). News lists it with a little red "Get back to" badge on its row (a row
  in a list that isn't its own mailbox's). Its envelope still flies to the drawer, but nothing
  leaves the list and the page stays on it (`Done::stayed`, which isn't `moved()`); ⌘Z flies it
  back without hiding it first. A sender taken out of the news, or blocked, takes theirs out of
  News too (it stays in Get back to). Deleted from Get back to and put back from the Trash, it's
  only in Get back to (`trashed_from` keeps one mailbox); ⌘Z of the delete puts it in both.
  Mine to decide: the page stays on the message rather than going on to the next, as it's still
  in the list; going on would be one line in `Root::act_on`.
- The drawers are level everywhere, in their full color, as over Sent; on a drawer's list only
  that one is pulled out. Pushed in (darker, lower, the shadow inside) is gone, and with it
  `DrawerColors::closed` (`open` is `front`).
- The order is the keys': the archive (`a`), Sort through (`s`), Get back to (`d`), then Spam,
  Blocked and the Trash. `⌘A` archives now (in a text field it still selects all), `⌘S` sorts
  through (writing, it's still the spelling walk), `⌘D` gets back to; `⇧A`, `⇧S`, `⇧D` open them.
  Tab goes in the new order; from another tab it's still Sort through first.
- No extra room before Spam: all six are as far apart. Each drawer logs its sides now (`drawer
  MAILBOX's left at X,Y`, `'s right`: not `drawer MAILBOX at`, which the e2e clicks), and the e2e
  checks the gaps.
- The archive is as wide as Spam's, Blocked's and the Trash's together, gaps included (from
  Spam's left to the Trash's right), so it balances them at the other end of the row; Sort
  through and Get back to share the rest. Every keycap is one width now (`KEYCAP_WIDTH`, room
  for ⌫), so an icon drawer's width is known and the archive's follows from it, with no frame
  measured first (an icon drawer about 89 wide, the archive about 283). In the narrowest window
  (900) Sort through and Get back to get about 140 each, and their names are cut short.
- Space in a list opens the selected message, as Return does (on a page it still scrolls).
- Asked for after the preview: the archive's, Spam's, Blocked's and the Trash's drawers white,
  as an empty Sort through is (the page's own color, a hairline round them, the headings' gray on
  them), full or not, and dark in the dark. Only Sort through and Get back to have a color now.
  The archive's gray stays where it was used besides its drawer: the line under its name over
  its list, and the circle the Drafts tab counts in (`Theme::gray`, which was `archive`).
- The digits are the tabs alone: `1`–`4` (and `⌘`) Inbox, Sent, News, Drafts; 5–8 are gone, the
  drawers opening with `⇧` and their keys. The View menu lists only the tabs: with ⌘5–⌘8 gone,
  the drawers' first keys would be `⇧` and a letter, which a menu item would take from every
  text field. ⌥Tab and ⇧⌥Tab go round the tabs (`Mailbox::step_tab`; from a drawer, from the
  Inbox tab), Tab and ⇧Tab still round the drawers (their actions are `NextDrawer` and
  `PreviousDrawer` now). `toolbar_tab` is a `Mailbox` method, beside them.
- Learned: ⇧⌥Tab never reached a binding, on any Mac. gpui sends a key with no character of its
  own (⇧Tab's backtab counts as none) and neither ⌘ nor ⌃ to macOS's text system first, and
  dispatches it only when that answers with a command; the standard key bindings have one for
  ⇧Tab (`insertBacktab:`) and ⌥Tab, none for ⇧⌥Tab, so it went in as text, and nowhere. A local
  event monitor gives it Tab's character (`keys::let_shift_option_tab_through`), so gpui
  dispatches it first, as `alt-shift-tab`. The e2e found it: the key went missing from `app.log`
  in three runs out of three. (It looked like the VM dropping ⇧ at first: count the keystrokes.)
- The e2e in the VM: in the last two runs (09:10, 09:16) every check of this phase's passed.
  What failed was the VM's input: the end of a typed address lost, and the contract read in its
  3-second race (09:10); a Return dropped before the contract's thread, with its checks after it,
  and the original's window slow to open after Safari came up for a link (09:16). On `main` on
  the way: the VM back to 8 cores (4 dropped more, and lost the races), the helper typing and
  pressing keys at a hand's pace, and waiting for its events to land before it exits (what was
  typed lost its end otherwise), and the contract no longer raced: the test waits for it to be
  read, then m marks it unread and read again. Showing its quote early didn't help: once a
  countdown starts, only another message being the current one stops it (not as the note of
  2026-12-08 has it, starting again each time). Not seen passing yet: in two of the last three
  runs the Return that opens the contract's thread was dropped (as once on 2026-12-08), each with
  its cascade; one of them dropped clicks and typing too (396 passed, 59 failed). This phase's
  checks passed in all of them, the white drawers' run (444 passed) included.
- To try for the VM's dropped input: the screen recording (ffmpeg, the whole 2560×2100 screen)
  is the heaviest thing running there; a lower frame rate or size may leave the input alone.

### 2026-12-08: The review, and its fixes (branch `review-fixes`)

A review of the code (by Fable 5.2, in a subagent) for idiomatic Rust, modularity, what to clean
up, and a data model fit for the JMAP sync. Fixed, a commit each (or a few together):

- The database ready for the sync (1–5): migration 8 builds `emails` again, its ids never given
  again (AUTOINCREMENT, past any id a pending change names), `mailbox` and `trashed_from` must
  be mailboxes there are and `in_reply_to` a message there is (a foreign key empties it), with
  `message_id` and `references_header`; the steps run with foreign keys off, each committed only
  if every key still finds its row. Emptying the Trash keeps what's waiting to be sent. Sending
  gives a message a Message-ID and a reply its References. My own mail makes no sender. A
  `Change` reads back from its code; `pending_changes` has an index by message.
- Mailboxes and languages are stored and read as themselves (`ToSql`, `FromSql`), an unknown code
  an error; rows are read by column name (19, 22).
- Errors (14): the `Store` returns a `Result` from everything; a view logs what it can only go
  on from with `LogErr::log_err` (Zed's idiom).
- `mail::change` is a function per action (15); Sort through and Get back to one `whole_list`
  (16); the actions that show a mailbox one table, `show_actions!`, the digits from
  `Mailbox::NUMBERED` (17); asking first is `confirm::act`/`confirm::ask`, for either window
  (`Asks`, 13); writing starts from a pure `compose::start`, unit tested (11).
- A thread loads in two queries; a message's HTML only when the original's window opens it
  (`has_html`, `Store::html`); a message read or moved keeps its text, and its selection (10).
- No module-wide `allow(dead_code)` (20): it hid three things. `store.rs` is in parts, and where
  a mailbox is in the window is `navigation.rs` (12). A message's id is an `EmailId` (21).
  Queries built once, fewer copies, narrower visibility (23). Comments left from renames (18).

Not done, and why: `text_field.rs` stays one file (3,650 lines, in MARK sections), to stay in
step with Self's copy. Findings 3 (the rest), 4–9 and 16 are about the sync, and wait for it:
they're under Phase 5 above. The review judged these fine: the queue's design, `in_transaction`,
migrations, paging, senders and `remote_content`, `address.rs`, `mail::apply`/`revert`, FTS5,
`attachments.rs`, the key contexts, `MailEvent`, `root.rs`'s size, `log_keystrokes`.

The mail file's `references` (findings 1–5) was read as a string, but `build.py` writes a list:
the operator's file didn't load and the preview opened empty, the error only on stderr, which
`open` drops. It's a list now, and a test loads the operator's file when it's there.

### 2026-12-08: Phase 4.6, every list's name in its color; quiet dates; the Trash empties (branch `phase-4.6`)

On the branch `phase-4.6`, from `phase-4.5`.

- Every list has its name over it, as the inbox's drawers had (`Row::Title`, was `Row::Drawer`),
  underlined in a color of its own (`Theme::section`): Spam brown, Blocked purple, the Trash
  white, Sent green (the brief's); News blue and Drafts teal (mine: the brief named none); the
  named drawers keep theirs. The Trash's white has a faint shadow under it in light mode
  (`underline::paint`), or it wouldn't show on the paper. The empty lists' drawings take the
  same colors, but the Trash's, which stays the archive's gray.
- The date dividers are quiet: in capitals, the interface's size, regular, a little gray, a faint
  line (`theme.separator`) going on from each to the column's right edge, through its middle.
- The Trash keeps a message 30 days (`store::TRASH_DAYS`), as it says under its name, then
  deletes it for good: as the app starts and every hour while it runs (`Mail`'s purge). When it
  went there is `emails.trashed_at` (migration 7: what was there already starts its days at the
  upgrade). `Store::destroy_trash` deletes the rows (their attachments' rows by cascade, and
  their downloaded files), drops what was queued about them and queues `destroy=<jmap id>`
  instead (nothing, if the server never had it); `Mail` drops their ⌘Z entries.
- Empty, red, on the right of the Trash's name while it has mail, asks first (`confirm.rs`,
  `Asking::empty_trash`): Return deletes all of it for good.
- The e2e test sees the lists' names (logged once per place, as every position is: a list seen
  before has logged it already), empties the Trash (no, then yes), and sets a message's time in
  the Trash back 31 days by hand to see it gone at relaunch.
- The log has every keystroke the app gets and what it ran (`keys::log_keystrokes`), but what's
  typed in a text field: in the run on this build, the first `e` of "e blocks a sender" is
  missing from it, so the VM dropped it (and the ⌘Z after it undid the step before).
- The e2e run (2026-12-08 21:02) failed 12 checks: the dropped `e` (6), the drafts discard that
  fails in about half the runs (3, Pending), and three of my own (a list's name and Empty looked
  for since the mark, when they'd been logged before), fixed in the commits they came in.

### 2026-12-08: Phase 4.5, new keys for sorting, along the left of the keyboard (branch `phase-4.5`)

On the branch `phase-4.5`, from `phase-4.4`.

- The keys that sort a message are along the left of the keyboard, as the drawers are along the
  page: `a` Sort through, `s` Get back to, `d` the archive, `x` Spam, `e` Blocked (blocking the
  sender), `⌫` the Trash; `q` approves a new sender, `w` writes a new message. With ⌘ in a text
  field (`⌘S`, `⌘D`; ⌘A and ⌘X stay the field's own select all and cut, ⌘E its monospace). The
  old keys are gone (i, y, b, n, plain d and q); ⌃Q alone shows a reply's quote. The drawers'
  keycaps, the band's buttons (Approve Q, Block E), the quote's box, the empty lists' hints, the
  shortcuts panel and the README follow.
- Moving an approved sender's message to Spam, or blocking them, asks first, over the page, as
  moving a sender to News does (`mail::asks_first`, `mail::Ask`; `confirm.rs` words each one):
  Return does it, Escape doesn't. A new sender's mail goes straight there; taking a message out
  of Spam, or a sender out of Blocked, never asks.
- `⇧` and the same key opens the drawer (`⇧A` … `⇧⌫`), in the main window, outside a text field:
  Get back to has a key of its own now (`ShowLater`). The digits are as they were.
- The e2e runs on this build (2026-12-08 20:45 and 20:51) both failed from "Return opens it" (the
  contract, after G and k three times, right after the new ⇧ step) on: nothing was logged for the
  Return, in both. The run on Phase 4.6's build, the same steps, got it; that build logs every
  keystroke (`keys::log_keystrokes`), to tell a key the VM dropped from one that did nothing.

### 2026-12-08: Phase 4.4, Drafts is the last tab; writing closed flies to it (branch `phase-4.4`)

On the branch `phase-4.4`, from `phase-4.3`.

- The tabs: Inbox, Sent, News, Drafts (`Mailbox::TABS`). Drafts' count, how many drafts there
  are, is in a neutral gray circle, the archive drawer's (the brief's "neutral/non-yellow"), as
  the Inbox's is in Sort through's yellow. Every mailbox is a tab or a drawer now, so the tab
  added at the end for an open mailbox that had none is gone, and so is `theme.toolbar`, which
  only that count used. The ⋮ menu is the appearance, the settings and the shortcuts.
- Writing stopped without sending, its draft kept (Escape, ⌘W, Close, or another page picked
  meanwhile: `ComposeView::finish`), folds its sheet into an envelope that flies to the Drafts tab
  (`MailEvent::DraftKept`, from where the sheet was: `flight::Origin`), in the main window only
  (a message's own window has no tabs). A reply only opened, with nothing written, isn't kept,
  and nothing flies.
- Each tab logs where it is (`tab MAILBOX at X,Y`), for the e2e test.
- The e2e run (2026-12-08 20:36) passes: 393 checks, Drafts' tab and the flight to it among them.

### 2026-12-08: Phase 4.3, Spam, Blocked and the Trash are drawers (branch `phase-4.3`)

On the branch `phase-4.3`, from `phase-4.2`, so the preview has all three.

- The drawers along the bottom are six: Sort through, Get back to and the archive by name
  (`Mailbox::named_drawer`), then, a little apart (the gap between two drawers again), Spam,
  Blocked and the Trash, each only an icon (Lucide's `shield-alert`, `ban`, `trash-2`) and the
  key that moves a message there (`S`, `B`, `D`), in the archive's gray (`Theme::drawer`), with no
  count (`Mailbox::counted`). They take the room they need; the named ones share the rest.
- Spam's tab is gone (the tabs: Inbox, Sent, News), and so are the ⋮ menu's Trash and Blocked;
  the Inbox tab is open with any of the six. Tab and ⇧Tab go round all of them. The drawers show
  over the Trash's list too (it's a drawer now), and an envelope deleted flies to its drawer.
- The digits are as they were (`Mailbox::NUMBERED`: 5 Spam, 7 the Trash, 8 Blocked), the pending
  item about renumbering them still open.
- The icons are compiled in from a list in `theme.rs` (`icons!`): `shield-alert` was left out of
  it at first, and Spam's drawer showed only its key (the e2e screenshots showed it, not a check).
  A unit test now loads every `.svg` in `assets/icons`.
- The e2e run on Phase 4.4's build (2026-12-08 20:36) passes: 393 checks. The one before it lost
  a `j` in the dinner's thread, as the 4.2 run did; the run after got it.

### 2026-12-08: Phase 4.2, sorting goes on to the next message; empty drawers with drawings (branch `phase-4.2`)

On the branch `phase-4.2`, from `phase-4.1` (as 2.10 was on 2.9), so the preview has both.

- "Sorting" (the docs' word, the brief's): moving a message into another drawer or mailbox. Sorted
  from its page, the page goes on to the message under it in the list it was opened from, past its
  thread (a thread's other rows go with it); with none under it, the list's first; with nothing
  left, back to the list, which says it's empty (`Root::go_on`, `mail_list::next_after_sorting`).
  The list is read again right then (and once more as `MailEvent::Changed` comes): the next one
  is picked from it as it is. A paged list's next page's first counts as under the last loaded.
- ⌘Z goes back to the message's page, the envelope flying back to its sheet, while the page is
  still where sorting went on to (`MovedOn`, a stack: ⌘Z after two sortings goes back to each in
  turn), as power through did. Anywhere else (back to the list with Escape, another thread with h
  or l), ⌘Z puts it back in the list, as before. A message's own window still closes.
- Empty lists: a drawing of what the drawer or mailbox is for, empty, over a headline and what
  puts mail there (`empty.rs`, `assets/empty/<code>.svg`): an in-tray swept clean (Sort through,
  "All sorted" and a green check, the empty drawer's), an alarm clock asleep (Get back to), a box
  (the archive), a paper plane (Sent), a newspaper (News), a shield with a check (Spam), a bin
  (the Trash), a door hanger with a ban (Blocked), a sheet and a pencil (Drafts). Not the
  search's. gpui draws an SVG as a one-color mask, so each file has a group per ink (`paper`,
  `tint`, `accent`, `line`, `check`), split once into layers drawn one over the other in the
  theme's colors (`svg().data`). The files' own colors are only for opening them on their own.
- The e2e run (2026-12-08 20:23): 352 passed, 38 failed, all after two keys the VM dropped (the
  Return on the contract, then a j in the dinner's thread): nothing logged for either. Everything
  new passed (going on from the spam, the thread and in Get back to, the empty drawer and its
  drawing, ⌘Z twice), but the invoice's archive and ⌘Z, after the cascade: run again.

### 2026-12-08: Phase 4.1, the archive's drawer without a count (branch `phase-4.1`)

On the branch `phase-4.1`, from `main` (after `inbox-drawers` was merged into it).

- The archive's drawer shows no count, nor a check: only Sort through and Get back to, which are
  emptied, say how many they hold (`Mailbox::counted`). The archive's count isn't read at all
  now (`Root::refresh_counts`).

### 2026-12-08: An empty drawer in the page's color; the drawers over every page with mail (branch `inbox-drawers`)

- The operator's pick in `references/drawers-empty.html`: 5, Empty, no tinge, the green at 142.
  An empty Sort through or Get back to is in the page's own color, a hairline round it, its name
  and key in the headings' gray, only its check green (OKLCH 0.600 0.170 142; 0.760 0.150 142 in
  the dark): `Theme::drawer_holding`. The archive stays gray; the line under a drawer's name over
  its list keeps the drawer's own color, empty or not.
- The drawers over every page with mail, so a message goes into one from anywhere: the inbox's
  lists, Sent, News, Spam, Blocked, search results, and a message's page from any of them
  (`Root::shows_drawers`, `Mailbox::has_drawers`). Off the inbox's lists they're level, the
  mockup's second pick: none pulled out, none pushed in, each in its full color, as low as one
  pushed in, a little shadow under it.
- Settled: not over the Drafts nor the Trash (I, E and A do nothing there); not while a reply's
  written at the bottom of a thread (the keys go to the reply, which has the page to its
  bottom). A message's countdown runs only with its end above the drawers
  (`EmailView::set_under_drawers`); a list and a thread leave `ui::DRAWERS_HEIGHT` under their
  last row or sheet.
- The e2e test: Get back to emptied with I (its check, the page's color) and filled again with
  ⌘Z; a click on Get back to's drawer from the newsletter's page opens its list.
- Learned: the e2e check "left within 3 seconds, the contract is still unread" races the
  countdown. The contract's end is on the page whenever its quote is hidden, and the countdown
  starts again each time; on a slow VM one of those stretches can pass 3 s. It was so before
  the drawers came over the thread.

### 2026-12-08: The drawers, empty and everywhere, a mockup; inbox zero; a soft tip

- `references/drawers-empty.html`: Sort through and Get back to green when they're empty, each
  green with a tinge of its own color, five ways: a drop of its color mixed in (OKLab), its
  weight (as light as its color, the same kind of text on it, the hue leaning toward it), a rim
  of its color along its top edge, a blush of it toward its key; or, the operator's idea, empty:
  the drawer in the page's own color, a hairline round it, only its check green. Sliders for the
  tinge and the green's hue, the OKLCH values (light and dark) under the window; "All" compares
  them, with the other drawer empty and not. The line under a drawer's name keeps its own color,
  never green (the operator's). And the drawers on every page with mail (a message's, Sent,
  News, Spam), three ways for them to sit there: where you are (the drawer a message is in
  pulled out on its page, the rest pushed in), level, low. It starts with both drawers empty.
- Inbox zero is just that: Sort through empty says "Inbox zero, Nothing to sort through.", and
  the latest news (five of them, under a heading) no longer shows under it.
- The line under a drawer's name ends in a soft, round tip on the right, 1.8 px thick (it thinned
  out to a needle's point), its left end still a point; as it draws in, its end is round, a pen's
  tip (`underline::outline`: a middle line and a thickness along it, half a circle at its end).
  The mockup draws the same outline, in SVG.

### 2026-12-08: The inbox in drawers (branch `inbox-drawers`)

- Power through dropped (`power.rs`, P, the button beside "New", the strip along the bottom,
  `MailAction::MarkRead`, `Store::new_in_inbox`): reading, h and l go up and down the list, as
  they do outside it. The e2e test reads through the new mail from the oldest with h instead.
- Get back to: a mailbox of its own (`later`, migration 6). E files a message's whole thread
  there, as A archives it (from the inbox, the archive and News; read or not, as it was); I puts
  it back in the inbox (from Get back to and the archive); archiving takes it from Get back to
  too (`mail::file_thread`). A sample message waits there.
- The Centered variant of `references/inbox-mist.html` (`root/drawers.rs`): the drawers along the
  bottom of the inbox's page, in a mist of the page's color (a gradient, clear at its top and 94%
  from 60% down: gpui has no backdrop blur, so the list fades into it rather than blurring). The
  open one pulled out, in its full color, a shadow under it; the others pushed in, 5 px lower, a
  shade darker (L and C × 0.895), an inset shadow along their top. On each, its count (all it
  holds, read or not; `format::count`, "1,284"), a check when it's empty, and its key with an
  arrow down in its keycap. A click opens one; flights land in them (`Anchor::Drawer`; the Inbox
  tab while they're out of sight, as on a message's page), the drawer coming out a little as it
  swallows the envelope.
- The open drawer's name heads its list (`Row::Drawer`): centered, 32 px bold, a little gray,
  underlined in its color (`underline.rs`: the top edge of a flattened ellipse, 3.5 px thick in
  the middle and nothing at its ends, turned a degree, drawn in from the left over 550 ms on
  `cubic-bezier(.3, .7, .3, 1)` as the drawer opens; at once with Reduce Motion). A drawer's list
  leaves `ui::DRAWERS_HEIGHT` (120 px) under its last row, for ⌃D too.
- Sort through is one list, read or not, newest first (in the sample, the read mail is all older
  than the unread, so the order is as it was); Get back to is listed whole; the archive pages as
  before, under its name. The toolbar's tabs: Inbox, Sent, News, Spam. The digits stay as they
  were: 4 opens the archive's drawer.
- In the dark, the drawers' colors are toned down from the mockup's: yellow L 0.76 C 0.125, red
  L 0.58 C 0.14, gray L 0.50.
- Tab and ⇧Tab go from drawer to drawer, around; from another tab, to Sort through
  (`Mailbox::step_drawer`). The Inbox tab's count is what's to sort through (the inbox, read or
  not), in a circle of Sort through's yellow.
- e2e: E on the Q4 numbers, a click on Get back to's drawer, I back, ⌘Z, I again, a click on Sort
  through's; Tab and ⇧Tab round the drawers. Two runs, the E and I step passing in both: 321
  passed, 45 failed (a Return before the contract's thread dropped and the thread's checks after
  it cascading, a `b` dropped, a scroll the archive never got), then 359 and 8 (a Tab dropped,
  the Return opening Jana's 3 s late, the drafts' flake). Each failure was an input the app never
  logged, or logged late.

### 2026-12-08: The inbox's sections, headed, a mockup

- The operator picked Mist (`references/inbox-drawers.html`, 3: the drawers at the bottom of
  the page, the glass thickening from nothing so the list dissolves into it).
  `references/inbox-mist.html` adds each section's name as a heading at the top of its list,
  underlined as "Your data comes along" is on the OK10 marketing page (`friendly.html`: the top
  edge of a flattened ellipse, a stroke thinning out at its ends, tilted a degree) in the
  section's color; opening a drawer draws the line in (not with Reduce Motion).
- Four ways to set it: where "New" is now (left, in line with the sheets' text, a size bigger
  than the archive's dates, Power through beside it), centered over the column, the name in
  the section's color too (as that page's green), bigger and tighter (as that page's headline).

### 2026-12-08: The inbox's drawers, a mockup

- The operator picked the drawers (variation 4 of `references/inbox-sections.html`).
  `references/inbox-drawers.html` has eight variations on them, the original first: no handle,
  lower (40 px, 45 pulled out), and a count on each drawer: every message in it, read or not
  (Sort through's too, and the toolbar's Inbox count with it; the archive's with older mail the
  mockup doesn't list). An empty drawer has a check in place of the count.
- The operator kept the original and asked for the rest on the page's light background, with
  glass around them so they sit well against the list. 2–8 put the drawers on the page, at its
  bottom over the list, which scrolls under frosted glass (`backdrop-filter`): a frosted band
  across the page, mist (the glass thickening from nothing, no edge), a glass tray as wide as
  the sheets, tinted glass panes (the open one in full color), an edge of color that fills the
  drawer as it opens, a recess set into the band (a dot of color on each), and halos (each
  drawer in glass of its own, no band). One at a time or all eight, the same mail in each;
  "Sort it all" empties Sort through and Get back to, to show the checks.

### 2026-12-08: The inbox in three sections, a mockup

- `references/inbox-sections.html`: ideas for the inbox as three sections, each with a tab in
  its color, from the operator's sketch (the page and its tab one piece, hanging at the bottom
  of the window): Sort through (yellow), what "New" and "Seen" are now as one list, newest
  first, a message read staying in it; Get back to (red), new; Archive (gray), the archive as
  it is, leaving the toolbar (Inbox, Sent, News, Spam). The key on each tab moves the selected
  message into it, an arrow with the key saying so: I (free now; picked for Sort through), E
  (free), A. Going to a section is a click on its tab, or h and l.
- Ten variations: along the bottom, the folder tab as sketched (outlined in the section's
  color), a tinted folder (the page in its section's tint), a glass dock (pills floating over
  the list), drawers, sticky notes; on top, folder tabs, highlighted headings (where "New" is
  now), a segmented control, the toolbar (the Inbox tab opening into the three), bookmark
  ribbons. Light and dark (theme.rs's), the app's sizes and font. It works: j/k, I E A (the
  sheet folds into an envelope that flies to the tab), ⌘Z, h/l.

### 2026-12-08: A new sender in purple; a reply sent, the page glides to it

On the branch `new-sender-mark-and-reply-glide` (the operator asked for a branch partway through;
main went back to `origin/main`).

The operator: in place of the "New sender" badge on a list's sheet, a purple question mark in a
circle before the sender's name, inline; then bigger, the line no taller, a slight purple glow at
its edge, a little lower (centered on the name's letters), the name purple too; the band over a
new sender's message purple to match, its note the same on every message, nothing counted. And:
once a reply is sent, the page should scroll to it, a little off its middle, as j and k put a
message.

- The mark (`mail_list::new_sender_mark`): `circle-help.svg` at `MARK_SIZE` (18 px in the UI's
  scale: the circle about as tall as a name's letters from cap tops to descenders; the line,
  26 px, no taller), before `render_who` (outside it: it clips, for the name's ellipsis, and would
  cut the glow), 6 px from the name. Atkinson's capitals sit on the middle of its line box (hhea
  984/−316, caps 668: (984 − 316) / 2 = 668 / 2), so `items_center` puts the circle level with
  them; most of a name is lowercase (x-height 496, its middle 1.5 px lower at this size), so it's
  `MARK_DROP` (1 px) lower, by `relative().top()`, which moves nothing else.
- The glow: gpui's drop shadow fills what it's under (`shadow_fragment` isn't clipped to the
  outside), so it's the shadows of a disk under the icon, its circle's size (through the middle of
  its stroke) and the sheet's color: the disk hides the shadow's inside, and an inset shadow
  (this gpui has them) glows on it, inside the circle. 3 px blur; `theme.new_sender_glow`.
- One purple for a new sender, `theme.new_sender` (OKLCH 0.54/0.20/305 light, 0.74/0.15/305
  dark): their name and mark in a list, the band's icon and "New sender";
  `new_sender_background` 0.955/0.035/305 and 0.30/0.06/305. It was amber. The band has a 1 px
  border a darker purple, `new_sender_border` (0.76/0.12/305, 0.44/0.11/305), to stand out from
  the gray page; its padding gives up the width, so the band's no bigger.
- The band's note: "Nothing remote loads from their mail until you approve them." (or "…: they're
  blocked."), the count of remote images gone from it (`remote_images` stays, for the sync).
- A reply sent (`EmailView::follow_sent`): the message sent still shows at once where the reply
  was (all the room the reply took kept below it). Once it's drawn, the room below it is made what
  it needs for its top to reach the page's top (more if it's above it now, so nothing moves), in
  place of the reply's `reply_room`, which can be out of date: it's measured as the view is
  drawn, not as the reply's sheet changes (⌃Q hiding a quote leaves it as it was with the quote
  shown, and the column too short: the first try glided to the end, jumping 38 px and back). The
  frame after, laid out with that room, it glides there (`Destination::Current`), if it's still
  the current message. With Reduce Motion, as j and k there: its top at the page's top.
- e2e: the first place the message sent is drawn is the reply's (within 6 px: "the page didn't
  jump"); then it glides at least 20 px, up or down, in two places or more between
  (`glided_away`); k and j back to it put it within 3 px of where sending did (`sheet_near`).

### 2026-12-08: ⌃D and ⌃U only scroll

The operator: ⌃D/⌃U shouldn't move the selected card; asked, they meant the same message stays
selected (not the highlight staying put on the page). Then: the thread view the same, nothing
made the current message by ⌃D/⌃U.

- In a list, `half_page` is now just where the list goes: half a page down or up, as far as it
  goes. The selection stays, on the page or off it (j and k go on from it, bringing it back).
  The aim kept across presses (`half_page_aim`, `HalfPage`) is gone with the selection's move.
- A thread's ⌃D/⌃U never changed the current message itself: the mouse did. A sheet becomes the
  current one (a list's, selected) on a mouse move over it, and once the page has glided under
  the pointer, any move, a nudge of the trackpad, picks what's under it now. `glide::StillMouse`
  keeps where the mouse was at ⌃D/⌃U; until it's moved 8 px from there, a move picks nothing
  (`EmailView::hover`, `MailList::hover`). j/k's glides in a thread don't hold it (not asked).
- e2e: in the archive, five `j` down, the mouse over the selected sheet, ⌃D: the same one
  selected, half a page higher; a 3 px nudge selects nothing; ⌃U brings it back where it was.
  The thread's step already checked the current message stays (its answer is taller than the
  page, so no other sheet comes under the mouse there).

### 2026-12-08: A new sender's mail like anyone's in the inbox

The operator: new senders' mail should have no special place in the inbox, ordered as the rest,
newest to oldest. Asked, they had it go under Seen once read, as anyone's, and power through take
it by its date.

- `mail_list::inbox`: "New" is the unread mail, "Seen" the read, each newest first; a new sender's
  is only marked ("New sender"). It used to come after the approved senders' unread mail, however
  new, and stay under New, read, until they were approved.
- `Store::new_in_inbox` (what powering through goes through, and "New"): the inbox's unread mail,
  oldest first. `power::still_new` is unread in the inbox. It used to go through the approved
  senders' first, then straight on to the new senders', read or not.
- The e2e scenario follows: three `j` down to the recruiter's (a new sender's, by its date);
  powering through goes contract, then the new sender's partnership (2 of 6, its band checked,
  skipped with `l`, unread), the invoice, Jana's, the Q4 numbers and the build (6 of 6), which
  `m` marks read, the end. Back in the inbox the build is first under Seen, then Jana's; the
  partnership, still unread, is last under New, and `b` blocks it there. `g` then finds the Q4
  numbers first, so they're what `d` deletes later; the Trash step goes down past what's newer
  there (the sample's trashed reply to them is) rather than one row.

### 2026-12-08: ⌃D and ⌃U in a list

The operator: ⌃D and ⌃U should work on the lists too (they did only while reading).

- In a list (`MailList` context) they glide half a page down or up (`glide::Glide`, as in a
  thread; with Reduce Motion, there at once), and the selection goes as far, staying where it was
  on the page, as Neovim's cursor does. Where the list can't go on (its top or end), the selection
  goes on alone, to the first or the last message at most. A selection scrolled off the page by
  hand starts from the page's top. It always ends on a message whose sheet is whole on the page
  (the nearest to where it was aimed), so Return opens what's seen. Again on the way, it adds up.
- Back and forth, it comes back to the same message, as in Neovim: the next ⌃D or ⌃U aims from
  where the last one aimed (`MailList::half_page_aim`, while the selection is still the one it
  picked; a reload forgets it), not from the sheet it landed on, and the aim stays between the
  first message and the last. The first e2e run without it: a date heading where ⌃D aimed put the
  nearest sheet 57 px off, more than half a message, and ⌃U then came back to the second message.
- gpui's list is virtualized: it knows a row's height only once it's drawn, and gives no place
  for a row above its scroll top. So where each row is comes from `row_height`, a plain
  function: a message's row and a heading are drawn exactly that tall (their `h` is set to it);
  an empty list's message and "Loading more…" are guesses, harmless at the start or the end.
  `scroll_of` and `list_offset` turn gpui's `ListOffset` (a row, how far into it) into how far
  down the list is and back; `half_page` works out where it goes and what's selected (all
  unit tested, on rows of messages and on the sample archive with its date headings, at page
  heights from 600 to 1200: six ⌃D and six ⌃U come back to the first message; without the aim,
  that fails at 600). gpui draws the scroll-top row `ui::PAGE_TOP` below the
  page's top, less how far into it, so a sheet is whole on the page from there to the bottom.
- The glide stops when the list is scrolled by hand, a tab is picked, or `j`/`k`/`g`/`G`/`h`/`l`
  move the selection (they reveal it at once). The selected sheet logs where it's drawn (`email N
  in the list at X,Y`) for the e2e test: ⌃D in the archive moves the selection on, gliding, to
  about where the first one was; ⌃U brings back the first, exactly where it was.

### 2026-12-08: A list's rows: who it's from before the text, read subjects regular (branch `list-rows`)

The operator, with a screenshot of another mail program's row (its picture left out: we have
none): the thread's count and the attachments after the subject; the sender's name starting the
second line, then a dim chevron and the start of the text; a read message's subject regular. The
address only where there's no name.

- First line: the subject, then the thread's stack and the paperclip right after it (they were on
  the right); the badges (New sender, a search result's mailbox) stay on the right.
- Second line: `mail_list::who` (plain, unit tested), the sender's name, or the address in
  `theme::MONO` without one; sent or a draft, `To Jana and 2 more` (no address beside the name any
  more); then `icons/chevron-right.svg` (Lucide, new) in `theme.placeholder` and the start of the
  text, cut short. At most 300 px for who; with no text, no chevron. The address no longer shows
  in a list beside a name: a new sender's is in the band when the message is open.
- Asked after a look: who it's from a little darker than the text after it (`theme.heading`, between
  the subject's color and the text's in both themes); less room around the chevron, 2 px each side
  (`CHEVRON_GAP`, was 6: the icon's own blank sides add about 6 more). Two more e2e runs after
  them, 338 of 341 each, the failures again dropped input elsewhere (typed text cut short, a `j` in
  a thread and a `1` that never came), passing in the runs before.
- The subject is semibold while unread (as the folded corner: `!seen && !is_outgoing()`), regular
  once read, and for what you sent or are writing.
- e2e in the VM: 320 of 341, then 339 of 341. Each run's failures were dropped input away from the
  lists, and each passed in the other run: a click on a thread's quote box went to another sheet
  (the mouse on its way picked it), and " cestu." typed in a new message came out " na ".

### 2026-12-08: The folded corner cut away, its shadow following the fold (branch `folded-corner`)

The operator: a folded corner showed a "fake" corner. A triangle in the page's color was painted
over the sheet's corner, a pixel past its edges, and the sheet's box shadow stayed square around
it: a faint square outline, and a flat patch where the page wasn't quite that color. The page and
the shadow should follow the corner's shape, turning too, without artifacts.

- `fold::sheet` gives a sheet (a list's, a message's) its background and shadow: with the corner
  flat, the div's own; folded or turning, a canvas under what's on it. Its paper is the sheet
  with the corner cut away along the fold, so whatever's behind shows there. Folded down, it
  leaves out the corner's whole square, so the fold's edge is drawn once, by the corner turned
  over (drawn twice, it left a light line along it). `Fold::cut` is gone.
- The shadow follows the paper seen from above (`Fold::outline`): the corner cut away and, where
  the corner turned over is beyond the fold, that too (the hull of both, so it's convex). As the
  corner comes down over the page, the shadow grows back to the whole sheet's.
- gpui only blurs boxes, so `fold/paper.rs` (plain functions, unit tested) splits each layer. Away
  from the corner it's gpui's box shadow, masked off. Around the corner it's drawn as bands: the
  shape (moved, spread and out to whole pixels, as gpui does it) shrunk by a rounding (1.15 σ√2,
  gpui's `r0`), then grown by more and more. Between two bands' edges it's as dark as gpui's
  profile there (its `erf7`), each band at most 0.003 darker than the next, 16 at most. A band is
  a ring, painted once: laid over each other, the dark theme's bands showed nothing in the VM.
  Each was a third of an 8-bit step darker than the one under it, so each rounded back to it
  (the window's colors are 8-bit). The light theme's had got away with it. The masks
  are on whole device pixels, so the two parts meet exactly. The banded part reaches past where
  gpui's shadow differs from its edges' (its `r1`, 2 σ√2), so where they meet they agree, within
  an 8-bit step. A layer the cut makes no difference to (an open message's two widest, far softer
  than the corner) stays gpui's alone.
- Checked offline first, with a render of the plan at 8× (gpui's shadow shader ported): folded,
  turning, over the page, nearly flat, folding back down, and in the dark. Then in the VM.

### 2026-12-08: A gold dot for the selection, nothing lifted (branch `selection-dot`)

The operator: no more enlarging what's selected, anywhere; a golden dot beside its first line
instead. Asked, they had the raised shadow go too (every sheet lies alike), and the dot inside the
sheet, in the middle of its left padding.

- A list: every sheet lies alike (`theme::card_shadow`, the hairline and a close shadow: the
  lifted one's far layers are gone). The selected one (the one under the mouse while the list
  hasn't the keyboard, as was lifted: `MailList::dotted`) has `ui::selection_dot`, 8 px across,
  `Theme::selection_dot` (gold, `oklch(0.76 0.15 82)`, `0.82 0.14 86` in the dark), level with
  the subject's line. `lift.rs` is gone, and with it the shadow a raised sheet cast over the ones
  around it (`ui::on_top`, `ui::cast_shadow`, `layer::ON_TOP`).
- A thread: every sheet is as big as a message on its own, with its shadow
  (`theme::sheet_shadow`); the current one has the dot, level with its text's first line (in a
  thread only: a message on its own has none). The one answered keeps it while a reply's written.
  `Sizing`, `Growth`, `SMALLER` and `REACH` are gone, and what kept the column still as a place grew
  (`keep_in_place` is `keep_gliding`): a place doesn't change with the current message now.
- Nothing is drawn at a scale any more: `ui::badge`, `ui::key_hint`, `fold::corner`,
  `email_view::footer_button` and the sheets' parts lost their `scale` (and AGENTS.md its
  `z(n * UI_SCALE)`).

### 2026-12-08: Who wrote a message, higher beside its sheet

The operator: in a thread, the picture and the name should sit a little higher beside the sheet
(and, after 22, higher still). `email_view::MARGIN_TOP` is 16 (was 30): the picture's top 18 px
above the first line of text (the sheet's top padding is 34). A message being written keeps its own (`compose::MARGIN_TOP`,
18, its first line's top: its sheet's padding is 18).

### 2026-12-08: Quotes: every way the operator's mail says who wrote one

The operator: lines such as "Dňa 14. 10. 2026 o 16:07 … napísal(a):", "On October 14, 2026, "…"
<…> wrote:" and "Dňa st 14. 10. 2026 o 15:02 … <…> napísala(a):" should start the quote hidden.
A survey of `references/mail` (553 messages, run through a scratch copy of `rich`, `end_quote` on
each; plus the mbox) found 14 forms of the line (HEY, Thunderbird, Gmail on the web and its apps,
in English, Slovak and Czech, Roundcube, Help Scout, Apple Mail), all recognised already: what
failed was around them.

- A forward anywhere in the quote made it a forward (`end_quote` looked for the marker down to
  the quote's end): a reply quoting a reply to a forward was never hidden, the operator's three
  examples among 6. Now only in the block of lines above the quote that says what it is (Gmail's
  forward header, up to `FORWARD_HEADER` lines) and the quote's first three. That fixes a forward
  that was hidden too: Gmail's header ends in an empty `To:`, taken for who wrote it.
- A text part wraps a long line (`wraps_into`): Gmail after `<` (as before), others after the
  address (`napísal(a):` alone under it), before it (`<…> wrote:`) or the verb alone; the first
  half starts like such a line (`On`, `Dňa`, a date: `opens_attribution`) and the second ends in
  its verb (`says_who_wrote`), so a line of the reply over "She wrote:" stays. 16 of the text
  parts had one; the list's preview leaves both halves out too.
- A tracker's mark (Mailtrack's `ᐧ`) counts as a blank line, and parts of a quote with only blank
  lines between them are one: Gmail's tracker split two of HEY's quotes. HEY's `<photo.jpg>`, the
  names of the quoted message's attachments after it, go with the quote. A line saying who wrote a
  message with nothing quoted under it, last, is hidden as its quote would be (while reading
  only).
- An original under its headers where no element marks it (Outlook on the desktop, centrum.sk's
  `> Od:` written as text under a line of underscores) is a quote in HTML too, as it was in a text
  part (`from_text::outlook_original`, shared; in HTML only with an address in its `From:`, so a
  ticket's "From: Bratislava, To: Wien, Date: …" isn't one). 6 messages.
- Left as it is: centrum.sk's HTML in one of HEY's quotes puts only its first paragraph in the
  blockquote, so the rest looks like an answer between quotes; and in a text part, Roundcube's
  link footnotes ("Links:", "[1] …") after a quote (its HTML is read).
- What the app reads (the HTML of 503 of them, the text of 49): 18 messages hide more (or, the
  forward, nothing), and no other changed; in the text parts, 27, each a wrap or one of the above.

### 2026-12-08: A thread's messages keep their places when the current one changes

The operator: hovering over the messages of a thread shifted the page a little; as in a list, the
sheets should stay where they are as one grows.

- As in a list, each message's place in the column is as tall as its sheet lying with the others
  (`SMALLER`), whichever is the current one; lifted, the sheet grows about its middle over the
  gaps around it (negative margins, `Sizing::reach`), and nothing else moves. Before, the sheets
  grew in the layout from their tops, the column scrolled to keep the current one still, and the
  others moved.
- A sheet's height comes from how it was drawn last (`Message::full_height`), so a thread's
  first frame is laid out hidden (`settling`, which only a message opened further down had), the
  sheets measured, and shown in the next one, as they'll stay.
- A very tall sheet is smaller by less than `SMALLER`: lifted, no sheet reaches more than `REACH`
  (half the gap) past its place, so it never touches the next one, and the edges of a long
  message's sheet move at most 8 px as it's lifted, rather than 1% of its height.
- `keep_in_place` scrolls by how much the places above change (`size_sheets`): now only when a
  sheet is first measured, or a reply opens under a message on its own (or closes unsent). A
  message on its own with a reply under it is sized as in a thread already: sent, the reply made
  it a thread of two, the first message's place shrank, and with the page at its top the column
  couldn't scroll to make up for it (the message sent jumped up 7–8 px, a failed e2e run).
- e2e: the mouse over the proposal makes it the current one, the reply under it shrinks, and the
  contract under them is where it was, to the pixel.

### 2026-12-07: Atkinson Hyperlegible Next, a message's text at 20, the interface at 105%

The operator's pick from `references/message-fonts.html`: Atkinson Hyperlegible Next, at Albert
Sans's x-height (its own is 0.496 of its size, Albert Sans's 0.5: the sizes carry over as they
are), a message's text at 20 px, the interface at 105%.

- The font: Google Fonts' four static weights (400–700) and its OFL in `assets/fonts/`, in place
  of Albert Sans's, from the same place (Albert Sans's files were byte for byte what the API
  serves). `fonts::FAMILY` is "Atkinson Hyperlegible Next". Like Albert Sans it has every Slovak
  letter and no ⌘, ⇧, ↩ or arrows (the system font draws those).
- A message's text, and one being written: `BODY_SIZE` 20, `BODY_LINE_HEIGHT` 31 (18/28 before,
  the same proportion as the mockup's).
- Everything else in `theme::UI_SCALE` (1.05), one knob: a text size, a line height, or the
  height of what holds a line (a button, a keycap, a tab's pill and its count, a list's sheet
  through its lines, the compose labels' column) through `theme::ui_px`, constants times
  `UI_SCALE`, and `z(n * UI_SCALE)` on sheets drawn bigger or smaller. Each window's rem (gpui's
  16 px, the size where nothing sets one, as on the pages) is in it too
  (`theme::scale_window`). The room around (padding, gaps), icons, the toolbar's height, the
  search field's and the power strip's stay as they were. AGENTS.md has the rule.

### 2026-12-07: A font for the app, a mockup

- `references/message-fonts.html`: ideas for the app's font, in place of Albert Sans for the
  whole UI (`theme::SANS`), a little less formal, still sans-serif and made to be read, for the
  operator to pick from. 18 of them in three groups (open and warm, soft and rounded, a hand in
  it), each in the app's window at 1:1, everything in it in that font but the addresses (SF
  Mono): the inbox ("New" and "Seen", Power through, the sheets with their badges), the contract
  thread with a reply being written (its fields and buttons), a long letter, a Slovak thread;
  light and dark; or all at once in a grid. First asked for a message's text only; the operator
  then wanted the whole UI in it.
- "Same x-height" sizes each to Albert Sans's lowercase. Two sliders on top: a message's text
  (18/28 in the app) and the interface, everything else, with its line heights. The font's
  details say what the sizes come to (the text, a list's subject and preview, a button's label):
  gpui has no font-size-adjust, so they'd change with the font.
- All but two are Google Fonts, every one with the Slovak letters (checked against their cmaps:
  ľ ĺ ŕ ť ď ň ô ä), so the pick can be bundled as Albert Sans is. Recursive's Casual and Shantell
  Sans's Informal are axes: the app would bundle static instances at the setting picked. Seravek
  and SF Pro Rounded are the Mac's own, by name as SF Mono is; SF Pro Rounded shows in a browser
  only in Safari (`ui-rounded`), and its CoreText name is still to be found.

### 2026-12-07: Phase 3

On the branch `phase-3`, from `main`. The plan, its decisions and its measurements of real mail
are in `phase3-plan.md`.

- `--mail FILE` (and `script/preview --mail FILE`) fills a new database from a JSON file
  (`mail_file.rs`) instead of the sample mail: the operator's real mail, kept outside the repo
  (in a folder git ignores through `.git/info/exclude`, so nothing in the repo names it).
- Storage (migration 5): `emails.html` (the HTML part as it came, for the original's window
  only), `emails.rich` (what the sheet shows, the model as JSON: `Rich::to_json`, not HTML as the
  plan had it, so nothing has to be parsed again as it's drawn), `emails.preview` (cut when the
  message comes in, so lists don't cut it every frame), `attachments.content_id`. `body` is the
  text of what's shown (`Rich::to_text`): search and quoting read it, HTML-only mail too.
- `rich.rs`: one model for reading and writing. A message comes in through `rich::incoming`: its
  HTML part through our subset (`from_html`, `scraper`) when that has text, its text part tidied
  (`from_text`) otherwise, its images only after that. 99% of HTML parts go through the subset.
- Reading: the read-only text field draws the model (headings, lists with their markers, quotes
  with a bar, muted; links in the accent color, a click opens one: `opened link URL`); tables in
  columns, each as wide as its widest cell, the wide ones sharing the room; images as chips, a
  little picture drawn in the theme's colors (`theme::image_*`) and the alt text. The sheet mutes
  a signature. The Markdown leftovers from Self are gone (`markdown.rs`, `pulldown-cmark`, the
  field's Markdown mode), in the same commit.
- The quote at the end of a reply is hidden (`Rich::end_quote`), with the line saying who wrote
  it, under a "Reveal quoted text" box, or `q` (a reading action of `EmailView`, not a
  `MailAction`: it changes nothing to undo). A quote between the reply's lines stays, a forward
  is never hidden. List previews already left every quote out.
  After the operator's look at the preview: the quote shown hides again, the box saying "Hide
  quoted text" then, and `q` a toggle (`ToggleQuote`; `hid the quote of email N`).
  Then a reply being written too: its quote starts hidden (`Rich::split_reply_quote`, as
  `end_quote` but with no text needed above it, since there's none yet), kept beside the text
  (`ComposeView::quote`) and joined to it in the draft and what's sent (`Rich::with_quote`).
  `⌃Q` (`ToggleReplyQuote`, in the Compose context: `q` is typed there and `⌘Q` quits) or the
  same box under the text puts it in the text, to edit, and takes what's at its end out again;
  the text's undo starts over then (`set_rich`). `compose quote: shown`, `compose quote: hidden`.
  A reply with its quote hidden is short: room below it (`EmailView::reply_room`, kept when it's
  sent) lets its top still reach the top of the page, and the message sent shows where it was.
- After the operator's look: a long subject over a thread wraps, each line in the middle, no
  wider than a sheet (the read-only field in a flex row kept its longest line's width: a box with
  `min_w(0)` around it). The sample newsletter's subject is long enough to show it.
- After the operator's look: `a` archives a message's whole thread (`MailAction::Archive`), in a
  list as on a message open, not only the message: on my own message it did nothing (Sent isn't
  archived). It takes the thread's mail in the inbox and News, and the message itself from spam or
  Blocked; a spam message elsewhere in the thread stays. With none of that left, what's archived
  goes back to the inbox. Mine stay in Sent. A draft (a reply's is in the thread it answers) or a
  message in the trash isn't archived, nor its thread. `Done::email_id` is then a message that
  moved (this one, or the thread's newest that did), so undo shows it again and the envelope is
  its. (First only on a message open, as `ArchiveThread`; the operator wanted lists the same.)
- After the operator's look: `⌃Q` shows and hides the quote while reading too, as `q` does, so
  one key does it while reading and writing.
- The original (`original.rs`, `⇧O` or the Original button): the HTML part in a `WKWebView`, in a
  window of its own, through gpui's `NativeView` (a subview added beside gpui's own view didn't
  show: gpui composites native views under its content and orders them itself). No JavaScript;
  a link clicked opens in the browser (`mailto:` in the mail app); the page itself goes nowhere.
  Remote content: a Content-Security-Policy `<meta>` put first in the page (`default-src 'none'`
  unless `Store::remote_content` says Allowed, which fails closed), simpler than a
  `WKContentRuleList`; inline images (`cid:`) become data URLs from the attachments, rather than
  a URL scheme handler. Not offered for a blocked sender's mail. `loaded the original of email N`
  is logged when the page has loaded (the e2e waits for it before its screenshot).
- Writing: the compose body is a rich field (`TextField::rich`). `rich/edit.rs` keeps the spans
  and paragraphs in step with each edit of the string (`Rich::replace`, `replace_with` for rich
  text pasted), so the field's editing, IME, undo (its snapshots hold them too), selection and
  spelling still work on a string. `⌘B`, `⌘I`, `⌘⇧X`, `⌘E` (with nothing selected: what's typed
  next), `⌘⌥1–3`, `⌘⌥0`, `⌘⇧7`, `⌘⇧8`, `⌘K` (the URL on the clipboard, or the selection's own;
  on a link, off); `- `, `* `, `1. `, `> ` at a paragraph's start; Return on an empty item ends
  the list, `⌫` at an item's start makes it text, Tab and `⇧Tab` its level (elsewhere they go on
  to the fields). A URL typed (ended by a space or Return) or pasted is a link. HTML on the
  pasteboard (`pasteboard.rs`) is pasted through `from_html`, and what's copied puts our HTML
  there too. Plain text pasted stays as it is, its URLs linked: not `from_text`, whose tidying
  is for mail coming in (a pasted `> ` or `**` would turn into formatting).
- Sending: a draft keeps its rich text (`Draft::rich`, `emails.rich`); sent, the signature is
  added in paragraphs of its own (`Rich::with_signature`), and the message gets its HTML part
  (`Rich::to_html_document`, our subset) and its text (`to_text`) from the same rich text. A
  reply quotes what its message shows, a quote deeper (`format::reply_body`); a forward has it
  unquoted. The e2e writes a list and a bold word in a draft and checks both parts.
- `rich.rs`'s `#![allow(dead_code)]`, there while the model came in before what uses it, is gone;
  one link lookup (`rich::link_at`) for the model and the field.

### 2026-12-07: A new logo

- `references/logo.png` replaced: the same envelope and waves, a brighter blue, the waves
  drawn flat and clean. `script/make-icon` made `assets/app-icon/` from it as it was: no white
  at the corners or along the edges. The theme's blues stay as they are.

### 2026-12-07: Phase 2.12

On the branch `phase-2.12`, from `main`.

- A mockup first, `references/thread.html`: five ideas for a thread as a conversation (Now, In
  the margin, Name tag, Sides, Two columns), with toggles for light and dark, a message's own
  window (1000 wide), a long thread, a new sender, the picture's placeholder, scrolling and
  replying. The operator picked In the margin with the silhouette, and asked for no address
  there; a new sender's yellow notice as a band of its own under the subject, with the address
  and Block; no buttons beside the sheet; and mine on the right, as in Messages. That's
  "Conversation", the first variant in the file now. Asked then, they said yes to: the compose
  page's buttons along the bottom of its sheet, as a reply's; a Reply-To that isn't the sender in
  red under the name (in the band for a new sender); a blocked sender's mail getting the band
  too ("Blocked", Unblock and Approve).
- `margin.rs`: `margin::beside` puts who wrote a message (`Who`: side, name, when, badges, a
  warning) in the margin on their side, theirs on the left (lined up with the sheet's edge), mine
  on the right, the picture `MARGIN_TOP` down from the sheet's top. `layout::Layout` has the
  margins now (`names`, `margin`): 140 at least for a name; narrower (a message's own window),
  a 36 px picture alone and the name · when on a line above the sheet, on its side. The default
  window keeps the 880 sheet. Gone: `layout::beside_column`, `EmailView::render_actions` and
  `in_window`, `compose::side_buttons`, `ui::Tooltip`, the sheet's header and its rule, the
  remote-content notice in the sheet, the `reply_to` field (the warning is a label now).
- The band (`EmailView::render_band`), under the heading, for the thread's first message from a
  sender who isn't approved: what they are, their address (the read-only field, selectable), what
  doesn't load, a Reply-To that isn't them, and Approve and Block (Unblock). A button makes their
  message the current one and then dispatches `ApproveSender` or `ToggleBlock`
  (`Window::dispatch_action` is deferred, so the select comes first).
- `ui::key_button` (`ButtonKind`: plain, danger, primary), a button led by its keycap: the band's,
  and a message being written's along the bottom of its sheet (`ComposeView::render_buttons`:
  the language, Close, Discard; Send on the right). A message being written has me beside it
  (`compose::me`, the identity's name) with what it is under the name ("Reply", "New message"),
  where the To row had it.
- While a reply's written, the message it answers stays lifted, its name in full color (none
  was lifted while the reply had the keyboard, since Phase 2.5): at the operator's word, after
  their look at the preview. A message on its own is kept lifted too, so a reply opening under
  it doesn't shrink it to lift it again.
- A new message (or a forward, or a draft) sent from its page goes back to the page it was
  written from, as closing it does, at the operator's word: not on to Sent with it selected
  (`Root::sent_from_page` is gone; `ComposeEvent::Sent` closes the page). Its envelope still
  flies to the Sent tab. The e2e sends the draft from Drafts and finds the drafts' list again,
  empty, and no `showed tab sent`.
- A reply sent stays in its thread: the message sent shows at once where the reply was written,
  and the page doesn't move (the operator's word, twice: first a fold in place, its sheet folding
  up into the envelope and unfolding again as the message sent, `flight::refold`; then "too
  complicated", no animation at all). The column keeps the room the reply took (`room_below`:
  the reply's height at first, then what it had more than the message sent, once that's drawn:
  `JustSent`, `follow_sent`), so the scroll offset needn't shrink. `MailEvent::Sent`'s `from` is
  `None` for a reply: nothing flies to Sent, and the Sent tab doesn't gulp (`Direction::Arrive`
  is gone: only replies were sent from a message's own window). e2e: the reply's place (`reply in
  its thread at X,Y`) and the message sent's (`email N in its thread`) within 6 points, and no
  `flew email N to sent`.
- No toasts, at the operator's word: with the envelopes flying, the band and the sheets moving,
  they said nothing new. Gone with them: "Copied ADDRESS" (the log line stays), "Undone: …",
  "Sent to …" (`MailEvent::Sent` has no `to` now), "Nothing new to power through" (`p` does
  nothing then; the button isn't there), and the ⌘Z hint (the `undo-2` icon). An error they showed
  ("Couldn't do that", "Couldn't undo", "Couldn't write that") goes to stderr now, as a message's
  own window already did; writing still shows its own ("Couldn't send it").
- The countdown is in the sheet's bottom left corner now (was the right), where the eye is at
  the end of the text. A green bar along the bottom of the sheet instead, filling up from the left
  with "Marking as read" in its middle, was made at the operator's word and then taken back at
  theirs before it was pushed: it's on the local branch `backup/phase-2.12-countdown-bar`.
- e2e: new positions `band of email N`, `approve button` and `block button`. It checks the band
  over the new sender's message (above its text), a click on its Approve (and ⌘Z), the band
  while powering through to the new sender's, the date in the left margin (`in_left_margin`), and
  the countdown in the bottom left corner (`in_bottom_left`). In the VM: 296 passed.
- The VM came up with its screen locked (the screen lock was on again), and a run saw only the
  lock screen: 242 failed from the first key. `sysadminctl -screenLock off` and the screen
  saver's idle time again, and, with the operator's go-ahead, the password typed by key code from
  a `.command` in Terminal there (it reads `~/password` itself).

### 2026-12-07: Phase 2.11

On the branch `phase-2.11`, from `main`.

- Power through goes through all of the inbox's "New" in one queue: `Store::new_in_inbox()` has
  the approved senders' unread mail first, then the new senders' (read or not, as "New" lists
  them), each oldest first (`ORDER BY approved DESC, received_at`). `PowerStage`,
  `PowerQueue::of` and `Page::PowerDone` (its page, its focus, and `ContinuePowerThrough` on
  Return) are gone, and so is the log line `power through: done with approved senders, N from new
  senders`. The strip says "Powering through" all along, counting the whole queue (6 in the e2e
  run: 5 and 1); a new sender's message says so in its header, with Approve and Block beside it.
  `h` and `l` cross between the two as between any threads. The shortcuts panel's Return line for
  the page is gone. e2e in the VM: 289 passed.
- TASK.md's Phase 2.11 had an inbox rework too (sections "Unread" and "Seen", a new sender's mail
  under Seen once read, the section headings a little gray), which the operator took out of the
  spec while it was being done (their "spec" commit on the branch). It had been committed and
  pushed; the branch was rebuilt from `main` without it, and the first try is kept on the local
  branch `backup/phase-2.11-unread-seen`. (The headings were gray all across the app already,
  since Phase 2.9.)

### 2026-12-07: A list's raised sheets' shadows

- Two sheets moving at once (one rising, one settling, as the mouse or `j`/`k` goes from one to
  the next) hid each other's shadow until one was down, then it popped in: a raised sheet was
  drawn whole after the rest (`ui::on_top`), so one of the two covered the other's shadow,
  whichever was drawn last. Putting the higher in the list on top (`lift::layer`, the first try)
  fixed going up and broke going down: the lifted sheet's shadow reaches the one above it too
  (gpui's blur radius is a sigma: the shadow's drawn 3 of it out). Now a raised sheet is drawn in
  its place with the rest, its shadow's near layers with it (the hairline and the close shadow,
  the same lying or lifted), and the far ones fade as it rises (`theme::card_shadow`); what it
  casts (`theme::cast_card_shadow`, the far layers fading in) is drawn over everything, around
  the sheet and not on it (`ui::cast_shadow`: four content-mask bands, their inner edges rounded
  away from the sheet's, as a mask covers whole device pixels). Shadows blend the same in any
  order, so two sheets cast theirs on each other however high each is, and at rest (0) or lifted
  (1) the two parts make the shadow there was. Lifted, a sheet grows ~1.3 px into the 8 px gap:
  sheets never overlap, only shadows. The deferred draws' priorities are named
  (`ui::layer`: `ON_TOP`, `MENUS`, `QUESTION`; 0, 1, 2 as they were).

### 2026-12-06: Phase 2.10

`phase-2.9` merged into `main` first (a fast-forward, with the operator's spec commit on it). On
the branch `phase-2.10`, a commit for each feature: the operator's asks (the inbox's "New", Power
through beside it, the subjects a weight lighter), then TASK.md's blocking.

- The inbox's first section is "New" (was "Unread"): the approved senders' unread mail, then the
  new senders' mail, read or not: it stays there until the sender is approved (or blocked, or
  it's moved). "Seen" has only the approved senders' read mail. `Store::new_in_inbox` (was
  `unseen_in_inbox`) is what powering through goes through, so it's what "New" lists:
  a new sender's read message comes up again when powering through, until it's dealt with
  (`power::still_new` reads the summary: in the inbox, and unread or a new sender's).
  `Store::summary` isn't test-only any more. The e2e test marks the partnership read powering
  through and finds it still at the bottom of "New".
- Power through is on the right of the "New" heading (`render_heading` takes what's `beside` it;
  `ui::inline_side_button`, a side button as wide as its key and label), not beside the column.
  It's there while "New" is. Always with its label: there's room by the heading.
- A list's subjects are semibold (were bold).
- Blocking (TASK.md's Phase 2.10, "Blocked" rather than "Screened out", for `b`): migration 4
  adds the `blocked` mailbox and `senders.blocked`. `Store::set_sender_blocked` sets the flags
  (blocked: not approved, not in the news, so nothing loads) and moves their mail: blocked, from
  the inbox and News to Blocked; unblocked, from Blocked to the inbox, a new sender's again
  (`move_senders_mail`, shared with `set_sender_news`). Later mail follows (`insert_incoming`).
  `MailAction::ToggleBlock` is `b` (no `⌘B`: that's bold in a text field), undone with `⌘Z`
  (`Revert::Sender` has `blocked` now). Approving a blocked sender, or filing them in the news,
  unblocks them first (`mail::unblock`), their mail on to the inbox or News. No question first
  (unlike News: TASK.md doesn't ask for one, and it's undone with `⌘Z`). Blocked is `8`/`⌘8`,
  last in `Mailbox::ALL` (Tab goes through it), the third row of the ⋮ menu (Lucide's `ban`).
  A message's buttons: Block beside Approve for a sender not approved, Unblock when blocked; its
  header says "Blocked" (not "New sender"), and so does the remote content notice; in Blocked's
  list there's no "New sender" badge (a blocked sender's mail elsewhere, archived, still has one:
  a list's summary doesn't know who's blocked). The sample has a blocked sender (Kevin from
  GrowthLoop) with a message in Blocked. Logged: `blocked sender A`, `unblocked sender A`.
- A comment over 100 columns from the countdown's commit (`render_sheet`'s) rewrapped.

### 2026-12-06: Phase 2.9

On the branch `phase-2.9`, a commit for each feature (the inbox's sections and the gray headings
apart).

- "Marking as read" and "Seen" are the last line of a message's sheet, under its text and
  attachments (`render_last_line`), not beside the date. The countdown starts only once that
  line is on the page, all of it, and not under the power-through strip: the line's canvas
  checks its bounds against the content mask as it's drawn (`window.content_mask()`: the
  scrolling column's clip) and defers `EmailView::last_line_shown`, which logs `marking email N
  as read` and starts the timer. Not while the column is laid out hidden (`settling`) or gliding
  (a glide up through a long message would show its end on the way). Once started it goes on if
  the line scrolls away again: it's been read to its end. `Reading` has a `countdown` (`None`
  until the line shows); `seen_here` is gone: every message read says "Seen" there, wherever it
  shows (the local copy is marked read when the countdown ends, the store follows). An unread
  message that isn't the current one has the line empty, so a sheet doesn't change height as
  it becomes the current one; what you sent has none. Writing a reply scrolls the thread past
  the message's end, so the e2e test waits for its countdown to start before `r`.
- The sample's long answer about the roadmap (the newest in the archive) is unread: the e2e
  test sees it isn't marked read while its end is off the page, and is once `G` gets there.
- The folded corner moved to `fold.rs` and is on a message open too (24 px, a list's is 20).
  Read, it unfolds, unread again it folds back down (`Folds`, a global keyed by message id,
  shared by every view, so a change plays once, wherever it's drawn first; first drawn, a corner
  is as it is). The corner turns over on the fold, seen from above: a point of the paper that
  far from the fold is seen as far across it as the integral of the cosine of its angle, the
  tip turned furthest and the paper at the fold up to 0.5 rad behind (`CURL`, most standing
  up), so the edges curve as paper curls; sampled, 8 points an edge. A first try bowed each
  edge through a control point; near standing up it made an S-shaped notch, seen in a contact
  sheet of frames drawn from the same maths (SVG, through `magick`). Past standing up, the
  paper's front (the sheet's color) shows; it darkens as it stands up, and its shadow draws away
  and fades. 520 ms all the way, eased in and out. Logged: `unfolded the corner of email N`,
  `folded the corner of email N`.
- A thread's sheets are 16 apart (`GAP`, was 24).
- In a thread the mouse moving over a sheet makes it the current message (`EmailView::hover`,
  `on_mouse_move`, as in a list), not while a reply has the keyboard; a click still does too.
  gpui sends no mouse move when the page glides under a still mouse, so `j`/`k` aren't undone.
- The inbox's sections are "Unread" (the approved senders', then the new senders', each newest
  first) and "Seen" (newest first); "New senders" is gone, each such message keeps its badge.
  Both sections have a heading. `h`/`l` go between them.
- Section headings are `theme.heading`, a little grayer than the text (light 0.44, dark 0.77):
  a list's and the settings' parts. Menu group labels and the shortcuts' sections were gray
  already (`secondary_text`).

Asked for after the phase, on the same branch:

- No "Seen" label any more, and no last line: "Marking as read" counts down absolutely
  positioned in the sheet's bottom right corner, under the text (`render_countdown`), so the
  sheet doesn't grow a line for it. The countdown starts once that corner is on the page, all of
  it (`EmailView::end_shown`, from its canvas, as before); until the countdown starts it's there
  unseen (opacity 0), to be measured. Read, it's gone, and the folded corner unfolds. Logged
  `countdown of email N at X,Y`, which the e2e test checks is right and below the text.
- `⌃D`/`⌃U` glide half a page (what's not under the power-through strip) down and up, as
  Neovim does with smooth scrolling (`scroll_half_pages`, a `Glide` to `Destination::Offset`;
  at once with Reduce Motion). Pressed again on the way, it goes on from where the glide was
  going, so a few in a row add up. The current message doesn't change. In a reading view only
  (`EmailView && !TextField`): in a field being written, `⌃D` and `⌃U` stay the field's (delete
  forward, delete to the start of the line). Logged `scrolled half a page down|up`; the e2e test
  sees the answer drawn on its way there, half a page, and back.

### 2026-12-06: Unread mail's folded corner; read mail as legible as unread

On `main`.

- The operator picked "Folded corner with a blue lining" from a canvas of ideas for telling
  unread mail from read in a list (a Claude Design canvas, not in the repo: an ink dot in the
  margin, read mail lying flat on the page, a tinted sheet, a bookmark ribbon, the fold, an
  airmail edge, a blue glow, a blend), a little smaller than drawn there (20 px, was 24).
- An unread message's sheet in a list has its top right corner folded down over it
  (`folded_corner`, `FOLD`). A triangle in the page's color cuts the corner away, a pixel past
  the sheet's edges to hide its shadow's hairline there (`Fold::cut`). The corner turned down
  (`Fold::flap`, the cut mirrored in the fold) is lined blue, a gradient in Oklab from
  `fold_lining_light` at the fold to `fold_lining` at the tip, over a shadow of two layers down
  and to the left (`FOLD_SHADOW`, `fold_shadow`). gpui paints them as paths (`paint_path`
  takes a gradient too). It grows with a lifted sheet. What's sent or a draft never has one.
- Read mail isn't dimmer any more: every sheet in a list has its subject bold and its text in
  `theme.text` and `secondary_text` (the operator's call, for reading). `read_text` and
  `read_secondary_text` are gone, and the dark theme's note on them.
- The sample's identity: TASK.md's Phase 2.8 bullet asks for `Me <me@example.com>` now, which is
  what the sample has, so Phase 2.8 is done. The operator redacted their name and address
  from TASK.md and from `main`'s history (rewritten and force-pushed; the last ten commits got
  new hashes) and deleted the phase branches, all merged into `main`, here and on GitHub.

### 2026-12-06: Phase 2.8

On the branch `phase-2.8`, a commit for each feature but the sample identity (pending, above).

- No line joining a thread's sheets, nor a dot at each date: the sheets are `GAP` (24) apart,
  and the first is under the subject. When a message came is in its sheet's top right corner,
  on the sender's line (`render_date`, `CORNER_SIZE`), scaled with the sheet; "Marking as read"
  and "Seen" go before it, so the date stays in the corner. A message being written has what
  it is ("Reply", "New message") in the same corner, at the end of its To row, so a new
  message's page starts with its sheet (`DATELINE_HEIGHT`, `DATELINE_GAP`, `dot_row` and
  `thread_line` are gone). `offset_to_show` counts the gap above a sheet where it counted the
  line. The e2e test checks the date is above the message's text and far right of it
  (`in_top_right`).
- No To line under the sender (`recipients_line` is gone): who else it went to isn't shown.
- A name and its address on one line: `Name · address`, the dot faint (`ui::name_dot`, the
  placeholder color), no angle brackets anywhere. `Address::display` is that form;
  `Address::header` is `Name <address>`, for what's stored and sent and the "wrote:" line of a
  quote (`format.rs`: it's the message's text, which other mail programs read). The To and Cc
  fields show the one and save the other (`ComposeView::draft`), and `parse_list` reads both
  (what's after a name's last dot, if it's an address with no space in it). A list's row
  shows an incoming message's address bare, a sent one's `To Name · address and 2 more`, up to
  380 wide (`WHO_WIDTH`, was 300: both the name and the address were cut short), the address
  cut short before the name (up to 170).
- E-mail addresses are always in a monospaced font: `theme::MONO`, the system's SF Mono by its
  CoreText name `.AppleSystemUIFontMonospaced` (font-kit loads it with all its weights; the
  `SF Mono` family name is only there with Apple's fonts installed by hand). `TextField`
  finds them in its text (`addresses`: `address::find`, a message's text, its address and
  Reply-To lines, a message being written) or treats what's typed where an address goes as one
  (`address_list`: `address::list_spans`, the To and Cc fields, settings), so the font doesn't
  change once an address is whole; the dots before them are faint there too.
  `ui::text_with_addresses` does it for a label (toasts, the News question, a signature, the
  settings' error). Markdown code uses `MONO` too (it was Menlo).
- Dark mode is "Warm graphite" from `references/dark.html`. Its read preview went from 0.615 to
  0.635: a list's messages are on sheets since that page was made, and on the sheet 0.615 was
  4.31:1; 0.635 is 4.66:1. The power-through strip kept its colors (it wasn't in that page).

### 2026-12-06: Phase 2.7

On the branch `phase-2.7`, a commit for each feature (AGENTS.md says so now for every phase).
The e2e test passes in the VM (240 checks), and its screenshots look right in light and dark.

- The subject is a heading in the middle of the page above the sheets (`EmailView::subject`), a
  thread's the first message's, and the sheets don't repeat it. It stays selectable: a read-only
  `TextField` learned to center its rows (`TextField::centered`): `HardLine::shifts` holds how
  far right each wrapped row starts (from the glyph positions at the wrap boundaries, as gpui
  centers a row when it paints it with `TextAlign::Center`), and the positions, hit-testing and
  selection rectangles add it. A contract opened in its thread shows "Proposal: website
  redesign" above it: its own subject isn't shown anywhere now.
- No circle with the sender's initial; the sender on one line: the name (17, semibold), the
  whole address beside it in grey (15, still the selectable field `c` and ⌘C copy), then the
  badges.
- The thread's line runs down the middle of the column, from the bottom of one sheet to the top
  of the next, through a dot at each date, the date on the dot's right. The dot is nearer the
  sheet it's for: 18 of line above its row, 8 below (`LINE_ABOVE`, `LINE_BELOW`). The reply
  being written joins it the same way. `LINE_X` and the date lined up with the sheet's text are
  gone.
- A message on its own has the dot at its date and the short line from it down to the sheet,
  as the first message of a thread does.
- j, k, g and G glide a message to a little above the middle of the page (its date and sheet,
  without the line above: 40% of the room left above it, 60% below, `ROOM_ABOVE`; the
  operator found the exact middle too low), or to its top if it's taller than the page
  (`offset_to_show`, unit tested); the first
  message still goes to the top of everything, and the last can't go further than the column's
  end. Powering through, the middle is above the yellow strip. The current message's own growth
  as it lifts counts (`Growth::own`). Opened further down a thread, the message is in the
  middle too: the first frame is laid out hidden (`settling`, at most `SETTLE_FRAMES`), and the
  next shows it in place; the flight back after an undo waits for that
  (`visible_sheet_bounds` is `None` meanwhile).
  - The sample has a thread of long messages, the newest in the archive: Sarah's "Roadmap for
    2027" (about 3,200 characters), a short question about it (sent) and her answer (about
    2,800). `THREADED` looks up the message that came in among those that came in, and what it
    follows among all of them, since the question and the answer share a subject. The e2e test
    opens it from the archive: k to the question checks it's drawn below a quarter of the window,
    k to the roadmap and j j back to the answer that they're at the top.
- `n` writes a new message (⌘N as before); `⇧N` moves the sender to News, after a question over
  the page (`confirm.rs`: a sheet with "Move NAME to News?", what it means, and its two answers
  led by their keys). Return says yes; Escape, a click beside the sheet or the keyboard going
  elsewhere (`on_blur`) say no. Taking a sender out of News doesn't ask (`mail::moving_to_news`
  decides). While it's open it has the keyboard in the `Modal` context: the plain and ⌘ mail
  keys and the tab keys are bound with `!Modal`, and `Root::number_row` leaves the keys alone.
  The main window and a message's own window both ask. Logs `asked about moving sender A to
  news` and `cancelled moving sender A to news`; the e2e test presses ⇧N on Forge's message,
  checks `a` does nothing under the question, Escape, then ⇧N and Return, and ⌘Z; and `n` starts
  the message it discards.

### 2026-12-06: Phase 2.6

On the branch `phase-2.6`, a commit for each feature.

- Threads: j, k, g and G glide the page to the message (or the end, G on the last) instead
  of jumping (`glide::Glide`). It's the distance still to go that eases out (`flight::ease_out`),
  not a fixed end: the end moves as the current message grows and the one before shrinks, and
  the glide follows it. The time grows with the distance, 200 ms plus 0.1 ms a pixel, at most
  400 ms (longer than the lift's 180 ms, so the sizes settle first).
  - `keep_in_place` works out each frame how much the sheets above the current message grow,
    and all of them: gliding, the end is the item's top from the column drawn last
    (`ScrollHandle::bounds_for_item`, which is from before scrolling) less how much the sheets
    above it grow this frame, within the end of the column (`max_offset` plus all of the
    growth); otherwise the column scrolls by the growth above, as before.
  - Scrolling by hand (`on_scroll`), Space, a click on a sheet or the reply having the keyboard
    stop it where it is. With Reduce Motion, or before the column's been drawn, it jumps
    (`jump_to`, the old `scroll_to`). Another j on the way starts from where it got to.
  - The e2e test presses j from the top of the power-through thread and checks the reply was
    drawn at least twice more than 40 px below where it ended up (`glided`).
- Threads: the messages but the current one are 0.98 of its size (`SMALLER`, was 0.96).
- The mouse moving over a list's message still selects it and lifts it: Phase 2.6's first
  draft took it out, and the operator took that item back after seeing it gone.

### 2026-12-06: Phase 2.5

On the branch `phase-2.5`, a commit for each feature.

- A thread's current message is lifted instead of having a blue dot: as big as a message on its
  own (and with its shadow), the others `SMALLER` (0.96), all of each, text included, about
  the middle of the column, with a list's lower shadow (`theme::thread_shadow`). It rises as
  the one before settles back, as in a list: the animation is `lift::Lifts`, shared with the
  list now. No message is lifted while the reply has the keyboard. The dots are all grey, and
  each date starts where the text on its sheet does.
  - The sizes change the layout (gpui has no scale transform for an element), so the messages
    below move. `EmailView::keep_in_place` scrolls the column by as much as the sheets above
    the current message (or the reply with the keyboard) grow or shrink in a frame, from how
    tall each was drawn last and how big (`Message::drawn_scale`): a click on a message under
    a longer one keeps it under the mouse. j and k scroll it to the top as before (gpui's
    `scroll_to_top_of_item` applies after layout, so it wins in the first frame).
  - 0.96 keeps the line (`LINE_X` 22) behind the smaller sheets: their edge is 17.6 in at the
    widest column.
- ⌘S while writing, as in Self's editor: the closest misspelled word behind the cursor,
  selected, its suggestions open under it; again, the one before, back through the fields (the
  text, then the subject; the addresses aren't spellchecked) and round to the last. Tab and ⇧Tab
  in its menu go to the next and the one before; 1–9, L and I (the text field's, from Self
  already) go on the way the last key went, and with none left the cursor goes back to where
  it was. The walk is `spelling_walk::SpellingWalk`, over the compose view's fields in their
  order (Self's `editor.rs` had it over its title and body; `neighbor`, `shift_offset` and
  their tests came along); `TextField::spelling_menu_word` came from Self too. ⌘S is free
  while writing: Spam's ⌘S is bound in `Mail && !Compose`. Logs `next misspelling: WORD` and
  `next misspelling: none`; the e2e test goes back from the text to "chatee" in the subject,
  ignores it, and ⌘S then finds none. The shortcuts panel lists it.
- Sent from its page, a new message (or a forward, or a draft) goes on to the Sent tab, where
  it's first and selected (`Root::sent_from_page`), instead of back to the page before. While
  powering through, it goes back to the message all the same, to go on. A reply sent stays in
  its thread, and becomes its current message (`ComposeEvent::Sent { id }`). The e2e test
  sends the Silvester draft from Drafts and checks Sent selects it.
- The mouse moving over a list's message selects it, and it lifts, as with j and k (the list
  doesn't scroll for it). Only a move does it (`on_mouse_move`): the list scrolling under a
  mouse at rest, or j and k, leave the selection where the keys put it. Without the keyboard
  (the search field has it, over its results), the sheet under the mouse lifts all the same.
- Powering through, a strip of yellow glass along the bottom of the window says so, "Powering
  through · 3 of 5" (the bar above the message is gone, and the message starts where any
  other does). Glass without a blur behind it (gpui has none for an element): a translucent
  yellow, lighter at its top (`theme::power_strip`), a bright top edge over a fine darker line,
  and a soft shadow up onto the page; what's under it shows through as it scrolls (it lets
  scrolling through, not clicks). Only over a message (not the page between approved and new
  senders, nor writing). The toast rises above it.
- The window opens bigger the first time (and in `script/preview`, on a new database): 1280 ×
  1050 (was 1100 × 820; the height is the operator's, read from the preview's `window`
  setting after resizing it), room for the widest column with the buttons' labels beside it.
  `Bounds::centered` keeps it within the display's visible area.
- The content is wider everywhere: the column lists and messages share is 880 at its widest
  (was 760), and the buttons beside it drop their labels before it gets narrower than 760
  (was 680). The settings are in the same column (they were 680 wide). A message's own window
  is 1000 × 820 (was 860 × 780), a sheet of 852 beside the buttons' keys; the compose window
  as wide as the column.
- Smaller gaps: 8 between a list's sheets (was 14), and 12 between a thread's sheet and the
  next message's date (was 26).
- Search: with something in the field, an × in its right corner empties it
  (`TextField::clear`, an edit, so ⌘Z in the field brings it back), and the list with it; the
  keyboard goes to the field, and a message open from the results goes back to them. Logs
  `cleared the search`, and `clear search button at X,Y` for the e2e test, which clicks it and
  searches again.
- Powering through: dealing with the last message (or `l` past it) goes back to the inbox
  list, with the action's toast (⌘Z brings the message back to its row). The page between the
  approved senders' and the new senders' new mail stays, only when there is new mail from new
  senders; the "All caught up" page is gone. Logs `power through: done`, then `showed list`.
- Writing happens in the main window, not a window of its own. A new message (⌘N, from any
  window), a forward or a draft is a page of its own (`Page::Compose`): "New message" above a
  sheet like a message's, To, Cc, Subject, the text and the signature on it, and beside it its
  buttons led by their keys (Send ⌘↩, the language ⌘L, Close Esc, Discard ⇧⌘⌫:
  `compose::side_buttons`). Sent, closed or discarded, the page before comes back (a message
  open, the power through included). A reply (or a draft of one, from Drafts) is at the bottom
  of the thread it answers (`EmailView::reply`), joined by the thread's line to a dot with
  "Reply" beside it, scrolled to and with the keyboard in it; while it has the keyboard, its dot
  is the lit one and the buttons beside the thread are its own. The same in a message's own
  window; a forward from there goes to the main window (`root::write_in_main_window`, through
  the `MainWindow` global).
- Sending folds the sheet into an envelope that flies to the Sent tab, from where it was
  written (`MailEvent::Sent` carries `flight::Origin`, the window and the sheet's bounds); sent
  from a message's own window, the main window's Sent tab only gulps (`Direction::Arrive`, as
  before). `flight::send_frame` is gone.
- The keyboard: writing switches it to the message's language, as before, and now back to the
  one there was when writing ends (sent, closed, discarded, or the view gone:
  `input_source::current`, `restore`), since it's the main window's keyboard: the shortcuts
  would have been on Slovak's QWERTZ after a Slovak reply.
- A `ComposeView` saves its draft however it goes (`cx.on_release`): another tab, the search,
  another thread. A reply or a forward isn't kept as a draft until something's written in it
  (`touched`): `r` then Escape leaves nothing behind.
- While writing, the mail keys don't act on the message open: the ⌘ versions are bound in
  `Mail && !Compose` (⌘S was spam, ⌘D delete, ⌘Z undo of the last action), the plain letters
  in `Mail && !TextField && !Compose`. Escape in the `Compose` context closes it (a field's own
  Escape first closes its spelling menu).
- Logs: `opened compose (KIND)` (was `opened compose window (KIND)`), `showed compose`,
  `closed compose`, `replying at the bottom of the thread of email N`; the e2e test checks the
  reply in the thread, its flight to Sent, the keyboard back to U.S., the new message's page,
  and a reply started and closed in a news message's own window (no draft kept).
- Decisions:
  - The compose buttons beside the sheet, led by their keys, as a message's are: the app's
    one place for what can be done, rather than a bar on the sheet. In a thread they're the
    reply's only while it has the keyboard (what the keys act on).
  - A forward is a new message (its own page), not a reply in the thread.
  - The language menu is gone: with two languages, its button switches (⌘L as before).
- A side button's key of three symbols (⇧⌘⌫) is in smaller type, to fit the column of keys.
  The shortcuts panel says Escape closes too.
- Tests: 83 unit tests (`root::answered`: a reply, and a draft of one, under what it answers;
  anything else on a page); e2e 202 passed in the VM.
- The rest of Phase 2.5 (the second round): 87 unit tests (`lift`: a sheet rising as the other
  settles; `spelling_walk`: neighbors through the fields, the cursor shifting with a fixed
  word); e2e 217 passed in the VM. One run before that hung in a window drag that never ended
  (the drag step's mouse-up lost, it looks like): AppKit logged "Window move completed without
  beginning" and the app took no more input, ⌘Q included. The next two runs passed it. If it
  comes back, sample the app in the VM (`sample Waterway 2`) while it's stuck.

### 2026-12-06: The toolbar owns its drag

- Every window has `app_owns_titlebar_drag: true` (main, compose, a message's own): the toolbar
  moves the window itself (`ui::TitleBar`, `start_window_move`), so AppKit no longer drags it
  from the title bar's strip or holds clicks there back to tell a double-click (gpui's docs:
  first seen on macOS 27). The ⋮ button sits in that strip: a click on it now and then showed
  its hover and opened nothing, in the VM, here and in Self, and once the window ended up
  moving with the mouse and every check after it failed.
- `TitleBar` starts a move only while the left button is held (`pressed_button`), and forgets
  the press on a mouse-up off the toolbar too (`on_mouse_up_out`). Before, a press whose
  mouse-up it never saw stayed set, and the next move over the toolbar started a move with the
  button up. With AppKit out of the strip that did nothing visible, but it's what the code means.
- e2e: dragging the toolbar moves the window (only our code does it now), and a press dragged
  off the toolbar and let go on the page leaves ⋮ working and the window where it is. Without
  `app_owns_titlebar_drag` that step failed: AppKit dragged the window from its strip, the ⋮
  click landed on the desktop and Finder took the keyboard. 186 passed.

### 2026-12-06: Lists on sheets of paper, the selected one lifted; square sheets

- Each message in a list is on a sheet (`theme.sheet`) as wide as the column, as a message
  open is, with square corners: 28 × 16 px inside, 14 px between sheets
  (`SHEET_PADDING_X`/`_Y`, `SHEET_GAP`). No date on it (`format::list_time` is gone). Every
  sheet has the preview's line, so they're all one height (`SHEET_HEIGHT`). The headings are
  indented to start where the text on the sheets does.
- No dot. The selected message's sheet is lifted while the list has the keyboard: 3 % bigger,
  all of it (text, badges, the thread stack, in proportion), about its middle, with a bigger
  shadow (`theme::card_shadow`, between `CARD_SHADOW` and `LIFTED_CARD_SHADOW`). Its row keeps
  the flat sheet's height and the sheet is absolute in it, so nothing around it moves. It rises
  over 180 ms (ease out) and the one before settles back from as high as it got (`Lift`,
  `MailList::update_lift`, checked in `render`, so focus changes animate too). Reduce Motion:
  at once.
- A lifted sheet is drawn after the rest of the window (`ui::on_top`, like gpui's `deferred`
  but keeping the list's clip), so its shadow lies over the next sheet. The toast and the
  flying envelope are now `deferred` with priority 1 to stay above it, as menus are.
- The archive's fold starts from the sheet, as big as it's drawn (`row_bounds`).
- e2e: 182 passed; the inbox, the archive, search, dark mode, the ⋮ menu and the toast over a
  lifted sheet looked at.
- The VM: with 4 GiB, 3 runs of 5 lost input (a dropped Tab; the app drawing but getting no
  keys or clicks, ⌘Q included; keys going nowhere from the start), each in a different place.
  Mid-run it had 28 % memory free, 65 MB of swap used and 13.5k pageouts, ffmpeg's recording
  taking 630 MB. With 6 GiB (`limactl edit --memory 6`, and `script/vm/waterway-macos.yaml`),
  5 runs of 5 passed, 58–68 % free and no swap, the first one right after boot at a load of
  23: memory, not CPU. AGENTS.md and the README say 6 GiB now.
- `script/vm/e2e` hides the VM's window on the Mac as it starts the VM (`NSRunningApplication`
  `hide` on limactl's app from `ha.pid`, in JXA, every 0.2 s until the VM's desktop is up), so
  it doesn't come up over the user's work; `WATERWAY_VM_WINDOW=show` keeps it. Hidden, the VM
  still draws its screen: 182 passed, screenshots and the recording as usual.
- Decisions:
  - Sheets as wide as the column, with the headings indented, not sheets bleeding past the
    column: a message's sheet open is the same width, and its date above it lines up with the
    text in the same way.
  - A message open is on a square sheet too, for consistency (the operator's call), and the
    envelope's fold starts from square corners (`flight::frame`).

### 2026-12-05: Subjects in line with the headings

- A list's subjects and previews start at the column's left edge, under the headings ("New
  senders", the dates); the selected message's dot hangs in the margin left of the column
  (absolute, in the row's bleed, now 24 px a side: `CARD_BLEED`, `DOT_GAP`). The row still
  takes the dot's hover, and the archive's fold starts from the same card, a little wider.
- e2e: 182 passed; the inbox, the archive's dates and a flight looked at.

### 2026-12-05: Waterway

- The app is Waterway (TASK.md's last to-do): `Waterway.app` (`sk.klevo.waterway`), the
  `waterway` crate and binary, the menu and the window's title, `WATERWAY_DEBUG` and
  `WATERWAY_OPEN_IN_BACKGROUND`, and `~/Library/Application Support/Waterway/` (still
  `mail.sqlite` in it, as Self keeps `journal.sqlite`). Nothing to move on this Mac: there was
  no `Application Support/Mail` yet.
- The project is `~/projects/waterway`, the repo `klevo/waterway` (GitHub redirects the old
  name), and the VM `waterway-macos` (`limactl rename`; the tree in it is `~/waterway`,
  `WATERWAY_VM` picks another).
- `Mail` stays where it means mail, not the app: the `Mail` entity and its events, the `Mail`
  key context the mail actions are bound in, `mail.rs`.
- The sample notifications are about `[waterway]` now (the e2e test checks one by subject).
- The new logo (`references/logo.png`, a wave around the envelope) made into the app icon,
  `assets/app-icon/Waterway-1024.png` and `AppIcon.icns`, by `script/make-icon`. The corners
  show no white.
- e2e in `waterway-macos`: 182 passed.

### 2026-12-05: rustfmt

- The code had never been through rustfmt (126 places differed). `rustfmt.toml` (the 2024
  edition and style, so a plain `rustfmt` from an editor parses let chains as `cargo fmt`
  does; defaults otherwise, 100 columns) and one `cargo fmt` over everything, the files from
  Self too. `SCHEMA` and `MIGRATIONS` are byte for byte the same. AGENTS.md: `cargo fmt` and
  `cargo clippy --all-targets` before each commit.
- Self (`~/projects/self`) has no rustfmt setup either (33 places differ there); not changed.

### 2026-12-05: Code review, and what came of it

A review of the whole project (architecture, idiomatic Rust, modularity, readiness for Phases
3–5) by a Fable 5.2 agent: 19 findings. Done now:

- Atomic changes: `Store::set_email_state` (the change and its `pending_changes` row) and
  `mail::apply` (a whole action, the sender and the messages of `n` included) each run in one
  transaction. `in_transaction` starts the outermost one with `BEGIN IMMEDIATE` (a deferred
  one would fail with `SQLITE_BUSY_SNAPSHOT` if the sync's connection wrote between its read
  and its write) and keeps savepoints inside (`Store::depth`).
- `store::Change` (`Mailbox`, `Seen`, `Send`) instead of strings built at each call. Deleting
  an emptied draft deletes its pending changes too.
- `Store::sender` no longer counts the sender's mail (a scan of every message on each call,
  for a field nobody read: `Sender::email_count` is gone).
- A name with a comma is quoted (`"Acme, Inc." <billing@acme.com>`), with `\"` and `\\`
  escaped: Reply to such a sender used to split the name into a bad address.
- Saving a draft that's no longer in Drafts (moved to the Trash from the main window while
  it's written) fails, and the compose window says so, instead of saving nothing quietly.
  `ComposeView::save` returns a `Result`: Send stops on a failed save; discarding a draft
  that's in the Trash already doesn't put it back.
- `y` and `n` on your own mail (sent, a draft, in the Trash too) do nothing; they showed "no
  such sender". `sender_of` uses `Email::is_outgoing` too.
- A message's own window reads its thread again after a reply is sent (it only listened to
  `Changed`).
- `MailEvent::DraftChanged`: a draft saved as it's written (every pause in the typing) reads
  only the drafts' list and the counts again, not the list, the thread and every window.
- `n` takes the moved messages' states from `Store::set_sender_news` (it read the whole inbox
  to find them).
- `power.rs`: the power through queue (`PowerQueue::start`, `advance`, `skip`, `go_to`), out of
  `Root`, with unit tests. `root/more_menu.rs`: the ⋮ menu, its rows and its keys.
  `layout.rs`: the column and the buttons beside it (and `log_position`), which the list used
  to borrow from `email_view.rs`.
- `keys::on_mail_actions` registers the six mail actions for the main window and a message's
  window; `ui::TitleBar` is the toolbar's drag-to-move and double-click-to-zoom for all three
  windows (only the main window stopped a drag on a mouse-down elsewhere);
  `mail::copy_sender_address` is shared.
- `Done::moved()` from `to` (the field repeated it); `Revert::Email { id, state }`.
- `Store::signature`, `setting` and `identity` return `Result`: a failed read no longer sends
  a message unsigned, or re-runs the first launch. Preferences with a default read an error
  as unset (`.ok().flatten()`).
- A database from a newer Mail isn't opened.
- Clippy: `SentSample` for the sample's sent mail. JMAP is Phase 5 in the docs and comments, as
  in TASK.md (but not in `SCHEMA`'s comments, which aren't edited).
- Left for their phases (Pending, above): HTML beside the text and a fail-closed remote
  content check (Phase 3); the sync's connection, ingest model, collapsing pending changes,
  downloading off the UI thread, capped reloads (Phase 5).
- Not done: `EmailWindow` still only logs a failed action (it has no toast).
- Tests: 82 unit tests (`power.rs`'s, transactions, drafts gone, quoted names, your own mail,
  a newer database); the e2e test (182 checks) passes in the `mail-macos` VM (the first run
  lost a Tab in the new-message step, as the keyboard switched to Slovak; the rerun passed).

### 2026-12-05: Phase 2.4

- Marked read after 3 seconds (`email_view::MARK_READ_AFTER`): opening a message no longer
  marks it. The current message of an `EmailView`, if unread, starts a timer (`Reading`); when
  it's done, `Mail::mark_seen`. Another message becoming the current one, or the view going
  (another message, the list, a tab), drops the timer, and it stays unread. Beside its date a
  green ring (`progress_ring`, a `PathBuilder` arc) fills up, "Marking as read", then a check
  and "Seen" (for the messages marked in that view). `theme.success`. Logs `marking email N as
  read` and `email N seen after 3 s`. The same in a message's own window.
- Threads in full: every message of a thread on its own sheet (`Message`: the email, its
  sender, its selectable text fields), no folding. The current one (`EmailView::current`) has
  the blue dot; the buttons and the keys act on it. `j`/`k` go from one to the next, `g`/`G` to
  the first and the last (`G` on the last: its end), each scrolled to the top of the page
  (`scroll_to_top_of_item`: each message is a direct child of the scrolling column). A mouse
  down anywhere on a sheet (capture phase, so on its text too) makes it the current one. Opening
  a message further down its thread starts with it at the top. The line moved left, to 22 px
  from the sheets' edge (it doesn't line up with the avatars), and the dates start where the
  sheets' text does.
- `h`/`l` while reading: the previous and next thread. Powering through, the previous and next
  message of the queue that isn't in the thread open (forward: still new; with none left, the
  page at the end). Otherwise the list's neighbor past the messages of the thread open.
- The power through bar has no keys (they're on the buttons beside the sheet), and stays above
  the column, so it shows however far down a thread the message is.
- Powering through, `m` is `MailAction::MarkRead`: it marks read and goes on, and if the message
  is read already (open for 3 s) it just goes on. Its button says "Mark read" throughout.
- Lists: `g`/`G` (`SelectFirst`, `SelectLast`); in a paged mailbox `G` loads the rest
  (`MailList::load_rest`). The thread count is on a little stack of two cards (`thread_stack`).
- Tabs: `Tab`/`⇧Tab` (`NextTab`, `PreviousTab`) go through `Mailbox::ALL` (the tabs, then
  Drafts and Trash) and around. Only the inbox has a count (News and Spam don't). The open
  tab's pill is `theme.tab_pill` on `theme.tab_pill_text`: as before in light mode, dark
  (oklch 0.215 0.030 252, nearly the page) in dark mode.
- The ⋮ menu by keyboard: `0` or `⌘0` (`ToggleMoreMenu`; `0` by position on Slovak, `é`)
  opens it with its first row picked. Its rows are `MoreItem::GROUPS` (Drafts and Trash, the
  appearance, the settings and the shortcuts); while it's open, it has the keyboard (the
  `MoreMenu` context on the ⋮ button's box): `j`/`k`/↓/↑, `g`/`G`, `h`/`l` from group to group,
  Return or Space picks, Escape closes and gives the keyboard back to the page. The mouse over a
  row picks it too (`ui::menu_row`, lit with `selected_row`: `hover` is the menu's own color in
  dark mode). Logs `opened the more menu`, `more menu: ROW`, `closed the menu`, and `appearance:
  MODE` when the appearance changes.
- `references/dark.html`: variations of the dark palette, easier on the eyes, with contrast
  ratios and the Rust to paste (`Theme::dark`). Light mode stays.
- Decisions:
  - The 3 seconds count while powering through too, and while the window is behind another
    (writing a reply to it, say): replying to it is reading it.
  - `j`/`k` stay in the thread (at its ends they do nothing); `h`/`l` are for going on, so they
    skip what's in the thread open.
  - "Seen" stays beside the messages marked read in that view, until it's left.
- Tests: 75 unit tests; the e2e test (182 checks) passes in the `mail-macos` VM, with new
  checks for the 3 seconds (unread before, read after; left sooner, still unread), j/k/g/G in a
  thread, h/l powering through, a click on another message of a thread, g/G in the inbox and
  the archive (G loading the rest), Tab and ⇧Tab, the ⋮ menu by keyboard (and its `0` on the
  Slovak keyboard), and dark mode screenshots.

### 2026-12-05: Phase 2.3

- Power through is a button beside the inbox, on its right, where a message's buttons are
  (`email_view::beside_column`), led by `P`, while anything in the inbox is unread. Logs
  `power through button at X,Y` for the e2e test. Lists now share the message's column and
  layout (`email_view::Layout::for_window`): the column is as wide as the sheet, with room for
  the buttons on its right; the side buttons are a little wider (164) so "Power through" fits.
- Powering through goes through the approved senders' unread mail first, oldest first
  (`Store::unseen_in_inbox(true)`), then a page (`Page::PowerDone`): "Done with your approved
  senders", how many new messages are from new senders, Return to go on with them
  (`ContinuePowerThrough`, bound in `PowerDone`), Escape back to the inbox. With none, or after
  the new senders', "All caught up" (it replaces the toast). With nothing from approved senders,
  it starts on the new senders'. Their bar says "Powering through new senders" and hints Y
  to approve. ⌘Z on the page brings the last message back. Logs `power through: done with
  approved senders, N from new senders` and `power through: done`.
- The inbox: no heading over the approved senders' mail (the list has `PAGE_TOP` of padding
  instead); "New senders" is a heading with nothing else. Headings (`Row::Heading`, which
  replaces the header and the divider) are 26 px bold, bigger than the subjects, with no line.
  Spam and Trash lost their header and explanation.
- Every mailbox but the inbox is under headings by date: Sent, News, Spam, and Drafts and Trash
  too. Search results under "N messages".
- List rows: subject 17 → 19, preview 16 → 17, sender 14 → 15, date 13 → 14.
- Threads (migration 3: an index on `thread_id`, and threads for the replies a database has):
  a reply joins the thread of what it answers when its draft is first saved
  (`Store::join_thread`; `local:<id of the first>` until the server's ids come in Phase 5).
  `Store::thread` is everything in it but drafts and the trash, oldest first. A message in a
  thread shows with the others, each on a sheet, the others folded to their sender and the
  start of their text (a click opens one: `showed email N in its thread`, and marks it read).
  A line under the senders' initials joins them, from the first date to the last, behind the
  sheets; each date has a dot on it, the open message's in the accent color. Before the open
  message, more than three fold into "N earlier messages" but the last two. A list row shows
  how many messages its thread has. The sample mail has two threads: Maria's proposal, the
  reply to it and the contract (in the inbox); Jana's photos and the reply.
- Decisions:
  - Lists stay one row per message (not per thread), and actions act on the open message, not
    the thread: JMAP and the mailboxes are per message. The thread is for reading.
  - A thread doesn't show drafts or what's in the trash (but for the message opened).
  - Powering through still goes through unread mail only, from new senders too.
  - Date headings in Drafts and Trash too, for one kind of list everywhere.
  - The page at the end shows after the new senders' too ("All caught up"), instead of the
    toast.
- Tests: 74 unit tests; the e2e test (138 checks) passes in the `mail-macos` VM, with new checks
  for the button, the order (approved senders' first), the page between them and its Return,
  the reply joining the thread, and opening another message of a thread with a click.

### 2026-12-05: Phase 2.2

- h/l in a list: the first message of the previous or next section (`SelectPreviousSection`,
  `SelectNextSection` in `MailList`). Sections are the inbox's (approved senders, new
  senders) and the archive's dates, split by headers and date headings (`section_starts`);
  `l` loads pages until the next date shows (a month can run past a page). In the first
  section, `h` goes to its first message. Lists with one section: nothing to jump to.
- Tabs: no hover. Picking another tab slides the pill over (`tab_pill.rs`, 360 ms): the
  leading edge goes first and the trailing one follows, so it stretches and gathers itself up.
  It's drawn under the row of tabs from where they were in the last frame (relative to the
  row, which stays put as Drafts or Trash is added at its end), and each tab's text and count
  darken as much as the pill is under them. When it's not sliding, the open tab draws its own
  pill, as before (so the gulp still scales it). Reduce Motion: no slide.
- Lists: no background for the selected message, or under the mouse. A dot beside it marks
  it (accent), and a faint one the row under the mouse (`group_hover`). Unread is bold, read
  is dimmer: `theme.read_text`, `theme.read_secondary_text` for the subject, then the
  sender, preview and date. Sent and Drafts aren't dimmed (nothing there is unread).
  Subject 16 → 17, preview 15 → 16 on one line.
- A message: no Copy button by the address (`c` still copies it), and no "N messages since"
  line. When it came is above the sheet, "3 hours ago" (`format::time_ago`, brought up to
  date every 30 s); a click shows the full date instead, in every message and window, saved
  as the `full_dates` setting (`FullDates` global). The mouse over it shows the other form.
  Logs `showed dates in full` / `showed dates as time ago`, and `date of email N at X,Y`.
- The buttons beside the sheet have no icons: each leads with its key in a keycap, in a
  column of their own; in a narrow window, only the keys (with tooltips). They start level
  with the sheet's top. Icons no longer used are gone.
- Decisions:
  - The dot is the selection only: unread shows as bold and full color, read as dimmer. (It
    was the unread marker; the brief has it mark the current message instead.)
  - "Top nav" is the tabs: the toolbar's icon buttons (search, compose, ⋮) keep their hover.
  - h/l only in lists; while reading, j/k go on as before.
  - The date's form is a preference, kept across messages and launches, not per message.
- Tests: 71 unit tests; the e2e test (121 checks) passes in the `mail-macos` VM, with new
  checks for h/l in the inbox and the archive and the date's click, and a screenshot of the
  pill sliding.

### 2026-12-05: Phase 2.1, after the operator's look

- Albert Sans (OFL, Google Fonts): its four static weights (400–700) bundled in the binary and
  registered at launch (`fonts.rs`), `theme::SANS`. The body is 18/28.
- The frame: the "Lagoon to sea" gradient from `references/frame.html` (OKLCH, top to bottom,
  interpolated in Oklab) on the window behind the pages, in the main window, a message's own
  window and the compose window; the toolbars are transparent on it.
- More room between the frame and each page's content (`ui::PAGE_TOP`, 40 px): the list's
  first header, the message's sheet, the settings and the compose window.
- Spam is a tab again (`5`, with its unread count). Drafts moved into the ⋮ menu (`6`, with
  its count), above the Trash (`7`).
- The inbox keeps what's read: everything in it is listed, from approved senders first, then
  new senders, until it's archived (or moved). No Seen section. "Inbox zero" (with the latest
  news) only when it's empty. Powering through still goes through the unread mail.
- "Mark unread" is "Unread".
- Undo flies too, backwards (`flight::Direction::Back`): the tab gives a gulp as it spits
  the envelope out, the envelope flies back and unfolds into the message's row or sheet,
  which stays hidden until it lands (`flight::Landing`, shared with the list and the open
  message). Where it lands is found once the message is laid out again (`Root::returning`,
  in the middle of the page after 250 ms). Logs `flew email N back from MAILBOX`.
- Spam: the letter turns red as it folds, and so does the envelope (and back, undoing it).
- Sending: the compose window's page folds into an envelope that flies up out of the window
  past the Send button (`flight::send_frame`), and the window closes as it goes (0.82 s);
  the main window's Sent tab swallows it on the same clock (`flight::Direction::Arrive`:
  the gulp without an envelope). The drawing is shared (`flight::render`). Sending or
  discarding twice in that time does nothing.
- Selectable text: a message's subject, sender's address, Reply-To, recipients and body are
  read-only text fields (`TextField::read_only`): drag, double-click for a word, triple-click
  for a paragraph, ⇧-click to extend; `⌘C` copies the selection, or the sender's address with
  nothing selected. Its key context is `SelectableText`, so the shortcuts keep working. The
  body is one field, quotes and the signature muted, quoted lines indented past a bar, blank
  lines half a line (as before). Logs `text of email N at X,Y` for the e2e test.
- Bug: the digits stopped showing the tabs. It didn't happen in the VM on the U.S. layout
  (powering through and approving the last new sender with `y`, four ways, twice). Two causes
  are fixed: on the Slovak layout the number row types + ľ š č…, which the digit bindings
  never match (the compose window switches the keyboard to Slovak for a Slovak message, so
  it can stay that way), now read by position (`keys::number_row_digit`, `Root::number_row`);
  and when the focused element leaves the tree no binding matches at all, so the main window
  gives the keyboard back to its page (`on_focus_lost`, logs `main window lost focus`).
- Decisions:
  - `c` copies the sender's address even with text selected; `⌘C` copies the selection.
  - `⌘A` still archives in a message's text (it isn't a text field you edit).
- Tests: 67 unit tests; the e2e test (112 checks) passes in the `mail-macos` VM, with new checks
  for double-clicking a word and copying it, ⌘C with nothing selected, the flight back on
  undo, and the tabs from the number row on the Slovak keyboard.

### 2026-12-05: Phase 2.1

- The envelope (`flight.rs`): an action that moves a message out of sight (archive, spam,
  trash, news, and back) folds its row or sheet in half, then into an envelope, which flies on
  an arc to the tab (or the ⋮ button for Spam and Trash), fading as it goes in; the tab
  grows by a quarter and shrinks back past its size, "as if it just ate something". One
  clock (1.16 s), pure functions for where things are, the main window drawing them each
  frame. The tab scales inside a box fixed to its normal size, so its neighbours don't
  move. Skipped with Reduce Motion. Logs `flew email N to MAILBOX`.
- Trash (migration 2: the `trash` mailbox and `emails.trashed_from`): `d`/`⌘D`/`⌫`/`⌘⌫`
  deletes; in the Trash the same key puts the message back where it was. Discarding a draft
  (⇧⌘⌫) moves it there, undoable with ⌘Z like the other actions.
- Tabs: Inbox, Sent, News, Drafts, Archive (`1`–`5`); Spam and Trash in the ⋮ menu (`6`, `7`,
  with Spam's unread count), and a pill of their own after the tabs while one is open.
- Home: "New from approved senders", then "New senders" (all inbox mail from senders not
  approved, read or not); no Seen section. The latest news only when nothing is new.
- Archive: pages of 100 (keyset paging on `received_at, id`), the next loading when the list
  reaches its end (scrolling, `j`, or reading on), under date headings: Today, Yesterday, This
  week, Last week, Earlier this month, then "November", or "October 2025" for earlier years.
  A reload keeps the scroll position (it used to jump to the top).
- `/` opens the search (outside text fields).
- The message on a white sheet of paper with a layered shadow, the header compact (subject,
  then avatar, name, badges and date on one line, address with Copy and history on the
  next, recipients). The buttons float beside the sheet, which stays centered; in a narrow
  window they turn into icons with tooltips.
- Spelling: leaving a spellchecked field (Tab, click) checks the word that was being typed.
- Text sizes up a little (body 15 → 17, list subject 15 → 16, preview 14 → 15) until the font
  is picked.
- HTML previews: `references/frame.html` (8 solid blues and 7 soft gradients, light and dark,
  with the Rust to paste) and `references/fonts.html` (18 Google sans-serifs with Slovak
  diacritics, as a list row and a message, at a base size you set).
- Decisions:
  - "Verified" in the brief is "approved" in the app, as before.
  - The flight goes to the ⋮ button when the mailbox has no tab showing.
  - Date headings only in the Archive; the other mailboxes are short and newest-first anyway.
  - `delete_draft` stays (sending removes the draft); discarding moves to the Trash instead.
  - With a News sender's message open, `n`'s button says "Not News" (it said "To Inbox", the
    same as `a`'s in the Archive).
- Tests: 62 unit tests; the e2e test (104 checks) passes in the `mail-macos` VM.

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
- 2026-12-07: another (a brighter blue, flat waves); `script/make-icon` unchanged.
- 2026-12-05: a new logo (a deeper blue, one wave curling over the envelope).
  `script/make-icon` now finds the squircle itself (trimmed off the white, 6 px more off for
  its rim) instead of a crop measured by hand, and the mask's corners are rounder (225 px of
  824, was 215): at 215 the new logo's rim showed at the corners.

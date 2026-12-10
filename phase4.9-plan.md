# Phase 4.9: a thread, in one place

The plan for Phase 4.9 (TASK.md): what the operator asked for, how the database models it, and
the commits on the `phase-4.9` branch. WORK.md keeps what's done.

## The brief

Actions (archive, Get back to, Sort through, spam, block, the Trash) are taken on a thread, not
on a message, and a thread is in one place: never Archived (its stamp) and in Sort through at
once. A new message in a sorted thread takes it out (out of the archive, to Sort through) and it
loses the stamp. For every drawer and tab.

The operator's answers (2026-12-10):

- **A list shows a thread once**, by its newest message (who, the start of its text, its date),
  the stack with how many messages it has, unread while any of it is. Opening the row opens the
  thread.
- **New mail takes its thread where it goes itself** (Sort through; News for a sender in the
  news; Blocked for a blocked one), out of the archive, the Trash, Sort through, News and
  Blocked alike. Spam keeps it unless the sender's approved. Get back to keeps it, the new
  message unread there.
- **Sent lists threads**: each thread I've written in once, by my latest message in it, wherever
  it's sorted. `⌫` takes the whole thread to the Trash, mine too: out of Sent until it's put
  back.
- **A thread of only mine can be sorted**: it starts in no drawer (Sent only), and `d` puts it
  in Get back to (waiting on an answer), `a` in the archive. An answer coming in then follows
  the rule above.

## Today

A message's place is its own: `emails.mailbox` (with `also_in`, `trashed_from`, `trashed_at`),
and a thread is only a shared `emails.thread_id` string (`local:<id>`). `mail::file_thread`
moves a thread's messages one by one, and some never move: from Spam, Blocked and the Trash only
the message acted on goes. So a thread's messages can be in different drawers: the sample's
contract is in the inbox while the proposal it follows is archived (its page is stamped
Archived), and `labels::of` and `labels::drawer` work out a thread's place from all of its
messages. A list has a row per message.

## The model

### `threads`, where a thread is

A new table, every message in exactly one thread (a message on its own is a thread of one):

```sql
CREATE TABLE threads (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,  -- ThreadId
    jmap_id      TEXT UNIQUE,      -- the server's threadId (Phase 5)
    mailbox      TEXT REFERENCES mailboxes (role)    -- where it is; NULL: no drawer (only mine)
                 CHECK (mailbox IS NULL OR mailbox NOT IN ('sent', 'drafts')),
    also_in      TEXT REFERENCES mailboxes (role)    -- news put in Get back to
                 CHECK (also_in IS NULL OR (mailbox = 'later' AND also_in = 'news')),
    trashed_from TEXT REFERENCES mailboxes (role),   -- where it was before the Trash
    trashed_at   TEXT,
    latest_at    TEXT NOT NULL     -- its newest message's received_at, for ordering lists
);
CREATE INDEX threads_by_mailbox ON threads (mailbox, latest_at DESC, id DESC);
```

- `mailbox` is one of the drawers or News: Sort through (`inbox`), Get back to, the archive,
  Spam, Blocked, the Trash, News. Sent and Drafts aren't places: they're lists of mine.
- `NULL` only for a thread with no mail that came in: one I started, or a draft's.
- `latest_at` is kept by triggers on `emails` (insert, delete, an update of `received_at`,
  `thread_id` or `role`), as the search index is: no code can forget it.
- `ThreadId(i64)`, a newtype as `EmailId` is (AUTOINCREMENT: never given to another).

### `emails`, what a message is

- `thread_id INTEGER NOT NULL REFERENCES threads (id)`.
- `role`: `received`, `sent` or `draft` (a CHECK), in place of `mailbox`. `also_in`,
  `trashed_from` and `trashed_at` move to `threads`.
- `seen` stays the message's own: a message is read when it's been read to its end
  (`mark_seen`), each in a thread on its own.
- An index for a thread's messages, newest first: `(thread_id, received_at DESC, id DESC)`.

A message's place is its thread's, with one truth for it. What the server is told (Phase 5) is
worked out from it by a pure function, tested: `server_mailbox(role, thread mailbox)`: mail
that came in is in its thread's mailbox; mine is in Sent or Drafts, or in the Trash with its
thread.

### Drafts

A draft is a thread of its own until it's sent: then a reply joins the thread of what it
answers (`in_reply_to`), and its own thread goes. (Today a reply joins on its first save;
nothing needs that: a draft is found at the bottom of its thread through `in_reply_to`.) So
discarding a draft takes its own thread to the Trash, and `s` there puts it back in Drafts,
without touching the thread it answers. Drafts lists drafts whose thread isn't in the Trash.

Sending a reply into a thread in the Trash brings the thread back where it was
(`trashed_from`).

### Moving a thread

- `ThreadState { mailbox: Option<Mailbox>, also_in: Option<Mailbox> }`, and
  `Store::set_thread_state(thread, state)` the only writer of it: it refuses Sent, Drafts, and
  `also_in` outside Get back to; it records `trashed_from`/`trashed_at`; in the same
  transaction it queues each message's `mailbox=`/`also=` change for the server, where
  `server_mailbox` changes (what Phase 5 sends stays a message's: JMAP's `Email/set`).
- `Store::set_seen(email, seen)` for read and unread, queuing `seen=`. `set_email_state` goes.
- `Store::thread_state(thread)`, and `Email`/`EmailSummary` carry `thread_id`, `role` and the
  thread's state. Where code asks a message's `mailbox` today it asks its thread's, or, for a
  list, the list it's in.

### A thread's sender

A thread is someone's when all the mail that came in it is theirs (a thread of only mine is
nobody's). What a sender's flags move (blocking, News, letting them in) are their threads.
Approving, blocking and News still act on the sender of the message acted on (the current one in
a thread, a row's in a list).

### New mail

`Store::insert_incoming` takes the thread a message belongs to (sample mail and `mail_file.rs`
by key, the server's `threadId` in Phase 5). Where the message goes on its own is worked out as
now (a blocked sender's to Blocked, a sender in the news's to News, else Sort through, Spam if
it came as junk). Its thread then goes:

| The thread is in | It goes to |
|---|---|
| no drawer (only mine), the archive, the Trash, Sort through, News, Blocked | where the message goes |
| Get back to | stays (the new message unread there) |
| Spam | stays, unless the sender's approved: where the message goes |

Through `set_thread_state`, so the server hears of the other messages moving; not an action to
undo. A pure function `file_new_mail(thread's mailbox, message's mailbox, approved)`, tested
case by case.

But Spam and Blocked never take someone else's thread with them: held out, below.

### Held out of a thread (the operator's, 2026-12-10)

Spam and Blocked are about who sent a message, not the conversation. A message bound for one of
them (new mail, `x`, `e`) joins its thread only if the thread is there already, or is the
sender's (above): then the whole thread goes. Out of anyone else's thread (one I started too),
it's held out: it goes on a thread of its own in Spam or Blocked, and remembers the thread it
was written in (`emails.held_out_of`, emptied if that thread is deleted for good). A sender's
messages held out of one thread into one place share a thread there.

- In Spam or Blocked, the band over a held message says where it was written: "Wrote in
  *subject*", a click opening that thread. The thread itself shows no trace of it.
- `x` on a message in someone else's thread takes the sender's messages out of it to Spam, the
  thread staying where it is (a phishing reply in a real conversation). `e` holds a sender's
  messages out of others' threads into Blocked; their own threads in Sort through and News go
  to Blocked whole, as today.
- `s` on a held message (anywhere) puts it back in its thread, which then goes where new mail
  takes it. `q` letting a blocked sender in does the same with everything of theirs held in
  Blocked. ⌘Z holds them out again.
- A message trashed alone out of a thread (the migration's, an import's) is held out into the
  Trash too: `s` puts it back.

## What changes for each action (`mail.rs`)

Every move is the thread's, from any of its messages (a row in a list, the current message in a
thread), and goes one way as now (to where the thread is already: `None`, refused, shaken).

- `a`, `d`, `s`: the thread to the archive, Get back to, Sort through. The archive reads all of
  it. From the Trash, Spam and Blocked too: the whole thread now (today it's the message
  alone). `s` on a thread of only mine in the Trash puts it back where it was (no drawer: Sent,
  or Drafts).
- `x`: the thread to Spam; refused for a thread with no mail that came in.
- `⌫`: the whole thread to the Trash, mine too. A draft's is its own thread.
- `e`, `⇧N`, `q`: the sender's flags as now; their threads (above) move.
- Mark read or unread: in a thread, the current message; on a list's row, the thread (all of it
  read; unread: its newest message).
- Undo: `Revert::Thread { id, state }`, `Revert::Seen { id, seen }` and `Revert::Sender`.
  `Done` gets `thread_id`; `email_id` stays the message acted on (the row or sheet its envelope
  flies from and back to).
- The log keeps its wording (AGENTS.md's invariants): one `archived email N`, `moved email N to
  later`, … for each message that came in whose place changed; mine don't log (they stay in
  Sent).

## What the pages show

- **Drawer lists and News**: a row per thread (`threads_by_mailbox`), by its newest message
  (mine too: a thread waiting on my answer shows whom I wrote). The subject is the thread's (its
  first message's), as its page has it. Unread while any of it is; the fold, as now, on the
  row's message. News lists the threads in Get back to from News too.
- **Sent**: a row per thread I've written in, by my latest message in it, its thread not in the
  Trash. **Drafts**: a row per draft, as now. **Search**: a row per thread, by its best
  matching message, opening the thread at that message.
- **Counts** on Sort through and Get back to, and the Drafts tab's: threads (drafts).
- **Labels**: where the thread is, from `threads.mailbox` (Spam, Get back to, Archived, Deleted,
  Blocked), and who sent it from its messages' senders (New sender, Blocked) as now.
  `labels::drawer` is the thread's mailbox. The Phase 4.8 rule (a thread is Deleted only when
  opened from the Trash) goes: a thread is in the Trash or it isn't.
- **A thread's page** shows all of its messages but drafts (`Store::thread`), nothing left out
  for the Trash.
- Going on after sorting (`Root::go_on`, `next_after_sorting`) and the envelope's landing on
  undo find a row by its thread.

## The migration (10)

Rebuilds `emails` (as 8 did), with `threads` filled from what's there:

- A thread for each `thread_id` in use, and one for each message without one.
- A draft, and a message trashed alone out of a thread that isn't in the Trash, get threads of
  their own (a draft's in no drawer; the trashed one's in the Trash, `trashed_from`/`trashed_at`
  its own), so nothing deleted comes back.
- A thread's `mailbox` is its newest message that came in's (`also_in` with it); with none, the
  Trash if all of it is there, else none.
- `role` from `mailbox` (or, in the Trash, `trashed_from`): `sent`, `draft`, else `received`.
- A test upgrades a version 9 database: the sample's contract thread (proposal archived,
  contract in the inbox) comes out in Sort through, whole; the Q4 numbers' discarded draft in
  the Trash on its own; a thread of only mine in no drawer.

`mail_file.rs` files the operator's mail the same way (a thread is where its newest message that
came in is), and says so in its doc comment.

## The commits (branch `phase-4.9`)

1. **Threads, each in one place.** Migration 10 and its test; `ThreadId`, `ThreadState`,
   `set_thread_state`, `set_seen`, `server_mailbox`; drafts on their own until sent; `mail.rs`
   acting on threads, its undo; labels and the drawer from the thread; `sample.rs` and
   `mail_file.rs`; unit tests rewritten for thread states. The e2e's SQL helpers (`mailbox_of`,
   `drawer_of`, `draft_titled`, the `local:` thread check, `also_in`), and the checks that flip:
   the contract's thread isn't stamped Archived (it's in Sort through, pulled out), and `s` from
   the Trash, Spam or Blocked takes a thread. README (Sorting, Threads, Trash, Labels) and
   AGENTS.md's invariants (below). The bulk of the phase: the model can't change by halves.
2. **A list shows a thread once.** Drawer lists, News, Sent and search a row per thread;
   counts in threads; read and unread on a row; going on and the undo's landing by thread. The
   e2e's `loaded N emails` counts that change. README (Lists of paper, An inbox in drawers).
3. **New mail takes its thread along.** `insert_incoming` with a thread, `file_new_mail` and its
   tests; the sample and `mail_file.rs` through it. README.
4. **Spam and Blocked hold a sender's messages out of others' threads.** Migration 11
   (`held_out_of`, and what's in Spam or Blocked out of others' threads held out); `x`, `e`,
   `q` and `s` as above; the band's "Wrote in"; the sample's lookalike invoice a reply in Maria's
   thread, held out into Spam; its e2e checks. README.
5. **WORK.md**: what was done, the e2e runs, and Phase 5's notes updated: `threads.jmap_id` is
   where the server's `threadId` goes (adopting it merges a `local` thread into the server's);
   a thread's place from the server's per-message mailboxes by the migration's rule when
   another client moved one message; `coalesce` unchanged (changes stay per message).

Each commit: `cargo fmt`, `cargo clippy --all-targets` clean, `cargo test`; the e2e in the VM
after 1 and 2 (screenshots looked at); the preview for the operator at the end, with what to
try: the contract's thread in Sort through, unstamped; `a` on any of a thread's messages, `⌫`
on one, `s` out of the Trash; Sent's rows; `d` on a message of mine on its own.

### AGENTS.md, what changes

- Every change goes through `Store::set_thread_state`, `set_seen` or `send_draft`.
- A thread is in one place (`threads.mailbox`), or none; in Get back to, News too
  (`ThreadState::also_in`). A message's place is its thread's; mine are in Sent or Drafts
  besides.
- Threads: the `threads` table (`ThreadId`; `jmap_id` in Phase 5). A reply joins the thread of
  what it answers when it's sent; a draft is a thread of its own until then.
- Only the Trash deletes for good: a thread, after `TRASH_DAYS` from its `trashed_at`.
- Lists: a row per thread (Drafts: per draft). Labels from the thread's place.
- The log lines keep their wording.

## Risks

- Commit 1 is big: every query that reads `emails.mailbox` changes. `cargo test` and the e2e
  catch most; a grep for `mailbox` across `src/` and `script/e2e/run` before it's done.
- The list's queries per thread (the newest message by a subquery on the thread index) must
  page as fast as today's in a 2,000-message archive: measured on the operator's mail in the
  preview.
- The e2e's VM drops keys now and then (WORK.md's Phase 3 follow-ups): a failure is read from
  its first failed check.

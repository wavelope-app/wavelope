---
name: waterway-store
description: Change or review Waterway's SQLite schema, mail actions, thread filing, contacts, drafts, undo, pending sync changes or the records kept on the server.
---

# Change Waterway's mail store

Start with README.md under Storage. The store, the sync and the mail actions are in `core/`, which has no gpui. Trace a mail action from `core/src/mail.rs` (`src/mail.rs` only tells the windows) through `core/src/store.rs` and `core/src/store/`. Test the change and its undo against a scratch `Store`. Check what a list reads back and what the sync queue contains as well as the affected rows.

## Writes and undo

- Append schema changes to `MIGRATIONS` in `core/src/store/schema.rs`. Leave `SCHEMA` (v1), shipped migrations and their comments untouched. Test upgrading from the previous version. Each step runs with foreign keys disabled and must pass the foreign key check before commit. Refuse databases newer than the code.
- Queries by contact or mailbox start from the addresses or the threads, with `CROSS JOIN` where SQLite would otherwise go through all the mail that came in. A test checks their plans.
- Mail that leaves the Trash, or goes for good, has its date in `trash_dates` forgotten (`forget_trash_date`). Nothing joins or is put back in a thread in the Trash but newer mail, which brings it out.
- Open file connections only through `Store::open` or `store::connect`, or `Store::open_read_only` for a command that only reads. They register `recovery::committed`, which leaves checkpoints to the archive (`core/src/recovery.rs`). Never checkpoint, VACUUM or change `journal_mode` outside `recovery`. A restore keeps queue and table IDs ahead and drops changes already sent (`recovery::restore::reconcile`): keep that in step with new AUTOINCREMENT tables and queues.
- Keep typed IDs distinct. Never recycle an `EmailId` or `ThreadId`. Undo, pending changes and replies refer to them. Return `Result` from store operations and use `LogErr::log_err` in views that must continue after a failure.
- Keep `apply` and `revert` atomic. `Store::in_transaction` uses `BEGIN IMMEDIATE` and nested savepoints. Route moves, read state and sending through `set_thread_state`, `set_seen` and `send_draft`. Queue changes per affected message in the same transaction, including on undo. Keep `Change::code` and `FromStr` in sync in `store/changes.rs`.
- A move to the current or a forbidden destination returns `Ok(None)` and changes nothing. For counted or marked rows, confirm once, run `Actions::perform_all` in one transaction and undo the group in reverse order. Keep refused rows marked. Shake only on total refusal.
- Move contacts between Approved, New senders and Blocked with `Actions::move_contacts`. It pushes `Undo::Contacts` onto the same stack as mail, so ⌘Z undoes whichever came last. Blocking keeps its `Revert`s for the mail it refiled. A contact already in the drawer is refused.
- What's undone is `Actions`' (the core's), and the app's `Mail` wraps it. A new action goes in `Actions` or beside it, returning what changed, and `Mail` emits. Emit `MailEvent::Changed` for changes visible across windows. `Sent` also triggers a refresh. `DraftChanged` and `DraftKept` refresh the drafts list and drawer counts.

## Filing and senders

- Move the whole thread from any message. Keep `Role::mailbox_in` and SQL `rows::MAILBOX_OF` consistent. Sent and Drafts are message roles with their own mailboxes until the thread goes to Trash. A thread is in one mailbox only: News's drawers (`news_archive`, `news`, `read_later`) are mailboxes like the inbox's, and `threads.also_in` is dead since migration 18. Check `file_new_mail` when changing incoming filing, especially for Get back to, Read later and Spam. `Mailbox::is_news` and `mail::files_as_news` decide whether `a`, `s` and `d` file into News's drawers or the inbox's.
- Resolve senders through `emails.from_address_id` and `contact_addresses`. Use `ContactId` for flags across all addresses and `contact_of` at import boundaries. Only fill an empty name from mail. Use `contacts::theirs` for threads whose incoming mail all belongs to one contact.
- Mail that says it's an approved sender's may not be. `Store::trust` decides, by the server's word on the message (`dmarc::theirs`), and `remote_content` and the band (`doubt`) both go by it. Mail Fastmail never had come in has no word, and loads as before.
- Blocking affects all their mail outside Trash. Preserve `blocked_from`. For Spam or Blocked in a mixed thread, isolate that sender's messages (`store/held.rs`, `held_out_of`). Keep the original thread in place. Test putting the messages back and undoing that with the same IDs.
- Enforce case-insensitive address uniqueness in the editor and database. Move address rows when splitting or merging so mail follows. Split a removed address with mail into a contact of its own. Confirm merges first, as there's no undo. A contact's addresses have no primary, only an order (`position`), the editor's and the suggestions'. The first is the index card's, the language rule's and, for me, the identity's. Keep the first contact's addresses first and its flags, fill missing details, and refile the combined mail.

## Drafts and permanent deletion

- `save_draft` returns another id when the draft is gone, sent or in the Trash: what's written is kept as a new one. Use the id it returns. `save_draft_with_files` brings the files along, all or nothing.
- A draft has its own thread. A reply points to its parent via `in_reply_to` and joins the parent's thread on send. Preserve Message-ID and References for sync.
- `delete_draft` bypasses Trash. Undo via `restore_draft` reuses the ID and withdraws a queued destroy when possible. For other mail, keep `trashed_from` and `trashed_at`. Only `destroy_trash` purges it, mine not sent yet too: a queued send is held while its thread is in the Trash (`HELD` in `store/sync.rs`, kept in step by `due_changes`, `next_retry` and the counts) and due again once it leaves. Drop undo entries for purged messages. Permanent deletion replaces pending changes with `destroy=<jmap id>` only for server mail.
- `destroy_spam(before)` empties Spam of the mail that came in, in threads whose `arrived_at` is before the cutoff (`SPAM_GRACE_SECONDS` before the click), and leaves mine in Sent, the thread in no drawer. Triggers from migration 30 set `threads.arrived_at` as a thread is made or moved, or a message is added to it or joins it: nothing in Rust writes it.

## Records on the server

- What isn't mail (contacts worth keeping, signatures, language rules, words, three settings, the Trash's dates) is written to the server as records (`store/records.rs`, `sync/records.rs`, doc/remote-sync.md). Triggers from migration 26 bump `records.changed` for anything a record is made of. A new table or column that belongs in one needs a trigger and a field in `Store::current_record`, and applying it in `apply_record`. A Mac's own settings (theme, window) stay out.
- `records.fields` is what the server has (last written or read). `records_to_write` writes only a record whose current fields differ from it, and `record_written` clears `changed` only if it's what was read (a change made meanwhile is written next).
- A contact's record is kept once made: taken back to New senders, they're written as not approved, never left out, or another Mac would approve them again. A contact gone leaves a tombstone (`merged_into` for a merge) kept 90 days; one never written is dropped.
- Applying a record must leave the database as the record says, so nothing is written back: test a second `Store` reading the first's records and having nothing to write. Records are read before the mail they bring, tombstones first.
- A restore keeps the server's revisions and ids (`reconcile_records`) and writes the restored state after them. Keep it in step with new columns of `records`.
- The address book (`store/cards.rs`, `sync/cards.rs`) is written from the contacts whenever the token reaches it. A card's addresses as last read decide what approves: only an address new on a card made elsewhere does, never one read again, so taking someone back to New senders here sticks while the phone's card stays. A card's contact is `cards.contact_id`: Waterway's (`ours`, by the record's uid) or one made elsewhere linked as it's read (`Store::link`: all its addresses one approved contact's or mine, and no other card of theirs). Both are written, the latter around what's on it (`in_step`); only `ours` cards are ever deleted, and a card once Waterway's stays so. A restore takes the replaced database's `cards` and its card sync state (`reconcile_cards`), each card linked to its contact by the record's uid.

# Trash and Spam retention: Waterway's and Fastmail's

Findings, 2026-12-22. The operator asked whether Waterway could let Fastmail empty the Trash and Spam instead of doing it itself, since Fastmail's settings say both are emptied after about 31 days. They also asked whether the API says so, so that the app could tell the operator. Nothing is built yet: the operator picks from the [options](#options) below.

## In short

- **Fastmail already empties both, and Waterway already follows it.** A message Fastmail destroys comes back through `Email/changes` and is deleted here too.
- **Waterway can't read the setting.** Fastmail's own web app sees `autoPurge` and `purgeOlderThanDays` on each mailbox, but an API token can't. A plain `Mailbox/get` leaves them out, naming them fails with `invalidArguments`, and Fastmail refuses the capability that carries them ([checked on the operator's account](#checked-on-fastmail-2026-12-22)).
- **On Fastmail today, Waterway decides for the Trash and Fastmail for Spam.** Waterway's 30 days run out before Fastmail's 31, so Waterway destroys the Trash's mail on the server first. Waterway doesn't empty Spam on its own, so Fastmail does, and the app never says so.
- **Recommended: keep Waterway's own purge** ([A](#a-keep-waterways-purge-recommended)), the only one whose days the app knows and can state. Give Spam the same rule and the same note under its heading.

## What Waterway does now

- `Mail::purge_trash` (`src/mail.rs`) runs as the app starts and then every hour (`PURGE_EVERY`). It calls `Store::destroy_trash(Purge::Before(now − TRASH_DAYS))` (`src/store/changes.rs`), and `TRASH_DAYS` is 30 (`src/store.rs`).
- **It goes by thread.** A thread is deleted when it has been in the Trash 30 days, counting from `threads.trashed_at` (`Store::doomed`, `src/store/changes.rs`). Taken out and put there again, it counts from then.
- **The date is the same on every Mac.** It travels in the Trash's dates record (`store/records.rs`, [remote-sync.md](remote-sync.md)), so every Mac counts the 30 days from the same day.
- **Undo keeps the date.** Undoing a move out of the Trash keeps the original `trashed_at`.
- **The server destroys the mail too.** Each message deleted queues `Change::Destroy`.
- **It takes mine not yet sent.** Such mail (waiting, or refused) is in the Trash only here and goes with the rest.
- **The Trash's heading has a fixed note:** "Messages in the Trash are deleted for good after 30 days." (`MailList::render_title`, `src/mail_list.rs`).
- **Spam is emptied only by hand,** with "Permanently delete all spam" (`Store::destroy_spam`, `src/store/changes.rs`), and its heading has no note.
- **What the server destroys goes here too.** It arrives as `Email/changes` `destroyed` (`Engine::pull`, `src/sync.rs`) and is deleted by `Store::server_destroyed` (`src/store/sync.rs`), attachments downloaded with it. Fastmail's own purge already reaches Waterway this way, with nothing more to build.

## What Fastmail does

From [Auto-purging folders and labels](https://www.fastmail.com/help/articles/9662440846735):

- **A setting of each folder.** It's under Settings → Folders → the folder → Show advanced preferences → "Permanently delete unpinned messages after" N days, from 1 to 365. Labels can have it too.
- **Counted from when a message was put there, message by message.** "Auto-purge occurs based on when a message was placed in the folder/label, rather than when the message was received." A message received a year ago and moved to a Trash set to 30 days is purged 30 days after the move.
- **Pinned messages stay.** "If you have any pinned messages in the folder, those messages will not be deleted." Fastmail's pin is the `$flagged` keyword, which Waterway neither reads nor sets.
- **Purged means gone.** Purged mail doesn't go through the Trash.
- **How often it runs isn't said,** nor what a new account starts with. The operator's Trash and Spam say about 31 days.
- **One account's values are on record.** [fastmail-mcp issue #124](https://github.com/JonathanGodley/fastmail-mcp/issues/124) gives `autoPurge: true, purgeOlderThanDays: 31` for a Trash mailbox. It doesn't say how they were read, and neither that project's code nor [mcp-fastmail](https://github.com/adriendellagaspera/mcp-fastmail)'s asks for them.

## Checked on Fastmail (2026-12-22)

One read-only script against the operator's account, with Waterway's API token from the Keychain. It read the session and sent `Mailbox/get`, and nothing else:

1. **The session's capabilities:** `urn:ietf:params:jmap:core`, `mail`, `submission`, `contacts`, `vacationresponse` and `https://www.fastmail.com/dev/maskedemail`. Nothing else of Fastmail's.
2. **`Mailbox/get` with `properties: null`** (all of them) returns the standard properties and nothing more: `id`, `name`, `parentId`, `role`, `sortOrder`, `isSubscribed`, `myRights` and the four counts. Neither `autoPurge` nor `purgeOlderThanDays` is on Trash, Spam or any other mailbox.
3. **`Mailbox/get` naming them** (`["id", "name", "role", "autoPurge", "purgeOlderThanDays"]`) fails: `{"type": "invalidArguments", "arguments": ["properties[3:autoPurge]", "properties[4:purgeOlderThanDays]"]}`.
4. **The same with `https://www.fastmail.com/dev/mail` in `using`** is refused before it runs: HTTP 403, `urn:ietf:params:jmap:error:unknownCapability`, "Disallowed capabilities for this type/client: https://www.fastmail.com/dev/mail". The capability exists, but only for Fastmail's own clients.
5. **The same with Cyrus's `https://cyrusimap.org/ns/jmap/mail`** is refused too, as [remote-sync.md](remote-sync.md) found for its contact filters.

A web session's token and cookie could reach it, but [remote-sync.md](remote-sync.md#fastmails-contacts-for-what-only-cards-do) already notes that Fastmail's terms forbid its unpublished APIs (as for Sieve). So the app can't know the days Fastmail keeps either mailbox, or whether it empties them at all.

## How the two meet on Fastmail today

1. **Waterway decides for the Trash.** Its 30 days run out a day before Fastmail's 31, and it destroys the mail on the server. Fastmail's purge only takes what Waterway didn't get to in time. That could be mail trashed on the phone while every Mac was off, which Waterway dates from when it first sees it in the Trash.
2. **Fastmail decides for Spam,** about 31 days after each message came there. Waterway deletes it here as the server destroys it, and the app never says Spam is emptied.
3. **The operator's Fastmail setting doesn't reach Waterway.** With the Trash set never to be purged, Waterway still destroys its mail at 30 days. Set to 7, Fastmail purges at 7, and the note's 30 is wrong.
4. **Pinned mail is lost.** A message pinned on the phone and then deleted would be kept by Fastmail, but Waterway destroys it with its thread.
5. **The clocks differ a little.**
   - Fastmail counts each message from when it was put in the folder, and Waterway a thread from `trashed_at`.
   - Undoing a move out of the Trash keeps Waterway's date, but Fastmail starts again: a move out and back is a new placement there.
   - A thread whose messages went to the Trash at different times can lose its oldest ones first on Fastmail.
   - None of this matters while Waterway's days are the fewer.

## Options

### A. Keep Waterway's purge (recommended)

Waterway stays the one that empties the Trash, and its note stays true because the number is its own.
- **Any server.** It works the same on Fastmail, on Stalwart and on any other JMAP server.
- **Any Mac, and without an account.** It runs on every Mac, with the same dates through the record, and before an account is connected or without one.
- **Mine not yet sent goes too.** Such mail, which the server never had, is deleted with the rest.

Follow-ups, if wanted:
- **Spam gets the same rule.** Mail there is deleted for good 30 days after its thread last had a message come in: `threads.arrived_at`, which `destroy_spam` already goes by. Spam's heading gets the Trash's note, "Spam is deleted for good after 30 days."
  - It's hourly, with `purge_trash`.
  - The server is told as when Spam is emptied by hand (`Store::destroy_spam`), mine in such a thread staying in Sent.
  - Its README line and the empty-spam scenario need it too.
- **31 days, not 30.** `TRASH_DAYS` could be 31, so that Waterway and Fastmail's settings show the same number. Waterway would then still go first or at the same time, as Fastmail's purge runs at some point in the day.

It doesn't fix pinned mail being lost (4 above). Waterway would have to read `$flagged` and leave such mail alone, and the pin isn't shown anywhere in Waterway.

### B. Let Fastmail empty them, without a number

When the account is Fastmail's, Waterway stops its own purge. Its notes say who does it, not when: "Fastmail deletes messages here for good after the days set in its folder settings."
- **For:** the operator's setting, "never" included, and pinned mail are honoured, with one place to change it.
- **Against:**
  - The app can't say when.
  - Mine never sent stays in the Trash for good, since the server never had it, so Waterway would still have to purge that itself.
  - Other servers still need Waterway's purge, so both ways stay in the code.
  - Telling whether a server is Fastmail's goes by its address.

### C. A setting in Waterway that copies Fastmail's

Settings gets "Fastmail empties the Trash after [31] days" (and Spam's), typed in by the operator. Waterway's note shows it, and Waterway purges a day later, so the server normally goes first.
- **Against:** two places to change the same thing, which drift apart without anyone noticing, and "never" has to be offered too.

## If Fastmail opens it

Should `autoPurge` and `purgeOlderThanDays` ever come back to an API token, the operator's choice (2026-12-22) is that Waterway follows Fastmail, a purge turned off there included:

- **Read them in `Engine::refresh_mailboxes`** (`src/sync.rs`), which already runs again whenever `Mailbox/changes` says something changed. Ask for `properties: null`, or name them only when the session has the capability that carries them. An unknown property name is `invalidArguments` ([RFC 8620 §5.1](https://www.rfc-editor.org/rfc/rfc8620#section-5.1)), which would break the request on Stalwart and other servers.
- **Add them to `jmap::Mailbox`** (`src/jmap.rs`), both `#[serde(default)]`.
- **Keep them on `mailboxes`,** in a new migration, written by `Store::set_server_mailboxes` (`src/store/sync.rs`): unknown (the server doesn't say), off, or N days.
- **Purge by what the server says.** While the server empties the Trash, Waterway purges only mail without a `jmap_id` (mine never sent), after the server's days. The rest goes as the server destroys it. With the server's purge off, it purges nothing. With the server silent, it purges as today.
- **Notes from the same values.** The Trash's and Spam's notes say the server's days ("1 day" when it's one), "until you delete them" when it keeps them, and Spam has none when the server doesn't say.

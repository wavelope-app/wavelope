# Keeping all of Waterway's data on the server

Findings for [TASK.md](../TASK.md)'s "Sync all content remotely" (2026-12-19): what Waterway keeps only on this Mac, and how the server could hold it. Waterway's own data would go in a mailbox of its own, as messages carrying JSON, and Fastmail's contacts would be an optional layer for what only they can do. Nothing here is built. The record format and Fastmail's contacts were tried against the local Stalwart only, not against Fastmail itself.

## In short

- **A mailbox of records.** A mailbox, "Waterway", holds one message for each record: a contact with anything worth keeping, my signatures, the language rules and so on. Each message has a header saying what it is and a JSON attachment, and a picture beside it where there is one.
  - A record changes by being written again as a new message, the old one destroyed, as a draft is now.
  - It needs only the Mail access tokens have already, works on any JMAP server, and runs on code the sync has: mailboxes made by name, messages written with `Email/set`, `Email/changes` and push.
  - It can hold everything, blocked senders and spammers too, without anyone becoming a contact in Fastmail.
- **Keywords for where a thread was.** Before the Trash, Blocked or Spam, it's in a few custom keywords on the thread's messages, which go wherever the messages go.
- **Fastmail's contacts, optional.** Only cards can do three things: file mail on the server while the Mac is off (a rule on a contact group), keep known senders out of spam, and suggest them on the phone. A layer on top could write approved contacts and a News group to Fastmail's address book from the records. It costs a token with Contacts access, a rule written once by hand in Fastmail's settings, and writes to the operator's real address book. Anyone on a card is a contact to Fastmail, so new senders, blocked senders and spammers stay off it unless the operator decides otherwise.

## What stays on this Mac today

The sync sends mail's place and keywords and nothing else (README, Syncing with a JMAP server: "Contacts (approved, blocked, a spammer, in the news) stay on this Mac"). Lost with the database, or missing on a second Mac:

- Contacts (`contacts`, `contact_addresses`): name, company, picture (a PNG, 256 pixels at most), addresses with the primary first, the flags `approved`, `news`, `blocked`, `spam` (a spammer) and `me`, their face's two hues (`face_background`, `face_shirt`) and when they first wrote.
- A contact's language: a rule for each of their addresses in `language_rules`, with the rules for domains and top-level domains.
- My signatures, one for each language (`signatures`).
- The spellchecker's learned and ignored words (`learned_words`, `ignored_words`), and settings (`settings`): diacritics as you type, full dates, the theme and the window's place. The theme and the window's place belong to the Mac and stay there.
- Where a thread was (`threads`): before the Trash (`trashed_from`, and when, `trashed_at`), before Blocked (`blocked_from`), before Spam (`spam_from`), and the thread a message was held out of (`held_out_of`).

Already on the server: every drawer is a real mailbox there (Get back to, News, News archive, Read later and Blocked are made by name), along with read, answered, spam and not spam (`$seen`, `$answered`, `$junk`, `$notjunk`), drafts and sent mail. A held message is in Junk or Blocked there while the rest of its server thread is elsewhere, so a new database could probably work holding out again from that.

## A mailbox of records

There's precedent: Kolab kept contacts and events as messages in IMAP folders, each marked by an `X-Kolab-Type` header with its data attached, and Apple Notes kept notes in an IMAP folder.

### The records

| Record | What it holds |
|---|---|
| A contact, one each | Its `uid`, name, company, addresses with the primary first, the flags (approved, in the news, blocked, a spammer, me), language, face hues, and the picture as a second attachment. |
| Signatures | Mine, one for each language. |
| Language rules | Those for domains and top-level domains. A contact's is in their record. |
| Words | The spellchecker's learned and ignored words. |
| Settings | Diacritics as you type, full dates. Not the theme or the window's place. |
| The Trash's dates | When each thread in the Trash went there, by its server thread id, so the 30 days count from the same day on every Mac. Entries go as their threads leave the Trash. |
| A tombstone | A contact deleted or merged into another (`merged_into` its `uid`), kept for 90 days so every Mac applies it. |

A contact has a record only once it has something mail can't give again: approved, blocked, a spammer, in the news, me, edited, merged, or given a picture or a language. A new sender with nothing else is made again from their mail, as now. That keeps it to hundreds of records rather than everyone who has ever written, and a new sender's arrival writes nothing to the server. Their face's hues are picked on each Mac until they have a record.

### A record as a message

- In the mailbox "Waterway", made by name the first time it's needed (as Get back to is) and unsubscribed (`isSubscribed: false`), so IMAP clients that go by subscriptions leave it out.
- From and to me, read (`$seen`). The subject is "Waterway record" and the text a line saying what the message is for. Neither names the contact, so searching the mail for someone doesn't find their record (the JSON attachment wasn't searchable on Stalwart; on Fastmail, see the checks).
- A header saying what it is: `X-Waterway-Record: contact urn:uuid:…; rev=7` (or `signatures`, `settings` and so on, with their revision).
- The JSON as an attachment, `record.json` (`application/json`): the record's type, `uid`, revision, when it changed, which Mac wrote it, and its fields. A version number in it lets a later Waterway read an earlier one's.
- A contact's picture as a second attachment, `picture.png`. A new revision reuses the picture's blob by its id unless the picture changed, so changing a name doesn't upload the picture again.
- Its own Message-ID, `<contact-…-7@waterway.invalid>`, and no In-Reply-To or References, so each record is a thread of its own.

### Changing, finding and deleting

- **Replaced, not edited.** A message can't be edited, so a change writes revision n+1 and destroys revision n in the same `Email/set`, as a draft's revisions are. If the write goes through and the destroy doesn't, the next read finds two: the higher revision counts, and the lower is destroyed.
- **Two Macs at once.** Both may write revision 8 of the same record from 7. The later `updated` wins, then the Mac's id, so every Mac picks the same one, and the other is destroyed. One person on two Macs rarely edits the same contact on both before they sync, so a field-by-field merge isn't worth it.
- **The same person twice.** Two Macs may each make a record for one address (both approved the same new sender before syncing). An address is one contact's, so the record with the lower `uid` keeps it, and the other becomes a tombstone merged into it.
- **Recognised by the header, wherever it is.** The sync keeps every message's header section already (`emails.headers`), so a message with `X-Waterway-Record` is a record, never mail, in any mailbox. Moved out by another app (archived on the phone), it's moved back. Today mail in a mailbox Waterway doesn't know comes in to the archive (`place_on_server`), so this check comes before that. Searching the server for the header doesn't work on Stalwart (below), so it's found as it's read, not by a query.
- **Deleted only by a tombstone.** A record that's simply gone (the folder deleted in Fastmail's web, a message destroyed by another app) isn't a deletion: the Mac that has it writes it again. Only a tombstone deletes or merges a contact elsewhere.

### The sync's side

- **First sync.** It reads the records (`Email/query` in the Waterway mailbox) before any mail, so a blocked sender's mail is filed as theirs as it comes in, not refiled after. The backfill leaves the mailbox out (`inMailboxOtherThan`).
- **After that.** `Email/changes` and push bring records as they bring mail, and records are written between batches as the queue is sent.
- **A record from another Mac changes the contact only.** That Mac moved the mail already, and the moves come in as another app's do. The flags then file what comes in later.
- **Locally.** A table of records, each with its `uid`, revision, the server message's id and whether it has changes to send. The sync writes a record's current state, not a diff, so several changes to a contact before a sync are one write.
- **Restoring.** A record with a higher revision on the server than here wins, so going back to an earlier state doesn't overwrite what other Macs did since. The restore's `reconcile` keeps the table in step, as it does the queue (the store skill).
- **The cost.** Every change is a new message and a destroyed one, and each is pushed to every client the account has. That's fine for the few a minute that sorting contacts makes. A merge of many contacts writes as many tombstones.

### Keywords for where a thread was

Before the Trash, Blocked or Spam, it's a fixed set of keywords on the thread's messages (`waterway_was_archive`, `waterway_was_later` and so on, one for each drawer, without the `$` that starts the registered ones). They go wherever the messages go, where a record keyed by a message would be left behind when the mail is destroyed. Cyrus allows 128 user flags per mailbox (`MAX_USER_FLAGS` in [`mailbox.h`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/mailbox.h)), and a [2012 post on info-cyrus](https://lists.andrew.cmu.edu/pipermail/info-cyrus/2012-May/036162.html) says a slot isn't freed once used. A fixed handful is safe; a keyword per contact or per date isn't. When a thread went to the Trash is the Trash's dates record's.

## Fastmail's contacts, for what only cards do

### What Fastmail offers

- **The API.** [fastmail.com/dev](https://www.fastmail.com/dev/) lists its scopes: core, mail, submission, vacation response, contacts (`urn:ietf:params:jmap:contacts`: AddressBook and ContactCard, "to read and manage a user's contacts", with no read-only variant) and Masked Email. Calendars are CalDAV only for now and files WebDAV only. Sieve isn't offered at all.
- **Contacts over JMAP** ([RFC 9610](https://www.rfc-editor.org/rfc/rfc9610.html); cards are [JSContact, RFC 9553](https://www.rfc-editor.org/rfc/rfc9553.html)). A card is in one address book or more (`addressBookIds`), and one book is the default (`isDefault`). `ContactCard/changes` and push work as mail's do. A photo is uploaded as a blob and set as `media` of kind `photo`. A card fits a Waterway contact: `name.full`, `organizations`, `emails` (the primary with `pref: 1`), `preferredLanguages` (`sk` for `sk_SK`) and `keywords`. A group is a card with `kind: "group"` and `members`, keyed by the members' `uid`.
- **Contacts are Fastmail's allow list** ([Improving spam protection](https://www.fastmail.com/help/receive/stopspam.html), [Spam filtering](https://www.fastmail.com/help/articles/360060591413/spam-filtering/)). "Emails that come from senders in your contact list will not get flagged as spam. They avoid greylisting and get a spam score of 0." "Entries in a shared contact group are also included." There's no separate Trusted Senders list.
- **Its own Blocked senders** ([Filters & Rules](https://www.fastmail.com/help/articles/1500000278122)) moves their mail to the Trash, and blocking someone deletes their contact. It's checked first, then spam, then address actions, then rules. It isn't in the API, and the Trash isn't Waterway's Blocked, so it doesn't fit.
- **Rules are edited only in Fastmail's web settings.** "Edit custom Sieve code", under Settings → Filters & Rules, leaves editable areas between four blocks Fastmail generates ([Using Sieve scripts](https://www.fastmail.com/help/articles/1500000280481/using-sieve-scripts-in-fastmail/)). There's no API for them: [fastmail-sieve](https://github.com/hugoh/fastmail-sieve) uses the private `SieveBlocks/get` and `SieveBlocks/set` methods with a web session's token and cookie, says API tokens have no Sieve scope, and notes Fastmail's terms forbid unpublished APIs. Waterway can't write a rule, then: the operator writes it once.
- **Rules can depend on contacts.** The rule editor has "Sender is not a contact" ([Screening emails](https://www.fastmail.com/help/articles/8661280554511/screening-emails/)). Fastmail's server is Cyrus, and Cyrus's `Email/query` has filters on contacts ([`jmap_mail_query.c`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/jmap_mail_query.c)): `fromContactCardUid`, `fromContactGroupId` and `fromAnyContact`, with `to`, `cc` and `bcc` forms. A group is found by its card's `uid`. Its members' addresses are read from every address book the account can reach, each time a filter runs, delivery included (`lmtpd`, through Sieve's `vnd.cyrus.jmapquery`). A rule that names a group follows its members as they change. It's unconfirmed whether the editor offers "sender is in group …"; a custom Sieve block should do it either way. A sketch, untested on Fastmail; copy the `fileinto` form Fastmail generates for a "Move to" rule:

```sieve
require ["fileinto", "vnd.cyrus.jmapquery"];
if jmapquery text:
{"fromContactGroupId": "urn:uuid:<the News group card's uid>"}
.
{
  fileinto "News";
}
```

### The catch: a card makes them known

In Fastmail, anyone on a card in any address book is a contact: whitelisted from spam and greylisting, suggested as a recipient on the phone, and never matched by "Sender is not a contact". Cyrus's `fromAnyContact` reads every address book, so a second book doesn't keep anyone out of it. The records can hold everyone; the address book should hold only the people the operator knows.

### A layer written from the records

- **Approved contacts and me** become cards in the default address book. Waterway changes only what it owns (`name/full`, `organizations`, `emails`, the photo, `preferredLanguages`) by patch, and leaves phone numbers and anything else as they are. Each record keeps its card's `id`; the card's `uid` is the record's.
- **In the news** is a group card, "News", plus the rule the operator writes once. Their mail goes to News while the Mac is off, and Waterway finds it there. Only a card can be in a group, so a new sender in the news would become a contact to Fastmail (decisions, below).
- **New senders, blocked senders and spammers** have no card, unless the operator wants Blocked and Spammers groups with rules of their own (decisions).
- **The records decide.** The cards follow them, and a card's changes made elsewhere (a name fixed on the phone) are read back only into what Waterway owns.
- **The first time,** existing cards are matched by address so none is made twice. Fastmail keeps whoever is written to in its Autosaved group, so many will be there already. Writing to the operator's address book is a large change, so it asks once, as replacing a database's mail does.
- **The token.** `urn:ietf:params:jmap:contacts` goes in `using` only when the session offers it. A token without Contacts access goes on syncing mail and records, and Settings says what it can't do and what token to make, as it does for sending.

## Tested on the local Stalwart

Stalwart 1.2.4 (`script/stalwart`), as test@example.com, with throwaway scripts, everything they made destroyed again:

- **The records.**
  - An unsubscribed mailbox made and read back unsubscribed.
  - A record written with `Email/set`: the header (`header:X-Waterway-Record:asText`) read back as written, and the JSON attachment downloaded byte for byte. It was its own thread, read, with a `$hasattachment` keyword Stalwart adds.
  - Revision 2 written and revision 1 destroyed in one `Email/set`: both done. `Email/changes` from before the first showed only revision 2 created: what came and went in between doesn't show.
  - Moved to the Inbox, as another app might, it went.
  - `Email/query` for the header (`{"header": ["X-Waterway-Record"]}`, and with a value) found nothing, a minute on too: Stalwart doesn't search custom headers.
  - A word only in the JSON wasn't found by a text search either, while the message's own text and subject were at once.
- **Fastmail's contacts.** Stalwart offers contacts (`maxAddressBooksPerCard` 10, `mayCreateAddressBook`), and JMAP Sieve, metadata and file nodes besides, none of which Fastmail offers. In an address book of its own:
  - Kept as written: `name.full`, `organizations`, two `emails` with `pref` 1 and 2, `preferredLanguages` (`sk`), `keywords`, a group's `members`, and a photo set by blob (under a blob id of the card's own).
  - Refused: a vendor-specific property at the top of a card (`example.com:flags`, `invalidProperties`), though RFC 9553 says to keep them. One inside an email entry was kept. Nothing above depends on them.
  - `ContactCard/query` by `email`, right after, found nothing.

Stalwart's Sieve is a different interface, and `jmapquery` is Cyrus's own, so the rule on a group can only be tested on Fastmail.

## To check on Fastmail

Ideally on an account of its own, not the operator's:

1. The unsubscribed Waterway mailbox: shown or not in Fastmail's web interface, its iPhone app, and Apple Mail over IMAP.
2. A record written with `Email/set`: its header and attachment kept as written, a thread of its own, no notification on the phone, and not run through rules or the spam filter (it isn't delivered, so it shouldn't be).
3. Fastmail's search, on the web and the phone: does a word only in the JSON find the record? If it does, the attachment could go gzipped (decisions).
4. A new revision reusing the picture's blob by its id, after the revision that had it is destroyed.
5. A custom keyword (`waterway_was_archive`) on mail: kept, and not shown in Fastmail's interface.
6. For the cards layer: a token with Contacts access and its session; a card's keywords, a group's members and a photo kept; "sender is in group …" in the rule editor, or the Sieve above, filing mail from a member added a moment before; and whether a card in a second address book makes its sender known (`X-Spam-known-sender: yes`).

## For the operator to decide

1. **The cards layer: now, later or never.** It files News on the server while the Mac is off, keeps approved senders out of Fastmail's spam and suggests them on the phone. It costs a token with Contacts access, a rule written by hand, and writes to the real address book.
2. **Blocked senders and spammers on the server.** With records only, their mail is filed when Waterway next runs, and until then it's in the inbox on the phone. With Blocked and Spammers groups and rules, the server files it, and they become contacts (suggested on the phone, in Fastmail's contacts).
3. **With cards, a new sender in the news.** Only a card can be in the News group, and a card makes them known. Should `⇧N` approve them too, or should they stay a new sender here, with a card anyway?
4. **With cards, cards made or deleted elsewhere.** Should a card added on the phone approve that person here? Should a card deleted there make them a new sender again? And when someone is taken back to New senders here, should only the cards Waterway made be deleted?
5. **The JSON readable or gzipped,** if Fastmail's search finds it (check 3).

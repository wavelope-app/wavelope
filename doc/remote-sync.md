# Keeping all of Waterway's data on the server

Findings for an idea that was in [TASK.md](../TASK.md), "Sync all content remotely" (2026-12-19), decided with the operator in Phase 7.5 (2026-12-20), which built them: what Waterway kept only on this Mac, and how the server holds it. Waterway's own data goes in a mailbox of its own, as messages carrying gzipped JSON, and Fastmail's contacts are a layer over it for what only they can do. The record format and Fastmail's contacts were first tried against the local Stalwart, then against the operator's own Fastmail account (below). [What was built](#built-in-phase-75) differs from this in a few places, said there.

## In short

- **A mailbox of records.** A mailbox, "Waterway", holds one message for each record: a contact with anything worth keeping, my signatures, the language rules and so on. Each message has a header saying what it is and a gzipped JSON attachment, and a picture beside it where there is one.
  - A record changes by being written again as a new message, the old one destroyed, as a draft is now.
  - It needs only the Mail access tokens have already, works on any JMAP server, and runs on code the sync has: mailboxes made by name, messages written with `Email/set`, `Email/changes` and push.
  - It holds everything, blocked senders and spammers too, without anyone becoming a contact in Fastmail.
- **Keywords for where a thread was.** Before the Trash, Blocked or Spam, it's in a few custom keywords on the thread's messages, which go wherever the messages go.
- **Fastmail's contacts.** Only cards can do three things: file mail on the server while the Mac is off (a rule on a contact group), keep known senders out of spam, and suggest them on the phone. Approved contacts and me are written as cards to Fastmail's address book, the people in the news in a News group with a rule the operator pastes into Fastmail once. It needs a token with Contacts access, and is done whenever the token has it. The address book counts as the people the operator knows: a card added there approves them here, one deleted there makes them a new sender again. Blocked senders and spammers are never on a card.

## What only this Mac had

Before Phase 7.5 the sync sent mail's place and keywords and nothing else. Lost with the database, or missing on a second Mac:

- Contacts (`contacts`, `contact_addresses`): name, company, picture (a PNG, 256 pixels at most), addresses in their order (Phase 7.4: no primary, the first is the index card's, the language rule's and, mine, the one mail is sent from), the flags `approved`, `news`, `blocked`, `spam` (a spammer) and `me`, their face's two hues (`face_background`, `face_shirt`) and when they first wrote.
- The language rules (`language_rules`): one for an address (a contact's language, or remembered after writing to someone in a language), a domain or a top-level domain.
- My signatures, one for each language (`signatures`).
- The spellchecker's learned and ignored words (`learned_words`, `ignored_words`), and settings (`settings`): diacritics as you type, full dates, small square images, the theme and the window's place. The theme and the window's place belong to the Mac and stay there.
- Where a thread was (`threads`): before the Trash (`trashed_from`, and when, `trashed_at`), before Blocked (`blocked_from`), before Spam (`spam_from`), and the thread a message was held out of (`held_out_of`).

Already on the server: every drawer is a real mailbox there (Get back to, News, News archive, Read later and Blocked are made by name), along with read, answered, spam and not spam (`$seen`, `$answered`, `$junk`, `$notjunk`), drafts and sent mail. A held message is in Junk or Blocked there while the rest of its server thread is elsewhere, and a new database holds it out again from that as it comes in.

## A mailbox of records

There's precedent: Kolab kept contacts and events as messages in IMAP folders, each marked by an `X-Kolab-Type` header with its data attached, and Apple Notes kept notes in an IMAP folder.

### The records

| Record | What it holds |
|---|---|
| A contact, one each | Its `uid`, name, company, addresses in their order, the flags (approved, in the news, blocked, a spammer, me), face hues, and the picture as a second attachment. |
| Signatures | Mine, one for each language. |
| Language rules | All of them: an address's, a domain's, a top-level domain's. |
| Words | The spellchecker's learned and ignored words. |
| Settings | Diacritics as you type, full dates, up to how big square images are left out. Not the theme or the window's place. |
| The Trash's dates | When each thread in the Trash went there, by its server thread id, so the 30 days count from the same day on every Mac. Entries go as their threads leave the Trash. |
| A tombstone | A contact gone, merged into another (`merged_into` its `uid`) or not, kept for 90 days so every Mac applies it. |

A contact has a record once it has something mail can't give again: approved, blocked, a spammer, in the news, me, edited, merged, or given a picture. A new sender with nothing else is made again from their mail, as before. That keeps it to hundreds of records rather than everyone who has ever written, and a new sender's arrival writes nothing to the server. Their face's hues are picked on each Mac until they have a record. Once a contact has a record it keeps it: taken back to New senders, the record says so, or another Mac would go on having them approved.

The language rules are one record rather than each in its contact's: a rule goes by address, which a merge or a split moves from contact to contact, and Waterway remembers a language for an address no contact has (written to, never heard from).

### A record as a message

- In the mailbox "Waterway", made by name the first time it's needed (as Get back to is) and unsubscribed (`isSubscribed: false`), so IMAP clients that go by subscriptions leave it out. Fastmail's own web interface and iPhone app show it anyway, with nothing unread in it.
- From and to me, read (`$seen`). The subject is "Waterway record" and the text a line saying what the message is for. Neither names the contact, so searching the mail for someone doesn't find their record.
- A header saying what it is: `X-Waterway-Record: contact urn:uuid:…; rev=7` (or `signatures`, `settings` and so on, with their revision).
- The JSON gzipped, as an attachment, `record.json.gz` (`application/gzip`), so no search finds a name in it, whatever a server indexes: the record's type, `uid`, revision, when it changed, which database wrote it, and its fields. A version number in it lets a later Waterway read an earlier one's. `--records` prints them as JSON, for debugging.
- A contact's picture as a second attachment, `picture.png`. A new revision reuses the picture's blob by its id unless the picture changed, so changing a name doesn't upload the picture again.
- Its own Message-ID, `<contact-…-7@waterway.invalid>`, and no In-Reply-To or References, so each record is a thread of its own.

### Changing, finding and deleting

- **Replaced, not edited.** A message can't be edited, so a change writes revision n+1 and destroys revision n in the same `Email/set`, as a draft's revisions are. If the write goes through and the destroy doesn't, the next read finds two: the higher revision counts, and the lower is destroyed.
- **Two Macs at once.** Both may write revision 8 of the same record from 7. The later `updated` wins, then the database's id, so every Mac picks the same one, and the other is destroyed. A change here not written yet goes after one from the server, as the next revision. One person on two Macs rarely edits the same contact on both before they sync, so a field-by-field merge isn't worth it.
- **A database that never wrote a record** (a new Mac, a database put back on a new account) takes the server's, mine and the singletons too: its defaults don't overwrite what the account has.
- **The same person twice.** Two Macs may each make a record for one address (both approved the same new sender before syncing). An address is one contact's, so the record with the lower `uid` keeps it, and the other becomes a tombstone merged into it.
- **Recognised by the header, wherever it is.** The sync keeps every message's header section already (`emails.headers`), so a message with `X-Waterway-Record` is a record, never mail, in any mailbox. Moved out by another app (archived on the phone), it's moved back. Mail in a mailbox Waterway doesn't know comes in to the archive (`place_on_server`), so this check comes before that. Searching the server for the header doesn't work on Stalwart (below), so it's found as it's read, not by a query.
- **Deleted only by a tombstone.** A record that's simply gone (the folder deleted in Fastmail's web, a message destroyed by another app) isn't a deletion: the Mac that has it writes it again. Only a tombstone deletes or merges a contact elsewhere.

### The sync's side

- **First sync.** It reads the records (`Email/query` in the Waterway mailbox) before any mail, so a blocked sender's mail is filed as theirs as it comes in, not refiled after.
- **After that.** `Email/changes` and push bring records as they bring mail, and records are written as the queue is sent.
- **A record from another Mac changes the contact only.** That Mac moved the mail already, and the moves come in as another app's do. The flags then file what comes in later.
- **Locally.** A table of records (`records`), each with its `uid`, revision, the server message's id and the fields it last wrote or read. Triggers on the tables a record is made from mark it as changed, in the transaction that changed them, so no way of changing a contact is missed. The sync writes a record's current state, not a diff, so several changes to a contact before a sync are one write, and one whose fields come out as they were writes nothing.
- **Restoring.** A database put back to an earlier state writes that state as the next revision of every record, so going back to before a merge brings the merged contacts back on the server too, and a contact made since is a tombstone. The restore's `reconcile` keeps the table's revisions and server ids from the database it replaced, as it does the queue (the store skill).
- **The cost.** Every change is a new message and a destroyed one, and each is pushed to every client the account has. That's fine for the few a minute that sorting contacts makes. A merge of many contacts writes as many tombstones.

### Keywords for where a thread was

Before the Trash, Blocked or Spam, it's a fixed set of keywords on the thread's messages (`waterway_trashed_from_archive`, `waterway_blocked_from_later`, `waterway_spam_from_inbox` and so on, one for each drawer each can come from, without the `$` that starts the registered ones). Three sets, not one, as a thread in Blocked can go to the Trash and still go back to where it was before Blocked. They go wherever the messages go, where a record keyed by a message would be left behind when the mail is destroyed. Cyrus allows 128 user flags per mailbox (`MAX_USER_FLAGS` in [`mailbox.h`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/mailbox.h)), and a [2012 post on info-cyrus](https://lists.andrew.cmu.edu/pipermail/info-cyrus/2012-May/036162.html) says a slot isn't freed once used. A fixed handful is safe; a keyword per contact or per date isn't. When a thread went to the Trash is the Trash's dates record's.

## Fastmail's contacts, for what only cards do

### What Fastmail offers

- **The API.** [fastmail.com/dev](https://www.fastmail.com/dev/) lists its scopes: core, mail, submission, vacation response, contacts (`urn:ietf:params:jmap:contacts`: AddressBook and ContactCard, "to read and manage a user's contacts", with no read-only variant) and Masked Email. Calendars are CalDAV only for now and files WebDAV only. Sieve isn't offered at all.
- **Contacts over JMAP** ([RFC 9610](https://www.rfc-editor.org/rfc/rfc9610.html); cards are [JSContact, RFC 9553](https://www.rfc-editor.org/rfc/rfc9553.html)). A card is in one address book or more (`addressBookIds`), and one book is the default (`isDefault`). `ContactCard/changes` and push work as mail's do. A photo is uploaded as a blob and set as `media` of kind `photo`. A card fits a Waterway contact: `name.full`, `organizations`, `emails` (in their order by `pref`, the first 1), `preferredLanguages` (`sk` for `sk_SK`) and `keywords`. A group is a card with `kind: "group"` and `members`, keyed by the members' `uid`.
- **One address book.** The operator's account has one, "Personal", the default, and Fastmail's Autosaved group in it; its session says `mayCreateAddressBook: false`, so Waterway can't make a second one, and doesn't need to.
- **Contacts are Fastmail's allow list** ([Improving spam protection](https://www.fastmail.com/help/receive/stopspam.html), [Spam filtering](https://www.fastmail.com/help/articles/360060591413/spam-filtering/)). "Emails that come from senders in your contact list will not get flagged as spam. They avoid greylisting and get a spam score of 0." "Entries in a shared contact group are also included." There's no separate Trusted Senders list.
- **Its own Block** ([Filters & Rules](https://www.fastmail.com/help/articles/1500000278122)). Actions → Block on a message in the web interface, or an address or a whole domain under Settings → Filters & Rules → Blocked senders. Their mail is moved to the Trash as it comes in, checked first, before spam, address actions and rules, and blocking someone deletes their contact. It isn't in the API: Waterway can neither add someone to it as `e` blocks them nor see who was blocked on the phone, only their mail arriving in the Trash, which looks like mail deleted on the phone before Waterway saw it. And the Trash isn't Waterway's Blocked, which keeps their mail. So Waterway's Blocked isn't built on it; it's still there on the phone for anyone who must go at once, their mail then in Waterway's Trash.
- **Rules are edited only in Fastmail's web settings.** "Edit custom Sieve code", under Settings → Filters & Rules, leaves editable areas between four blocks Fastmail generates ([Using Sieve scripts](https://www.fastmail.com/help/articles/1500000280481/using-sieve-scripts-in-fastmail/)). There's no API for them: [fastmail-sieve](https://github.com/hugoh/fastmail-sieve) uses the private `SieveBlocks/get` and `SieveBlocks/set` methods with a web session's token and cookie, says API tokens have no Sieve scope, and notes Fastmail's terms forbid unpublished APIs. Waterway can't write a rule, then: the operator pastes it once, and Settings has it ready to copy.
- **Rules can depend on contacts.** The rule editor has "Sender is not a contact" ([Screening emails](https://www.fastmail.com/help/articles/8661280554511/screening-emails/)). Fastmail's server is Cyrus, and Cyrus's `Email/query` has filters on contacts ([`jmap_mail_query.c`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/jmap_mail_query.c)): `fromContactCardUid`, `fromContactGroupId` and `fromAnyContact`, with `to`, `cc` and `bcc` forms. A group is found by its card's `uid`. Its members' addresses are read from every address book the account can reach, each time a filter runs, delivery included (`lmtpd`, through Sieve's `vnd.cyrus.jmapquery`). A rule that names a group follows its members as they change. Fastmail's Sieve names a folder after `INBOX.` (["How to use Sieve"](https://www.fastmail.help/hc/en-us/articles/360060591373)), and files mail for one it doesn't find in the Inbox. The rule, as Settings has it:

```sieve
require ["fileinto", "vnd.cyrus.jmapquery"];
if jmapquery text:
{"fromContactGroupId": "urn:uuid:<the News group card's uid>"}
.
{
  fileinto "INBOX.News";
}
```

- **Spam's learning.** Moving mail into or out of Spam reaches the server as it should: `x` moves the thread to Junk with `$junk` (and a spammer's later mail that got past the filter as it comes in), Not spam moves it out with `$notjunk`. Fastmail's help says its filter learns from moves into and out of Spam "in the Fastmail web interface and/or Fastmail mobile app", that "there's no way to use our spam reporting system directly from a mail client", and offers folders it scans daily, "learn as spam" or "as not spam", instead. It doesn't mention JMAP or the keywords, which RFC 8621 says clients should set to train a filter. Whether Waterway's moves teach Fastmail's filter is unknown; the operator left it as it is.

### The catch: a card makes them known

In Fastmail, anyone on a card in any address book is a contact: whitelisted from spam and greylisting, suggested as a recipient on the phone, and never matched by "Sender is not a contact". Cyrus's `fromAnyContact` reads every address book, so a second book wouldn't keep anyone out of it even where one could be made. The records hold everyone; the address book holds only the people the operator knows.

### A layer written from the records and read back

- **Approved contacts and me** are cards in the default address book. Waterway changes only what it owns (`name/full`, `organizations`, `emails`, the photo, `preferredLanguages`) by patch, and leaves phone numbers and anything else as they are. A card Waterway makes has the record's `uid`; the database keeps which card is whose (`cards`).
- **In the news** is a group card, "News", its members the cards of those in the news, plus the rule the operator pastes once. Their mail goes to News while the Mac is off, and Waterway finds it there. `⇧N` approves a new sender as it puts them in the news (as it did already), so only someone approved is ever in the group.
- **New senders, blocked senders and spammers** have no card. With records only, a blocked sender's or a spammer's mail is filed when Waterway next runs, and until then it's in the inbox on the phone.
- **A card added elsewhere approves them here** (on the phone, in Fastmail's web, by Fastmail's Autosaved group as the operator writes to someone from the phone, and the cards already there the first time): the address book is a list of the people the operator knows, as mail sent from another app already approves whoever it went to. An address on it that no contact has is a new contact, approved, with the card's name. A blocked sender or a spammer here stays as they are.
- **A card deleted elsewhere makes them a new sender again** (by hand, or by Fastmail's own Block, which deletes the card), unless an address of theirs is still on another card. Me never.
- **A card made elsewhere that's one contact's is kept in step** (decided after the phase was merged: the operator's own card, made by Fastmail's Autosaved group with one address, didn't get the two others merged into Me). When all its addresses are one approved contact's, or mine, and they have no other card, it's theirs: what they lack here is taken from it first, then Waterway writes what it owns on it as on its own, around what's there (an address's labels kept, a name's parts unless the name changed, other media), and takes off only what it put there. A card with two contacts' addresses is left as it is.
- **Leaving Approved here deletes the cards Waterway made** (taken back to New senders, blocked, made a spammer), and takes them out of the News group. A card made elsewhere stays, no longer written to, phone numbers and notes with it, so Fastmail still counts them a contact (past its spam filter, suggested on the phone) until the operator deletes it there. It doesn't approve them here again: only a card added, or an address added to one, approves.
- **The rest is the records'.** A name or a company fixed on the phone, or a photo, is read back into the contact; the card's other fields stay Fastmail's.
- **The first time,** existing cards are matched by address so none is made twice. Settings asked once before writing at first; the operator then made it the default (migration 28 forgets the answer and reads the address book whole again).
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

## Checked on Fastmail (2026-12-20)

On the operator's own account, with a token of its own for the checks (Email, Submission and Contacts), by throwaway scripts that destroyed what they made. The operator looked at what they could see on the web and the phone.

1. **The Waterway mailbox,** made unsubscribed, read back unsubscribed, and shown all the same in the sidebar of Fastmail's web interface and in its iPhone app. Apple Mail wasn't checked (the operator doesn't use it).
2. **A record written with `Email/set`:** its header read back as written, both attachments there by name (`record.json.gz`, `picture.png`), the gzipped JSON downloaded byte for byte, read (`$seen`), a thread of its own. No notification on the phone. It isn't delivered, so neither rules nor the spam filter see it.
3. **Search** (`Email/query`'s `text`): a name only in the JSON found nothing, and the message's own line found it. The web's and the phone's search weren't tried.
4. **A new revision reusing the picture's blob:** revision 2 written with revision 1's picture blob and revision 1 destroyed in the same `Email/set`, then revision 3 from revision 2 the same way; revision 3's picture downloaded byte for byte.
5. **A custom keyword** (`waterway_trashed_from_archive`) kept on a message, and nothing shown for it in Fastmail's web interface.
6. **Cards,** a person and a group in the default address book, as Waterway writes them: the `uid`, `name.full`, the company, both addresses in their `pref` order, the language (`sk`) and the photo kept; the photo read back under a blob of the card's own, byte for byte; the group's `kind` and `members` (by `uid`) kept. A patch of the whole of what Waterway owns, `organizations` and `preferredLanguages` set to null, read back as written. `ContactCard/changes` listed both as created, and `ContactCard/query` answered (`canCalculateChanges` false).
7. **The rule on the News group: not checked.** `Email/query` refuses `fromContactGroupId` (`invalidArguments`) by the group's `uid` or its id, and asking for Cyrus's capability (`https://cyrusimap.org/ns/jmap/mail`) is refused (400). Only mail delivered with the rule pasted in Fastmail can show it works.

## Built in Phase 7.5

As above, with these choices made in building it:

- **Records** (`store/records.rs`, `sync/records.rs`, migration 26). A trigger on each table a record is made from marks it changed. A record from the server is kept as the server's JSON, so what this Mac doesn't know (the Trash's dates for threads not here yet) goes on being written. A tombstone is applied before the records it merged into. A change here that isn't written when another Mac's revision comes goes after it, unless the two agree. When two contacts have the same address, the one changed later keeps it, the lower `uid` on a tie. A record's message destroyed on the server by another app is written again, as the next revision. `--records` prints them. The backfill and the first sync's count leave the Waterway mailbox out.
- **Where a thread was** goes in `waterway_trashed_from_<mailbox>`, `waterway_blocked_from_…` and `waterway_spam_from_…`, set with the move and read as mail comes in.
- **A restore** writes the restored state as the next revision of every record, a contact made since as a tombstone (`reconcile_records`).
- **Cards** (`store/cards.rs`, `sync/cards.rs`, migrations 27 and 28): written whenever the token reaches the address book, after its first read. A name in parts (Fastmail's Autosaved cards have no `full`) is read given name first unless the card says its parts are in order (`isOrdered`). A card's addresses as last read decide what approves, so only an address new on a card made elsewhere approves, and taking someone back to New senders here sticks while their card stays. A person made from a card goes by the card's name. Fastmail gives a photo a blob of its own: it's read once, and not taken as a new picture when it's the one Waterway wrote.
- **The rule** names `INBOX.News`.

## Decided with the operator (Phase 7.5)

1. **The cards layer: now**, built with the records.
2. **Blocked senders and spammers: records only.** Fastmail's own Block was looked at and doesn't fit (above). A group and a rule for them would file their mail on the server, but make them contacts to Fastmail.
3. **`⇧N` on a new sender approves them**, as HEY's screening in to The Feed does: they get a card in the News group. It did already.
4. **Cards made or deleted elsewhere:** one added approves them here; one deleted makes them a new sender again, unless an address of theirs is on another card; leaving Approved here deletes the cards Waterway made, and leaves the ones made elsewhere (the operator first chose every card, then went back to this). After the merge: a card made elsewhere that's one approved contact's is kept in step, never deleted.
5. **The JSON gzipped**, always.
6. **Spam stays as it is** (`$junk` and `$notjunk` with the moves), unchecked.
7. **No question before writing the address book** (after the merge): it's kept whenever the token reaches it.

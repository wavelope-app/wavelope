# Keeping all of Waterway's data on the server

Findings for [TASK.md](TASK.md)'s "Sync all content remotely" (2026-12-19): what Waterway keeps only on this Mac, where Fastmail could hold each piece, and whether rules on the server should file the mail. Nothing here is built. Only the local Stalwart was tested; nothing was tried against Fastmail itself.

## In short

Fastmail offers its contacts over JMAP (RFC 9610), and a card holds nearly all of a Waterway contact. Fastmail can also file mail by a contact group's members as it arrives, through a rule written once by hand; Waterway then only has to keep the group's members up to date. The catch is that Fastmail treats anyone on a card as known: their mail is never spam and skips greylisting, and "Sender is not a contact" no longer matches them. So only people the operator knows go into Fastmail's address book. Approved contacts and me become cards, and News becomes a group with a rule. New senders stay off the server. Blocked senders and spammers are a decision (below). Signatures, language rules and the spellchecker's words would go in a document kept as a message, and where a thread was before Trash, Blocked or Spam in a few custom keywords.

## What stays on this Mac today

The sync sends mail's place and keywords and nothing else (README, Syncing with a JMAP server: "Contacts (approved, blocked, a spammer, in the news) stay on this Mac"). Lost with the database, or missing on a second Mac:

- Contacts (`contacts`, `contact_addresses`): name, company, picture (a PNG, 256 pixels at most), addresses with the primary first, the flags `approved`, `news`, `blocked`, `spam` (a spammer) and `me`, their face's two hues (`face_background`, `face_shirt`) and when they first wrote.
- A contact's language: a rule for each of their addresses in `language_rules`, with the rules for domains and top-level domains.
- My signatures, one for each language (`signatures`).
- The spellchecker's learned and ignored words (`learned_words`, `ignored_words`), and settings (`settings`): diacritics as you type, full dates, the theme and the window's place. The theme and the window's place belong to the Mac and should stay there.
- Where a thread was (`threads`): before the Trash (`trashed_from`, and when, `trashed_at`), before Blocked (`blocked_from`), before Spam (`spam_from`), and the thread a message was held out of (`held_out_of`).

Already on the server: every drawer is a real mailbox there (Get back to, News, News archive, Read later and Blocked are made by name), along with read, answered, spam and not spam (`$seen`, `$answered`, `$junk`, `$notjunk`), drafts and sent mail. A held message is in Junk or Blocked there while the rest of its server thread is elsewhere, so a new database could probably work holding out again from that.

## What Fastmail offers

- **The API.** [fastmail.com/dev](https://www.fastmail.com/dev/) lists its scopes: core, mail, submission, vacation response, contacts (`urn:ietf:params:jmap:contacts`: AddressBook and ContactCard, "to read and manage a user's contacts", with no read-only variant) and Masked Email. Calendars are CalDAV only for now and files WebDAV only. Sieve isn't offered at all.
- **Contacts over JMAP** ([RFC 9610](https://www.rfc-editor.org/rfc/rfc9610.html); cards are [JSContact, RFC 9553](https://www.rfc-editor.org/rfc/rfc9553.html)). A card is in one address book or more (`addressBookIds`), one book is the default (`isDefault`), and `ContactCard/changes` and push (a StateChange for `ContactCard`) work as `Email/changes` does. A photo is uploaded as a blob and set as `media` of kind `photo` by its `blobId`; the server must refuse a blob that isn't an image. `ContactCard/query` filters by `email`, `inAddressBook`, `kind`, `hasMember` and `text`, among others.
- **A card fits a Waterway contact.** The name goes in `name.full` (Fastmail's own may have only `name.components`), the company in `organizations`, and the addresses in `emails`, the primary with `pref: 1` and the others after it. The language goes in `preferredLanguages`, as a BCP 47 tag (`sk` for `sk_SK`). `keywords` is a set of strings (vCard's CATEGORIES). A group is a card with `kind: "group"` and `members`, keyed by the members' `uid`. RFC 9553 asks servers to keep vendor-specific properties (`example.com:name`), but see Stalwart below.
- **Contacts are Fastmail's allow list** ([Improving spam protection](https://www.fastmail.com/help/receive/stopspam.html), [Spam filtering](https://www.fastmail.com/help/articles/360060591413/spam-filtering/)). "Emails that come from senders in your contact list will not get flagged as spam. They avoid greylisting and get a spam score of 0." `X-Spam-known-sender: yes` keeps such mail out of Spam. "Entries in a shared contact group are also included." There's no separate Trusted Senders list.
- **Its own Blocked senders** ([Filters & Rules](https://www.fastmail.com/help/articles/1500000278122)) moves their mail to the Trash, and blocking someone deletes their contact. It's checked first, then spam, then address actions, then rules. It isn't in the API, and the Trash isn't Waterway's Blocked, so it doesn't fit.
- **Rules are edited only in Fastmail's web settings.** "Edit custom Sieve code", under Settings → Filters & Rules, leaves editable areas between four blocks Fastmail generates ([Using Sieve scripts](https://www.fastmail.com/help/articles/1500000280481/using-sieve-scripts-in-fastmail/)). Rules can be exported and imported as JSON by hand. There's no API for them: [fastmail-sieve](https://github.com/hugoh/fastmail-sieve) uses the private `SieveBlocks/get` and `SieveBlocks/set` methods with a web session's token and cookie, says API tokens have no Sieve scope, and notes Fastmail's terms forbid unpublished APIs. Waterway can't write a rule, then: the operator writes it once.
- **Rules can depend on contacts.** The rule editor has "Sender is not a contact" ([Screening emails](https://www.fastmail.com/help/articles/8661280554511/screening-emails/), which uses it to screen unknown senders into a folder). Fastmail's server is Cyrus, and Cyrus's `Email/query` has filters on contacts ([`jmap_mail_query.c`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/jmap_mail_query.c)): `fromContactCardUid`, `fromContactGroupId` and `fromAnyContact`, with `to`, `cc` and `bcc` forms. A group is found by its card's `uid`, and its members' addresses are read from every address book the account can reach each time a filter runs, delivery included (`lmtpd`, through Sieve's `vnd.cyrus.jmapquery`). A rule that names a group follows its members as they change. It's unconfirmed whether the editor offers "sender is in group …". A custom Sieve block should do it either way (a sketch, untested on Fastmail; copy the `fileinto` form Fastmail generates for a "Move to" rule):

```sieve
require ["fileinto", "vnd.cyrus.jmapquery"];
if jmapquery text:
{"fromContactGroupId": "urn:uuid:<the News group card's uid>"}
.
{
  fileinto "News";
}
```

- **Custom keywords on mail are fine in small numbers.** Cyrus allows 128 user flags per mailbox (`MAX_USER_FLAGS` in [`mailbox.h`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/mailbox.h)), and a [2012 post on info-cyrus](https://lists.andrew.cmu.edu/pipermail/info-cyrus/2012-May/036162.html) says a slot isn't freed once used. A fixed handful is safe; a keyword per contact or per date isn't.

## The catch: a card makes them known

Everyone who has written is a Waterway contact, but in Fastmail anyone on a card in any address book is a contact: whitelisted from spam and greylisting, suggested as a recipient on the phone, and never matched by "Sender is not a contact". Cyrus's `fromAnyContact` reads every address book, so a second book doesn't keep anyone out of it. Fastmail's address book should hold only the people the operator knows.

## Where each piece would go

| Waterway | On the server |
|---|---|
| Approved contacts, and me | Cards in the default address book. Waterway updates only what it owns (`name/full`, `organizations`, `emails`, the photo, `preferredLanguages`) by patch, and leaves phone numbers and anything else as they are. |
| In the news | A group card, "News", with a rule the operator writes once that moves its members' mail into the News mailbox. Their mail goes to News while the Mac is off, and Waterway finds it there. |
| New senders | Nothing. "Not a contact" is what a new sender is, and Fastmail's spam filter goes on judging their mail. |
| Blocked, spammers | A decision, below. |
| Signatures, language rules for domains and top-level domains, learned and ignored words, diacritics, full dates | One JSON document, kept as a message with it attached in a mailbox of Waterway's own (unsubscribed), replaced as it changes, the old one destroyed, as drafts are. The theme and the window's place stay on the Mac. |
| Where a thread was before the Trash, Blocked or Spam | A fixed set of keywords on its messages (`waterway_was_archive`, `waterway_was_later` and so on, one for each drawer; no `$`, which starts the registered ones), well under the limit. |
| When a thread went to the Trash | Nothing: a date would be a new keyword each day. A new database counts 30 days from when it first sees a thread in the Trash. |
| A face's two hues | The document (they must stay unique together), or a new database draws new faces. |

## Building it

- Name `urn:ietf:params:jmap:contacts` in `using` only when the session offers it. A token made without Contacts access goes on syncing mail, and Settings says what it can't do and what token to make instead, as it does for sending.
- Keep each contact's card (`id`, `uid`) in a table of its own, and the address book's and the cards' states with the others in `sync_state`. Follow `ContactCard/changes` and `AddressBook/changes` as mail's changes are followed, and ask the push for those types too.
- Queue a contact's changes in the transaction that makes them, as mail's are. `pending_changes` is keyed by a message (`email_id NOT NULL`), so contacts need a queue of their own, and the restore's `reconcile` has to keep it in step (the store skill).
- Two cards can share an address in Fastmail, while one address is one contact's here: the first card (or the one whose `pref` is lowest) has it, and the operator merges the others with `m`. A merge here destroys the others' cards after their addresses join the first's. Their phone numbers and the rest go with them unless they're carried over.
- A card added on the phone or the web is an approved contact here, and one deleted there is a new sender again (blocking in Fastmail's web deletes the card too, and moves the mail to the Trash, which Waterway sees as another app's move).
- The first sync meets an address book that's already full (Fastmail keeps whoever is written to in its Autosaved group). People already on cards become approved, and Waterway's approved contacts not there become cards. It's a large change to the operator's address book, so it asks once, as replacing a database's mail does.

## Tested on the local Stalwart

Stalwart 1.2.4 (`script/stalwart`) offers contacts (`maxAddressBooksPerCard` 10, `mayCreateAddressBook`), and JMAP Sieve (`urn:ietf:params:jmap:sieve`, RFC 9661), metadata and file nodes besides, none of which Fastmail offers. With a throwaway script, as test@example.com, an address book of its own was made and destroyed again with its cards:

- Kept as written: `name.full`, `organizations`, two `emails` with `pref` 1 and 2, `preferredLanguages` (`sk`), `keywords`, a photo uploaded as a PNG blob and set by its `blobId` (it came back under a blob id of the card's own), and a group card's `members`.
- Refused: a vendor-specific property at the top of a card (`example.com:flags`, `invalidProperties`), though RFC 9553 says to keep them. One inside an email entry (`emails/e1/example.com:x`) was kept. Cyrus keeps unknown properties in a vCard `JSPROP` ([`jscontact.c`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/jscontact.c)), so Fastmail may, but nothing should depend on them: keywords and groups do the work.
- `ContactCard/query` by `email`, right after the cards were made, found nothing. Not looked into: the sync would follow changes, not query.

Stalwart's Sieve is a different interface, and `jmapquery` is Cyrus's own, so the rule on a group can't be tested here: only on Fastmail.

## To check on Fastmail

Ideally on an account of its own, not the operator's:

1. A token made with Contacts access: the session's contacts capability and its account's (`mayCreateAddressBook`, `maxAddressBooksPerCard`).
2. A card's `keywords`, a group's `members`, a photo set by blob, and a vendor-specific property: kept as written?
3. The rule editor: is there "sender is in group …"? If not, does the custom Sieve above file mail from a group's member, and does a member added a moment ago count for the next message?
4. Whether a card in a second address book makes its sender known (`X-Spam-known-sender: yes`).
5. A custom keyword (`waterway_was_archive`) set on a message: kept, and not shown in Fastmail's interface?

## For the operator to decide

1. **Blocked and spammers.**
   - Option (a): kept on the Mac and in the document. Their mail reaches the inbox on the phone until Waterway runs and moves it.
   - Option (b): "Blocked" and "Spammers" groups, with rules moving their mail into Blocked and Spam. They become contacts: suggested on the phone and listed in Fastmail's contacts. (Their spam score of 0 doesn't matter, as the rule files their mail anyway.)
2. **A new sender in the news.** Only a card can be in the News group, and a card makes them known. Should `⇧N` approve them too, or should a keyword on their card say they're still a new sender here?
3. **Approved, moved back to New senders.** Taking someone out of "contacts" on the server means deleting their card, phone numbers and all. Ask first, or never delete one Waterway didn't make?
4. **The first sync.** Should it ask before it writes to the address book (see Building it)?

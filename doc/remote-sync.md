# Keeping Wavelope's data on the server

How the server holds what isn't mail, why it's done this way, and what was found on Fastmail and Stalwart. Decided with the operator and built on 2026-12-20 (`store/records.rs`, `sync/records.rs`, `store/cards.rs`, `sync/cards.rs`, migrations 26 to 29).

## In short

- **Records.** A mailbox, "Wavelope", has one message for each record, with a header saying what it is and gzipped JSON attached. It needs only Mail access, works on any JMAP server and holds everything, blocked senders and spammers too.
- **Keywords** on a thread's messages say where it was before the Trash, Blocked or Spam.
- **Cards.** Approved contacts and I are also cards in Fastmail's address book, for the three things only cards do: file mail while the Mac is off, keep known senders out of spam, and suggest them on the phone.

The theme and the window's place belong to the Mac and stay there.

## The records

| Record | What it holds |
|---|---|
| A contact, one each | Its `uid`, name, company, addresses in their order, the flags (approved, in the news, blocked, a spammer, me), face hues, and the picture as a second attachment |
| Signatures | Mine, one for each language |
| Language rules | An address's, a domain's, a top-level domain's |
| Words | The spellchecker's learned and ignored words |
| Settings | Diacritics as you type, full dates, up to what size square images are left out |
| The Trash's dates | When each thread went there, by its server thread id, so every Mac counts the 30 days from the same day |
| A tombstone | A contact gone, or merged into another (`merged_into`), kept 90 days so every Mac applies it |

- **A contact has a record** once it has something mail can't give again: approved, blocked, a spammer, in the news, me, edited, merged or given a picture. It keeps it from then on, or another Mac would go on having someone approved who no longer is. A new sender alone writes nothing.
- **Language rules are one record** because a rule goes by address, which a merge moves between contacts, and one may be for an address no contact has.

### As a message

- The mailbox is made by name when first needed, and unsubscribed.
- From and to me, read, with the subject "Wavelope record". Neither the subject nor the text names the contact, so a search for someone doesn't find their record.
- `X-Wavelope-Record: contact urn:uuid:…; rev=7` says what it is. The app was called Waterway before, and its header, mailbox and keywords are still read: see [rename.md](rename.md). `record.json.gz` has the fields, a format version, the revision, when it changed and which database wrote it. A picture is `picture.png`.
- Its own Message-ID, `<contact-…-7@wavelope.invalid>`, and no References: a thread of its own.

### Rules

- **Replaced, not edited.** A change writes revision n+1 and destroys n in the same `Email/set`, reusing the picture's blob. If both are found, the higher counts and the other is destroyed.
- **Two Macs at once.** The later `updated` wins, then the database's id. A change here not written yet goes after the server's, as the next revision, unless they agree. There's no merge field by field.
- **A new database** takes the server's records. Its defaults never overwrite them.
- **One address, two contacts.** The one changed later keeps it, the lower `uid` on a tie.
- **The header alone makes no record,** since anyone can write it on mail they send. A message is one only if its id is known here already, or it's in the records' mailbox and has no field a server writes as it delivers mail (`Return-Path`, `Delivered-To`, `X-Delivered-To`, `Authentication-Results`). Anything else is mail and changes nothing.
- **A known record moved** to another mailbox is moved back. One moved before a new Mac first syncs is mail to that Mac. Records are found as they're read, since Stalwart doesn't search custom headers.
- **One that can't be read** (damaged, or a later format) is logged and passed over.
- **Only a tombstone deletes.** A record that's simply gone from the server is written again.
- **Read before the mail** on a first sync, tombstones first, so a blocked sender's mail is filed as theirs when it comes in.
- **A record changes the contact, not mail.** The Mac that made the change moved the mail already.
- **Triggers** mark a record changed in the transaction that changed it. The sync writes its current state, and nothing if the fields come out the same.
- **Unknown data is kept.** The server's JSON is stored, so the Trash's dates for threads not here yet go on being written. A date is forgotten once its mail leaves the Trash.
- **A restore** writes the restored state as the next revisions, and a contact made since as a tombstone (`reconcile_records`).

## Keywords for where a thread was

`wavelope_trashed_from_…`, `wavelope_blocked_from_…` and `wavelope_spam_from_…`, one for each drawer. There are three sets because a thread in Blocked can go to the Trash and still go back to where it was before Blocked. The set is small and fixed on purpose: Cyrus allows 128 user flags per mailbox ([`mailbox.h`](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/mailbox.h)) and [doesn't free one once used](https://lists.andrew.cmu.edu/pipermail/info-cyrus/2012-May/036162.html), so never a keyword per contact or date.

## Fastmail's contacts, for what only cards do

### What Fastmail offers

- **The API** ([fastmail.com/dev](https://www.fastmail.com/dev/)): core, mail, submission, vacation response, contacts and Masked Email. No calendars, files or Sieve.
- **Contacts** ([RFC 9610](https://www.rfc-editor.org/rfc/rfc9610.html), cards as [RFC 9553](https://www.rfc-editor.org/rfc/rfc9553.html)). The operator's account has one address book and can't make another.
- **Contacts are the allow list** ([spam protection](https://www.fastmail.com/help/receive/stopspam.html)): no greylisting and a spam score of 0. There's no separate list.
- **Its own Block** ([Filters & Rules](https://www.fastmail.com/help/articles/1500000278122)) moves mail to the Trash and deletes the contact. It isn't in the API, so Wavelope's Blocked isn't built on it.
- **Rules are edited only in its web settings** ([Sieve](https://www.fastmail.com/help/articles/1500000280481/using-sieve-scripts-in-fastmail/)). [fastmail-sieve](https://github.com/hugoh/fastmail-sieve) uses private methods with a web session's cookie, and notes that Fastmail's terms forbid unpublished APIs. So the operator pastes the rule once.
- **Rules can go by a contact group.** Fastmail runs Cyrus, whose [`Email/query` filters](https://github.com/cyrusimap/cyrus-imapd/blob/master/imap/jmap_mail_query.c) have `fromContactGroupId`, read at delivery through `vnd.cyrus.jmapquery`, so the rule follows the group's members. Folders are named after `INBOX.`, and mail for a folder it doesn't find goes to the Inbox:

```sieve
require ["fileinto", "vnd.cyrus.jmapquery"];
if jmapquery text:
{"fromContactGroupId": "urn:uuid:<the News group card's uid>"}
.
{
  fileinto "INBOX.News";
}
```

- **Spam's learning.** Fastmail's help says its filter learns from moves in its own web and phone apps, and doesn't mention JMAP. Whether `$junk` and `$notjunk` teach it is unknown.

### A layer written from the records and read back

Anyone on a card is known to Fastmail: past its spam filter and suggested on the phone. So the address book holds only people the operator knows.

- **Approved contacts and me** are cards. Wavelope patches only the name, company, addresses, language and photo. A card it makes has the record's `uid`.
- **News** is a group card with a fixed `uid`. `⇧N` approves, so only someone approved is in it.
- **New senders, blocked senders and spammers** never have a card. Their mail is filed when Wavelope next runs, and is in the inbox on the phone until then.
- **A card or address added elsewhere approves,** unless that person is blocked or a spammer here. An address no contact has makes a new contact.
- **A card deleted elsewhere makes them a new sender,** unless an address of theirs is on another card. Never me.
- **A card made elsewhere is kept in step** when all its addresses are one approved contact's, or mine, and they have no other card. What they lack is taken from it first. It's never deleted. One with two contacts' addresses is left alone.
- **Leaving Approved** deletes only the cards Wavelope made. A card that stays doesn't approve them again; only one added, or an address added to one, does.
- **Names in parts** read given name first unless the card says they're in order (`isOrdered`): Fastmail keeps the surname first without saying so.
- **Photos.** Fastmail gives a photo a blob of its own, so it's read once and not taken as a new picture when it's the one Wavelope wrote.
- **Without asking.** The address book is kept whenever the token reaches it. A token that doesn't goes on syncing mail and records, and Settings says so.

## Checked on Fastmail (2026-12-20)

On the operator's account, with a token of its own; everything made was destroyed again.

- **The mailbox** shows in Fastmail's web and iPhone app though it's unsubscribed.
- **A record** reads back as written, byte for byte, with no notification on the phone. A new revision can reuse the picture's blob after the old one is destroyed.
- **Search** (`Email/query`'s `text`) doesn't find a name in the JSON. The web's and phone's own search weren't tried.
- **A custom keyword** is kept and not shown.
- **Cards**, a person's and a group's, read back as written and are listed by `ContactCard/changes`.
- **Not checked: the News rule.** `Email/query` refuses `fromContactGroupId`, and Cyrus's capability is refused too. Only mail delivered with the rule pasted can show it works.

## Checked on Stalwart (1.2.4)

- Records work the same. `Email/changes` leaves out what came and went in between, and `Email/query` for the header finds nothing.
- Cards are kept as written, but a vendor property at the top of one is refused (`invalidProperties`), though RFC 9553 says to keep it. `ContactCard/query` by `email` right after a write finds nothing.
- Its Sieve has no `jmapquery`, so the News rule can be tested only on Fastmail.

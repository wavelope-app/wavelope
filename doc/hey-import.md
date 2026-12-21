# Importing HEY's export

Phase 7.8 (2026-12-21): HEY's export imported into the account Waterway syncs with (`--import`, README.md, Importing from HEY), and compared with Fastmail's own import of it.

## What HEY's export has

HEY exports one mbox file with all the mail and its attachments, and the contacts as a vCard, apart ([HEY: Can I export my email, contacts, or calendars?](https://help.hey.com/article/730-can-i-export-my-email-and-contacts)). The operator's (2,255 messages, February 2025 to December 2026, 228 MB) was gone through:

- **Nothing of HEY's boxes.** No field says Imbox, The Feed, Paper Trail, Set Aside, Reply Later or the Screener, nor screened out; no labels, no folders. No message has `Status` or `X-Status`: no read state either. Someone who moved from HEY to Fastmail found the same ([dev.to](https://dev.to/borama/moving-from-hey-to-fastmail-phe)): the boxes are lost.
- **Mine is HEY's copy of what I sent:** 141 messages from my address with no `Delivered-To` nor `X-Original-To` (everything that came has one), none with a Bcc field. The mail was delivered to several addresses (`Delivered-To`), all taken as mine.
- **Every message has a Message-ID.** 9 are there twice: one a message I sent myself and the copy that came back, 8 the same message delivered to two of my addresses (they differ only in `Delivered-To`).
- **359 senders:** 40 I wrote to; 99 with `List-Unsubscribe` (newsletters, but receipts, bookings and notifications too); 147 with one message only.
- **Replies:** 97 of the 332 with `In-Reply-To` have no `References` (HEY writes them so); the server threads them (Stalwart did, and Waterway takes the server's threads).
- **The file:** a `From ` line before each message (its time when it came, in UTC, matching the Date to the second or so), the message in CRLF, an empty line after it; a line starting `From ` in a message is written `>From ` (16 of them).

HEY's contacts export (`contacts.vcf`, 553 cards, each a name and one address, one with a photo: mine) says nothing of the Screener either. No groups, notes or fields of HEY's own. It has 359 of the export's 361 senders, the 15 first seen in its last 30 days among them, and every newsletter; 69 of the 73 people I wrote to; and 156 addresses found nowhere in the export, half of them a service's (`info@`, `no-reply@`), the rest people's. Its names are the mail's for 302 of the 318 that have one; of the 16 others, some are better (a person's name where the mail has their company's), some worse (an address's local part, "Abridged recipients"), and commas come escaped (`Surname\, Name`).

A second export, a week on (2026-12-21), has 2,174 messages: 106 new, and 187 of the first's gone, from June to November 2026 (150 from the archive, 37 from News archive), every one of their senders with other mail still in it. The operator had turned on HEY's recycling in between.

So what the brief asked for, Paper Trail to the archive, contacts that go to News and blocked contacts, can't come from the export: it's worked out from the mail, and the blocked are left out (the operator's decision).

## Where it goes

Decided with the operator (2026-12-21): everything to the archive, read, but the News senders' mail (News archive, read) and the senders still in HEY's Screener (Sort through, as new senders); the blocked left out; the News senders found from the mail. A Paper Trail sender's later mail coming to Sort through is fine (Waterway has no Paper Trail).

- **Newsletters** (`is_news`): at least half of a sender's mail with `List-Unsubscribe`, and less than half of it notices (`is_notice`): its subject has a word for an order, a receipt, a payment, a booking, a registration, a sign-in, an account, a delivery, a policy (English, Slovak, Czech, without their marks), a number of six digits or more, or it starts with "You", "Your" or "Váš"; or the sender's address has such a word (`notifications@`, `billing@`, `receipts+…@`, `@notify.`, `messages-noreply@`, a network's `hit-reply@`, not `no-reply@`). One whose address or subjects name a newsletter (`newsletter`, `news`, `novinky`, `marketing`, `digest`, `weekly`, Substack, HEY World, Ghost and the like) is one unless all its mail is notices. `Auto-Submitted` isn't a notice's mark: a weekly newsletter had it on every issue. On the operator's export: 57 senders in the news, 399 messages; checked by hand against the senders with `List-Unsubscribe`, the few doubtful either way (a service's announcements, a network's notifications) with little in them.
- **HEY's Screener:** nothing in the export says who's still there, and the senders' first messages are spread evenly over the 21 months, with no sign of when the Screener was last cleared. Taken as: first message in the export's last 30 days (before its newest message, not now, so it's the same each time), never written to, not a newsletter. 16 senders on the operator's export, 25 messages, mostly recent sign-ups' receipts and confirmations; the report lists them.
- **Everyone else** was screened in: approved. That's 285 senders on the operator's, each a card in the account's address book once Waterway syncs (approved contacts are, doc/remote-sync.md), and so past Fastmail's spam filter. Senders HEY screened out are among them, if the export has their mail: there's no telling them apart.

## Fastmail's own import

Fastmail takes HEY's mbox under Settings → Migration → Import ([Migrate to Fastmail from HEY](https://www.fastmail.com/help/articles/5455711887631), [Import your mail](https://www.fastmail.com/help/articles/360058753594)): all of it into one folder, the Inbox unless another is chosen. Imported again, the same file brings nothing twice ("Messages that have already been successfully imported will not be imported again"); a newer export isn't mentioned, nor read state. The contacts are imported from the vCard apart; nothing of the Screener.

It wouldn't put the mail where it goes here: there's nothing in the export to go by, and it doesn't try. Everything would be in one folder, unread as far as is known; mine there would read as mail that came from me and approve no one I wrote to (WORK.md, After Phase 6); nobody would be in the news. A step after it would have to do what the import here does anyway: find each message by its Message-ID and move it, mine to Sent, and make the contacts. The import here does it in one go, each message where it goes as it's imported, and the same code put it into the local Stalwart for the preview.

## Not done

- A message deleted for good after it was imported comes back with a newer export (the server no longer has its Message-ID). Waterway keeps no list of what it imported.
- Mail a newer export no longer has (recycled in HEY, or deleted there) stays on the account: the import only adds. The second export over the first, in the preview: 106 imported, 2,059 there already, the 187 recycled kept, the sender blocked in the preview still blocked.
- HEY's vCard isn't read. It has no Screener, and its names are the mail's but for a few, no better on the whole. Its 156 people without mail in the export could be contacts (suggested in To), but whether HEY screened them in or out isn't known, and approved they'd be cards in Fastmail's address book, past its spam filter.
- It wasn't run against Fastmail: only against the local Stalwart, whose limits were raised for it. How Fastmail takes some 2,000 uploads and imports in a row, and the paged `Email/query` and `Email/get` of `header:Message-ID` over the whole account, is yet to be seen: `--dry-run` first, then the import, which can be run again if it stops.

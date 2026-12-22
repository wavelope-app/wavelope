# Importing HEY's export

What HEY's export has, how `--import` places its mail, and why not Fastmail's own import. How to run it is in [README.md](../README.md#importing-from-hey). It was imported into the operator's Fastmail account on 2026-12-21: 2,162 messages in about 4 minutes, none refused, 348 contacts made.

## What the export has

HEY exports one mbox with all the mail and its attachments, and the contacts as a vCard ([HEY's help](https://help.hey.com/article/730-can-i-export-my-email-and-contacts)). Findings from the operator's (2,255 messages, February 2025 to December 2026, 228 MB):

- **Nothing of HEY's boxes.** No Imbox, Feed, Paper Trail, Set Aside, Reply Later or Screener, no labels and no read state. [Others found the same](https://dev.to/borama/moving-from-hey-to-fastmail-phe).
- **Mine is HEY's copy of what I sent:** from my address, with no `Delivered-To` or `X-Original-To`, and no Bcc. The topmost `Delivered-To` and `X-Original-To` of each message are taken as mine: one further down may have come with the mail.
- **Every message has a Message-ID.** 9 were there twice, nearly all delivered to two of my addresses.
- **Replies** often have `In-Reply-To` without `References`. The server threads them, and Waterway takes its threads.
- **The file:** a `From ` line before each message with its time in UTC, the message in CRLF and an empty line after it. A line starting `From ` in a message is written `>From `. The messages aren't in date order.
- **HEY recycles.** A second export a week later had 106 new messages and 187 fewer old ones.
- **The vCard** (553 cards) has no Screener, groups or notes. Its names are nearly all the mail's, and 156 of its addresses are nowhere in the mail.

## Where the mail goes

Decided with the operator: everything to the archive, read, except newsletters (News archive, read) and senders likely still in HEY's Screener (Sort through, as new senders). A Paper Trail sender's later mail coming to Sort through is fine. Blocked and screened-out senders can't be told from the export.

- **Newsletters** (`is_news`): at least half of a sender's mail has `List-Unsubscribe`, and less than half of it is notices. A sender whose address or subjects name a newsletter is one unless all of their mail is notices.
- **Notices** (`is_notice`): the subject has a word for an order, a receipt, a payment, a booking, a sign-in, a delivery and the like (English, Slovak, Czech) or a number of six digits or more, or starts with "You" or "Your"; or the address has such a word. `Auto-Submitted` doesn't count: a weekly newsletter had it on every issue.
- **HEY's Screener** is a guess: first seen in the 30 days before the export's newest message, never written to, not a newsletter. It goes by the export, not by today, so it's the same each time. The report lists them.
- **Everyone else** is approved, and so becomes a card in the account's address book, past Fastmail's spam filter. Senders HEY screened out are among them if the export has their mail.

## Fastmail's own import

Fastmail takes the mbox under Settings → Migration → Import ([from HEY](https://www.fastmail.com/help/articles/5455711887631), [import your mail](https://www.fastmail.com/help/articles/360058753594)), all of it into one folder. The same file isn't imported twice; a newer export isn't mentioned. Mine would read as mail that came from me and approve no one, and nobody would be in the news. Fixing that afterwards means finding each message by its Message-ID and moving it, which is most of what `--import` does.

## Not done

- A message deleted for good comes back with a newer export: Waterway keeps no list of what it imported.
- Mail a newer export no longer has stays on the account: the import only adds. Mirroring would need that list, and an export known to be whole.
- The vCard isn't read. Its people with no mail could be contacts, suggested in To, but whether HEY screened them in isn't known, and approved they'd be Fastmail cards.

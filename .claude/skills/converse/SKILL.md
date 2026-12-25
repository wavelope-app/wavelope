---
name: converse
description: Play a cast of made-up people who mail the operator live through the local Stalwart server while they try Wavelope in a preview that syncs with it, replying to what they send and reacting to blocks, spam and moves. Only when the operator types /converse.
disable-model-invocation: true
---

# Converse

The operator tries Wavelope under real conditions: mail arrives while it runs, their replies go out and get answered in the same thread, and they block, mark spam, archive and file. You play the people who write to them. Make it funny. Anything after `/converse` steers it, such as "only the ex", "in Slovak" or "faster".

## Keep it on this Mac

- Send mail only with `script/converse send`. Never deliver, submit or relay mail any other way.
- Stalwart is sealed: it sits on an internal Docker network with no route out, and it routes every domain except example.com to a relay that doesn't exist (`script/stalwart`). `script/converse` checks this before it starts, sends or waits. If it says "not sealed", stop and tell the operator. Never work around it.
- Write only from addresses at domains reserved for examples: example.net, example.org, `*.example`, `*.test` and `*.invalid`. The script refuses anything else in From, To and Cc. Put links and remote images in HTML only at those domains too, such as `https://croissant.example/today`, so the app never fetches anything real.
- No real people, companies or brands. Don't use the operator's real name or anything personal about them. Characters call them by nicknames. Nothing from `references/mail/`.
- Never drive the app with keys or clicks. Mail is your only way in.
- Funny, never cruel. The ex is dramatic and petty, not dangerous: no threats, violence, self-harm, sexual content, slurs or stalking. If the operator asks to tone something down, do so.

## Start

1. Run `script/converse start`. It builds Wavelope.app (a minute or so), quits any open preview, clears me@example.com's mail and Stalwart's queue, and opens Wavelope on a new, empty database that syncs with that account. The scratch database in `target/preview/` is replaced.
2. Tell the operator in two lines that mail is on its way, and that they can say "stop" or quit Wavelope to end it.
3. Send the first message (beat 1 below). Make files for attachments in a scratch folder outside the repository, such as the session's scratchpad.

## The loop

- Run `script/converse wait 240` with `run_in_background: true`. It ends when the operator does something and says what: mail sent, with its text and what it answers; a message moved (to Blocked, Junk, Archive, Get back to, News), read, marked spam or not spam, flagged or deleted. Otherwise it says `nothing for 240 s`, or that Wavelope was quit. Run one wait at a time, and none while you send.
- React in character to what they actually did. Answer their mail with `--reply-to <id>`, using the id of their sent message, so the answer threads. Start new threads with `--subject`.
- Not everyone answers at once. Kika answers within the minute because she's always online. The others take a round or two: note what's due and use a shorter wait (`wait 60`) as the timer.
- After a quiet wait, one character may write unprompted with the next beat. After three quiet waits in a row, stop waiting and tell the operator to say "go on" to resume.
- Keep the chat to one short line a round at most, such as "Kika answered, from a new address". The operator is in the app.
- This is testing. If `wait` reports something the operator says they didn't do, or mail they sent never shows up, run `script/converse check`. It compares the app's database with the server and lists changes stuck in the app's queue with their errors. Report what looks wrong, with the ids.
- When the operator says stop, or Wavelope was quit, run `script/converse check` once, report anything wrong and stop. Quit Wavelope (`script/converse stop`) only when asked.

Mail they send to an address outside example.com, a character's or anyone's, waits in Stalwart's queue for a relay that isn't there and is never delivered. You read it from `wait`. The next `start` drops it.

## `script/converse send`

The body goes on stdin and the command prints the new message's id. Options: `--from "Name <address>"` (required), `--subject`, `--reply-to ID`, `--to` and `--cc` for more recipients, `--html FILE` with the body as its plain text part, `--inline FILE` for an image the HTML shows as `cid:<file name>`, `--attach FILE` (repeatable), and `--mailbox junk` for mail that arrives as spam.

- A PDF from text: `cupsfilter notes.txt > invoice.pdf`.
- A picture: `sips -s format png -Z 400 "/Library/User Pictures/Animals/Penguin.heic" --out penguin.png`. The folder also has Flowers, Fun (Fortune Cookie, Gingerbread Man) and Nature.

## The cast

- **Kristína "Kika" Hroznová**, `kika@sour-grapes.example`, the operator's ex. Hroznová means grapes, hence the domain. She's dramatic, petty and passive-aggressive, writes in CAPS when hurt, mixes Slovak words into her English and signs "Not that I care, K." She wants things back: her iron (žehlička), the air fryer they "co-parented", Gustáv the ceramic frog. She knows they still use her streaming profile. She sends an invoice for emotional damages as a PDF. When they read her mail and don't answer, she writes "I can see you read it." She's guessing. When they're kind, she softens for a message and then relapses.
  - Blocked (moved to Blocked): she writes again from new addresses with worse disguises, such as `kika.again@sour-grapes.example`, `not-kika@totally-a-stranger.example`, then "Your Bank" at `security@definitely-a-bank.example` asking them to "verify the iron". Then she tries through her mother and Brad.
  - Marked as spam: "SPAM?! I am a PERSON."
- **Brad Kettlebell**, `brad@crossfit-box.example`, Kika's new boyfriend, a CrossFit coach. Polite and alarmed: "Bro. Not cool, bro." He Ccs Kika, offers a free trial class and signs off "Stay hydrated."
- **Mária Hroznová**, `mama.hroznova@sour-grapes.example`, Kika's mother. She writes long letters in Slovak with all the diacritics, is still fond of them, sends recipes (bryndzové halušky), forwards chain letters and asks for the air fryer very politely. She sometimes Ccs Kika.
- **Dušan Lajdák**, `dusan@synergy-corp.example`, a manager made of buzzwords. "Quick sync?", "circling back", "per my last email". He sends `Q4_plan_FINAL_v7_really_final.pdf`, Ccs Zuzka (`zuzka@synergy-corp.example`) and replies all. His mail belongs in Get back to.
- **The Daily Croissant**, `news@croissant.example`, a newsletter in HTML with an inline picture, flaky puns and links to `https://croissant.example/…`. Its mail belongs in News.
- **Spam**: Prince Bitcoinius of Cryptolandia (`prince@crypto-royalty.example`) and a parcel "held at customs, pay 1.99 €" (`notice@parcel-depot.example`). Send some to the inbox for Spam, and some with `--mailbox junk` for Not spam.

Each tests something: new senders and approving them, blocking and a blocked sender's new addresses, spam and Not spam, threads that grow over replies, Cc and reply-all, attachments and inline images, HTML newsletters, Slovak text, and Get back to and News.

## Beats

Go roughly in this order when it's quiet, and skip what doesn't fit what the operator is doing:

1. Kika: "Moja žehlička" (where's my iron?).
2. The Daily Croissant's first issue.
3. Dušan: "Quick sync?", with an attachment.
4. Kika: "Also. The air fryer."
5. Prince Bitcoinius.
6. Mária, in Slovak: a recipe, with Kika in Cc.
7. Brad: "Bro.", with Kika in Cc.
8. Kika: the invoice for emotional damages, as a PDF.
9. The parcel notice, into Junk.
10. Dušan: "Per my last email", replying all to his own thread.
11. Kika: a photo of Gustáv the frog's empty shelf, inline in HTML.

# Waterway

<img src="assets/app-icon/Waterway-1024.png" width="96" alt="">

A macOS email client for [JMAP](https://jmap.io) (Fastmail), written in Rust with [gpui](https://github.com/zed-industries/zed/tree/main/crates/gpui). Everything happens on a local SQLite database first, and a background sync keeps it in step with the server.

- [What it does](#what-it-does)
- [Running](#running), [installing and the log](#installing-and-its-log), [going back to an earlier state](#going-back-to-an-earlier-state)
- [Syncing with a JMAP server](#syncing-with-a-jmap-server), [importing from HEY](#importing-from-hey)
- [Keyboard](#keyboard), [Code](#code), [Storage](#storage), [Tests](#tests)

## What it does

### Tabs and drawers

- The toolbar has four tabs: Inbox, Writings, News and Contacts. Each tab's pages have drawers along the bottom. A drawer opens with a click or with `⇧` and the key on it.
- **Inbox:** the archive, Sort through (everything in the inbox, read or not, newest first), Get back to, Blocked, Spam and the Trash. They're also under search results and an open message.
- **Writings:** Sent (where it opens) and Drafts. A new message, a forward or a draft is written here.
- **News:** News archive, Latest news (where new issues land and the tab opens) and Read later.
- **Contacts:** Approved (where it opens), New senders, Blocked and Spammers.
- Sort through, Get back to, Latest news, Read later and New senders show a count, or a green check when empty. Drafts, Approved and Blocked contacts show a count, 0 included. The others show none. Drawers count threads, and Approved leaves me out.
- Archiving or moving is the only way out of Sort through: a message read stays where it is.
- Mail that's moved flies into its drawer. If the page doesn't show that drawer, it comes up alone, stays 3 seconds after the mail arrives and goes back down.
- An empty list says so in one line, with a drawing.
- The Dock's badge is the number of unread messages in Sort through, leaving out new senders'. It counts messages, where the drawer counts threads.

### Lists

- A list has one sheet for each thread, ordered by when it was last written in. The sheet shows the thread's oldest unread message or, with all read, its newest. Sent shows my latest message in each thread, Drafts each draft, search each thread's best match.
- A row has the thread's subject, how many messages it has, a paperclip for attachments, the sender's picture and name, and the start of the text. Writings' lists say whom it's to instead.
- An unread message's subject is semibold and its sheet's corner is folded.
- Mailboxes other than Sort through and Get back to load as you scroll, under date headings.
- The gold dot marks the selected row. `j`, `k` or a moving mouse moves it. A `⇧`-click on a row starts marking there, as `v` does. While marking, the mouse moves the dot only with a click, which marks the row instead of opening it, or unmarks a marked one, and a `⇧`-click marks every row from the last selected one to it.

### Reading

- A thread shows every message in full, oldest first, each on its own sheet under the thread's subject. The gold dot marks the current message, which the keys act on. Moving the mouse over a sheet makes it current.
- **The subject** goes up into the toolbar as the page scrolls, getting smaller by as much as it's scrolled, and stays there in place of the tabs. The mouse on the toolbar brings the tabs back. A subject of more than one line is on one there, cut off if it's too long. While finding in a thread, the find's field is there instead. In a message's own window the toolbar is empty until then, and a click on the subject goes back to the top.
- **A question** about the thread (Trash, Spam, deleting it for good) points at its subject. One about the sender (Block, News) points at who wrote the message, or at the subject with them off the page.
- A message is marked read 3 seconds after the bottom of its sheet is on the page, with a countdown on its edge. While its pictures, or those above it, are still loading and could push it down, it waits. Leaving sooner keeps it unread, and the 3 seconds start over on coming back.
- Who wrote it is beside the sheet, theirs on the left and mine on the right, with "3 hours ago". A click on that shows full dates everywhere until clicked again.
- **The memo** at the top of a sheet lists To, Cc and, on mine, Bcc. "You" comes first. A message that names nobody says "Bcc you". A Reply-To that isn't the sender has a row of its own. A blocked contact has Blocked's icon.
- **A forward** (as Gmail, HEY, Thunderbird, Apple Mail, Outlook and Waterway mark them, in English, Slovak and Czech) is in a box under the message it came in, with its own memo. A forward inside it has a box under that. It isn't a message of its own: keys and the mouse pass it by.
- **The quote at the end of a reply** is hidden, and so is Outlook's unmarked original. A round button or `⌃Q` shows it. A quote between the reply's own lines stays, and a forward is never hidden.
- A signature is fainter than the text, and a little smaller: from a `-- ` line, or a last line that's only the sender's name.
- **Text and HTML** show in the app's own font and colors, from a subset of HTML: paragraphs, headings, lists, quotes, links, bold, italics, data tables and images. Layout tables become paragraphs, and very deeply nested HTML falls back to its visible text, with its lines, quotes and links. A message with no text to show says so.
- **The original** (`⇧O`) opens the HTML as it came in its own window, with no JavaScript. A blocked sender's mail has no original to open.
- **Finding in a thread** (`⌘F`) marks every match in the subject, the messages, their forwards and hidden quotes, ignoring case and diacritics.
- Subject, address and body text can be selected and copied.
- Any message opens in its own window (`o`, or ⌘-click). Moving the message closes that window.

### Remote content

- Remote images load only in my outgoing mail and in mail from approved, unblocked senders, never in Spam. Any error blocks them (`Store::remote_content`).
- Anyone can write an approved sender's address on their mail. If Fastmail delivered it and couldn't confirm the domain sent it, a red band over the message says so and nothing remote loads, until Load images, for that message alone. A DMARC pass confirms it. If the domain has no DMARC, so does its own DKIM signature or SPF. Mail brought in from elsewhere, which Fastmail never checked, loads as usual.
- Mail from one of my own addresses loads nothing without a DMARC pass by Fastmail. No other server's word is taken for either.
- For anyone else, an image is a chip in the text. A click opens its link in the browser, or a picture that came with the message in its app. An attachment that isn't a picture by its type and its name is never opened from a chip, only from its row.
- The original's web view follows the same rule. When remote content is blocked, it makes no connection at all.
- Files opened or saved from a message are marked as downloaded (`com.apple.quarantine`), so macOS checks an app or a script among them, and asks, before it first runs.
- Tracking pixels (smaller than 8 pixels either way) and decoration (no alt text) are left out.
- Square images up to a set size are left out too, with a link around them: 32 pixels to start with, 0 to 128 in Settings' Reading. "Square" allows a shorter side of ¾ of the longer.
- An image may be up to 25 MiB and 50 megapixels, 8,192 pixels a side. SVGs can't load anything else.

### Links and images

- A click on a link opens it in the browser. Only `http`, `https` and `mailto` links open.
- The mouse resting on a link for 0.3 seconds shows the URL it opens. A right-click offers Copy URL.
- Editing a contact from their card or from an image goes back, saved or not, to the page it was started from, scrolled where it was.
- A right-click on a drawn image offers Open Image in Browser, Use as Contact's Picture, Save to Downloads and, for a square one up to 128 pixels, Ignore Images This Size and Smaller. That last one only ever raises the setting.

### Attachments

- A file downloads only when it's opened or saved. A download may be up to 100 MiB.
- A double-click opens a file. A button on its row saves a copy to Downloads. "Save all to Downloads" makes a new folder named after the subject.
- Saving never writes over a file: the next free name is used (`faktura-2.pdf`). Names are made safe and cut when too long, keeping their extension.
- The box lists the message's files, inline images its text doesn't show, photos whose alt text is their file name, and images that couldn't load. The list doesn't depend on whether images load.

### Sorting

- A key acts on the whole thread, from any of its messages, mine too. My own messages stay in Sent, but go to the Trash with their thread.
- Sorting from an open message goes on to the one under it in the list, or to the first, or back to an empty list.
- A move to where the thread already is, or can't go, does nothing and the message shakes. A draft can't be archived. A blocked sender's mail can only go to the Trash or be let in.
- `s` takes a thread out of the archive, Spam, Blocked or the Trash to Sort through, and a newsletter out of News archive or Read later to Latest news.
- `⌘Z` in the main window undoes the last action, on mail or contacts, one after another. In a message's own window it undoes only what's typed there. Rows marked and moved together are undone together: their envelopes (contacts' pictures) gather into one that flies to the drawer, and undone it comes back out, splits, and each row unfolds in its place.
- `⇧⌘Z` does what `⌘Z` undid again, back and forth as often as you like, without asking again. What goes to the Trash again keeps the date it first went there. Doing something else, writing a draft or editing a contact, leaves nothing to redo.
- **What asks first:** moving an approved sender's mail to Spam, blocking an approved sender, moving a sender into or out of the news, moving anything to the Trash, deleting for good, blocking or merging contacts, and replacing the mail with another account's. Return answers yes, Escape or a click elsewhere no. The answer is red when something is lost.

### Senders

- **There's no screener.** A new sender's mail lands in the inbox, their name in purple with a question mark, until they're approved (`q`) or blocked (`e`). A band over their message shows their whole address, with Approve and Block.
- **Spam** goes before a sender being new. The band is red and offers only Not spam, which `q` does there too: the thread goes back to the drawer `x` took it from, or to Sort through, or to Latest news for a news sender. It approves no one. `e` still blocks.
- **A spammer** is a new sender whose mail was marked as spam, by `x`, the server's filter or another app. The rest of their mail in Sort through goes to Spam, and so does their later mail. They stay one until their mail is taken out of Spam or they're approved, blocked or made a new sender in Contacts. Deleting their spam changes nothing. An approved sender stays approved.
- **Blocking** moves all of a sender's mail to Blocked, except what's in the Trash, and later mail goes there too. `q` lets them in as approved, each thread back where it was (but never into the Trash). `s` lets them in as a new sender and takes that thread to Sort through. Nothing is sent to anyone blocked: Send is refused until they're taken out or let in, and a reply leaves them out.
- **News** (`⇧N`) sends a sender's mail to the News tab from now on, approving them. Taking them out moves their latest news to Sort through; News archive and Read later keep theirs. In News's drawers, `a`, `s` and `d` go to News's drawers.

### Threads

- A thread is in one place. A draft is a thread of its own until it's sent, then joins the thread it answers.
- A thread of only mine is in no drawer until it's put in one.
- New mail brings an archived, deleted or mine-only thread to Sort through, or to where its sender's mail goes. A thread in Get back to or Read later stays. One in Spam stays unless the sender is approved.
- A spammer's or blocked sender's message in someone else's thread is held out of it, on a thread of its own. The band links to where it was written. `s`, or letting the sender in, puts it back, unless that thread is in the Trash: then it's filed on its own.
- A message deleted alone in another app is a thread of its own in the Trash. Older mail and mine don't follow it there.

### Trash and emptying Spam

- The Trash and Spam keep a thread 30 days, then delete it for good, as the app starts and every hour. Each says so under its name. Spam counts from when the thread came there or last had a message come in. Undoing a move out of the Trash keeps the original date.
- `s` takes a thread out of the Trash, and one of only mine goes back where it was. A reply sent into a thread there brings it back.
- "Permanently delete all" empties it, and a thread open there has its own button. The server destroys the mail too, and `⌘Z` can't bring it back.
- Mail of mine not sent yet isn't sent from the Trash. Out of it, it's tried again.
- A draft never goes to the Trash. `⌫` in Drafts, or discarding while writing, asks and deletes it, and `⌘Z` brings it back. With nothing written, it doesn't ask.
- "Permanently delete all spam" leaves what came to Spam in the last 30 seconds before the click, so nothing unseen goes. Mine in a thread there stays in Sent. With nothing older, it says so and deletes nothing.

### Contacts

- Everyone who has written is a contact, and approved, in the news, blocked and spammer belong to the contact, across all their addresses. An address belongs to one contact.
- An index lists contacts alphabetically, ignoring case and diacritics, me first in Approved, then names that start with no letter under `#`. Search finds contacts in every drawer.
- `q`, `s` and `e` move the selected or marked contacts to Approved, New senders or Blocked. Blocking asks first and takes their mail along.
- `m` merges marked contacts into the selected one if it's marked, else into the first, or into me if I'm among them. Its addresses come first, what it lacks comes from the others, and all their mail follows. Where they differ in name, picture, company, where their mail goes (Inbox, News, a new sender's, Spam, Blocked) or language, the question has each value to pick from, that one's picked at first. A language picked is for all the addresses. Merged into me, where mail goes and the language aren't asked. A drawn face isn't a picture to pick. A merge can't be undone.
- A contact's page has their card over all their mail. The card has a switch for where their mail goes, Inbox or News, which doesn't ask. `h` and `l` go to the contacts before and after.
- The mouse resting on a name, picture, address or recipient shows a small card with the one address that's of.
- **Editing** (`i`): name, company, addresses, language and picture. Addresses are in an order, dragged or moved with `⌥↑` and `⌥↓`. The first is shown on the index, decides the language rule and, on my card, is the one mail is sent from. An address someone else has is refused: merge instead. An address taken off that has written becomes a contact of its own.
- **Me:** my card has my signatures, one for each language. Mail from any of my addresses is mine. I can't be blocked, a spammer or in the news.
- **Pictures** can be JPEG, PNG, WebP, GIF, TIFF, BMP or HEIC, up to 8,192 pixels a side, 50 megapixels and 25 MB, placed in a circle and kept at up to 256 pixels. Zoomed out past its edges, a picture gets its own background color. Anyone without one has a drawn face, and every spammer has the same pile.

### Writing

- A new message is a page under Writings. A reply is written at the bottom of its thread. Escape or `⌘W` closes it and keeps the draft, unless nothing was written. If saving fails, the editor stays open with the error.
- There's one reply, to everyone: the Reply-To or sender in To, everyone else in Cc, without me and anyone blocked. A follow-up to my own goes to whom it went, never its Bcc.
- **Recipients** are pills: blue for a contact, gray for an unknown address, red for one that's blocked or isn't an address. A comma, a semicolon or leaving the field finishes one. Only approved contacts are suggested. Cc and Bcc are hidden until asked for or filled in.
- **Rich text** has no markers: bold, italic, strikethrough, monospaced, headings, lists, quotes and links. `- `, `1. ` and `> ` start lists and quotes. It's sent as HTML and as text.
- **Links:** `⌘K` opens a field for the URL, filled from the link or the clipboard. `https://` or `mailto:` is added where it's missing. What isn't a URL is refused, and an empty field removes the link. A click on a link opens the same field.
- **A signature** goes under a `-- ` line, above the quote. One that starts with a dash (`—Me`) goes as written.
- A reply's quote starts hidden and can be edited (`⌃Q`). Inline images in it become their file names, and a reply carries no attachments.
- **Files** are attached with `⇧⌘A`, the paperclip, a drop or a paste (`⌘V`, Edit → Paste or the text's menu, in any field). A pasted image with no file becomes `Image.png`, and a file's path is never pasted. Folders are refused. Each file is copied beside the database at once, so the draft is whole offline. Removing one can't be undone.
- Files over the server's limits are refused once those are known, and Send is refused until they're removed.
- A forward carries the message's files and the inline images its text shows, without downloading them. They're saved with its draft or not at all.
- A message not sent yet says "Waiting to be sent", or "Not sent" with why and when it's tried again.

### Languages and spelling

- Spellchecking is in English and Slovak (Hunspell). A message's language comes from its recipient, by rules for an address, a domain or a top-level domain, and the keyboard and signature follow it.
- `⌘S` while writing goes to the misspelled word behind the cursor and opens its suggestions.
- **Diacritics as you type:** in a Slovak message, a misspelled word typed without diacritics gets them when a space, punctuation, Return in the body, or Tab finishes it (`napriklad` → `napríklad`). It happens only when one word is clearly meant: ten times as frequent as the next, or the only possible one. `⌘Z` takes them off. Links, monospaced text and learned words are left alone, and Settings turns it off.
- The frequencies are from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave (CC BY-SA 4.0), built by `script/fetch-word-frequencies`.

### Search

- Search ranks with FTS5's BM25, the subject weighing most, and ignores diacritics. Drafts are left out.
- Every word must match, by its start. `OR` in capitals means either, brackets group (up to 64 deep) and quotes make a phrase: `apple (invoice OR "payment received")`.
- In Contacts it searches names, companies and addresses with the same syntax.
- Escape goes back to where the search was opened.

### Window

- Closing the main window leaves the app running and syncing. The Dock's icon, `⌘N` or a menu bar item opens it again. What's being written is saved first, and the window stays open if that fails.
- The window opens where it was, with a place remembered for each display.
- Back and forward go through the pages shown, as in a browser, by keys or the mouse's side buttons.
- Appearance is System, Light or Dark, in the ⋮ menu. Reduce Motion turns the animations off.
- Settings (`⌘,`) has Account, Contacts, Languages, Writing and Reading.

## Running

A build run from the checkout needs `--db`. One Waterway at a time has a database open: a second one waits 5 seconds for the first to quit, then says so and exits. My own database, in Application Support, is opened only by the app installed in `/Applications` or `~/Applications`. Any other build is refused it, however its path is written, before it opens or logs anything.

```sh
cargo run -- --db /tmp/mail.db                 # a new database starts with sample mail
cargo run -- --db /tmp/mail.db --empty         # a new one without it
cargo run -- --db /tmp/mail.db --mail FILE.json  # a new one with a JSON file's mail (core/src/mail_file.rs)
cargo run -- --db /tmp/mail.db --preview       # a new one, with the preview's threads and pictures
cargo run -- --db /tmp/mail.db --my-picture FILE --my-signatures FILE.json  # a new one, with mine
cargo run -- --db /tmp/mail.db --server URL --user NAME  # a new one, syncing with a JMAP account
WATERWAY_DEBUG=1 cargo run -- --db /tmp/mail.db  # logs what it does to stderr, as the tests read it

script/preview                    # build Waterway.app and open it on a fresh scratch database
script/preview --keep             # on the last preview's database (--no-build: the build there is)
script/preview --mail FILE.json   # with a JSON file's mail
script/preview --server URL --user NAME [--import FILE.mbox]  # syncing; an import goes to the local Stalwart only
script/stalwart up                # a local JMAP server to sync with, in Docker (its header has the rest)
script/converse start             # the preview syncing with it, for the /converse skill's made-up people
script/bundle                     # Waterway.app in target/release/bundle.noindex/
script/install                    # build and install in /Applications
script/watch-log                  # follow the installed app's log
```

`--my-signatures` takes language codes to signatures: `{"en_US": "--\nMe", "sk_SK": "--\nJa"}`. `script/preview` uses `avatar.jpg` and `signatures.json` from `references/mail/` (outside Git) if they're there. Attachments in a `--mail` file must be relative to it and inside its folder. A failed import leaves the database ready to try again.

`script/cargo-link` uses `~/.config/bin/cargo-link-clean` when it's installed, which removes obsolete incremental object files after a link. Without it, it runs `cc`.

`ios/` is a proof of concept of Waterway for iPhone, on sample mail only: see [ios/README.md](ios/README.md).

`rune-poc/` is the message editor and the message animations built in Rune, to compare with gpui: see [rune-poc/README.md](rune-poc/README.md) and [doc/rune-vs-gpui.md](doc/rune-vs-gpui.md).

### The app icon

`assets/app-icon/icon.svg` is the icon's master, and every size is drawn from it. After a change to it, run `script/make-icon` and commit what it makes with it: the Mac's `AppIcon.icns` and `Waterway-1024.png`, in the frame of `macos.svg`, and the iPhone's `AppIcon-1024.png`. It needs `brew install librsvg imagemagick`.

### Installing, and its log

`script/install` builds the app and swaps it in over the one in /Applications. If Waterway is open, it waits for it to quit and then opens the new build. `--no-build` installs the build there is, and `--to DIR` installs elsewhere and opens nothing. Only the app is replaced: the database, attachments, log and Keychain token stay. A newer build upgrades the database as it opens it, and an older build refuses a database from a newer one.

It signs the installed app with the first valid code-signing certificate in your Keychain, so that Always Allow for the token carries over to the next build. Xcode makes one, Apple Development, with a free account. Without a certificate the signature is ad hoc, and macOS asks for the login password again after each new build. Don't share an app signed with your certificate, which can hold your name or email address: `script/bundle` always signs ad hoc.

A new database of mine is empty. Nothing is put there but what I connect, write or import.

The log is `~/Library/Logs/Waterway/Waterway.log`, or `Waterway.log` beside a database named with `--db`. A line has the time, the level, the area and what happened:

```text
2026-12-16 09:12:41.020 INFO  mail         archived email 7
2026-12-16 09:12:44.871 WARN  sync         the server refused change 4 for email 12: …
```

It has addresses and attachment names, but never a message's text or subject, a search, a token or a link. A remote image that fails is logged by its server alone. Past 5 MiB it's rotated, with three older files kept.

`script/watch-log` follows it in color. `--preview` or a file name follows another, `-n 200` starts with the last 200 lines, `--only REGEX` filters and `--problems` shows only warnings and errors.

### Going back to an earlier state

Every change to the database is kept for 30 days in `Recovery/` beside it (`NAME.Recovery/` for a database not called `mail.sqlite`, beside the file itself if its path is a link), so the database can be put back as it was at any moment since. Quit Waterway first; the binary is `/Applications/Waterway.app/Contents/MacOS/Waterway`, and `--db` names another database.

```sh
Waterway --restore-points                    # what it can be put back to
Waterway --restore-to '2026-12-17 14:30'     # put back as it was then (or RFC 3339, seconds optional)
Waterway --restore-to TIME --into FILE       # written to a new file instead, Waterway open or not
Waterway --vacuum                            # vacuum now
Waterway --records                           # print the records kept on the server, as JSON
```

- A restore is refused while Waterway has the database open. It's checked first, written in one transaction and archived as a change of its own, so it can be undone: it prints the time to restore to for that, with its UTC offset.
- After a restore the sync goes on from there. Mail comes back as the server has it. Contacts, signatures and the other records are written to the server as they were then. Nothing already sent is sent again, and no id is used twice.
- A copy made with `--into` has no account and nothing queued, so it never syncs. Only you can read the file.
- Part of the archive that can't be read is left as it is and listed by `--restore-points`. Archiving goes on in a new part, and the rest can still be restored to. A restore to a time only the damaged part has is refused.
- `--records` only reads, with Waterway open or not, and refuses a database of another version.
- `Attachments/` isn't archived. Received files are downloaded again as they're opened.
- Only the archive checkpoints SQLite's log. If it can't tell that the log is the one it was reading, it starts a new generation instead of leaving a gap a restore could cross.
- The app vacuums the database as it starts when a quarter of it and at least 64 MiB is free, and not while an account's mail is still coming in. The main window shows a screen of its own meanwhile, and `⌘Q` stops it safely.

### Syncing with a JMAP server

Settings' Account takes the server (Fastmail's to start with), the username and an API token (in Fastmail: Settings → Privacy & Security). Connect checks the token, then keeps it in the Keychain (service `Waterway: SERVER`), never in a file.

- A token without Email access is refused. One that can't send, is read-only or can't reach contacts connects, and Settings says what it can't do.
- Connecting a database that has other mail replaces that mail, after asking. My card, signatures, language rules and settings stay.
- HTTPS is required for the server and its session's endpoints. HTTP is accepted only on loopback, for testing.
- **config.toml:** my own database's server and username are also in `~/.config/waterway/config.toml` (or under `XDG_CONFIG_HOME`), in an `[account]` table. It's read as the app starts and as Settings opens. An empty database takes the account it names. Connect writes it, through a symlink, keeping the rest of the file. One that isn't valid TOML is never written over. Databases named with `--db` ignore it.
- `--server URL --user NAME` connects a new database without asking. It never replaces mail or changes an account.
- `WATERWAY_JMAP_SERVER`, `WATERWAY_JMAP_USER` and `WATERWAY_JMAP_TOKEN` override Settings, which shows them grayed.

A token can go in the Keychain from the command line too:

```sh
security add-generic-password -s "Waterway: https://api.fastmail.com" -a you@fastmail.com -w
```

**Mail coming in.** The first sync brings in all the account's mail, 50 messages at a time, newest first, the front drawers' before the rest, and goes on after a quit. After that the server pushes changes, or is asked every 30 seconds where it can't. It's asked every 5 minutes anyway, and a push stream that misses a change sent from here within a minute is started again. The sync state is saved only after its batch is. If the server can't say what changed, the records are read again and each stored message is checked before any is removed. An answer over 256 MiB is asked for again by halves.

**Changes going out.** Each change is queued in the transaction that made it and sent as soon as possible. A change that's refused or fails by itself is tried again after 30 seconds, doubling up to an hour, without holding up the others. Only losing the connection stops them all. A change not sent yet wins over the server's.

**Where mail is.** Drawers are mailboxes on the server: Inbox, Archive, Junk, Trash, Sent and Drafts by role, the others by name (Get back to, News, News archive, Read later, Blocked), made when first needed.

- Other folders and labels on a message are kept. Mail in a mailbox Waterway doesn't know shows in the archive.
- A move made by another app moves the thread here if it's the newest message that came in. Otherwise the message is put back with its thread.
- `$seen`, `$answered`, `$junk` and `$notjunk` go both ways. `waterway_trashed_from_…`, `waterway_blocked_from_…` and `waterway_spam_from_…` say where a thread was before.
- Someone I've written to from another app comes in approved.

**Sending.** A draft is saved on the server as it's saved here, its files uploaded first. After a send whose answer was lost, the message is looked for by its Message-ID, wherever it is now, so it isn't sent twice. Mail goes as the server's identity for its From address. A send the server refuses waits and says why.

**Records.** What isn't mail is kept on the server too, so another Mac has it: contacts worth keeping, signatures, language rules, the spellchecker's words, three settings (diacritics as you type, full dates, small square images) and when threads went to the Trash. Each is a message in a mailbox called Waterway, which some apps show. The later revision wins between two Macs, and deleting a contact leaves a tombstone for 90 days. See [doc/remote-sync.md](doc/remote-sync.md).

**The address book.** With a token that reaches contacts, approved contacts and I are cards in it, so Fastmail's spam filter and the phone know them.

- Waterway changes only the name, company, addresses, language and picture on a card.
- A card or an address added elsewhere approves that person, unless they're blocked or a spammer. A card deleted elsewhere makes them a new sender again, unless another card has an address of theirs.
- Leaving Approved deletes the cards Waterway made. Cards made elsewhere are never deleted.
- News senders are in a group card, News. Settings has a Sieve rule to paste in Fastmail so their mail is filed while the Mac is off.

**The local server.** `script/stalwart` runs [Stalwart](https://stalw.art) in Docker, sealed: no route out, reachable only on `127.0.0.1:18080`, delivering only to example.com. Each command that starts or uses it checks the seal and stops if it's broken.

### Importing from HEY

`--import FILE` puts the mail in HEY's mbox export on the account the database syncs with, and makes its senders contacts. Quit Waterway, look at a dry run, then import:

```sh
/Applications/Waterway.app/Contents/MacOS/Waterway --import ~/Downloads/HEY.mbox --dry-run
/Applications/Waterway.app/Contents/MacOS/Waterway --import ~/Downloads/HEY.mbox
```

The export says nothing of HEY's boxes, so places are worked out from the mail ([doc/hey-import.md](doc/hey-import.md)):

- Mine goes to Sent, and whoever I wrote to is approved.
- Senders of newsletters are put in the news, their mail in News archive.
- A sender first seen in the export's last 30 days, never written to, is a new sender, their mail unread in Sort through.
- Everyone else is approved, their mail in the archive.
- A sender Waterway already knows stays as they are, and their mail goes where theirs goes.

Messages are matched by Message-ID, so an import can be stopped, repeated or followed by a newer export, and only what's new is added. Nothing is ever removed. A read-only token is refused. A dry run only reads, here and on the server, and works with Waterway open.

## Keyboard

Letters work when no text field has the keyboard. In a text field the `⌘` versions do the same, except the field's own `⌘A`, `⌘C`, `⌘X` and `⌘Z`.

### Mail

| Key | |
|---|---|
| `a` / `⌘A` | Archive the thread and mark it read (in News's drawers: News archive) |
| `s` / `⌘S` | Sort through (in News's drawers: Latest news); a message held out of a thread, back in it |
| `d` / `⌘D` | Get back to (in News's drawers: Read later) |
| `x` / `⌘X` | Spam (asks for an approved sender) |
| `q` | Approve the sender; in Spam, Not spam. On my own message, the newest sender's in the thread |
| `e` | Block the sender (asks for an approved one) |
| `⌫` / `⌘⌫`, `⌦` | To the Trash (asks); a draft, deleted |
| `m` | Mark read or unread |
| `⇧N` | The sender into the news, or out of it from News's drawers (asks) |
| `c` / `⌘C` | Copy the sender's address (`⌘C` copies selected text first) |
| `o` / `⌘O`, ⌘-click | Open in a new window |
| `r` / `⌘R`, `f` | Reply to everyone, forward |
| `⌘Z`, `⇧⌘Z` | Undo the last of these, and do it again, in the main window (not under a question) |

### Moving around

| Key | |
|---|---|
| `⇧1`…`⇧4` | Inbox, Writings, News, Contacts, by the keys' places on any layout |
| `⌥Tab` / `⇧⌥Tab` | The next, previous tab |
| `Tab` / `⇧Tab` | The tab's next, previous drawer |
| `⇧A`, `⇧S`, `⇧D`, `⇧E`, `⇧X`, `⇧T` | In the Inbox: the archive, Sort through, Get back to, Blocked, Spam, the Trash |
| `⇧S`, `⇧D` | In Writings: Sent, Drafts |
| `⇧A`, `⇧S`, `⇧D` | In News: News archive, Latest news, Read later |
| `⇧A`, `⇧S`, `⇧D`, `⇧X` | In Contacts: Approved, New senders, Blocked, Spammers |
| Escape | Close what's open, or go a level up, to Sort through at the top |
| `⌘[` / `⌘]`, the mouse's side buttons | Back, forward; in a message's own window, `⌘[` closes it |
| `/` / `⌘F` | Search (`⌘F` on a thread finds in it) |
| `w` / `⌘N`, `⌘,`, `⌘/` | New message, Settings, the shortcuts |
| `0` / `⌘0` | The ⋮ menu, which takes `j`, `k`, `h`, `l`, `g`, `G`, Return or Space, and Escape |
| `⌘W` / `⌘M` / `⌘Q` | Close the window, minimize it, quit |

### Lists

| Key | |
|---|---|
| `j` / `k`, `↓` / `↑` | The next, previous row |
| `h` / `l` | The previous, next section |
| `g` / `G` | The first, last row |
| `⌃D` / `⌃U` | Half a page down, up, the selection going along |
| Return or Space | Open |
| `4j`, `4a`, `5G` | A count first: that far, that many rows from the selected one, or to that row |
| `v` | Start or stop marking rows; a key then acts on all marked, and Escape unmarks them |
| `⇧`-click | Start marking at that row; while marking, mark every row from the last selected one to it |
| Click | While marking: mark that row, or unmark it |
| `⇧V` | Unmark the selected row |

### Reading

| Key | |
|---|---|
| `j` / `k`, `g` / `G` | The thread's next, previous, first, last message |
| `h` / `l` | The previous, next thread of the list |
| Space / `⇧Space`, `↓` / `↑`, `⌃D` / `⌃U` | Scroll |
| `⌃Q` | Show or hide the quote |
| `⇧O` | The original |
| `⌘F`, then Return or `⌘G`, `⇧Return` or `⇧⌘G` | Find in the thread; the next, previous match |

### Contacts

| Key | |
|---|---|
| `q`, `s`, `e` | To Approved, New senders, Blocked (asks) |
| `i`, `n` | Edit the contact, add one |
| `m` | On the index: merge those marked (asks) |
| `←` / `→`, `↑` / `↓` | In that question: pick the value before, after; the line above, below (`h`, `l`, `k`, `j` and Tab too) |
| `h` / `l` | On a contact's page: the previous, next contact |
| `⌥↑` / `⌥↓` | In the editor: the address up, down a place |

### Writing

| Key | |
|---|---|
| `⌘Return`, Escape, `⇧⌘⌫` | Send, close and keep the draft, discard |
| `⌘L` | Switch language |
| `⌘S` | The misspelled word behind the cursor; then 1–9 picks a suggestion, `L` learns it, `I` ignores it |
| `⌥⌘C`, `⌥⌘B` | Show Cc, Bcc, or hide it while empty |
| `⇧⌘A` | Attach files |
| `⌃Q` | Show or hide the reply's quote |
| `⌘B`, `⌘I`, `⌘⇧X`, `⌘E`, `⌘K`, `⌘\` | Bold, italic, strikethrough, monospaced, link, plain text |
| `⌘⌥1`…`⌘⌥3`, `⌘⌥0` | A heading, text |
| `⌘⇧8`, `⌘⇧7`, `⌘⇧9` | A bulleted list, a numbered list, a quote (Tab and `⇧Tab` change a list's level) |

## Code

Two crates. Each file's own header says more.

- **`core/`** (`waterway-core`) is everything but the screens. It has no gpui in it, so an iPhone app or another framework could be built on it. `script/check-core` makes sure of that, and that it builds for an iPhone.
- **`src/`** (`waterway`) is the Mac app, in gpui. It draws what the core has and passes on what's done.

A module in both, like `mail.rs`, is the core's logic there, and what gpui needs of it here: a global, events, a background task. The app calls the core's modules as its own (`crate::rich`), and the open database is `cx.store()`. What the core has to say comes back as a value, or through a channel the app drains on its main thread (`sync::start`).

### The core

Paths are under `core/src/`.

| File | |
|---|---|
| `lib.rs` | `LogErr`, the debug log, and the switch that keeps the front end's tests off the network |
| `mail.rs` | what the keys do to mail and contacts, what asks first, undo and redo (`Actions`) |
| `navigation.rs` | the tabs, their drawers and keys |
| `store.rs` | the database: opening it, mail coming in, senders, remote content, search |
| `store/schema.rs` | the tables and their migrations |
| `store/model.rs`, `store/mailbox.rs`, `store/rows.rs` | what the app reads and writes, the mailboxes, rows read into structs |
| `store/changes.rs` | moves, read state, deleting for good, the queue's changes |
| `store/drafts.rs`, `store/attaching.rs` | drafts, and their files |
| `store/cache.rs` | downloaded attachments |
| `store/contacts.rs`, `store/merge.rs`, `store/held.rs` | contacts, merging them, messages held out of a thread |
| `store/settings.rs` | signatures, language rules, words, settings |
| `store/sync.rs`, `store/records.rs`, `store/cards.rs` | the sync's side of the database, the records, the address book |
| `sync.rs`, `sync/push.rs` | the sync: changes followed, status; the server's push stream |
| `sync/outgoing.rs` | the queue sent: moves, drafts, mail |
| `sync/backfill.rs` | all of the server's mail brought in |
| `sync/records.rs`, `sync/cards.rs` | the records and the address book, read and written |
| `sync/import.rs`, `import.rs` | an mbox imported into the account; read and planned |
| `recovery.rs` | point-in-time recovery: the hook, the archiving thread, the command line |
| `recovery/wal.rs`, `recovery/archive.rs`, `recovery/archiver.rs` | SQLite's log read, the archive's files, commits copied into it |
| `recovery/restore.rs`, `recovery/maintain.rs` | restoring, and keeping the archive to 30 days |
| `jmap.rs` | the JMAP client |
| `account.rs`, `config.rs` | the account, its token in the Keychain, connecting; `config.toml` |
| `headers.rs`, `dmarc.rs` | a message's header section; whether it's from who it says |
| `address.rs`, `query.rs` | addresses parsed and written, a search's words parsed |
| `contacts.rs` | contacts in order, found and suggested |
| `contact_picture.rs` | a contact's picture read, cropped and kept |
| `faces.rs` | the faces drawn for contacts with no picture |
| `memo.rs` | who a message went to, and a forward's header |
| `rich.rs` | rich text, and our subset of HTML and plain text written from it |
| `rich/from_html.rs`, `rich/from_text.rs` | an HTML part, a text part, read as rich text |
| `rich/edit.rs` | rich text kept in step with edits |
| `rich/forward.rs` | forwards found in a message's text |
| `rich/headers.rs` | header names, forward markers and subject prefixes, by language |
| `format.rs` | dates, sizes, quoting and forwarding |
| `find.rs` | words found in a text |
| `images.rs` | images in mail: fetched, checked, made pixels |
| `spelling.rs` | spellchecking, suggestions and diacritics |
| `languages.rs` | language rules |
| `quarantine.rs` | files from mail marked as downloaded |
| `uploads.rs` | how far each file being sent has got |
| `color.rs` | colors in OKLCH, in Display P3's values |
| `app_log.rs` | the log file |
| `sample.rs`, `sample/scenarios.rs`, `sample/pictures.rs`, `mail_file.rs` | sample mail, the preview's threads and pictures, mail from a JSON file |

### The Mac app

Paths are under `src/`.

| File | |
|---|---|
| `main.rs` | arguments, globals, menus, the main window closing and opening again, `place_window` |
| `keys.rs` | the mail actions, their bindings, the number row by position |
| `mail.rs` | the core's `mail.rs` for every window: the one `Mail`, the events windows listen to, what shakes |
| `root.rs` | the main window: the page shown, search, actions on mail |
| `root/toolbar.rs` | the toolbar: tabs, the search field, its menus |
| `root/pages.rs` | Contacts and a contact's page, the editor, Settings, writing, and the ways back |
| `root/flights.rs` | what flies over the pages |
| `root/more_menu.rs` | the ⋮ menu |
| `root/history.rs` | back and forward through the pages shown |
| `root/contact_moves.rs` | contacts moved between drawers |
| `root/drawers.rs` | the drawers along the bottom, and one coming up for a flight |
| `root/find.rs` | the find field in the toolbar |
| `tab_pill.rs` | the open tab's pill, sliding |
| `email_window.rs` | a message in its own window |
| `mail_list.rs` | the list of messages: a mailbox's, a search's, a contact's |
| `list_scroll.rs` | a list's scroll position, and half pages |
| `marks.rs` | counts and marked rows |
| `email_view.rs` | a thread open: its messages, its sheets, a reply at its bottom |
| `email_view/texts.rs` | a message's text, its forwards and its images |
| `email_view/files.rs` | a message's attachments: their rows, opening and saving them |
| `email_view/reading.rs` | marking as read, and the pill that counts down |
| `email_view/scrolling.rs` | the column gliding from message to message |
| `email_view/subject.rs` | the subject going up into the toolbar as the page scrolls |
| `email_view/band.rs` | the band over a new or blocked sender's mail, and in Spam |
| `email_view/image_menu.rs` | the menu on an image |
| `email_view/finding.rs` | finding in the open thread |
| `memo.rs` | who a message went to, and a forward's header, drawn |
| `margin.rs` | who wrote a message, beside its sheet |
| `quote_button.rs` | the button that shows and hides a quote |
| `original.rs` | the original in a private web view |
| `opening.rs` | links and files opened with macOS's `open`; nothing off screen |
| `images.rs` | images in mail as gpui draws them: loaded in the background, kept while they're shown |
| `attachments.rs` | attachments opened, and saved to Downloads |
| `downloads.rs` | attachments downloaded in the background |
| `compose.rs` | writing a message: fields, recipients, draft, sending |
| `compose/band.rs` | the band under it: language, formatting, Discard, Send |
| `compose/files.rs` | the files it carries |
| `pills.rs` | a recipient's pill |
| `text_field.rs` | the text field, and its parts in `text_field/`: |
| `text_field/{editing,input,movement,keys}.rs` | changes and undo, macOS's text input, the cursor and the selection, key bindings |
| `text_field/{formatting,links,words,menu}.rs` | styles and lists, the link popup, spelling and diacritics, the right-click menus |
| `text_field/{layout,element,pictures}.rs` | lines shaped and wrapped, drawing them, images in text |
| `spelling.rs`, `spelling_walk.rs` | the dictionaries loaded in the background, `⌘S` through the misspellings |
| `input_source.rs` | the keyboard following the language |
| `contact_list.rs` | the contacts' index |
| `contact_card.rs`, `hover_card.rs` | a contact's card, on their page and over any page |
| `contact_editor.rs` | editing and adding a contact |
| `avatars.rs`, `feather.rs` | pictures as drawn, soft edges |
| `confirm.rs`, `confirm/bubble.rs`, `confirm/choices.rs` | questions, where their bubble goes, and what's picked in one |
| `picture_crop.rs` | cropping a contact's picture |
| `settings_page.rs`, `settings_page/account.rs`, `secret_field.rs` | Settings, its Account, and the token's field |
| `help.rs`, `empty.rs` | the shortcuts panel, empty lists' drawings |
| `flight.rs`, `glide.rs`, `shake.rs`, `wheel.rs` | motion: envelopes, gliding columns, a refused move, a smooth mouse wheel |
| `fold.rs`, `fold/paper.rs`, `underline.rs` | the folded corner, its outline and shadow, the line under a name |
| `theme.rs`, `color.rs`, `ui.rs`, `fonts.rs`, `layout.rs` | colors, shared pieces and buttons, fonts, the columns |
| `window_state.rs`, `dock.rs`, `pasteboard.rs` | the window's place, the Dock's badge, HTML on the pasteboard |
| `store.rs`, `sync.rs`, `account.rs`, `config.rs` | what gpui needs of the core's: the database open, the sync running, the account being connected |
| `vacuuming.rs` | the vacuum's screen as the app starts |
| `input_log.rs` | the input events the VM's driver waits for |
| `ui_tests.rs`, `ui_tests/` | the UI tested off screen |

## Storage

`~/Library/Application Support/Waterway/` has `mail.sqlite` (WAL), `Attachments/` (downloads and drafts' files, a private folder each) and `Recovery/`. What no message names any more is cleared from `Attachments/` as the app starts.

- **Threads.** Every message is in a thread, and `threads.mailbox` is where it is, one place only. It's empty for a thread of only mine. A message's role (`received`, `sent`, `draft`) and its thread's place give its mailbox (`Role::mailbox_in`). `trashed_from`, `blocked_from` and `spam_from` remember where a thread was. Triggers keep `latest_at` and `arrived_at`.
- **Messages** keep their HTML as it came, their header section, what the sheet shows (`rich`, JSON), plain text for search and a preview. `emails_search` is an FTS5 index kept by triggers.
- **Contacts** have one address or more, in order, and an address belongs to one contact, ignoring case. A message names the address it came from, so its sender is whoever has that address.
- **Writes.** Every change queues what the server must be told (`pending_changes`) in the same transaction. A newer change to the same field replaces the pending one under a new id, so acknowledging the old one leaves it pending. Transactions take the write lock at once, and nested ones are savepoints.
- **Ids** of messages, threads, attachments and queued changes are never reused.
- **Checkpoints** are the archive's alone. Open a database only with `Store::open` or `store::connect`.
- **Schema.** `SCHEMA` is version 1, and `MIGRATIONS` has every step since. A database from a newer version isn't opened.

## Tests

```sh
cargo fmt --check
cargo clippy --all-targets        # and again with --features ui-tests
cargo test                        # both crates: storage, actions, undo and redo, sync logic, recovery, parsing, formatting
script/check-core                 # the core on its own: no UI framework, and it builds for an iPhone
script/ui-test [scenario...]      # the UI off screen on this Mac (--list names the scenarios)
script/stalwart test              # the sync against the local Stalwart
script/vm/e2e core                # the app in a macOS VM, its core tier
script/vm/e2e full                # every scenario
script/cargo-link-test            # script/cargo-link, on fixtures and real builds
script/prune-e2e-runs-test        # script/prune-e2e-runs, on fixtures
```

Before each commit: formatting, both Clippy runs, `cargo test`, and after a change in `core/` `script/check-core`. From the root, Cargo goes over both crates. `cargo test -p waterway-core` runs the core's tests alone. After a UI change: `script/ui-test`, `script/vm/e2e core` and the scenarios it touches. After a change to the sync: `script/stalwart test`. Before merging a phase: `script/vm/e2e full`.

**Off screen.** `script/ui-test` runs each scenario (`src/ui_tests/`) in a process of its own, on a new database, in the app's own window at -10000,-10000. Keys go straight to gpui, time is gpui's test clock, and checks read the log, the database and the test clipboard. Nothing shows on screen or reaches past the app. The window is never active, so focus and blur, macOS's text system, keyboard layouts and real windows are the VM's to test. Logs, databases and pictures are in `target/ui-tests/<scenario>/`.

**In the VM.** `script/vm/e2e` builds the app and the test's driver, copies them into the `macos-dev` [Lima](https://lima-vm.io) VM and drives the app there with real input. The output is in `target/e2e-vm/<timestamp>/`: look at the screenshots even when it passes. Each scenario starts from a new database and stops at its first failed check. `script/e2e/run` has the scenarios and their two tiers. Don't run it on the Mac itself: it takes over the mouse and keyboard. The `jmap` scenario starts Stalwart on this Mac and reaches it through a tunnel.

The VM is shared with Self and its runs take turns, so leave it running. `script/vm/start` starts it: do that when work begins, as it's busy for its first minutes. `script/prune-e2e-runs` lists the runs that can go, all but the newest 10 and those a tracked file names (`e2e-vm/<run>`), and `--delete` removes them. The driver and helpers in `script/e2e/kit/` are vendored from the `macos-vm-e2e` skill: edit them there.

# Waterway

<img src="assets/app-icon/Waterway-1024.png" width="96" alt="">

A macOS email client for [JMAP](https://jmap.io) (Fastmail), written in Rust with
[gpui](https://github.com/zed-industries/zed/tree/main/crates/gpui). Everything you do happens
on a local SQLite database first; syncing with the server runs in the background (Phase 6).

What it's for:

- **Spam review that shows who it is.** A new (or blocked) sender's whole address is in a band over
  their message, under its subject (purple for a new sender, as their name is in a list), with
  Approve and Block; `c` copies any sender's, and a Reply-To that differs from the sender is a row
  of its own at the top of the sheet.
- **No screener.** Mail from senders you haven't approved lands in the inbox anyway, among the
  rest by its date, the sender's name in purple with a glowing question mark in a circle before
  it until they're approved, and never loads remote images or other external content. `q`
  approves the sender; `e` blocks them instead. In Spam, `q` takes the message out of it too, to
  Sort through (to News, a newsletter's sender's; back in its thread, one held out of it), even
  for a sender approved already.
- **An inbox in drawers.** Along the bottom of the page, over the mail, are the drawers: the
  archive (white), where `a` puts a thread; Sort through (yellow), everything in the inbox, read or
  not, newest first (a message read stays where it is), where `s` puts one back; and Get back to
  (red), where `d` puts one. Then three more, as far apart as the others, as white as the archive,
  each only an icon and its key: Spam (a shield, `x`), Blocked (a ban, `e`) and the Trash (a bin,
  `⌫`). The archive is as wide as those three together, balancing them at the other end of the
  row; Sort through and Get back to share the rest. Their keys are along the left of the keyboard
  as the drawers are along the page, and with `⇧` each opens its drawer (`⇧A`, `⇧S`, `⇧D`, `⇧X`,
  `⇧E`, `⇧⌫`). They're over the Inbox's pages and search results, so a message goes into one
  from there: the drawers' lists and a message's page (not while a reply's being written). News
  has none.
  They're level, each in its full color, a little
  shadow under it; on a drawer's list, that one is pulled out, taller, and nothing else changes
  (the others aren't darkened); on a message's page, the one its thread is in, wherever it was
  opened from. On Sort through and Get back to,
  how many threads each holds (not on the others: the archive only fills up); on each, the key that
  moves one into it, in a keycap. Empty, Sort through and Get back to
  lose their color: in the page's own, a hairline round them, only their check is green; the
  archive, Spam, Blocked and the Trash look like that always (without the check). A click
  opens one. They stand in a mist of the page's color, the mail fading into it as it scrolls under
  them. Every list's name heads it, a drawer's or a tab's, centered, underlined in its own color
  (the named drawers' own; Spam brown, Blocked purple, the Trash white, Sent green, News blue,
  Drafts teal) by a stroke thinning out to a point at its left end and to a soft, round tip at its
  right, a degree off, drawn in from the left as the list opens (`references/inbox-mist.html`,
  Centered). The toolbar's tabs are the Inbox (with its drawers), Writings, News and Contacts.
  Only archiving (or moving it elsewhere) takes a message out of the inbox.
- **Writings.** What I write, under a tab of its own (`⌘2`), in two drawers along the bottom of
  its pages, sharing the row: Sent (where the tab opens), light green, and Drafts, white, saying
  how many drafts there are (nothing, with none). `⌥S` and `⌥D` open them from anywhere, Tab and
  ⇧Tab go from one to the other, a click opens one. A new message, a forward or a draft
  is written under Writings too, its drawers under the sheet (neither pulled out); Escape keeps
  it in Drafts, its envelope flying into the drawer, and the page lands on the drafts' list, it
  selected (the back button says Drafts once something's written).
- **Contacts.** Everyone who has ever written is a contact, and their flags are the contact's
  (approved, in the news, blocked): one place for who someone is. The toolbar's last tab, Contacts
  (`⌘4`), has three drawers along the bottom of its pages, sharing the row, each saying how many
  it holds: Approved (where it opens), light green; New senders (who's written but isn't approved
  yet), purple; and Blocked, white. Tab and ⇧Tab go from one to the next, around, and a click
  opens one. Each lists its contacts in
  alphabetical order, case and diacritics aside (Čapek among the Cs), under their letters, each on
  a card of their own: picture, name (or the address, without one), primary address, and News if
  their mail goes there. The search finds anyone, whatever drawer they're in (none pulled out),
  saying New sender or Blocked of those who are. `j`/`k`, `h`/`l` from letter to letter, `g`/`G`,
  `⌃D`/`⌃U` half a page, as on a list of mail; Return (or a click) opens their page. New contact,
  under Approved's title (or `n`), adds one by hand: known (approved) from the start, their page
  shown once they're saved. Two or more marked with `v` (or a count, `3m`), `m` merges them into
  the first,
  once asked (Return; Escape doesn't): it keeps its name, primary address, flags (known, News,
  blocked) and picture (where it has no name, company or picture, it takes the first of the
  others'), the others' addresses join its own after its primary, their mail with them, filed as
  its is (into News, Sort through or out of Blocked), and the others go. It can't be undone; an
  address taken off in the editor is a contact of its own again.
- **A page for each person.** A contact's page is their card over all their mail: their picture,
  name and addresses (the primary first; text to select and copy, a drag across them, ⌘C), what they
  are (Known, New sender, Blocked, and what that means), and a switch for where their mail goes,
  Sort through or News (from then on, and what of theirs is in the inbox, or in News, now; a click,
  no question, nothing to undo: it switches back). A new sender's card has Approve and Block, as the
  band does. Under it, each thread they wrote in, by their latest message, wherever it is (a badge
  says where), under the dates, loading as it scrolls. A click on someone's name or picture beside
  their message, or on the band's address (a link), opens their page, in the Contacts tab; Escape
  goes back to the message (from the index, to their drawer's, the one they're in now: approved on
  their page, Approved). Contacts' drawers are along the bottom of their page, theirs pulled out,
  and of a message opened from it. A contact's name
  is the one their mail goes by, in lists and threads; mail coming in fills it in only when it's
  empty.
- **Their card over the page.** The mouse resting on someone's name on a list's row, their name or
  picture beside their message, or the band's address shows their card, a narrower one, after an
  eighth of a second: their picture, name, company and addresses (text to select and copy), what
  they are, the switch for where their mail goes, and Edit (the editor, over their page in the main
  window); a click on their picture opens their page. It stays while the mouse goes onto it, and
  goes a moment after the mouse has left both it and their name, at once with a key (not a ⌘ one: ⌘C
  copies from it), a click beside it, a scroll or another page. A click before it has shown (on
  their name, which opens their page) and it doesn't. Not on their own page.
- **Editing a contact.** `i` on their page or the index (or the card's Edit): their name, the
  company they're with (on their card under their name, by a building; none if it's empty), and
  their addresses, the primary first, another made the primary or taken off, one added in the
  empty field at the end (another comes under it). Return, `⌘S` or `⌘Return` saves; Escape leaves
  it as it was. What isn't an address is said, and nothing saved. An address is one contact's: one
  that's someone else's says whose it is as it's typed (in red), and isn't saved; merging the two
  on the index makes them one (`m`). One taken off that has written is a contact of its own again,
  as this one was. A thread is
  someone's when all the mail that came in it is theirs, from any of their addresses: News,
  blocking and Spam move it whole.
- **A contact's picture.** In the editor, a click on the picture (or Choose…) opens macOS's
  panel, or an image is dropped on it from the Finder: JPEG, PNG, WebP, GIF, TIFF, BMP, and
  through macOS HEIC too, turned upright as the camera had it. It shows under a circle, the rest
  of it dimmed, to move and zoom: drag it (or the arrow keys), and zoom with the slider under it,
  its − and +, the scroll wheel (about the mouse) or `=` and `-`, up to five times in. Done
  (Return) keeps what's in the circle, 256 pixels across at most (never blown up), as they're
  saved; Cancel (Escape, or a click beside it) keeps nothing. Remove takes it off. It's their
  picture beside their messages, on their card and on the index's.
- **A face for everyone without a picture.** A contact with no picture of their own has a face
  drawn for them (`faces.rs`): a cream head and dark shoulders on a gradient, light at the top left
  and deeper at the bottom right, as the mockups' stand-ins were. Its two colors are theirs alone:
  the background's hue and the shoulders' (well round the wheel from it), kept with the contact,
  unique together in the database, and picked as they're added from a sequence that spreads them
  out (the background by the golden angle), so contacts added one after another differ most.
  Whole degrees give 65,160 of them. It's their picture wherever theirs would be, and the editor's
  until one's chosen.
- **Sorting.** Moving a message into another drawer or mailbox is sorting it: `a`, `s` and `d`,
  spam, the Trash, News, blocking its sender. Moving an approved sender's message to Spam, or
  blocking them, asks first (Return, Escape), as moving a sender to News does. Sorted from its page,
  the page goes on to the message under it in the list it was opened from (with none under it, to
  the list's first), sliding up into its place as its sheet shrinks into its envelope, which flies
  off; with nothing left there, back to the list, which says it's empty. `⌘Z` puts it back, and the
  page goes back to it, the envelope flying back to its sheet. (In a message's own window, sorting
  it closes the window.) A move goes one way: its key where the message is already (`a` in the
  archive, `⌫` in the Trash, `x` in Spam, `e` on a blocked sender's, `⇧N` in News), or where it
  can't go (a draft to the archive; a blocked sender's anywhere but the Trash), does nothing, and
  the message shakes its head, its sheet or row going from side to side (`shake.rs`; not with
  Reduce Motion). Out of a place is into another: `s` takes mail out of the archive, Spam, Blocked
  or the Trash, to Sort through.
- **Empty, and glad of it.** An empty drawer's or mailbox's list has a little drawing of what it's
  for with nothing in it, in its color, over a friendly line and what puts mail there: an in-tray
  swept clean for Sort through ("All sorted", with a green check), an alarm clock asleep for Get
  back to ("Nothing to get back to"), a box for the archive, a paper plane for Sent, a newspaper
  for News, a shield for Spam, a bin for the Trash, a door hanger for Blocked, a blank sheet and a
  pencil for Drafts. Each is an SVG in `assets/empty/`, a group for each of its inks, drawn one
  over the other in the theme's colors (`empty.rs`).
- **Read when you've read it.** A message is marked read once it's been read to its end: 3 seconds
  after the bottom of its sheet is on the page. In its bottom left corner, where the eye is at the
  end of the text, a green ring fills up, "Marking as read"; then it's gone, and the folded corner
  unfolds. Going on sooner, or never getting to the end of a long one, leaves it unread.
- **A conversation.** Who wrote a message is beside its sheet, as in Messages: their contact's
  picture (or their face), level with the top of the sheet, and under it their name and when, in
  the margin on the left of theirs; mine on the right of mine, and of what I'm writing, with no
  picture (there's none of me yet): the name and when start at the top of the sheet. No address
  there, and no buttons beside a message: the keys do it all (`⌘/` lists them). In a narrow window
  (a message's own) the margins have only the picture, and the name and when are on a line above
  the sheet, on its side.
- **Who it went to.** At the top of a message's sheet, as a memo's header, are To and Cc (and Bcc
  on mine) in rows, as compose has them, a hairline under them fading into the sheet at its
  ends: "you" first, in bold, then the others by name, their card as the mouse rests on one (no
  contact: their address), the address where there's no name. A Reply-To that isn't the sender is a row over them, "Reply to" and its
  address, as plain as the others; its tooltip says where the message came from, and where
  that's at another domain, to check it's theirs. Every message has one, to you alone ("To you")
  and yours to one person too (a reply to one of a group, or to a Reply-To, says whom). One
  naming nobody, you had in Bcc: "Bcc you" (`references/recipients.html`, Memo).
- **Labels, stamped on the page.** Where a thread is and who sent it are stamped in the top right
  of its page, by the sheets, the first level with the subject, and stay there as the thread
  scrolls under them: Spam, Get back to, Archived, Deleted, New sender, Blocked, in capitals in
  their ink (brown, red, gray, gray, purple, gray), a little crooked and rough at the edge, as a
  rubber stamp is (`references/labels.html`, Stamps). Where it is is the thread's one place; who
  sent it, all of its messages'. A newsletter (in News, or from a news sender wherever it is) has
  a Newsletter sticker instead, last: stuck on the page rather than stamped, in News's blue, the
  letters and a newspaper light on it, its edge clean and a soft shadow under it. Sort through
  says nothing, nor a thread of only mine in no drawer.
  None under a name in the margin. In a message's own window, each is its icon alone, its name
  under the mouse.
- **Threads, each in one place.** A reply goes into the thread of the message it answers, once
  it's sent (a draft is a thread of its own until then). A thread is in one place, every message
  of it with it: never archived and in Sort through at once. What the keys do, they do to the whole
  thread, from any of its messages, mine too; mine stays in Sent (or Drafts) wherever its thread
  is, but for the Trash, where all of it goes. A thread of only mine is in no drawer until it's put
  in one (`d`: waiting on an answer). New mail takes its thread along: an answer to a thread
  archived, deleted or of only mine brings all of it to Sort through (or News, or Blocked, as its
  sender's mail goes); one waiting in Get back to stays there, the answer unread in it, and one in
  Spam stays, unless the sender's approved (a blocked sender's goes to Blocked from either). Spam
  and Blocked are about who sent a message: one bound there (`x`, a blocked sender's, spam as it
  came) from someone in another's thread, where someone else's mail came in, is held out of it, on a
  thread of its own, and the thread stays where it is. The band over it says where it was written
  ("Wrote in" the thread's subject; a click opens it there, after the message it came after). `s`
  puts it back in its thread (which comes to Sort through, as new mail would), and so does letting a
  blocked sender in (`q`), but for mail of theirs that was read already, which goes back as it was;
  `e` holds a sender's mail out of others' threads wherever they are (but the Trash). A reply
  from someone else or letting one sender in keeps the others' blocked mail in Blocked and
  their deleted mail in the Trash. A message in a
  thread shows with the others, oldest first, every one in full on a sheet of its own, one under
  the other, close together. The thread's subject (its first message's) is a heading in the middle
  of the page above them all (a long one on more lines, no wider than a sheet), and the sheets
  don't repeat it. A
  message on its own looks the same: its subject above its sheet. Every sheet is as big as a message
  on its own; the current one (what the keys do is done to it) has a gold dot beside its first line,
  in the sheet's padding, as a list's selected one has. `j` and `k` go from message to message, the
  dot going with them while the page glides up or down until it's a little above the middle of the
  page (or at its top, if it's taller than the page), `g` and `G` to the first and the last; the mouse moving over a sheet picks it, as
  in a list (a click too). A message opened further down a thread is a little above the middle of
  the page too. A list shows how many messages a thread has, on a little stack. `a` archives the
  whole thread, whichever of its messages is selected in a list or current in a thread, mine too
  (mine stay in Sent); archived already, it does nothing (`s` takes it out).
- **One-key shortcuts.** Plain letters when no text field has the keyboard; the same with `⌘`
  inside one (`⌘S` sorts through; `⌘A` archives, except in a text field, where it selects all).
- **Languages.** Spellchecking in English and Slovak (Hunspell dictionaries, as in Self), a
  message's language picked from its recipient (`.sk` is Slovak; rules per address, domain and
  top-level domain in Settings), the keyboard following it, and a signature for each language.
  While writing, `⌘S` goes to the misspelled word behind the cursor and opens its suggestions,
  as in Self: again, the one before; Tab and ⇧Tab in its menu, the next and the one before;
  1–9 picks a suggestion, `L` learns the word, `I` ignores it, each going on to the next.
- **Diacritics as you type** (from Self). In a Slovak message, a misspelled word typed without its
  diacritics gets them when a space finishes it, with no question asked: `napriklad` becomes
  `napríklad`, `uz` `už`. So does a mark typed right after it that ends a word, `. , : ; ! ? …`,
  a closing bracket or quote or a dash (`co?` → `čo?`), and Return in the body; not `-`, `'` or
  `/`, which come inside words and links; and Tab, ⇧Tab or Return leaving a field, for the word
  just typed there (the subject's last word, going on to the body). ⌘Z takes them off again,
  leaving what finished the word (the subject's: ⇧Tab back to it first), and ⇧⌘Z puts them back. Only when the word is clear: of the dictionary's words that
  differ from it only in their diacritics, the one that's at least ten times as frequent as the
  next (`už`, not the rare `úž`), and none if there's no such word (`nas` could be `nás` or
  `náš`, so it stays). The frequencies are the Slovak words with diacritics among the 50,000 most
  frequent in OpenSubtitles 2018 (`dictionaries/sk_SK_frequencies.txt`, made by
  `script/fetch-word-frequencies`, from [FrequencyWords](https://github.com/hermitdave/FrequencyWords)
  by Hermit Dave, CC BY-SA 4.0). A word that isn't among them is fixed if exactly one way of
  putting marks on it makes a word (`tazkopadnejsi` → `ťažkopádnejší`), trying at most 2,048
  ways, which Slovak spelling narrows (no `ď ť ň ľ` before e and i, `ä` only after b, p, m and v,
  `ĺ ŕ` only between consonants). Learned and ignored words are left as typed, and so is
  monospaced text and a link's. Settings turns it off (`spelling.rs`, `text_field.rs`).
- **Writing in place.** A new message (`w`, `⌘N` anywhere), a forward or a draft is a page of its
  own under Writings, a sheet like a message's with me beside it on the right, what it is under my
  name, Sent's and Drafts' drawers along the bottom of the page. A reply is
  written on a sheet at the bottom of the thread it answers (in a message's own window too), the
  page gliding to it as j and k go to a message, a little above its middle, the message it answers
  keeping its dot meanwhile. Along the bottom of the sheet, its buttons, led by their keys: the
  language, Close, Discard, and Send on the right. Escape or `⌘W` closes it and keeps the draft,
  its sheet shrinking into an envelope that flies into the Drafts drawer (as when another page is
  picked meanwhile), the page landing on the drafts' list (with nothing written, nothing's kept,
  and the page goes back to where it was written from); a reply only opened, with nothing
  written, isn't kept. Sent, a new message's envelope flies into the Sent drawer, and the page
  goes back to where it was written from; a reply stays in its thread, the current message.
  Drafts themselves cannot be replied to.
  There's one reply, to everyone: whoever it's answered to (its Reply-To, or its sender) in To,
  everyone else it was to or copied to in Cc, me aside, each once; a follow-up to my own goes to
  whom it went, its To and Cc (never its Bcc). Taking them out of To and Cc narrows it.
  If a draft fails to save, the editor stays open with the error so you can retry. Its fields are
  To, Cc, Bcc (kept with the draft, and with the message sent) and Subject, Tab going down them.
  Cc and Bcc are hidden till they're asked for (`references/cc-bcc.html`, Cc Bcc on To's row):
  quiet words at the right end of To, a click on one showing its row with the cursor in it, its
  word gone; ⌥⌘C and ⌥⌘B do it from any field (as in macOS Mail), and in their row, empty, hide it
  again, the cursor back where it was (with anyone in it, it shakes). A row with anyone in it
  always shows (a reply's Cc, a draft's Bcc); one left empty hides again as the cursor goes to
  To, the subject or the text. Tab and ⇧Tab skip what's hidden.
  In To, Cc and Bcc, angle brackets inside a quoted name stay part of the name, and contacts are
  suggested as a name or an address is typed, in a menu under the field: known ones only (no new
  sender, nor a blocked one), whose name or address has every word typed, case and diacritics
  aside; each contact's picture and name by their primary address, their other addresses that
  match under it, those whose name or address starts with what's typed first. ↓ and ↑ go through
  them, Return (or a click) puts one in, Tab too and goes on to the next field, and Escape closes
  them; ⌘Z takes one back. An address typed whole is the one put in; one in the field already
  isn't suggested.
- **Recipients as pills.** In To, Cc and Bcc each recipient is a pill, outlined in blue, with an ×
  to take it away (`references/address-pills.html`: Outlined, long lists wrapping): a contact's by
  their name, their picture (or face) at its left end; an address no contact has gray, the address
  itself, no picture; what isn't an address red, a wavy line under it. A comma or a semicolon finishes one as it's typed (the
  contact suggested for it, if there is one), and so does leaving the field. ⌫ at the start of
  what's typed selects the last pill (filled in blue, showing which address of theirs it is), ⌫
  again or ⌦ takes it away, ← and → go along them (past the last, back to typing), a double-click
  takes one out into what's typed to fix it, and ⌘Z takes the last of those back. The mouse
  resting on one says its address. A reply to a message that asks for replies at another address
  than its sender's has that address in To, a pill as any other (the thread's memo says so).
- **Writing in rich text**, with no markers: what's written looks as it will. `⌘B`, `⌘I`, `⌘⇧X`
  and `⌘E` make the selection (or what's typed next) bold, italic, struck through or monospaced;
  `⌘⌥1`–`⌘⌥3` a heading and `⌘⌥0` text again; `⌘⇧8` and `⌘⇧7` a bulleted or numbered list, as
  `- ` and `1. ` do at the start of a paragraph (`> ` a quote). In a list, Return on an empty item
  ends it, `⌫` at an item's start makes it text, and Tab and `⇧Tab` change its level. `⌘K` links
  the selection to the URL on the clipboard (or the URL it is), or takes a link off; a URL typed
  or pasted is a link. Rich text pasted from a browser (or a message) keeps what our subset has,
  and what's copied keeps its formatting. A reply quotes what the message shows, a quote deeper.
  Sent, it goes as HTML (our subset) and as text, from the same rich text; a draft keeps it.
- **Messages in windows of their own**, from anywhere: `o`, or ⌘-click a row.
- **Attachments on demand.** Their names and sizes are always shown; they download when opened.
- **Search** ranks with SQLite FTS5's BM25 (subject weighing most), ignoring diacritics. While
  the field has the keyboard (`/`, a click in it, back to it from a result), nothing in the
  results is selected, messages or contacts, no gold dot left on the one read last (and `⌘D`
  there moves nothing); Return or ↓ goes on to them, the first selected. The × in the field's
  corner empties it. In Contacts it searches contacts only ("Search contacts"): the index, only
  those whose name, company or one of whose addresses has every word typed, case and diacritics
  aside (`novak` finds Nováková); back from one's page comes back to them.
- **News.** Newsletters go to their own tab: `⇧N` moves a sender's mail there, from now on, once
  you've said yes to a question over the page (Return; Escape doesn't). `s` on mail in News takes
  the sender out, their mail there back in the inbox, from now on too, without asking. A newsletter
  put in Get back to (`d`) stays in News too, a little red Get back to badge on its row there, until
  it goes anywhere else (archived, say): then it leaves both. At inbox zero, Sort through says so
  and shows nothing else (not the news). News has no drawers along the bottom of its pages: its
  list and a message from it go down to the bottom of the window.
- **Trash.** `⌫` moves a message's thread to the Trash, mine too (out of Sent until it's put
  back); there, `s` takes it to Sort through (`a` and `d` to the archive and Get back to), and a
  thread of only mine back where it was (in no drawer: Sent, Drafts). A draft doesn't go there:
  `⌫` on one in Drafts, or discarding one being written (⇧⌘⌫), deletes it for good, nothing
  flying (it goes nowhere), and ⌘Z brings it back as it was. Undoing a move out of the Trash keeps the original deletion date and the
  place the thread came from. A reply sent into a thread in the Trash brings it back where it was.
  The Trash is a drawer; Drafts is one of Writings'. The Trash keeps a thread 30 days, then
  deletes it for good (as the app starts, and every hour while it runs); "Permanently delete
  all", outlined in red in the middle under its mail, deletes all of it for good, after asking
  (Return, Escape), and "Permanently delete this thread", the same under a thread open there, all
  of that thread (the page goes back to the Trash's list, or its own window closes). Gone for
  good, the server's told to destroy it too, and ⌘Z has nothing of it to put back. What's waiting
  to be sent stays until it's gone (the server needs it to send it).
- **Blocking.** `e` (beside `q` on a new sender's message) blocks the sender for good: all of
  their mail, wherever it is (Sort through, News, Get back to, the archive, Spam: all but the
  Trash), and whatever they send later, wherever it's filed, goes to Blocked, a drawer (`⇧E`),
  where none of it loads remote content; each thread remembers where it was. A blocked sender
  isn't approved or in the news any more, and their mail stays in Blocked: `a`, `d` and `x` on it
  do nothing (only `⌫` takes it, to the Trash). `q` lets them in, approved (on a row of theirs
  whose message is mine, a reply, too), each thread back where it was: the archive, Get back to
  or Spam, and the rest (News too) to Sort through, as does a thread new mail came in while they
  were blocked. The band over their message says Blocked, with Approve. `s` lets them in too, a
  new sender again (not approved), and takes that thread to Sort through. `⌘Z` undoes it.
- **Mail that goes somewhere shows it.** Archiving (or spam, trash, news) shrinks the message
  where it is into an envelope, which lifts off and flies into its drawer or tab, and that gulps
  it down. In a list, its row gets smaller and smaller, its text too, until it's the envelope, and
  the rows under it rise into the room it leaves as it goes. On its page, its text fades off the
  sheet as the sheet shrinks, and the next message's page slides up into its place. Spam turns it
  red on the way. Undo plays it backwards: the drawer spits the envelope out, the rows part to make
  room for it, and it grows back into the message where it shows again (gone back to another list
  than the one on the page, it opens in the middle of the page, its paper fading as it grows). A
  message sent shrinks the same way, from where it was written, and the Sent drawer swallows it. A
  reply stays in its thread: the message sent shows at once where it was written, and the page
  glides to it, a little above its middle, as j and k go to a message.
  Writing closed unsent, or left for another page, shrinks too, and the Drafts drawer swallows it.
- **A drawer comes up for it.** Mail moved into a drawer the page doesn't show (from News, which
  has none, or from Contacts; from Writings, into one of the inbox's) has that drawer slide up
  from the bottom, alone, at its place in its own row: the page's drawers slide down first, out of
  sight (where there are none, its mist comes up with it). It takes the envelope in, stays up 3
  seconds after, and slides back down, the page's drawers rising back into place. Undone, it comes
  up the same way first, to let the envelope out. If a second move needs a different drawer,
  the first slides down before the next one rises. It's the page's section's: another tab shown
  while it's up (or a page with other drawers), it's gone at once, theirs in place.
- **Mail in Waterway's own type.** A message shows in the app's font, size and colors, light and
  dark. Waterway keeps a subset of HTML (paragraphs, headings, lists, quotes, links, bold and
  italics). Very deeply nested HTML falls back to visible text. In plain text, links a newsletter
  wrote out as `text ( URL )` show as their text. Headings are
  larger, list items have their bullets and numbers, quotes a bar and muted text, links the
  accent color; a click on a link (not a drag) opens it in the browser. A table's data (a
  receipt's items, say) is in columns, each as wide as its widest cell (when they don't fit,
  the wide ones share the room and wrap), aligned as the HTML says, its header cells bold;
  tables that only lay a newsletter out are taken apart into paragraphs. An approved sender's
  images (and yours) are drawn: a paragraph of images alone as big as its HTML makes them (or as
  they are), no wider than the sheet, side by side as many as fit; one among text in it, no taller
  than a line. Inline images come from the message's attachments, and aren't listed again under
  it; one written into its HTML (a `data:` URL) from the HTML itself; the rest from the web, as
  the message is shown. A click on one opens the link it's in, if its HTML puts it in one, and
  nothing otherwise. For anyone else, nothing loads: an image is a chip in the text, a little
  colorful picture and its alt text, and a click opens it (or its link) in the browser, but not
  one written into the HTML, which has nowhere to open; decoration (an image with no alt text:
  icons, spacers) leaves nothing.
  An image that doesn't load is a chip too, or nothing if it's decoration. Tracking pixels (and
  spacers) leave nothing: an image smaller than 8 pixels either way is no picture, not even an
  icon. One whose HTML says so never loads; one whose HTML doesn't isn't drawn once it's loaded
  and turns out that small. A reply's quote and a forward leave decoration out, and so does HTML
  pasted.
- **The quote at the end of a reply is hidden.** What the reply quotes, under the line saying who
  wrote it (Gmail's, Apple Mail's, HEY's, Thunderbird's, in Slovak and Czech too: "On …, … wrote:",
  "Dňa … napísal(a):", even wrapped over two lines in a text part), or under the original's headers
  where nothing marks it as a quote (Outlook's, centrum.sk's), is left out when it's at the end: the
  messages before it are in the thread anyway. A box under the text, "Reveal quoted text", shows it,
  or `⌃Q` (the key while writing too); then it's "Hide quoted text", and `⌃Q` hides it again.
  A reply being written starts with its quote hidden too, under the same box: `⌃Q` puts it in the
  text, to edit, and takes it out again; the draft and what's sent have it. A quote between the
  reply's own lines stays (muted, with its bar), and a forward is never hidden (a forward further
  down, in a message the quote quotes, doesn't count).
- **The original, as it came.** A message's HTML, laid out as its sender made it, opens in a
  window of its own (`⇧O`, or the Original button under its text), in a web view where nothing
  runs (no JavaScript) and a click on a link opens it in the browser. Images and anything else
  from the web load there only for an approved sender's mail (or your own), and its inline
  images then come from its attachments; for anyone else, nothing calls home. A blocked sender's
  mail has no original to open. A message with nothing in it that shows as text says so.
- **Selectable text.** A message's subject, the band's address and the body select with the mouse
  (drag, double-click a word, triple-click a paragraph); `⌘C` copies the selection.
- **Names and addresses.** A name and its address on one line have a faint dot between them,
  `Jana Nováková · jana@example.sk`, with no angle brackets: a pill selected in To, Cc or Bcc (which
  take either as they're typed; a message's header has the usual `Jana Nováková <jana@example.sk>`, and so does the
  database). An address is always in a monospaced font (the system's SF Mono): in a list (a sender
  without a name), the band over a new sender's message, a message's text, the fields where one's
  typed (from its first letter, where an address goes), a question.
- **Mailboxes by date.** The archive, Sent, News, Spam, Drafts, Trash and Blocked load as you
  scroll, under quiet headings by date (Today, Yesterday, This week, Last week, Earlier this month,
  then the months): in capitals, the interface's own size, regular, a little gray, a faint line
  going on from each to the column's right edge. `h` and `l` jump from date to date.
- **Lists of paper.** A list has a sheet for each thread, as a message is on one open, with square
  corners and no date, all of them alike, in the order they were last written in: its oldest
  message unread, or, all of it read, its newest (mine too: whom I wrote, waiting on an answer).
  Sent has each thread I've written in by my latest message in it, Drafts each draft, search
  each thread by its best match. On its first line, the thread's subject (its first message's),
  then how many messages it has (on a little stack) and a paperclip for its attachments; on the
  second, who it's from
  (their name, their address only without one; sent, whom it's to), a little darker than the text
  after it, a faint chevron and the start of its text. The selected one has a gold dot beside its
  first line, in the sheet's padding; it moves with the selection, with `j` and `k` or the mouse
  moving over the sheets. Read or not, every sheet's text is in full color; an unread message's
  subject is semibold (a read one's regular), and its sheet has its top right corner folded down,
  showing a blue lining (open, its sheet too), the page showing where the corner was and the sheet's
  shadow following the fold. Read, the corner unfolds, turning over on the fold, standing up and
  then lying flat as a piece of paper does; marked unread, it folds back down. `m` on a sheet in a
  list reads all of its thread, or marks its newest unread again. `g` and `G` go to the
  first and the last. Another tab open slides its pill over; `⌘1`–`⌘4` pick one, `⌥Tab` and
  `⇧⌥Tab` go from tab to tab, around, and `Tab` and `⇧Tab` from drawer to drawer of the tab's,
  around (in News, both keys stay put). The tabs have no counts: Sort through's and Get back to's
  are on their drawers.
- **The ⋮ menu by keyboard.** `0` opens it; `j`/`k`, `h`/`l` (group by group), `g`/`G` and
  Return work in it as in a list.
- **Light and dark.** System, Light or Dark, in the ⋮ menu. The dark is "Warm graphite" from
  `references/dark.html`: a neutral grey with a trace of warmth, the sheets a step lighter than the
  page, and the blue left to the frame.
- **When, in words.** Beside a message's sheet, under who wrote it: "3 hours ago". A click shows the
  date in full instead, for every message, until clicked again.

## Status

- **Phase 1** (the logo): done, `references/logo.png`, made into the app icon by
  `script/make-icon`.
- **Phase 2** (the app on a local database with sample mail, no JMAP yet): done.
- **Phase 2.1** (the envelope animation, Trash, the archive's dates, the message on a sheet of
  paper with its buttons beside it): done, with the operator's picks from
  `references/frame.html` and `references/fonts.html`: the "Lagoon to sea" gradient around the
  pages, and Albert Sans.
- **Phase 2.2** (h/l between sections, the sliding tab pill, the dot for the selection and
  dimmer read mail, "3 hours ago" above the sheet, the buttons beside it led by their keys):
  done.
- **Phase 2.3** (power through from a button beside the inbox, approved senders then new
  senders; big headings, by date in every mailbox; threads): done.
- **Phase 2.4** (marked read after 3 seconds; threads in full, with j/k and g/G, h/l between
  threads; Tab between tabs; `0` and the keys in the ⋮ menu; the stacked thread count; a dark
  pill in dark mode; `references/dark.html`, ideas for an easier dark mode): done.
- **Phase 2.5** (a bigger window to start with, wider content, smaller gaps, the × in the
  search, back to the inbox after powering through, writing in the main window: a page for a
  new message, a reply at the bottom of its thread; powering through on a strip of yellow
  glass, the mouse selecting in lists, Sent after sending, ⌘S through the misspellings, a
  thread's current message bigger than the others): done.
- **Phase 2.6** (a thread's page glides from message to message; the others a touch smaller):
  done.
- **Phase 2.7** (the subject a heading in the middle of the page, the sender on one line, the
  thread's line down the middle, a message glided to a little above the middle of the page, `n` for
  a new message and `⇧N` for News after a question): done.
- **Phase 2.8** (no line joining a thread's sheets, the date in a sheet's top right corner, no
  To line; `Name · address`, with no angle brackets; addresses in a monospaced font; the dark
  mode "Warm graphite"): done.
- **Phase 2.9** (marking read in a sheet's bottom right corner, once it's on the page; the folded
  corner on a message open, turning over as it's read; a thread's sheets closer, the mouse picking
  one; the inbox's Unread and Seen; a little gray headings): done.
- **Phase 2.10** (`b` blocks a sender, their mail in Blocked, in the ⋮ menu; the inbox's "New",
  where a new sender's mail stays read or not, with Power through beside its heading; a list's
  subjects semibold): done.
- **Phase 2.11** (powering through all of "New" in one go, from the approved senders' straight on
  to the new senders'): done.
- **Phase 2.12** (a thread as a conversation, from `references/thread.html`: who wrote each
  message beside its sheet, theirs on the left and mine on the right, no buttons beside it; a new
  or blocked sender's address in a band under the subject; "Marking as read" in the sheet's bottom
  left corner): done.
- **Phase 3** (mail shown from a simple subset of its HTML, or its text; the original in a
  window of its own; the quote at the end of a reply hidden; WYSIWYG writing: `phase3-plan.md`):
  done.
- **Phase 4** (4.1–4.12: the inbox's drawers and their keys, Drafts and the digits for the tabs,
  a message's labels, threads each in one place, the Trash's buttons, images for approved
  senders, diacritics as you type): done.
- **Phase 5** (contacts: everyone who has written, a page for each with all their mail, editing
  them, their pictures, adding one, searching them, Bcc, and contacts suggested in To, Cc and
  Bcc): done.
- **Phase 5.1** (who a message went to, on each message of a thread, with the Reply-To in place of
  the red line under the sender's name, `references/recipients.html`: the memo; recipients in To,
  Cc and Bcc as pills with an × to remove them, the same cue on a reply's To,
  `references/address-pills.html`: outlined, the cue on the pill alone): done.
- **Phase 6** (a local JMAP server to develop against, and JMAP sync with Fastmail; changes made
  while offline are already queued in `pending_changes`): next.

## Running

```sh
cargo run                         # the database in ~/Library/Application Support/Waterway
cargo run -- --db /tmp/mail.db    # another database; a new one starts with sample mail
cargo run -- --db /tmp/mail.db --empty   # a new one without sample mail
cargo run -- --db /tmp/mail.db --mail FILE.json   # a new one with the mail in a JSON file
cargo run -- --db /tmp/mail.db --preview   # a new one, with the preview's threads and pictures
WATERWAY_DEBUG=1 cargo run        # logs what it does to stderr (the e2e test reads this)
script/bundle [--install]         # Waterway.app in target/release/bundle.noindex/
script/preview [--keep]           # build Waterway.app and open it on a scratch database (a new
                                  # one with --preview)
script/preview --mail FILE.json   # the same, with the mail in a JSON file
```

Until there's a server, a new database is filled with sample mail (`src/sample.rs`): an inbox
with two messages from new senders, a message to get back to, news, spam, sent mail, a draft, the
trash and an archive
going back more than a year. The newest in the archive is a thread of messages longer than the
page (Sarah's roadmap for 2027, a question about it and her answer, unread). Or, with `--mail`,
with the mail in a JSON file (its format is in `src/mail_file.rs`): real mail, say, kept
outside the repo, each message in the mailbox the file gives it. Attachment files must be
relative to the JSON file and stay inside its folder. A failed import leaves the database ready
to retry. Incoming mail from your own address needs approval like any other sender. `--preview` (which
`script/preview` gives a new database) adds threads at the top of Sort through, each subject
saying what it shows of who a message went to (`src/sample/scenarios.rs`: a group thread of three
replying to all, with my reply's Bcc; only in Cc; a mailing list; a Reply-To at another domain and
at the sender's own; fourteen people; people no contact has; addresses with no names; a new sender
writing to a group; to me alone), written by made-up people to the database's identity. Then it
gives every other one of their people, and of the known contacts (those written with most
first), a picture: macOS's own account pictures, an owl, a sunflower, read from
`/Library/User Pictures` (`src/sample/pictures.rs`), so threads show people with a picture and
people with their face.

## Keyboard

| Key | |
|---|---|
| `a` / `⌘A` | Archive the whole thread (and mark read) |
| `s` / `⌘S` | Sort through: the whole thread in the inbox, from Get back to, the archive, Spam, Blocked or the Trash (from the Trash, a thread of only mine back where it was); from News, the sender's mail too, from now on; held out of a thread, back in it |
| `d` / `⌘D` | Get back to: the whole thread there, out of the inbox (read or not, as it was); news stays in News too |
| `x` / `⌘X` | Spam: the whole thread, or the sender's messages held out of someone else's (an approved sender's asks first: Return, Escape) |
| `e` | Block the sender (their threads to Blocked, from now on, and their messages out of others'; an approved one asks first) |
| `⌫` / `⌘⌫` | Delete: the whole thread to the Trash, mine too |
| `⇧A`, `⇧S`, `⇧D`, `⇧X`, `⇧E`, `⇧⌫` | Open that drawer: the archive, Sort through, Get back to, Spam, Blocked, the Trash |
| `⌥S`, `⌥D` | Open Writings' drawers: Sent, Drafts |
| `q` | Approve the sender (their remote content loads from then on; blocked, what of theirs was held out goes back in its thread); in Spam, the message comes out of it |
| `m` | Mark read or unread |
| `⇧N` | The sender's mail to News (it asks first: Return, Escape) |
| `c` / `⌘C` | Copy the sender's address (`⌘C` copies selected text instead, when there is some) |
| `o` / `⌘O` | Open in a new window (also ⌘-click) |
| `r` / `⌘R`, `f` | Reply (to everyone: take them out of To and Cc to narrow it), forward |
| `⌘Z` | Undo the last of the above (not under a question: Edit → Undo is greyed out there); done to rows marked, all of them at once |
| `j` / `k`, `↓` / `↑`, Return or Space | Move through a list, open; while reading: the thread's next, previous message |
| `h` / `l` | The previous, next section of a list (a mailbox's dates); while reading: the previous, next thread in the list |
| `g` / `G` | The first, last message of a list or a thread |
| Space / `⇧Space` | Scroll a message (in a list, Space opens the selected one) |
| `⌃D` / `⌃U` | On a list (the contacts' index too) or in a thread: half a page down, up, gliding there (as Neovim with smooth scrolling); again on the way, it adds up. The selection goes as far, as Neovim's cursor does, keeping its place on the page (in a thread, the current message is the one at the reading line, where j and k put one), so j and k go on from what's on the page; at the top or the end, it goes on to the first or the last. The mouse picks nothing as the page goes by under it, until it's moved |
| Escape, `⌘[` | Back to the list; close the search |
| `4j`, `4a`, `5G` | As in Vim, a count on a list (the number row, plain): `j`, `k` go that far, `g`, `G` to that row; a key that does something to a message does it to as many rows from the selected one down (`4a`, `3m`). Escape, or any other key, ends it |
| `v` | On a list (a mailbox's, a search's, a contact's, the contacts' index): marks rows as the selection moves, gold; `v` again stops, keeping them, for another stretch elsewhere; Escape unmarks them. A key then does it to every row marked, once asked if any of them asks, `⌘Z` undoing all of it (the rows it refused stay marked; refused for all, the marks stay as they were); `m` leaves them all read, or all unread. On the contacts' index, `m` merges them |
| `i` | In Contacts: edit the contact (on their page, or selected on the index) |
| `n` | In Contacts: add one |
| `m` | On the contacts' index: merges the contacts marked (or a count's, `3m`) into the first of them, once asked (Return, Escape): its name, primary address and switch for News stay, the others' addresses join it, their mail with them, and the others go. It can't be undone |
| `⌘1`…`⌘4` | The tabs: Inbox, Writings (Sent and Drafts), News, Contacts (the number row by position, so on Slovak too); the inbox's drawers open with `⇧` and their keys |
| `⌥Tab` / `⇧⌥Tab` | The next, previous tab, around (from a drawer, from the Inbox tab) |
| `Tab` / `⇧Tab` | The tab's next, previous drawer, around: the inbox's, Writings' Sent and Drafts, or Contacts' Approved, New senders and Blocked (no effect in News) |
| `0` / `⌘0` | The ⋮ menu (`0` with no count before it); in it `j`/`k`, `h`/`l`, `g`/`G`, Return, Escape |
| `/` / `⌘F`, `w` / `⌘N`, `⌘,`, `⌘/` | Search, new message, settings, these shortcuts |
| `⌃Q`, `⇧O` | While reading: the quote at the end of a reply shown or hidden, the original in a window of its own |
| `⌘Return`, `⌘L`, `⇧⌘⌫`, Escape | In a message being written: send, switch language, discard (deleted for good; ⌘Z brings it back), close (the draft kept) |
| `⌃Q` | In a reply being written too: its quote shown (in the text) or hidden |
| `⌘B`, `⌘I`, `⌘⇧X`, `⌘E`, `⌘K` | In a message being written: bold, italic, struck through, monospaced, a link |
| `⌘⌥1`…`⌘⌥3`, `⌘⌥0`, `⌘⇧8`, `⌘⇧7` | In a message being written: a heading, text, a bulleted or numbered list (Tab and `⇧Tab` its level) |
| `⌘S` | In a message being written: the misspelled word behind the cursor, then the one before it; then 1–9 picks a suggestion, `L` learns the word and `I` ignores it, each going on the same way |

Letters work when no text field has the keyboard. In a text field, the `⌘` versions do the same,
apart from the field's own `⌘A`, `⌘C`, `⌘X` and `⌘Z` (select all, copy, cut, undo typing). `e`
and `q` have none (`⌘E` is monospaced while writing, `⌘Q` quits), nor has `w` (`⌘N` instead).

## Code

| File | |
|---|---|
| `main.rs` | arguments, globals, key bindings, menus, the main window; `off_screen` and `place_window`, for the UI tested off screen |
| `ui_tests.rs`, `ui_tests/` | the UI tested off screen on this Mac (`script/ui-test`, the `ui-tests` feature): the runner, `Ui` (what a scenario drives and checks) and the scenarios, an area each |
| `store.rs` | the SQLite database: opening it, mail coming in (its text, its HTML as it came, what its sheet shows, its preview), threads, senders, search |
| `store/drafts.rs` | saving, discarding, restoring and sending drafts |
| `store/schema.rs` | the tables (`SCHEMA`) and every change to them since (`MIGRATIONS`) |
| `store/model.rs` | what the rest of the app reads and writes: a message (whole, or as a list row), attachments, senders, drafts |
| `store/mailbox.rs` | the mailboxes, as the database names them |
| `store/cache.rs` | downloaded attachments, each in its own private folder beside the database |
| `store/changes.rs` | moving a message and marking it read, the Trash emptied (or a thread in it deleted: `Purge`), and the changes the server's told of (`Change`, `pending_changes`) |
| `store/settings.rs` | who mail is sent as, signatures, language rules, the spellchecker's words, settings |
| `store/rows.rs` | the columns each query reads, and the structs made from them |
| `store/contacts.rs` | contacts: everyone who has written (a contact each as their first message comes), their addresses (the primary first) and flags, a message's sender through the address it names, merged into one |
| `store/held.rs` | messages held out of a thread into Spam or Blocked (or the Trash), each on a thread of its own, and put back in it |
| `navigation.rs` | where each mailbox is in the window: the tabs (`Tab`: the Inbox, Writings, News, Contacts), each one's drawers (`Drawer`: the inbox's; Writings', Sent and Drafts; Contacts' groups), their digits |
| `sample.rs` | sample mail for a new database (Phase 2) |
| `mail_file.rs` | mail from a JSON file for a new database instead (`--mail`) |
| `sample/scenarios.rs` | threads for the preview at the top of Sort through, each subject what it shows of who a message went to (`--preview`) |
| `sample/pictures.rs` | pictures for every other one of the preview's people and known contacts of a new database, macOS's own (`--preview`) |
| `mail.rs` | what the shortcuts do to mail (`apply`, in one transaction; a move to where it is already, nothing), and undoing it (`revert`); the events every window listens to |
| `root.rs` | the main window: toolbar, tabs (the pill sliding to the one open), list or message, search, a contact's page (and back from it: `Back`) |
| `root/more_menu.rs` | the ⋮ menu and its keys |
| `root/drawers.rs` | a tab's drawers along the bottom of its pages, in a mist: the inbox's (Sort through, Get back to, the archive, Spam, Blocked, the Trash), Writings' (Sent, Drafts), Contacts' (Approved, New senders, Blocked); pulled out (its list, or a message in it) or level; their counts and keys; one come up for a flight (`Visit`) |
| `tab_pill.rs` | the open tab's pill sliding over to the next one |
| `mail_list.rs` | the list of messages (a mailbox's, a search's, a contact's under their card): its name over it (the Trash's with how long it keeps mail; under its mail, "Permanently delete all"), and the dates over a mailbox's, paged; a row leaving shrinks into its envelope where it was, the rows under it rising into its room (and one coming back grows out of it) |
| `contact_list.rs` | the Contacts tab's index: a drawer's group (Approved, New senders, Blocked) or the search's, alphabetical, under their letters, on cards; `m` merging those marked |
| `list_scroll.rs` | where a list is scrolled, in its rows' terms, and ⌃D/⌃U on it (the mail list's, the contacts' index): half a page, the selection going as far |
| `marks.rs` | Vim's combos on a list: a count typed before a key (`Count`, ended by any other), and the rows marked with `v` (`Marks`) |
| `contact_card.rs` | a contact's card (`ContactCard`, a view): over their mail on their page (`ListMode::Contact`, the list keeps it), or narrower over any page (`Kind::Hover`, `hover_card.rs`): who they are, their name, company and addresses to select, the switch between Sort through and News, Edit, a new sender's Approve and Block (on their page) |
| `contact_editor.rs` | editing a contact, or adding one: name, addresses (the primary first), picture, saved through `Store::save_contact` |
| `contact_picture.rs` | a picture chosen for a contact, read upright, and as it's kept: what's in its circle (`Crop`, moved and zoomed), square, small, a PNG |
| `hover_card.rs` | a contact's card over the page (`contact_card::Kind::Hover`) as the mouse rests on their name, picture or address: one for each window, shown after a moment, hidden as the mouse leaves it, a key, a click beside it, another page (`HoverCard::on_page`) |
| `picture_crop.rs` | a picture chosen, under a circle over the editor: dragged, zoomed with a slider, the scroll wheel or keys; Done keeps the circle |
| `avatars.rs` | contacts' pictures as they're drawn, each read from the database once: their own, or their face |
| `faces.rs` | a contact's face, drawn until they have a picture: a head and shoulders in two hues of their own, picked from a sequence that spreads them out |
| `contacts.rs` | contacts in alphabetical order, case and diacritics aside, and the letter each is under; those a search finds; those suggested as a recipient is typed (no gpui: unit tested) |
| `underline.rs` | the line under the open drawer's name, thinning out to a point on the left and a soft tip on the right, drawn in as it opens (its outline unit tested) |
| `email_view.rs` | a message on its sheet: body, attachments, marking it read in its corner; the band over a new or blocked sender's (their address, what doesn't load, Approve and Block); its thread, every message in full, the current one with the gold dot; in the Trash, "Permanently delete this thread" under it |
| `margin.rs` | who wrote a message, beside its sheet: their picture, name and when, theirs on the left, mine on the right; a click on theirs shows their contact's page |
| `memo.rs` | who a message went to, at the top of its sheet: To, Cc, Bcc on mine, and a Reply-To that isn't the sender (what it says unit tested) |
| `labels.rs` | a thread's labels (where it is, who sent it, a newsletter), stamped in the top right of its page (Newsletter stuck on it), staying there as it scrolls |
| `labels/stamp.rs` | a label's stamp as SVG: its frame, icon and letters (the font's outlines), turned and rough at the edge; or a sticker, filled, clean cut, with a shadow (no gpui: unit tested) |
| `fold.rs` | an unread message's folded corner, in a list and open, turning over as it's read or unread (shared by every view: `Folds`); the sheet's paper and shadow while it's folded |
| `fold/paper.rs` | a sheet with its corner cut away: its outline seen from above, and its shadow following it, gpui's box shadow away from the corner and bands around it (no gpui: unit tested) |
| `layout.rs` | the column lists and messages share, the margins beside it, and positions logged for the e2e test |
| `flight.rs` | a message shrinking into its envelope where it is (a list's room closing up, the next page rising), the envelope flying to its drawer or tab, which gulps it (and backwards, for undo) |
| `shake.rs` | a message shaking its head at a move it refuses (to where it is already): its sheet or row from side to side, wherever it's drawn (`Shakes`) |
| `email_window.rs` | a message in a window of its own |
| `compose.rs` | writing a message, on a page of its own or at the bottom of a thread: drafts, language (and the keyboard), signature, sending, its buttons along the bottom of its sheet, Cc and Bcc hidden till asked for (their words at the end of To, ⌥⌘C and ⌥⌘B), contacts suggested under To, Cc and Bcc, and their recipients as pills (typed, picked, selected, taken away, taken back) |
| `pills.rs` | a recipient's pill in To, Cc and Bcc: what it is (a contact's, an address no contact has, not an address), what it says and its tip (unit tested) |
| `settings_page.rs` | identity, signatures, language rules, diacritics as you type (its switch) |
| `help.rs` | the keyboard shortcuts panel |
| `keys.rs` | the mail actions and their key bindings (`on_mail_actions` hooks them up in a window) |
| `confirm.rs` | a question over the page before something that lasts (moving a sender to News, an approved sender's message to Spam, blocking them, emptying the Trash or deleting a thread in it), Return or Escape; `confirm::act` asks before a mail action that asks first, in either window (`Asks`) |
| `languages.rs` | language rules: address, domain, top-level domain |
| `rich.rs` | rich text, what a message's sheet shows and what's written: paragraphs (text, headings, list items, a table's rows; quoted or not) and spans (bold, italic, struck through, monospaced, links, images); plain text and our subset of HTML out (no gpui: unit tested) |
| `rich/from_text.rs` | a text part as rich text, tidied: `format=flowed` joined, `>` quotes, links written out by newsletters (`text ( URL )`, `<URL>`, `[URL]`) shown as their text, `**bold**`, leftover HTML codes decoded, invisible padding gone, Outlook's unquoted original made a quote |
| `rich/edit.rs` | rich text as it's written: spans and paragraphs kept in step with each edit, the typing style, styles toggled, URLs made links (no gpui: unit tested) |
| `rich/from_html.rs` | an HTML part as rich text, parsed as a browser does (`scraper`): our subset kept, layout tables as blocks, a table's rows with two or more cells with text as columns, images with their source, size and alt text (decoration with none; not tracking pixels, nor anything smaller than 8 pixels either way), anything hidden left out (by its `style` or the message's own style sheet), Outlook's original made a quote |
| `original.rs` | a message's original in a window of its own: a private web view (gpui's `NativeView`) with no JavaScript, links to the browser, remote content only when `Store::remote_content` allows it |
| `pasteboard.rs` | HTML on the pasteboard beside the text: copied with its formatting, pasted through our subset |
| `images.rs` | a message's images loaded (gpui's assets, in the background): from the web (`ureq`, macOS's TLS), an inline image's attachment or a `data:` URL in the HTML, decoded up to 25 MiB and 16 megapixels, first frame only. Mail SVGs cannot load embedded or local images |
| `text_field/pictures.rs` | images in a message's text: how each shows (drawn, a chip, nothing: a tracking pixel, loaded), how big, a paragraph of them laid out in rows, and the room the text makes for one among it (no gpui to test) |
| `address.rs`, `format.rs`, `attachments.rs` | addresses, dates/sizes/quoting, downloading attachments |
| `text_field.rs`, `spelling.rs`, `input_source.rs`, `color.rs`, `window_state.rs` | from Self (`TextField::read_only` is new: a message's selectable text; rich text, drawn and clicked, and written (`TextField::rich`), instead of Self's Markdown) |
| `spelling_walk.rs` | ⌘S through the misspelled words of a message being written, as Self's editor does it |
| `theme.rs`, `ui.rs`, `fonts.rs` | colors (OKLCH in Display P3) and the frame's gradient, shared UI pieces (the toolbar as title bar, `TitleBar`), the bundled Atkinson Hyperlegible Next (OFL, `assets/fonts/`), the interface's scale (`UI_SCALE`, `ui_px`) |

## Storage

One SQLite file (WAL), `~/Library/Application Support/Waterway/mail.sqlite`, with downloaded
attachments in `Attachments/` next to it. `emails_search` is an FTS5 index kept up to date by
triggers. Every message is in a thread (`threads`; on its own, a thread of one), which is where
it is: `threads.mailbox`, a drawer or News (none: a thread of only mine). A message is mail that
came in, mine sent or a draft (`emails.role`), and its mailbox is its thread's, mine in Sent or
Drafts or in the Trash with it (`Role::mailbox_in`). Each change to a message (its mailbox as its
thread moves, read state, sending) is also written to `pending_changes` (`store::Change`), in the
same transaction, for the sync to send to the server. A transaction takes the write lock from the
start (`BEGIN IMMEDIATE`), ready for the sync's own connection. Nested writes use savepoints.
Attachment and queue IDs never get reassigned, even after a purge or an empty queue.
Incoming messages can carry a server Email ID, separate from the Message-ID header. The queue
records filing rules applied on arrival, including both mailboxes for news in Get back to.
Each draft save replaces the pending revision. The composer and store check To, Cc and Bcc
separately before queuing a send in its place. Undoing a discard restores attachments, headers
and pending edits, even after emptying Trash. A saved reply keeps its References header if the
original is purged. If the original is still there, the reply joins its thread when sent.
`threads.jmap_id` is for the server's thread id. Everyone who has written
is a contact (`contacts`: a name, a picture, approved, in the news, blocked), with one address or
more (`contact_addresses`, the primary first, each address one contact's: `UNIQUE`); a message
that came in names the address it came from (`emails.from_address_id`), so its sender is that
address's contact, and an address moved to another contact (merged, split off) takes its mail
with it. `mock_blobs` stands in
for the server's blob storage until then. A thread in the Trash remembers where it was
(`trashed_from`), to be put back there. Get back to is a mailbox of its own (`later`), as the
archive is; a newsletter there is in News too (`also_in`, only ever while it's in Get back to). A
thread's newest message's time is kept by triggers (`latest_at`), and an emptied thread goes. A
message keeps
its HTML part as it came (`html`, for the original's window),
what its sheet shows (`rich`, `rich::Rich` as JSON), its plain text (`body`, for search and
quoting) and its list's line (`preview`). The schema is version 1 (`SCHEMA`); later changes are steps in `MIGRATIONS`. A
database from a newer Waterway (a higher version than this one knows) isn't opened.

## Tests

```sh
cargo test        # storage, search, actions and undo, languages, addresses, formatting
cargo fmt --check # the code is rustfmt's (rustfmt.toml); `cargo fmt` formats it
cargo clippy --all-targets  # and again with --features ui-tests
script/ui-test    # the UI off screen on this Mac, in scenarios (below)
script/vm/e2e core  # the app end to end in a macOS VM, its core tier (below); alone, all of it
```

`script/ui-test [--list] [scenario...]` tests the UI off screen, on this Mac, in 10 seconds or so:
the app's own main window, opened at -10000,-10000 through gpui's `VisualTestAppContext` (built
with the `ui-tests` feature, which a release never has), drawn by the real Metal renderer, its
tasks and timers on gpui's test clock. Keys go straight to gpui's dispatch (`simulate_keystrokes`; typed text
through the window's input handler), as the window would hand them on, so none is lost. Nothing
shows on screen: the window never takes the keyboard and macOS lists the process as a background
one (no Dock icon); macOS's run loop never runs (it would bring the window back onto the screen),
so the window is never active, and gpui's focus and blur listeners don't run (leaving a field is
the VM's); and nothing reaches
past the app (`off_screen`: not the pasteboard, the browser, Finder, the keyboard's input source or
the network; other windows open off screen too, `place_window`). It's scenarios
(`src/ui_tests/`), as the VM's test is, each in a process of its own on a new database with the
sample mail, several at once, stopping at its first failed check (`failed.png` and the end of the
log say where); the checks read the same log lines (`WATERWAY_DEBUG`), the database and the
clipboard (the test platform's own). Between them, it moves through Sort through with j, k, g, G
and l, copies a new sender's address with `c`, goes from drawer to drawer with Tab and ⇧Tab, opens
each drawer with `⇧` and its key, goes from tab to tab with ⌥Tab and ⇧⌥Tab, shows the tabs by
their digits with ⌘ (Contacts the fourth, none past it; a digit alone a count), goes from Sent to
Drafts and back with Tab and ⇧Tab, moves a sent message to the Trash from Sent (Writings'
drawers sinking, the Trash's coming up alone, going back down 3 seconds after, and again for ⌘Z;
none coming up on a page gone to as an envelope flies), goes as far as a
count says (`3j`, `2k`, `5G`, `1g`, Escape ending one), archives four rows with `4a` and puts them
all back with one ⌘Z, marks rows with `v` (j and k taking the rows they pass, k one back; `v`
again keeping them, another stretch after; Escape unmarking them), archives the rows marked
(one ⌘Z for all; one row marked, only it leaving), keeps rows marked when `a` is refused for all of
them (in the archive, `v` still on), leaves three marked all read with `m` and all unread again, marks contacts on
the index (a count going as far there) and a search's results, blocks a new sender with `e` (their message flying to Blocked's drawer,
the change queued for the server), lets them in with ⌘Z and blocks them again, shows Blocked with
`⇧E` (Space opening its newest), blocks Jana (`e` asking first: she's approved), her photos
going from the archive to Blocked with her dinner, `a` refused there and `q` letting her in, each
back where it was, moves through the ⋮ menu by keyboard (`0`, then h, l, g, G,
Escape), switches to dark mode from it (Sent's list and a thread in dark, `a` in Sent archiving
my thread with Maria's contract in it and ⌘Z bringing it back) and back, deletes a message and
puts it back from the Trash (a click on its drawer; opened there, it's stamped Deleted; `⌫` there
shaking it, `s` taking it out), moves a sender's mail to News with ⇧N (Edit → Undo greyed out
under the question, Escape at it first, then Return) and undoes it, asks before `x` moves an
approved sender's message to Spam
(Escape, then Return, then ⌘Z) and before `e` blocks them (Escape), shows News (no drawers
along its bottom; put in Get back to, its drawer comes up for it, and goes back down 3 seconds
after, and again for ⌘Z) and an HTML newsletter (its images drawn, a tracking pixel left out,
the Newsletter sticker by the sheet; a click on a link
and on a picture opening the link, logged only), puts it in Get back to (it stays in News too)
and undoes that, reads through the new mail in its thread from the oldest unread (the quote at
the end of a reply shown and hidden with ⌃Q and a click on its box, marked read 3 seconds after its
end is on the page; j, k, g and G, the column gliding; the mouse over a message making it the
current one, the one under it staying put; m; h going on up the list, a new sender's left unread),
downloads an attachment when it's clicked, archives a message from its page, going on to the one
under it, and brings it back with ⌘Z, puts a message in Get back to with `d` and back with `s`
(⌘Z after), sorts from a page (going on to the message under it, or the list's first, or the list,
emptied, with its drawing; ⌘Z going back to each page in turn), sees a new sender's band over their message and its label, New sender, stamped by
the sheet level with the subject (Sort through's drawer staying pulled out), the message marked read
3 seconds after its end is on the page (counting down in its sheet's bottom left corner, its folded
corner unfolding), finds its date in the margin on the left of its sheet and switches it between
"ago" and in full with clicks, approves the sender (the label gone, the logo drawn) and undoes it
(by key, and by the band's button), moves the message to spam without asking (the envelope flying
to the Spam drawer, the page going on to the next), shows Spam (its drawer an icon), opens the sample's lookalike invoice, held out of
Maria's thread into Spam, and clicks the band's "Wrote in" to her thread, puts it back with `s` and
holds it out again with ⌘Z, approves the prize's sender in Spam with `q` (its message flying to
Sort through) and undoes it, jumps through the archive's dates, opens its thread of long messages and moves
through it with k and j (a short one a little above the middle of the page, the long ones at its
top; the long unread answer marked read only once G has gone to its end, 3 seconds on gpui's clock;
⌃U and ⌃D gliding half a page up and back down, its label, Archived, staying where it is; from
the top, ⌃D past the long first message making the answer at the reading line the current one, k
going on to the reply just above it; `a`
there shaking it, archived already; in the archive's list, m folding its corner back down and up
again), scrolls the archive with the mouse until it loads the next page and goes to its very end
with G, glides half a page down and back up its list with ⌃D and ⌃U (the selection going as
far, to the message nearest its place on the page, a date's heading or not, j going on to the one
under it; a nudge of the mouse leaving it), writes a new message on a page of its own, under
Writings (its drawers, Sent and Drafts, along the bottom; the language following a `.sk`
address, the misspelled last word in the subject found with ⌘S on leaving it with Tab and ignored)
and closes it as a draft (its envelope flying to the Drafts drawer, the page landing on the
drafts' list, it selected), writes Slovak words without their
diacritics (Tab out of the subject, a space, a period, a comma, a question mark and Return putting
them on, ⌘Z taking them off and ⇧⌘Z back, `nas` left alone; turned off in Settings with a click on its switch, nothing
changing then), goes on with it as rich text (a list,
bold) and sends it back to Drafts' list, deletes a draft there for good with `⌫` (nothing flying,
not in the Trash) and puts it back with ⌘Z, discards a message being written (⇧⌘⌫, deleted for
good too, ⌘Z bringing it back), replies in Slovak at the bottom of a thread (for a `.sk` address, with its signature,
saved as it's written, its quote shown and hidden with ⌃Q; sent in its place, nothing flying and the
page not jumping, then gliding to it), archives the whole thread with `a` on my reply (going on to
the next, ⌘Z bringing it back), goes from page to page with l and h, marks with m, opens the sent
reply's thread in Sent (the mouse over it and a click making it the current one), searches (`/`,
diacritics, BM25 order, `⌘A` in the field selecting rather than archiving, the × emptying it; no
drawer pulled out over the results, the one its thread is in over a message opened; `/` again
leaving no gold dot, not even on a result opened with a click, Return selecting the first result,
a click in the field deselecting it, `⌘D` there moving nothing),
and deletes a
thread in
the Trash with the button under it and empties the Trash with the button under its last row (each
clicked, in the middle; Escape at the question first, then Return), and shows the contacts (`⌘4`,
from the search field too, ⌥Tab past News, a click on the tab, View → Contacts) on Approved, going
from drawer to drawer (New senders, Blocked) with Tab and ⇧Tab and a click, the approved in
alphabetical order, going through them with j, l, h, G and g (⌃D
and ⌃U gliding half a page down and back, the selection keeping its place on the page), opens
Jana's page (her two threads, the archived one too) and switches her mail to News and back with
clicks, opens a message from there and goes back to her page and the index with Escape, and opens a
new sender's page from their message (a click on the name beside it, on the band's address, on the
picture; New senders' drawer pulled out), approving them with the card's button (Approved's).
It edits Jana (`i`, the card's Edit, and `i` on the
index): her name, her company (on her card, under her name) and another address saved with Return,
`⌘S` and `⌘Return`, the primary made another and one taken off, an address that isn't one refused
and Escape leaving it, and Rust Digest's address refused (it's theirs: merging is for that); drops
a file that isn't a picture on hers (refused) and a landscape picture in three bands under a circle
(Escape cancelling it; then zoomed in all the way with the slider and `=`, dragged onto the red,
Done keeping that), saved and drawn on the index, her card and beside her message (level with the
top of its sheet, a click on it her page), then removed (her face in its place, its cream head);
searches the contacts (`novak`, then `acme` for both Maria Chens, no mail searched; no card
selected until Return selects the first), back from one's page to what was found (no gold dot left
on hers until ↓, a click in the field taking it off again); and adds Zuzana by hand (New contact refusing nothing written, then `n`),
known, on her page, under Z. It marks Jana and Rust Digest on the index in two stretches and
merges them with `m` (nothing to merge with one alone; Escape at the question first, then
Return): Rust Digest's address hers after her primary, its contact gone, its issue out of News
into Sort through, filed as hers is; `2m` asks about two.
Writing, it has contacts suggested in To, Cc and Bcc: Jana's primary address first and her other one
under it, ↓ ↑ Return, Tab and a click picking one, her other address typed whole picked as it is,
Escape closing them, ⌘Z taking a pick back, and no new sender, blocked one or lookalike of a known
one among them. The new message's recipient, a pill, is taken out to edit with a double-click
(compose). Cc and Bcc are hidden on a new message, their words at the end of To, Tab going past
them (copies): a click on Cc shows its row, ⌥⌘B Bcc's; one left empty hides again as the cursor
leaves it, and ⌥⌘B in it, empty, hides it too, the cursor back at the end of the subject; ⌥⌘C in
Cc with someone in it shakes it; a reply's Cc shows, with its recipients. The mouse resting on a new sender's name on her row shows her card after a moment
(not at once): her name and address dragged across and copied, it staying while the mouse is on it,
going a moment after it has left (at once with `k`, or a click beside it); on her name beside her
message and the band's address the same, its switch sending her mail to News and back, its Edit
opening the editor over her page and her picture her page (the card gone, and not back); a click on
her name before her card has shown opening her page with no card over it, and View → Contacts (no
click, no key) taking the card with the page. One scenario (`preview`) starts with the preview's
threads too (`sample::scenarios`): the group thread on top, each of its memos as it should be
(mine with its Bcc), the fourteen wrapping onto more lines, a contact's name their card's and a
stranger's not. Each scenario's log, database and pictures (drawn by
the renderer: no title bar's buttons) are in `target/ui-tests/<scenario>/`, in Display P3 as the
window draws them (the file says so).
The app's animations and countdowns go by gpui's clock too (`crate::now`, the real one in the
app), so a check of something moving, or a picture of it, draws a frame every 16 ms of it, at
once, as the window would (`Ui::wait`): a run draws the same frames every time. What needs macOS's
own path for input (the text system, keyboard layouts, input sources), real windows or the mouse
stays in the VM.

`script/e2e/run` launches `Waterway.app` on a throwaway database with the sample mail and drives it
with real keyboard and mouse events, in scenarios (`script/e2e/run --list`), each on a new database
of its own: none starts from what another left. They come in two tiers. `core` (`script/vm/e2e
core`, about a minute), after every UI change, is what only macOS's own input, windows and clock
can show, and what the app can't do without: it launches on a new database (the drawers along the
bottom), sees ⇧Tab, ⇧⌥Tab and ⇧⌫ get through macOS's text system to the drawers and tabs (⇧⌥Tab
around to Contacts), reads
through the new mail from the oldest (its countdown marking it read, the column gliding from
message to message in its thread), archives a message from its page (its envelope flying to the
drawer, the next one sliding up) and brings it back with ⌘Z, replies in Slovak at the bottom of
the thread (the language, keyboard and signature following the `.sk` address, the keyboard back to
U.S. after) and sees the reply show at once in its place in the thread, then the page glide to it
(where j puts it), on the Slovak keyboard counts with the number row and shows tabs with ⌘ and
it, puts a message in Get
back to with `d` (flying to its drawer, the rows closing up), opens that drawer with a click, puts
it back with `s` and undoes that, writes a new message on a page of its own (typed through macOS's
text system, the keyboard switched to Slovak for a `.sk` address and back to U.S. after; a
misspelled last word in the subject underlined on leaving it with Tab; a word typed without its
diacritics getting them as a period finishes it) and closes it as a draft,
goes on with it from Drafts as rich text and sends it (back to Drafts after, not to Sent), shows a
newsletter's picture (no drawers under it, nor its list; put in Get back to, its drawer comes up
for it, alone, and goes back down 3 seconds after) and opens its original in a window of
its own (⇧O) and closes it, switches to
dark mode from the ⋮ menu (a list and a thread in dark), and quits and relaunches, a message 30
days in the Trash (by hand) deleted for good as it starts. `full`, every scenario (as with no
names), before a phase is merged, adds what the off-screen test has too, but here with macOS's own
mouse, pasteboard, windows and apps: it selects a word of a new sender's message by double-clicking
it and copies it (to the pasteboard; with nothing selected, the sender's address), clicks the
band's address for the contact's page (Escape back), q still approving the sender after, opens one in Spam in a window of its own (its label an icon alone
there), downloads and opens an attachment (in Preview, in the background: Waterway stays in
front), opens my reply to Maria's proposal in Sent and moves through its thread with k, the mouse
moving over a message and a click, opens a news message in its own window, starts a reply there
and closes it (no draft kept), and archives it, then opens the build in its own window, where ⌘Z
under `x`'s question undoes nothing (macOS gives it to the Edit menu's Undo, greyed out there),
searches (`/`, diacritics, BM25 order, `⌘A` in the
field selecting rather than archiving, the × emptying it; no drawer pulled out over the results,
the one its thread is in over a message opened; `/` again leaving no gold dot, Return selecting
the first result), drags the window by its toolbar, and opens the
settings and the shortcuts. Each step is checked against the app's log (`WATERWAY_DEBUG`) and the
database. A scenario stops at its first failed check (a screenshot, `failed-<scenario>.png`, and the
end of its app log say where it was), and the next one starts; at the end, each one's count of
checks passed and where it stopped. `script/e2e/run thread reply` runs only those, and `core`
its tier. Screenshots go to `target/e2e/<timestamp>/` (and a screen recording, with `--record`),
each scenario's database and app log to a folder of its own there (`01-launch/`).

The test's machinery is the `macos-vm-e2e` skill's kit (`~/.claude/skills/macos-vm-e2e/`),
vendored in `script/e2e/kit/` (edit it in the skill, never here; the skill's `bin/vendor` copies
it in); `script/e2e/config.sh` says what it needs of Waterway, and `script/e2e/run` has the
scenarios. The keys, clicks and scrolls go through one driver for the whole run (`uihelper serve`,
`kit/uihelper.swift`). It posts each event once the one before has arrived in the app, which logs
every event it takes off its queue with the tag the driver put on it (`input 17 key-down 36`,
`input_log.rs`, under a marker only the driver's events carry), and posts one that hasn't arrived
again (the app takes each tag once). The run's `inputs.txt` says what was posted again, what never
arrived and where it was lost (`kit/inputs`: the driver's log, its session event tap's and the
app's). `script/e2e/run --record` records the screen too (in the VM, it more than doubled the load
and filled the memory: the run took 600–800 s against 230, each launch slower than the one before),
and `--load N` keeps N more cores busy; `script/vm/e2e` passes them on.

## Testing in a macOS VM

`script/vm/e2e [--no-build] [options] [core | full | scenario...]` builds `Waterway.app` and the test's helper
here (`script/bundle`), copies the working tree and them into the `macos-dev`
[Lima](https://lima-vm.io) VM, waits for its load to settle, runs `script/e2e/run --no-build` in
Terminal there, and copies the output to `target/e2e-vm/<timestamp>/`. The test takes over the
VM's mouse and keyboard, not yours.

`macos-dev` is shared with Self (`~/projects/self`), whose runs take turns with Waterway's: a run
holds a lock on the VM, and one that finds it held says whose it is and waits. The VM is kept up
all day for both. `script/vm/start` starts it with its window hidden (`limactl` in the Dock shows
it), for when work begins on something that will need a run: a VM just started is busy for minutes
(a load of 40–60 in its first minute), and `script/vm/e2e` waits for the load to fall under 3
before it runs. It's macOS 27 with automatic login, the U.S. and Slovak keyboard layouts, Terminal
allowed Accessibility and Screen Recording, kept quiet (no Spotlight, Siri or widgets), its
screen saver and screen lock off (a run turns them off again, and unlocks the screen if it finds
it locked: `kit/unlock.command`), with 8 cores and 6 GiB of memory: the skill's `setup.md` says
how it was made, and `SKILL.md` what to do when a run goes wrong.

```sh
script/vm/start             # starts it, its window hidden; script/vm/e2e does too
limactl stop macos-dev      # only when you're asked: Self's sessions test in it too
```

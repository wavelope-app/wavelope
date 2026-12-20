# Attachments: reading, replying, forwarding and writing

Findings and a design, 2026-12-20, for Phase 7.7 in [TASK.md](../TASK.md). They started with "Test attachment", a message from HEY with two iPhone photos in its text, a reply to it, and a forward of it written in Waterway. Two of its problems are fixed already (below). The rest is proposed: none of it is built.

## In short

- **Reading.** An inline photo is drawn in the text and listed in the attachment box too when its alt text is its file name, as HEY writes it (`alt="IMG_1234.jpg"`), so Save all saves it. What's listed goes by the message alone, never by whether its images load, and an image that fails to load is listed. A double-click on a drawn photo opens it, as one on a row does.
- **Replies** carry no attachments, as in every mail app. The quote's inline images (`cid:`) become their names, `<IMG_1234.jpg>`, as HEY writes them, instead of references to parts the reply doesn't have.
- **Forwards** carry the original's files and the inline images its forwarded text shows. They're the server's already: the forward refers to the same blobs and uploads nothing.
- **Writing.** A file is attached with `⇧⌘A` (a panel), a paperclip on the band, a drop on the sheet or a paste. It's copied into Waterway's own folder at once, so the draft is complete here, offline too, and uploaded by the sync. The box while writing is the one a message shows, with a remove on each row.
- **On the server**, a message with attachments is created with a full `bodyStructure`: the RFC doesn't say how a server would build one from `htmlBody` and `attachments`.

## What happened with "Test attachment"

- **The photos weren't drawn** (fixed, 01f448f). They were 5712×4284, 24.5 megapixels, and decoding refused anything over 16. Now it takes up to 50 megapixels (a 48-megapixel phone's photo) and makes anything wider than the text on a Retina display 1584 pixels wide as it loads.
- **The reply's quote showed as the reply's text** (fixed, 7a6b89c). HEY ended the quote before the quoted message's photo names (`<IMG_1234.jpg>`) and began another after them. Those names now join the parts of a quote, as blank lines do.
- **No attachment box under the message.** Both photos are inline: the HTML refers to them by `cid:` and their Content-IDs match. The box leaves out every inline image the text draws (`listed_attachments` in [email_view.rs](../src/email_view.rs)). Before the first fix they were neither drawn (chips) nor listed. Now they're drawn and still not listed: there's no Save all for them, and a click on one does nothing. See Reading.
- **The forward has no photos.** Waterway copied the original's text with its images (`format::forward_body` in [format.rs](../src/format.rs)), still `<img src="cid:blob-…@hey.com">`, but a draft has no attachments of its own, and sending (`email_object` in [sync.rs](../src/sync.rs)) makes a text part and an HTML part, nothing else. It went as `multipart/alternative` with no image parts, so the references point at nothing, for anyone it's sent to, not only here. That forward can't be repaired: the photos aren't in it. See Forwards.

## Reading

What the box lists now: the message's attachments but those whose Content-ID the text draws (`Texts::drawn_inline`, filled by `pictures` in [email_view.rs](../src/email_view.rs)). An image counts as drawn as soon as the text asks for it, before it's loaded.

The oddities this leaves:

1. **A photo sent in the text can't be saved.** HEY and Apple Mail put photos in the text; there they're the sender's files, as much as a PDF is, but with no row there's no download and no Save all.
2. **An image that fails to load is neither drawn nor listed.** Its download or its decoding fails, the text shows its chip, and the box leaves it out, as if it were drawn.
3. **What's listed depends on whether images load.** From a new sender, or in Spam, nothing loads, nothing counts as drawn, and every inline image is listed: a newsletter's logo, its hero, its icons. Approve the sender and they leave the box.
4. **A click on a drawn photo does nothing** (unless the HTML puts it in a link).

Proposed:

- An inline image is listed when its alt text is its file name (the attachment's `name`; the alt text is the image's span in the rich text, after its image character, `rich::IMAGE`), drawn in the text as well. HEY writes them so; a newsletter's images rarely name their files. To check against Apple Mail's and Gmail's photos once there's one of each: `references/mail/` has four messages with inline images, all newsletters.
- An inline image whose download or decoding failed is listed, its chip in the text too.
- What's listed goes by the message alone: its files, the inline images that name their file, and those that failed. Never by whether its images load: from a new sender, a newsletter's logo is a chip in the text (a click opens it), not a row.
- A double-click on a drawn photo opens it as a row's does (downloaded first, opened as a file in Finder). A single click stays the link's.
- Already in [WORK.md](../WORK.md): a received forward's own attachments and the message's aren't told apart; all are listed at the end of the last forward.

## Replies

A reply carries no attachments. Its quote is the message as it shows (`format::reply_body`), decoration left out, so an inline image with alt text stays in it as `<img src="cid:…">`, which the reply has no part for. In the quote, a `cid:` image becomes its name in angle brackets, `<IMG_1234.jpg>` (its attachment's name, or its alt text), as HEY writes a quoted message's photos, which Waterway's quote reading takes as part of the quote already (`is_file_name` in [rich.rs](../src/rich.rs)). An image from the web stays an image: the recipient's mail loads it as the original did. A `data:` image is in the HTML itself and stays.

## Forwards

A forward carries the forwarded message's files and the inline images its forwarded text shows. Decoration (`without_decoration`) is left out of the text, and its parts are left out with it.

- When the forward is started, its draft gets rows of its own (`attachments`, its `email_id`) for each: name, type, size, `content_id` for an inline image, and the original's `blob_id`. No file of their own: opened while writing, one downloads as any attachment does.
- Sending refers to the same blobs. RFC 8620 §6: "Any blobId that exists within an account may be used when creating/updating another object in that account", and "it could attach any existing attachment of an old message without having to download and upload it again."
- If a blob is gone when it's sent (`blobNotFound`: the original deleted for good and the server's cleared its blobs before the draft was saved there), the file is uploaded from its download here if there is one, and otherwise the forward says which file is missing and isn't sent.
- Its inline images are drawn in the forwarded text while it's written, from those rows, as they're drawn when reading. They're chips there now: an editable field doesn't load pictures (`TextField::render`).
- One taken out of the forwarded text isn't sent: only the Content-IDs the HTML being sent refers to go as inline parts.
- A file is taken out with its row's remove, as any attached file is.
- A forward of a forward carries what the message it forwards has; nothing tells its own attachments from those of the messages in it.

## Writing with attachments

### Adding files

- `⇧⌘A` (Apple Mail's Attach Files; free in [keys.rs](../src/keys.rs)) opens macOS's panel, several files at once, no folders. A paperclip on the band does the same: a group of its own after the formatting, enabled with the cursor in To, Cc, Bcc or Subject too. Its tooltip says what it does, with its key. The panel is guarded with `crate::off_screen()`.
- Files dropped anywhere on the sheet are attached (gpui's `ExternalPaths`). While they're dragged over it, the box shows where they'll go, there already or drawn for them.
- `⌘V` with files on the pasteboard (copied in Finder) attaches them. An image with no file (a screenshot) is attached as `Image.png` for now; images in the text while writing are a later decision (Open questions).
- A folder is refused ("A folder can't be attached"), and so is a file over what the server takes (below).

### The box while writing

The box a message shows (`render_attachments`, [references/attachments-outline.html](../references/attachments-outline.html), Rows), under the text and the forwarded message, above the band: how many on its top line at the left, and "Attach files…" at its right instead of Save all (an interface link: no hover effect). A row each: its kind's icon, name, size and state, a remove (×) at its right, always there, not only under the mouse.

- States: nothing once it's on the server; "Waiting to upload" (offline, or no account); "Uploading 40%" with the accent's line along its foot, as a download has; "Too large for your server" or "Couldn't upload: …" in red under the rows.
- A double-click opens the file, as reading does.
- From the keyboard: `↓` from the text's last line (or the forwarded message's) goes into the box, as it goes into a reply's quote; `↑` and `↓` move along the rows, `⌫` removes one, Return opens it, `↑` from the first row goes back to the text.
- Sent, the same rows are the sent message's: Sent shows its box as any message's.
- A mockup comes first: `references/compose-attachments.html`, the box with a file, several, one uploading, one too large, and a forward's, in light and dark.

### Kept here first

A file attached is copied at once into `Attachments/` beside the database, where downloads go (a folder per row, its name made safe by `store::file_name`), and gets a row in `attachments` with the draft's `email_id`, `path` set and no `blob_id` until it's uploaded. The draft is complete here, offline or with no account, and doesn't depend on where the file was (moved, edited or deleted after). No schema change: `attachments` has every column it needs, a row with a `path` and no `blob_id` being one still to upload.

- Removing a file deletes its row, and its copy when no other row uses that path.
- Discarding the draft (`⇧⌘⌫`) keeps the rows for ⌘Z (`restore_draft` puts attachment rows back already) and the copies with them; they go when the undo does.
- Recovery restores the database, not `Attachments/`: a restored draft's file that's gone since shows "File missing" in its row, to attach again.

### On the server

- **Limits.** The session's `maxSizeUpload` (RFC 8620 §2, the most a single upload may be) and the mail account's `maxSizeAttachmentsPerEmail` (RFC 8621 §1.3.1, "the maximum total size of attachments, in octets, allowed for a single Email object", unencoded), read as the sync connects and kept. A file over the first, or attachments together over the second, are refused as they're attached, or shown in red once the limits are known. The RFC allows a server to refuse a message with less, so a refusal from `Email/set` is shown too.
- **Uploading.** Each row with a `path` and no `blob_id` is uploaded (`Client::upload` in [jmap.rs](../src/jmap.rs), which takes the bytes in memory; streaming the file is for later) just before the draft's revision is written, in the same sync round. An unreferenced blob is kept at least an hour (RFC 8620 §6), and once a draft refers to it it stays. Its `blob_id` is saved on the row.
- **Draft revisions.** Each is a new message, the one before destroyed after it's made: the blobs are referred to the whole time and never uploaded again.
- **The message's structure.** Without attachments, `textBody` and `htmlBody` as now. With them, a `bodyStructure`: RFC 8621 §4.6 says "If a "bodyStructure" property is given, there MUST NOT be "textBody", "htmlBody", or "attachments" properties", and doesn't say how a server would build a message from the latter, so Waterway gives the whole tree, as Thunderbird structures one:

```
multipart/mixed                     only with files
├── multipart/alternative
│   ├── text/plain                  partId "t"
│   └── multipart/related           only with inline images
│       ├── text/html               partId "h"
│       └── image/jpeg              blobId, cid, disposition "inline", name
└── application/pdf                 blobId, disposition "attachment", name
```

- **Sending** makes the message in Drafts and submits it (`send_mail` in [sync.rs](../src/sync.rs)), with the same structure and blobs. Tried again after a try whose answer was lost, it looks for it by its Message-ID first, as now, so nothing's uploaded or sent twice.

## Security

Opening, saving and scanning files is [attachment-security.md](attachment-security.md), a separate idea. A forwarded file opened while writing goes the way any attachment opened does, so whatever that brings applies to it. Attaching reads the operator's own files and sends them; nothing here opens or runs them.

## Order of work

1. The mockup of the box while writing, decided with the operator.
2. Reading: what's listed (photos that name their file, failed loads, the message alone), a double-click on a drawn photo.
3. Replies: the quote's `cid:` images as their names.
4. The store: a draft's attachments (attached, forwarded, removed, discarded and brought back, sent), the copies in `Attachments/`.
5. The sync: limits, uploads, `bodyStructure`, revisions, `blobNotFound`, refusals.
6. Writing: `⇧⌘A`, the paperclip, drops, pastes, the box, its keys.
7. Forwards: rows for the original's files and inline images, its images drawn while writing, the parts sent only for what the HTML refers to.

## Tests

- Rust: the rule for what's listed; a reply's quote with `cid:`, web and `data:` images; the `bodyStructure` for text alone, with inline images, with files, with both; a forward's rows; a draft's rows through save, discard, ⌘Z and send.
- The sync against Stalwart: a forward referring to another message's blobs; a file uploaded, a draft revised twice, sent; inline images arriving as `multipart/related` and drawn when the sent message is read back; a limit refused. Then once against Fastmail itself, which the sync hasn't been yet (WORK.md).
- Off screen: the box while writing, a file attached (the panel can't open there: a test hook adds paths), a drop (`ExternalPaths`), removing from the keyboard, a forward of the sample's newsletter with its images drawn.
- In the VM: `⇧⌘A` and the real panel, a drop from Finder, `⌘V` after copying a file in Finder.

## Decided

The operator's picks in `references/compose-attachments.html` and after it:

- The box while writing: Rows, a remove on each (the reading box's rows, a × at each row's right, always there).
- An image pasted or dropped while writing: a file in the box (`Image.png`), not an image in the text.
- Removing is for good: ⌘Z doesn't bring a file back; attaching it again does.
- With no account yet, or before the sync has read them, the limits are unknown: nothing's refused until they're known. Then a file over them is refused as it's attached, one attached before turns red, and Send is refused until it's removed.
- A file too large for the server is refused; no link is offered instead.
- A forward always carries its files, a remove away; it doesn't ask.

Left for later: a forward's inline images drawn in its text while it's written. They're chips there still: an editable field would have to treat a drawn image as one character (the cursor stepping over it, ⌫ taking it whole, a click beside it), which it doesn't.

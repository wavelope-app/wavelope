# Attachments: findings and decisions

Built in December 2026. [guide.md](guide.md#attachments) says how attachments behave; this keeps why, what the RFCs allow and what's left. Opening, saving and scanning files safely is [attachment-security.md](attachment-security.md), not built.

## What started it

"Test attachment", a message from HEY with two iPhone photos in its text, showed four faults:

- **The photos weren't drawn.** They were 24.5 megapixels, and decoding refused anything over 16.
- **A reply's quote showed as the reply's own text.** HEY ends the quote before the quoted message's photo names (`<IMG_1234.jpg>`) and starts another after them.
- **The photos couldn't be saved.** The box left out every inline image, though HEY and Apple Mail put the sender's own photos in the text. It also depended on whether images load, and an image that failed was neither drawn nor listed.
- **A forward lost them.** Its text kept `<img src="cid:…">`, but no image parts were sent.

## Decided

### Reading, replies and forwards

- **What's listed** goes by the message alone, never by whether its images load: its files, inline images its text doesn't show, a photo whose alt text is its file name (as HEY writes it; a newsletter's images rarely name their files) and images that couldn't be downloaded or decoded.
- **Replies** carry no attachments. A `cid:` image in the quote becomes its name in angle brackets, as HEY writes them. Web and `data:` images stay.
- **Forwards** always carry their files, a remove away, without asking. They refer to the original's blobs and upload nothing (a file still to upload is copied). They're saved with the draft in one transaction. Decoration stays behind, and an image taken out of the text isn't sent.

### Writing

- **The box while writing** has a row for each file with a remove that's always there. Removing is for good: `⌘Z` doesn't bring a file back.
- **A pasted or dropped image** is a file in the box (`Image.png`), not an image in the text.
- **Limits.** While the server's aren't known, nothing is refused. Then a file over them is refused as it's attached, one attached before turns red, and Send is refused until it's removed. No link is offered instead.
- **Copied first.** A file goes into `Attachments/` as it's attached, so the draft is whole offline and doesn't depend on the original. Recovery doesn't keep that folder: a restored draft's missing file has to be attached again.

## What the RFCs say

- **Blobs can be used again.** RFC 8620 §6: "Any blobId that exists within an account may be used when creating/updating another object in that account". An upload nothing refers to is kept at least an hour. A draft's new revision is made before the old one is destroyed, so its blobs are always referred to.
- **Limits.** `maxSizeUpload` (RFC 8620 §2) is for one upload, and `maxSizeAttachmentsPerEmail` (RFC 8621 §1.3.1) for a message's attachments together, unencoded. A server may still refuse a message with less.
- **Structure.** RFC 8621 §4.6 doesn't say how a server builds a message from `htmlBody` and `attachments`, and doesn't allow them beside a `bodyStructure`. So a message with attachments is given as a whole tree, nested as Thunderbird does:

```
multipart/mixed                     only with files
├── multipart/alternative
│   ├── text/plain                  partId "t"
│   └── multipart/related           only with inline images
│       ├── text/html               partId "h"
│       └── image/jpeg              blobId, cid, disposition "inline", name
└── application/pdf                 blobId, disposition "attachment", name
```

## Left

- A forward's inline images are chips while it's written. An editable field would have to treat a drawn image as one character: the cursor stepping over it, `⌫` taking it whole, a click beside it.
- Whether Apple Mail's and Gmail's photos have their file name as alt text wasn't checked.
- A forward's own attachments aren't told apart from those of the message it came in.
- Uploads hold the whole file in memory.

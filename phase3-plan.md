# Phase 3: showing mail, and writing it

The plan for Phase 3 (TASK.md points here): what the operator asked for, what real mail looks
like, and how Waterway shows a message and writes one. Its work list is at the end; WORK.md
keeps what's done.

## The brief

- A message is shown in Waterway's own type, size and colors, light and dark, never the
  sender's layout. It comes from one of three routes, in this order:
  1. **Its HTML, through a simple subset**: links, bold, italics, headings, lists, quotes,
     paragraphs, line breaks, tables (in columns) and images (as their alt text, beside a
     colorful image icon). Whenever the HTML part has text to show.
  2. **Its text part**, when there's no HTML, tidied (below).
  3. **Its HTML anyway**, when it has images and no text (each image's chip, below); and when
     there's nothing at all, the sheet says so, with the button that opens the original.

  No threshold: an earlier idea took the HTML only when 90% of its text was in the subset;
  with tables and images in it, 99% of HTML parts are entirely in it (below).
- Any message with HTML can open its **original** in a window of its own, a web view: with
  JavaScript off, links opening in the browser, remote content only for approved senders, and
  not at all for a blocked sender. A button, and a key.
- The **quote at the end of a reply** is hidden under a dim box, "Reveal quoted text"; a key
  reveals it too. Only the one at the end: quotes between the reply's own lines stay.
- **Writing is WYSIWYG**, with the same subset, and it's sent as that HTML and a text part.
- A text part is **tidied**: links written out by newsletter services shown as links,
  leftover HTML codes decoded, invisible padding stripped, `**bold**` shown bold, and
  `format=flowed` lines joined.
- **No Markdown.** Markdown in the text field is a leftover from Self, the app Waterway's
  text field came from. Mail comes in as HTML and goes out as HTML; Markdown between the two
  would only add escaping (every `*`, `_`, `#` or `1.` in someone's text) and a syntax nobody
  writes mail in. One rich-text model of our own serves reading and writing (below).

## What mail looks like

Measured on a real mailbox: 2,255 messages over 21 months, 2,113 received and 142 sent (from
HEY). Only these totals are kept here: the mail itself never goes into the repo.

**Parts.** Of the mail received, 64% had a text and an HTML part, 30% HTML only and 6% text
only. Newsletters and lists were 11% HTML only; the rest (receipts, orders, bookings,
notifications, people) 37%: payments, invoices, deliveries, tickets, government and bank
notices. Plain text alone can't show a third of that mail.

**The subset.** 95% of the HTML parts are entirely in the subset as planned here (2,014 of
2,124), and 99% are 90% or more in it. By route:

| | HTML | Text | HTML, images only |
|---|---|---|---|
| Newsletters and lists (539) | 98% | 2% | 0 |
| Everything else received (1,574) | 92% | 8% | 4 messages |
| Of which written by people in a mail program (151) | 74% | 25% | 3 messages |
| Sent (142) | 100% | 0 | 0 |

The text route is the mail with no HTML: people who write plain text (37 of the 151), and a
few services. None has nothing to show.

**Tables decide it.** Without tables, the subset takes only 15% of the commercial mail and
leaves a third of it for the web view: nearly all of it is laid out in tables. Most tables
are layout (a column of blocks); 18% of the commercial HTML parts have a tenth or more of their
text in data rows (two or more cells with text, as a receipt's "Order no. | 1066…"). Those rows'
cells are short: the longest cell is under 40 characters in 84% of the 2,594 rows, under 120 in
99%; 10 rows (7 messages) have a cell over 300 characters, articles side by side.

**Images.** Of 10,790 images: 1,832 tracking pixels (3 px or less, or hidden), 2,492 with an
empty `alt` (decorative, by HTML's rule), 1,570 icons of 32 px or less with alt text (mostly
social links), 3,309 others with alt text and 1,458 with no `alt` at all; two thirds are links;
129 are inline (`cid:`). As chips (below), a message gets 1 (the median), 8 (the 90th
percentile), 46 at most.

**What else is in the HTML.** Hidden text (the line a list shows as a preview, padded out,
with `display:none` and the like) in 31% of HTML parts: it must not show. Images in 76% (logos,
photos, buttons), none of which load on the sheet. Of the formatting the subset keeps: links in
89% of HTML parts, bold in 62%, headings in 30%, lists in 18%, quotes in 9%.

**Text parts.** Newsletter services write links as `text ( URL )` (47% of their text parts),
`text [URL]` (21%) or `text <URL>` (5%); 75% of them have URLs over 100 characters. Leftover HTML
codes (`&nbsp;`, `&amp;`, `&#8217;`) in 22% of the other text parts; invisible padding (zero-width
characters, soft hyphens) in 8% of newsletters'; `**bold**` in 15%; `format=flowed` in 4–7%, and
in 25% of the mail with a text part only. Barely any text part is a stub ("view in browser"
with nothing else): one.

**Replies.** 158 replies came from people and help desks. Their attribution lines were Slovak
("… napísal(a):") 62 times and English ("On … wrote:") 21. Gmail, Thunderbird and webmail quote
at the end with `>`; Outlook (12 of 15) doesn't quote at all: the original follows a `____`
line and a "From:/Sent:" (or "Od:/Odoslané:") block. Quotes between the reply's own lines: one
reply. The HTML marks the quote (`blockquote`, Gmail's `gmail_quote`, Outlook's
`divRplyFwdMsg`) in nearly all of them.

## The routes

### 1. The HTML subset

The HTML parsed as a browser would (`scraper`: see "The parser"), then a walk over the tree that
builds the rich text (below):

- **Kept**: `p`, `div`, `section`, `article`, `header`, `footer`, `center` and the like as
  paragraphs; `br` as a line break; `h1`–`h6` as headings (three sizes: `h1`, `h2`, the rest);
  `ul`, `ol`, `li` as list items, nested, numbered or not; `blockquote` as a quote, nested;
  `a href` (`http`, `https`, `mailto`) as a link; `b`/`strong`, `i`/`em`, `s`/`strike`/`del`
  as bold, italic, struck through; `code`, `tt`, `kbd`, `pre` in the monospaced font.
- **Taken as their contents**: `span`, `font`, `small`, `big`, `sup`, `sub`, `u`, `label`,
  `time`, `nobr`, `details`, `summary`.
- **Tables**: a row with one cell holding text is a block per cell (layout). Rows with two or
  more cells holding text are a table, shown in columns: as wide as their cells (a long cell
  wraps), aligned as the HTML says (`align`, `text-align`; left otherwise), `th` cells bold. A row
  with a cell over 300 characters is layout again (articles side by side): its cells one under
  the other. In nested tables, the innermost row decides.
- **Dropped, with what's in them**: `head`, `style`, `script`, `title`, `template`, `svg`,
  `video`, `audio`, `iframe`, `object`, form controls; anything hidden: `display:none`,
  `visibility:hidden`, `mso-hide:all`, `max-height:0`, `opacity:0`, the `hidden` attribute, in
  the element's `style` or by a rule of the message's own `<style>` (outside `@media`). Not
  `font-size:0` or `line-height:0`: tables set them on a wrapper and reset them inside.
- **Images**: each is a chip in the text, a colorful image icon and its alt text ("Image" when
  it has no `alt`). A click opens its link, or, when it isn't in one, the image itself in the
  browser; an inline (`cid:`) image's chip opens the attachment (downloading it then). No chip
  for a tracking pixel (3 px or less, or hidden), an image with an empty `alt` (decorative, by
  HTML's rule) or an icon of 32 px or less with no `alt`. Nothing loads for a chip: the image
  is only fetched when it's opened, by the browser.
- **Whitespace** collapses as HTML's does; empty blocks go; one empty line at most between
  blocks; invisible padding characters are stripped (U+034F, U+200B–U+200D, U+2060, U+FEFF,
  U+00AD).
- **Quotes**: `blockquote` (Apple Mail's `type="cite"`, Gmail's inside `gmail_quote`) is a
  quote, and its attribution line (`gmail_attr`, Thunderbird's `moz-cite-prefix`, the paragraph
  just before) goes with it. Outlook marks no quote: everything after `divRplyFwdMsg` or
  `appendonsend` is made one.

### 2. The text part

When there's no HTML part, or the HTML has no text of its own and a text part has some. Into the
same rich text:

- Each line a line (no reflowing), but `format=flowed` (RFC 3676, `DelSp`) joined into
  paragraphs.
- `>` lines a quote, as deep as their `>`s.
- Links: bare URLs, and `text ( URL )`, `text <URL>` and `text [URL]` as the text alone, a link.
- `**bold**` bold. HTML codes decoded. Invisible padding stripped.
- Outlook's unquoted original (after a `____` line, or a "From:/Sent:" or "Od:/Odoslané:"
  block) made a quote; an attribution line ("On … wrote:", "… napísal(a):", which Gmail
  wraps over two lines when it's long) goes with the quote after it. A forward ("Begin
  forwarded message:", "---------- Forwarded message ---------") is never a quote.

### 3. Images only, or nothing

An HTML part with images and no text, and no text part: route 1 all the same, its images'
chips (4 messages of the 2,255). Nothing at all to show: the sheet says so, with the button
that opens the original (none of the 2,255).

## The parser

`scraper` (0.29: html5ever 0.40 inside, Servo's `selectors` and `cssparser`; ISC licence):

- **It parses as a browser does.** Mail HTML leaves `p`, `li` and `td` unclosed, nests tags
  wrongly, closes what it never opened and carries Outlook's `o:p`; html5ever recovers from all
  of it by the HTML standard's rules, as the browsers the senders tested in do.
- **A tree to walk**, read-only, with parents, children and siblings: the tables (rows, cells,
  the innermost row), the attribution line before a quote, everything after Outlook's
  `divRplyFwdMsg`.
- **CSS selectors**: the quote markers (`.gmail_quote`, `.gmail_attr`, `#divRplyFwdMsg`,
  `#appendonsend`, `blockquote[type=cite]`, `.moz-cite-prefix`), and the message's own
  `<style>` rules that hide something (`.preheader { display: none }`), applied by selecting
  their selectors (`cssparser`, which comes with it, reads the rules).
- The cost: html5ever, `selectors`, `cssparser` and `ego-tree` to build, all of them Servo's
  or long-standing.

Not these:

- **`html5ever` alone**: the leanest, but it needs a DOM of our own; `markup5ever_rcdom` says
  it's "basic, unsupported… for use by tests", and the selectors would be by hand. Only if
  `scraper`'s dependencies come to matter.
- **`kuchikiki`** (Brave's `kuchiki`): html5ever too, with a tree to change; nothing here changes
  the HTML.
- **`lol_html`** (Cloudflare): streams HTML through CSS-selector handlers, without a tree;
  tables and "what comes after" need one.
- **`ammonia`**: a sanitizer, for showing HTML; the sheet never shows HTML, and what's sent is
  written by `to_html`.
- **`tl`, `html5gum`**: fast, but neither builds a tree the standard's way (`tl` guesses,
  `html5gum` only tokenizes): mail HTML would come out wrong.

## The original, in a window of its own

- A `WKWebView` (`objc2-web-kit`, or `wry`; gpui has no web view) in a window of its own:
  JavaScript off (`WKWebpagePreferences`), a click on a link opens the default browser (the
  navigation delegate), remote loads blocked by a `WKContentRuleList` unless remote content is
  allowed. Inline images (`cid:`) from the message's attachments, through a URL scheme handler,
  for senders whose remote content is allowed (opening the original downloads them).
- Offered on any message with an HTML part, by a button and a key (`⇧O`, beside `o` that opens
  a message in a window); not for a blocked sender.
- Whether remote content loads is decided in one place that fails closed:
  `Store::remote_content(&Email) -> RemoteContent { Allowed, Blocked }`, allowed only for your
  own mail or a sender row with `approved = 1` (an error or a missing row blocks). Today a
  missing sender row counts as approved (`summary_select`'s `coalesce(…, 1)`; `email_view`'s
  band shows only for a row with `approved = 0`): harmless on the sheet, not in a web view.
  The band's note ("Blocked N remote images…") then speaks of the original.

## One model, for reading and writing

`rich.rs`, plain functions over plain data, unit tested without gpui:

- **The model**: the text as one string, paragraphs separated by `\n` (so the text field's
  editing, IME, undo, selection and spellchecking keep working on a string), each paragraph's
  kind (text, heading 1–3, list item with its depth and whether it's numbered, quote with its
  depth, a table's row: its cells separated by `\t`, which text never holds once whitespace is
  collapsed, with each cell's alignment and whether it's a header), and spans over the text:
  bold, italic, struck through, monospaced, a link with its URL, an image (over its alt text)
  with its source and its link.
- **In**: `from_html` (route 1) and `from_text` (route 2).
- **Out**: `to_html`, our subset as HTML (only our tags, `href` the only attribute): what's
  stored, what a draft holds and what's sent; `to_text`, the plain text: the text part sent
  (list items as `- ` and `1. `, quotes as `> `, links as `text <URL>`), previews, search,
  quoting.
- **Edits**: a style over a range on or off, a paragraph's kind, typing and deleting (spans
  move with the text), splitting and joining paragraphs.

**Storage** (a migration step): `html TEXT`, the original HTML part, read only by the original's
window; `rich TEXT`, the model as `to_html` writes it, what the sheet shows; `preview TEXT`.
`body` becomes the plain text of what's shown (`to_text`): search (the FTS triggers stay as they
are), previews and quoting read it, and HTML-only mail can be searched. `summary_select` reads
`coalesce(preview, substr(body…))`, so the list stops re-cutting previews every frame. The routes
run when a message comes in (`insert_incoming`; the sync in Phase 5), never as it's drawn.

**Reading**: the read-only text field draws the model: headings larger, list items with their
markers hanging left, quotes with the bar quotes have now, links in the accent color; a click
on a link (not a drag) opens it in the browser. A table's rows are laid out in columns, each
column as wide as its widest cell (a long cell wraps, within the sheet). An image's chip is its
alt text with a colorful image icon before it, drawn in code in the theme's colors (as the
envelope in `flight.rs` and the folded corner are, light and dark; gpui's `svg()` tints an icon
one color); a click opens it, as a link's does. `⌘C` copies the text.

**Writing**, in the same field, editable, with no markers ever:

- `⌘B`, `⌘I`, `⌘⇧X` (bold, italic, struck through) and `⌘⌥1`–`3`, `⌘⌥0`, `⌘⇧7`, `⌘⇧8`
  (headings, text, numbered and bulleted lists), the bindings the field has now; `⌘K` a link
  (it asks for the address; a selected URL becomes one at once).
- Typing `- ` or `1. ` at the start of a paragraph starts a list, `> ` a quote, as Notes and
  Pages do; Return on an empty list item ends the list, Backspace at an item's start makes it
  text; Tab and ⇧Tab indent an item (elsewhere they still go from field to field).
- A URL typed or pasted becomes a link. Pasted HTML (from a browser, another message) goes
  through `from_html`; plain text through `from_text`.
- Tables and images aren't made while writing (no keys for them); one pasted, or in the message
  a reply quotes, stays as it is, whole: it can be deleted, not edited cell by cell.
- Sending: `multipart/alternative`, `to_text` and `to_html`. A reply quotes the message it
  answers as a quote (`blockquote type="cite"` in the HTML, `> ` in the text) under its "On …,
  … wrote:" line. Signatures stay plain text, a paragraph each line.

**The Markdown leftovers go**: the text field's Markdown mode (`TextField::markdown`, the
`markdown::Document` it keeps, the marker styling) and `markdown.rs` (its list preview's plain
text becomes `rich::to_text`), and `pulldown-cmark` with them. `text_field.rs` is a copy of
Self's, so Self keeps its own.

## Hiding the quote

- The quote at the end: the last quote paragraphs of a message, with the attribution line
  before them and anything after them that's only a signature. Quotes between the reply's own
  paragraphs stay as they are now (muted, with the bar). A forward is never hidden.
- Under the reply, a dim box: "Reveal quoted text". A click or a key (`q`, through
  `keys::on_mail_actions`: a new `MailAction`) shows it, for that message, while the view
  lasts. New log lines for the e2e script, in AGENTS.md's list.
- `store::preview` leaves out the same quote (one function, unit tested).

## Test mail

- Unit tests for `rich.rs` on made-up HTML and text, written after the patterns above: a Gmail
  reply in Slovak, an Outlook reply, Apple Mail's quote, a newsletter in layout tables with a
  hidden preview line (inline, and by a `<style>` rule), social icons and a tracking pixel, a
  receipt with data rows aligned right, articles side by side, a text part with `text ( URL )`
  links, leftover codes and flowed lines, a picture with no text. No real mail.
- The sample mail (`sample.rs`) gets HTML parts for the same cases, changed together with the
  e2e script.
- Real mail is for checking by hand, on this Mac, outside the repo: never committed, and not
  named here.

## Work, in commits

On the branch `phase-3`, a commit for each, with its tests, its e2e checks and its README lines:

- [x] Preview mail from a file: `--mail PATH` loads a JSON file of messages (identity,
      senders and their flags, and each message's mailbox, read state, thread, headers, text
      and HTML parts and attachment files) into a new database instead of the sample mail;
      `script/preview --mail PATH` passes it on. For trying Phase 3 on real mail kept outside
      the repo.
- [x] Storage: the migration (`html`, `rich`, `preview`), `Email::html` and `Email::rich`,
      `summary_select`'s preview, `insert_incoming` taking the parts.
- [x] `rich.rs`: the model, `to_text`, `to_html`, and `from_text` with the tidying (route 2).
- [x] `from_html` (route 1), with `scraper`; `insert_incoming` picks the route.
- [x] Reading: the read-only field draws the model; links open in the browser.
- [x] Tables in columns.
- [x] Images' chips, and their icon.
- [x] Hiding the quote at the end, and `q`.
- [x] The original in its window, `⇧O`; `Store::remote_content`; the sheet for a message with nothing to show.
- [x] Writing: the editable field on the model, its keys, pasting.
- [x] Sending the text and the HTML; a reply's quote.
- [x] The Markdown leftovers gone (in the Reading commit).
- [x] WORK.md.

## Decided

- Built differently from the plan: the rich text is stored as JSON (`Rich::to_json`), not as
  HTML; the original's remote content is kept out by a Content-Security-Policy `<meta>`, not a
  `WKContentRuleList`, and its inline images are data URLs, not a URL scheme handler; its web view
  is a gpui `NativeView`; `⌘K` takes the URL from the clipboard or the selection and doesn't ask
  yet (WORK.md); plain text pasted isn't tidied by `from_text`, only its URLs linked.
- No threshold for the HTML route (it was to be 90% of the text in the subset): with tables and
  images in the subset, 99% of HTML parts pass it anyway.
- The parser: `scraper` (above).
- Images: a chip, a colorful icon and the alt text, opening the image (or its link).
- Tables: real columns.
- Not Markdown: one rich-text model of our own.

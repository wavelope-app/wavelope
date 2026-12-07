# Phase 3: showing mail, and writing it

The plan for Phase 3 (TASK.md points here): what the operator asked for, what real mail looks
like, and how Waterway shows a message and writes one. Its work list is at the end; WORK.md
keeps what's done.

## The brief

- A message is shown in Waterway's own type, size and colors, light and dark, never the
  sender's layout. It comes from one of three routes, in this order:
  1. **Its HTML, through a simple subset**: links, bold, italics, headings, lists, quotes,
     paragraphs and line breaks (tables taken apart: see below). When at least 90% of the
     HTML part's visible text is in what the subset understands, that's what's shown.
  2. **Its text part**, when the HTML doesn't pass (or there's none), tidied (below).
  3. **Neither**: the sheet says the message can't be shown here, with the button that opens
     the original.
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
2,124), 4% at 90–99% and 1% under 90%. By route:

| | HTML | Text | Neither |
|---|---|---|---|
| Newsletters and lists (539) | 97% | 2% | 0 |
| Everything else received (1,574) | 91% | 7% | 4 messages |
| Of which written by people in a mail program (151) | 71% | 26% | 3 messages |
| Sent (142) | 88% (100% leaving quotes out) | 12% | 0 |

People's mail goes to text when they write plain text only (37 of the 151 had no HTML).
Everything under "neither" is a picture with no text.

**Tables decide it.** Without tables, the subset takes only 15% of the commercial mail and
leaves a third of it for the web view: nearly all of it is laid out in tables. Most tables
are layout (a column of blocks); 18% of the commercial HTML parts have a tenth or more of their
text in data rows (two or more cells with text, as a receipt's "Order no. | 1066…").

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

A real HTML parser (`html5ever`: mail HTML leaves `p`, `li` and `td` unclosed), then a walk that
builds the rich text (below):

- **Kept**: `p`, `div`, `section`, `article`, `header`, `footer`, `center` and the like as
  paragraphs; `br` as a line break; `h1`–`h6` as headings (three sizes: `h1`, `h2`, the rest);
  `ul`, `ol`, `li` as list items, nested, numbered or not; `blockquote` as a quote, nested;
  `a href` (`http`, `https`, `mailto`) as a link; `b`/`strong`, `i`/`em`, `s`/`strike`/`del`
  as bold, italic, struck through; `code`, `tt`, `kbd`, `pre` in the monospaced font.
- **Taken as their contents**: `span`, `font`, `small`, `big`, `sup`, `sub`, `u`, `label`,
  `time`, `nobr`, `details`, `summary`.
- **Tables**: a row with one cell holding text is a block per cell (layout). A row with two or
  more cells holding text is one line, its cells joined by a faint dot (as `ui::name_dot` joins a
  name and an address). The innermost row decides, in nested tables.
- **Dropped, with what's in them**: `head`, `style`, `script`, `title`, `template`, `svg`,
  `video`, `audio`, `iframe`, `object`, form controls; anything hidden: `display:none`,
  `visibility:hidden`, `mso-hide:all`, `max-height:0`, `opacity:0`, the `hidden` attribute.
  Not `font-size:0` or `line-height:0`: tables set them on a wrapper and reset them inside.
- **Images**: not shown. A linked image with alt text becomes the link, the alt its text.
  Inline (`cid:`) images are listed with the attachments.
- **Whitespace** collapses as HTML's does; empty blocks go; one empty line at most between
  blocks; invisible padding characters are stripped (U+034F, U+200B–U+200D, U+2060, U+FEFF,
  U+00AD).
- **The measure**: the share of the visible text (characters, hidden text left out) inside
  elements the walk knows. Under 90%, or no text at all, and the route fails.
- **Quotes**: `blockquote` (Apple Mail's `type="cite"`, Gmail's inside `gmail_quote`) is a
  quote, and its attribution line (`gmail_attr`, Thunderbird's `moz-cite-prefix`, the paragraph
  just before) goes with it. Outlook marks no quote: everything after `divRplyFwdMsg` or
  `appendonsend` is made one.

### 2. The text part

When the HTML fails, or there's none. Into the same rich text:

- Each line a line (no reflowing), but `format=flowed` (RFC 3676, `DelSp`) joined into
  paragraphs.
- `>` lines a quote, as deep as their `>`s.
- Links: bare URLs, and `text ( URL )`, `text <URL>` and `text [URL]` as the text alone, a link.
- `**bold**` bold. HTML codes decoded. Invisible padding stripped.
- Outlook's unquoted original (after a `____` line, or a "From:/Sent:" or "Od:/Odoslané:"
  block) made a quote; an attribution line ("On … wrote:", "… napísal(a):", which Gmail
  wraps over two lines when it's long) goes with the quote after it. A forward ("Begin
  forwarded message:", "---------- Forwarded message ---------") is never a quote.

### 3. Neither

An HTML part with no text the walk can show, and no text part: the sheet says the message
can't be shown here, with the button that opens the original.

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
  depth, a data row), and spans over the text: bold, italic, struck through, monospaced, a link
  with its URL.
- **In**: `from_html` (route 1, with its measure) and `from_text` (route 2).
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
on a link (not a drag) opens it in the browser. `⌘C` copies the text.

**Writing**, in the same field, editable, with no markers ever:

- `⌘B`, `⌘I`, `⌘⇧X` (bold, italic, struck through) and `⌘⌥1`–`3`, `⌘⌥0`, `⌘⇧7`, `⌘⇧8`
  (headings, text, numbered and bulleted lists), the bindings the field has now; `⌘K` a link
  (it asks for the address; a selected URL becomes one at once).
- Typing `- ` or `1. ` at the start of a paragraph starts a list, `> ` a quote, as Notes and
  Pages do; Return on an empty list item ends the list, Backspace at an item's start makes it
  text; Tab and ⇧Tab indent an item (elsewhere they still go from field to field).
- A URL typed or pasted becomes a link. Pasted HTML (from a browser, another message) goes
  through `from_html`; plain text through `from_text`.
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
  hidden preview line and an image-only button, a receipt with data rows, a text part with
  `text ( URL )` links, leftover codes and flowed lines, a picture with no text. No real mail.
- The sample mail (`sample.rs`) gets HTML parts for the same cases, changed together with the
  e2e script.
- Real mail is for checking by hand, on this Mac, outside the repo: never committed, and not
  named here.

## Work, in commits

On the branch `phase-3`, a commit for each, with its tests, its e2e checks and its README lines:

- [ ] Preview mail from a file: `--mail PATH` loads a JSON file of messages (identity,
      senders and their flags, and each message's mailbox, read state, thread, headers, text
      and HTML parts and attachment files) into a new database instead of the sample mail;
      `script/preview --mail PATH` passes it on. For trying Phase 3 on real mail kept outside
      the repo.
- [ ] Storage: the migration (`html`, `rich`, `preview`), `Email::html` and `Email::rich`,
      `summary_select`'s preview, `insert_incoming` taking the parts.
- [ ] `rich.rs`: the model, `to_text`, `to_html`, and `from_text` with the tidying (route 2).
- [ ] `from_html` and its measure (route 1); `insert_incoming` picks the route.
- [ ] Reading: the read-only field draws the model; links open in the browser.
- [ ] Hiding the quote at the end, and `q`.
- [ ] The original in its window, `⇧O`; `Store::remote_content`; the sheet for "neither".
- [ ] Writing: the editable field on the model, its keys, pasting.
- [ ] Sending the text and the HTML; a reply's quote.
- [ ] The Markdown leftovers gone.
- [ ] WORK.md.

## Open questions

- The HTML parser: `html5ever` with `markup5ever_rcdom`, or `scraper` (built on it) for
  convenience. `lol_html` streams, without a tree: the measure and the tables need one.
- Images' alt text: shown faint, or not at all (only a linked image's, as its link's text)?
- Data rows as a line with dots, or a real grid (cells in columns, in a field that's one string
  today)?
- 90% is the operator's figure; on the mailbox measured, only 1% of HTML parts fall under it,
  so the threshold matters less than what the walk understands.

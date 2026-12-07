# MacOS email client

- Supports only [JMAP](https://jmap.io/)
- Will be used together with [Fastmail](https://www.fastmail.com/)
- Tech stack: Rust + GPUI. In a similar fashion as `~/projects/self/`

## Motivation

HEY.com is OK as an email service/client, but it's not fitting me precisely. Some things are plain annoying and I miss the delightful feeling of rolling my own solutions for my own problems, like I did with Self.

## Features

- Reviewing spam messages is a pain. I want to see the sender details easily, be able to copy the sender email address easily. HEY doesn't allow me.
- Spellcheck and language selection as in Self writing app (`~/projects/self`). Defaults per sender and per domain (`.sk` = Slovak).
- Signature per language.
- "Power through all" in inbox missed shortcuts to archive and/or mark as seen and archive at the same time. Also the index view with all new emails open is a bad idea. Instead we enter the oldest new email in full, and marking that email (Read, Archive, Spam, etc.) moves to the next email. Cmd+Z for undo of the last action.
- Open an email in a new window from anywhere, especially useful on the Feeds page.
- One key shortcuts. For example, when viewing an email, "a" or "cmd+a" (when there is no input focus, that captures the keys, then use plain letters, like "a" for shortcuts, otherwise when inside a text input field allow cmd+ prefix to trigger the same) should archive the email, instead of HEY's m+v+p dance I have to do.
- No Screener, but mark new senders, I have not approved yet, on the inbox, and perhaps have a separate section for them. Such unapproved/unscreened senders email content never downloads any images or other external assets.
- Attachments are never downloaded by default, only on demand, when I want to open one. File name and size are shown at all times.
- BM25 full text search via https://sqlite.org/fts5.html
- Offline first - all interactions are against local SQLite database and sync is done over JMAP in the background.

## Phase 1

Logo. Done: `./references/logo.png`.

## Phase 2

SQLite backend with mock data, no JMAP integration yet.

User interface mock and basic interactions, like writing an email, inbox, sent section, drafts. See `./references/mail-mockup.jpg` for ideas.

## Phase 2.1

- Archiving an email animates it - it folds it into a small mail envelope icon and sends it into the Archive section. The Archive nav item grows and then shrinks again as if it just ate something. Other actions with similar semantics should work the same.
- Spam and Trash (a new section, for deleted emails and drafts) should move to the three dots menu and out of main nav.
- "Sent" should go right after "Inbox" in the top nav.
- Let's prepare a HTML preview with ideas for the blue app frame. Variations on that color, including soft gradient ideas.
- HTML preview of sans-serif Google Fonts we can use, I want something legible, elegant, relaxing. The base size should be quite a bit larger than what we have now in the app.
- Home page: "New senders" should go after "New from verified senders". No Seen section on homepage.
- Archive should have infinite scrolling and divider headings, like Today, Yesterday, Last week, October 2025, etc.
- "/" shortcut to search.
- When viewing an email, the email action buttons (Archive, Mark...) should be floating in the right hand side of the email (the email should still stay centered)
- When writing a subject, the last word, if misspelled is not underlined if one presses Tab and goes to the next field. It only gets underlined if followed by space. Leaving the input with Tab should spell check the last word too.
- The email view should be a white sheet of paper, including the header with sender info and the body, with an elegant shadow. The header should be more compact than now - not so much vertical white space.

## Phase 2.2

- When there are multiple section on a screen that support j/k navigation, h/l should jump to the previous/next section.
- Get rid of the mouse hover styling for top nav. Add sliding animation of the pill when switching menu items.
- Get rid of the background color for selected emails. Instead use the unread dot as a selector of the current item.
- Email list styling: make the subject and body excerpt slightly larger. The body excerpt should just be one line. The difference between unread and read email should also be a dimmer color of the subject and text.
- Email view: Remove the Copy button next to sender's email. Also the X messages since that follows.
  - The timestamp of the email should be before the paper, as "3 hours ago". If clicked it toggles between a full date and time and "time ago" format.
  - The email actions on right hand side: get rid of the icons, and lead with the key shortcut

## Phase 2.3

- Power through on home screen should be a button on the right hand side, like the email view actions.
- Power through should work on both approved senders and new senders. It starts on approved (if any) and once done with those, a blank screen with a done message is displayed, asking whether to continue with New senders, if any, giving the count. Esc/Enter to cancel or proceed.
- Get rid of the "From approved senders" heading, that section should just start with emails, no heading. Don't forget margin from top of the page, so it breaths.
- "New senders" should be the only content of that section's heading. No count, no legend. The heading itself should be bigger than the email subjects. The same goes for the other divider headings, like Today, November, etc. Once it's a large heading, there's no need for the divider line.
- Add the same date headings/dividers from Archive to Sent, News, Spam.
- Email subject with excerpt should have larger font still.
- Add data and UI for threads. If I reply to an email, it should go into a thread. Mails in a thread should be connected using a line and the "time ago" should be next to that line with a little dot on that line.

## Phase 2.4

- The thread count icon on email excerpt should be two blocks overlaid on each other slightly offset to illustrate "more stuff".
- Tab and Shift+Tab should navigate between top nav sections, including section hidden under 3 dots menu.
- News and Spam should not have count indicators (top nav).
- When viewing an email, it should be marked as read only after 3 seconds of viewing. If navigating elsewhere before that it stays unread. Next to the "time ago" there should be a little circular "Marking as read" animation that is replaced with "Seen" with a check icon, all in green.
- I don't love the dark mode contrasts of text and various backgrounds. Let's prepare a HTML preview of variations that are more easy on the eyes. Light mode is great as is.
- Dark mode top nav pill bg should be dark.
- Powering through box doesn't need the keyboard shortcut explanations, they are already on top right side next to emails.
- Powering through next/previous thread should be done by h/l shortcuts.
- j/k on email view should move between the messages in the thread.
- g/G should jump to the first/last message in a list or thread.
- There should be no collapsing of messages in thread view.
- Thread view: vertical lines should move a bit to the left, they don't have to be aligned with the profile photo.
- "0" opens the 3 dot menu and you can navigate with the vim style navigation consistent with the above within this menu.

## Phase 2.5

- Make the default size of the app when opened (like in the preview) a bit wider and taller.
- Search input, when there is text inside, should have an "x" in the right corner to clear the search.
- When action is taken on the last item in "Power through" go back to Inbox.
- Write email and reply should be part of the UI, not a new window. Reply should happen on the bottom of the thread. Write email (without reply) should be it's own blank screen with just the email.
- Make the content wider everywhere.
- Smaller gap between email list items, as well as the emails in a thread view.
- When inside "Powering through" mode the notification about it should be a yellow strip on the bottom of the window, with light see through/glass effect.
- Default window size: read it from the open preview, I resized it to how I want it.
- Mouse hover should select the list entries, i.e. trigger the enlargement animation.
- Writing a new email, sending it, should take you to Sent section. The current behavior when replying is good, remains, with the tweak that when a reply is send it should be selected.
- Implement cmd+s behavior from ~/projects/self
- Thread selected email change: Instead of blue dot, let's use the same enlarged selected email approach. The enlarged email should be the current size of the email in the email view and the rest of the items in the thread should just be smaller.

## Phase 2.6

- Thread view: smooth scroll when selecting the next email; the non-selected emails should be slightly larger

## Phase 2.7

- Thread/email view: the subject should be a centered heading before the list of the cards start. The email in the thread do not display the subject anymore.
  - Remove the profile photo/circle.
  - Sender should be on one line: Name (slighly larger) email (slight gray)
  - The connecting lines should move to the center. The date/ago remains to the right of the dot. The dot and the date/ago should move a little closer to the email paper it belongs to, leaving the line above a bit taller compared to the line below the dot.
- Single email view should have the same starting dot and line as a thread does. Same goes for the centered subject.
- Keyboard navigation on thread with j/k should center the selected email on the screen, instead of moving the scroll all the way so it's on top. Only do the top move, like it's now, if the email is taller than the screen. Add a thread do the seed data that has got such long emails.
- "n" should be a shortcut for write new email, "N" should be the move to News. Move to News should have a confirmation dialog, asking whether you want to receive emails from this sender into News from now on.

## Phase 2.8

- Thread/email view: Let's remove the connecting lines. The date/time ago moves to top right of the email paper.
  - Remove the "To:" line from the email display.
- In the test data, my name and email should be "Me <me@example.com>"
- Add a gentle dot between name and email address, where they are displayed together on one line. Let's make the display consistent and remove "<>" characters where they are still present.
- Email addresses should always be displayed in a monospace font.
- Apply the `graphite` dark theme variant from `references/dark.html`, adjusting for the changes in layout and styling we did since that artifact was generated.

## Phase 2.9

Move the Seen countdown to the bottom of the email as the last line. It should only start if that line is visible. After it's Seen, leave that label there, everywhere on all emails.

The blue corner indicating and unread email should be on the email/thread view as well. It should also be animated when email seen status is changed - it should flatten or bend naturally as you'd do with a piece of paper.

Email in a thread view should be a little bit closer together.

Email thread view: mouse should enlarge and select the email it's over, similar to email list on Inbox for example.

## Phase 2.10

Screening new senders out. New section "Screened out" or "Blocked". "b" next to "y" approves for permanent blocking. Blocked senders go to that section. This new section is hidden under 3 dots menu.

## Phase 2.11

- Power through should go seamlessly through all emails in New section, including new senders. There's no need for the "continue with new senders?" special screen.

## Phase 2.12

- Redesign thread view with the sender name and email address moving to the left, outside of the email paper, together with a profile image placeholder. The idea is to make it look more like a conversation. Let's start with a HTML artefact with variations we can try.
- The message read countdown should move from right corner to the left corner, so it's more naturally in the line of sight.

## Phase 3

Render all emails as plain text: the `text/plain` part most emails send alongside the HTML (`multipart/alternative`). That is both secure, fast, zero-dependency and fully supports the dark mode, font size - it's completely consistent on all fronts. No HTML to text conversion for now.

- Links in the text are clickable. Text parts generated by newsletter services put the URL after the link's text, like `Read more ( https://… )`, `text <URL>` or `text [URL]`: show just the text, clickable.
- An email with HTML can open its original in a native webview window of its own (WKWebView), with a button and a key. JavaScript is off there and links open in the browser. Remote content loads there only for approved senders, as everywhere else. The webview is disabled for blocked senders.
- An HTML-only email says so in place of the body, with the button to open the original.
- Quoted reply hiding by default, to clean up threads and make them look more like a seamless conversation. The hidden (duplicate) part of the email is hidden under a dim box that says something like "Reveal quoted text". A key reveals it too.
  - Only the quote at the end of a reply is hidden: the "On … wrote:" line (Slovak "… napísal(a):") and the quoted text after it, or Outlook's unquoted original under its "From:/Sent:/To:" lines. Quotes between the reply's own lines (an inline reply) stay as they are now.
  - A forwarded message is never hidden.

I'll provide a few of my real emails as `.eml` in `./references/mail/`, with my personal details removed, to test against real world stuff: newsletters, replies from Gmail, Apple Mail and Outlook, an HTML-only one.

## Phase 4

Contacts section. Clicking on an email address or name takes you to details about this person/address, where you can configure whether the email arrive into Inbox or News.

Ability to add new contact.

Contacts sit in the 3 dot menu.

To/Cc/Bcc fields contact autocomplete using a dropdown menu of matches.

### Phase 4.1

Contact profile picture. Figure out a way to not have the placeholders displayed when a contact doesn't have the picture. Maybe pictures can be absolutely positioned to the left of the email paper on both lists and full view, only if they are available. First create HTML mockup with a few variations and other ideas to resolve the UI problem of useless profile picture placeholders.

## Phase 5

- [Stalwart](https://stalw.art/) for local JMAP server to develop against. Test suite integration against it.
- JMAP integration.

## e2e testing

End to end testing via lima's `waterway-macos` VM. Duplicate the `self-macos` VM, as it includes macOS properly configured with screen recording and various permissions. This approach is already established within `~/projects/self/` which you can use as an example on how to set up the e2e tests.

## Agentic development

Create `AGENTS.md` based on these instructions.

- Keep a history of pending and complete work/goals in `WORK.md`, so a long interrupted work session can be resumed easily. File should be commited and pushed.
- Work in `main` branch unless otherwise instructed.
- Use the VM for e2e testing, never the host, unless specifically asked.

## VIM inspired combos

It would be nice to be able to do `4a` to archive the item under the cursor and the next 3 under it in the list. But that would clash with top navigation, so I have to figure different binds for that.


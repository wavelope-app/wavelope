# MacOS email client

- Supports only [JMAP](https://jmap.io/)
- Will be used together with [Fastmail](https://www.fastmail.com/)
- Tech stack: Rust + GPUI. In a similar fashion as another project of mine

## Motivation

HEY.com is OK as an email service/client, but it's not fitting me precisely. Some things are plain annoying and I miss the delightful feeling of rolling my own solutions for my own problems.

## Features

- Reviewing spam messages is a pain. I want to see the sender details easily, be able to copy the sender email address easily. HEY doesn't allow me.
- Spellcheck and language selection as in another project of mine. Defaults per sender and per domain (`.sk` = Slovak).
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
- Implement cmd+s behavior from another project of mine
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

See [phase3-plan.md](phase3-plan.md): emails shown from a simple subset of their HTML (links, bold, italics, headings, lists), or their plain text, or the original in a webview window; the quoted reply at the end hidden; WYSIWYG writing with the same subset.

## Phase 4

### Phase 4.1

Archive drawer doesn't need an email counter.

### Phase 4.2

When viewing an email/thread and taking an action that moves the email into another drawer or section (let's call this "sorting" in the docs), like Archive, Move to inbox, etc., move to the next email in the list where the just moved email was. If there are no next emails, jump to the beginning of that drawer/section. If there are no more unsorted emails, return back to the empty drawer screen. Each drawer screen empty state should have a simple vector drawing illustrating the state given the type of the drawer/section and a simple friendly message, like "All sorted :checkmark.", "Nothing to get back to."

### Phase 4.3

The "Spam", "Blocked" and "Trash" sections should all move into the drawers part of the UI, and be represented only by an icon and the keyboard shortcut to move email there. Use the same style as the Archive drawer in terms of color. No counters on these.

### Phase 4.4

Drafts should move as the last item in the top menu, and include a counter (neutral/non-yellow bg). When reply or new message is cancelled, either by navigating away or Esc, first perform the move to drafts animation.

### Phase 4.5

New keyboard shortcuts to replace the old ones completely:

a - Move to Sort through s - Move to Get back to d - Move to Archive x - Move to Spam (with confirmation if an approved sender) e - Move to Blocked (with confirmation if an approved sender) Backspace - Move to Trash

shift+(one of the above) navigates to that drawer

w - Write new email q - approve new sender

### Phase 4.6

All section/drawers should have a heading, like the primary 3 drawers, with a unique color underline for each. Blocked is purple, Spam is brown, Sent is green, Trash is white.

The date divider headings (Today, Last week, ...) should be a thin, base sized, uppercase styled with a faint line going from the end of the heading to the right content border, vertically centered.

Emails in trash should be permanently deleted after 30 days. There should be a dim message about that under the section heading.

There should be a red button on the bottom on the top right of Trash saying "Empty" with confirmation saying this will permanently delete all emails in the Trash.

### Phase 4.7

- Moving an email from News to "Get back to" should not remove it from News.
- The drawers styling should always look like on Sent section for example currently. The only effect is the enlarged drawer when it's open. I don't want the darkening of the rest of the drawers.
- Let's switch the order of the drawers and the keybinds: a - Archive; s - sort through; d - get back go;
- There should be no extra space on the left of the spam drawer. All drawers are equally spaced.
- Let's make the Archive drawer the same width as the Spam/Blocked/Trash combined.
- Space press on selected email should go to email/thread view.
- "4" should go to Drafts. Remove "5" binding. The number shortcuts are only 1-4 representing the top navigation. option+Tab and shift+option+Tab should navigate between the top nav items, similar to how Tab does between drawers.

### Phase 4.8

New place for email view / thread labels: floating top tight, sticky (when scrolling), starting where the subject starts in terms of vertical position. The labels that are in this place: New sender, Spam, Blocked, Get back to, Archived. There should be no more labels under the profile.

If an email is present in some drawer, when viewing that email, that drawer should be in the open state.

### Phase 4.9

We need a proper Thread database entity, on which the actions like Archive, Block, etc. will be taken, instead of individual messages. Because we never want a state where a thread has both Archived stamp and is in Sort through section as well, as an example. If there's a new message in a thread, that makes it appear in Sort through for example, the whole thread moves out of Archived (and looses that Stamp). This should apply for all the states and drawers and sections. Let's model this properly.

### Phase 4.10

Trash - move the Empty button to the bottom of the page, centered. It should only have a red outline and say "Permanently delete all". The same should be on an individual thread in Trash, saying "Permanently delete this thread".

### Phase 4.11

Inline image rendering: For email rendered from HTML, render the inline images, if the sender is approved. No special link wrapping of the image, unless the HTML received itself links the image somewhere.

Skip rendering or displaying any tracking pixels - i.e. images that are so small they don't make sense even as a small icon.

We should have a "Newsletter" sticker, that displays on emails categorized as News.

### Phase 4.12

The native macOS emoji picker (ctrl+cmd+space) is broken. Review how another project of mine handles this and implement the same (there it works great).

Integrate the automatic Slovak diacritic feature added recently to another project of mine

## Phase 5

Contacts section. Email thread profile - clicking on an email address, name or photo takes you to details about this contact. Every address that ever emailed you gets a contact page. It clearly shows the status known / new sender and a infinite scrolling list of all their email. On this page you also see and can change whether the email arrive into Inbox (Sort through) or as Newsletter. You can edit a contact. It always has a primary email address and you can add secondary email addresses. When editing a contact you can upload a profile picture.

Ability to add new contact. It's a button on the Contacts index. The index shows all contacts in alphabetical order.

Contacts sit in the main top menu.

To/Cc/Bcc fields contact autocomplete using a dropdown menu of matches, matched by name and email address. Primary email address is suggested first, matching secondary addresses for the same contact are underneath. Blocked or new senders are not suggested.

When in the contacts section, the search searches contacts only.

### Phase 5.1

- Create a HTML mockup how To:, Cc: and Bcc: should display on top of a message in thread view, because currently I can't see important details about group emails.
- Create a HTML mockup, with variations on how to display contacts in To:, Cc: and Bcc: fields, as blue pills, with an X to remove.

### Phase 5.2

- Thread view: profile photo should be slightly bigger, and start, in terms of vertical position, where the email paper starts.
  - Do not show the profile photo for contacts without one on thread view.
- Adjust `script/preview` data so that some contacts have a profile photo.
- The popup contact card shown when hovering over contact: it should appear and disappear with a shorter timeout, about half the current time.

### Phase 5.3

- Cc: and Bcc: should be hidden by default when writing/replying and toggleable somehow. Let's explore options in a HTML mockup.
- Merging contacts: when selection is implemented (see VIM inspired combos), selecting multiple contacts and pressing "m" merges them under the first contacts name and primary email address and the rest of the email addresses are secondary.
- Email addresses should be unique. i.e. adding an email to a contact which already belongs to another contact is denied.
- Reply should default to Reply all behavior. To opt out of Reply all one simply edits the To:, Cc: fields. Otherwise there is no distinction between Reply and Reply all.
- Deleting a draft should be a permanent delete, no move to Trash.

### Phase 5.4

Reorganize top navigation/sections:

#### Inbox, Writings, News, Contacts

Sent and Drafts is merged under Writings, and the new Writings section has got "Sent" and "Drafts" drawers. Writing a new email moves you to the Writings section and the Sent and Drafts drawers are on the bottom. Escaping from writing a new email animates into the Drafts drawer and lands you on the Draft inbox.

News section should no longer have drawers on the bottom.

When an email is moved to a particular drawer, from a screen that doesn't have drawers, like News, the particular drawer should slide up from the bottom, accept the animation (email moving into it) and then slide down again after 3 seconds. If the section has different set of drawers, compared to the one an email moves to via an animation, the current set of drawers first slides down, the one we're moving an email to slides up, accepts the animation and once it's gone, the previous drawers slide back into place.

Contacts is split into drawers: Approved, New senders, Blocked.

### Phase 5.5

Let's split News into drawers, similar to inbox:

News archive | Latest news | Read later

Use the same background colors as Archive, Sort through and Get back to have in Inbox respectively.

Action keys that move newsletters there: a | s | d

shift+option+a/s/d takes you to the appropriate drawer (global navigation)

Writings drawers: let's add the "option+s" and "option+d" keyboard icons to the drawers there. For "option" use the appropriate icon. The same for the new News drawers, with shift icon. Also let's make the Drafts drawer here with dark gray/black background, matching the feel of the dark green Sent one. Apply the same color to Blocked drawer on Contacts.

### Phase 5.6

Actions when within a Contact, like block, currently operate on a selected email. This is unintuitive. It should operate on and animate the contact movement between the contact drawers.

On contact lists, "q" should approve the contact and animate the movement into the appropriate drawer, like email does, but with the profile picture instead of the envelope. "s" should move to "New senders" and "e" to blocked. Blocking requires confirmation. The same animation should be present when doing this from the contact details page, but it folds the contact card on top, instead of action on the email list item(s).

The Contact drawers should have the "a|s|d" keyboard icons on them, with cmd+shift prefix (as icons).

"Their email goes to": rename "Sort through" to "Inbox".

When entering an email from Contact screen, the Contact drawers do not seem appropriate. Perhaps we should enter the Inbox drawers view when viewing a regular email thread (not Newsletter). That would make it more intuitive when taking an action on that particular email, like moving it to Get back to, etc.

### Phase 5.7

HTML mockup on improving the contrast and tint of the link color in email bodies.

HTML mockup of the unread email corner also in the bottom left. Variations with email lists having it too vs. only thread view having it.

### Phase 5.8

New senders and Spam. If an email is classified as Spam, it takes precendence over the new sender status. Within the Spam drawer and when viewing the Spam email, it should show a reddish spam dialog, instead of the new sender one. "q" should be be "Not spam", which moves the mail out of the Spam folder, and into Sort through, unless it was previously already in another drawer, like Archive. It's new sender status is retained (if it had it).

### Phase 5.9

Approved Contacts should have Me as the first letter/section and my profile card under it. When clicked it doesn't show any emails, just the profile card, with Signatures as well. Editing my profile is similar to other contacts, with secondary email addresses, with the addition of signatures, which move from global settings page in there.

Preview, no matter the data source, should use `references/mail/avatar.jpg` (outside Git) as my profile picture.

All contacts: Show Language that is set for a contact and include it on the edit screen.

New contact button moves to top right corner of the Approved Contacts page.

## Phase 6

- [Stalwart](https://stalw.art/) for local JMAP server to develop against.
- JMAP integration.
- e2e tests and the VM should ideally connect to the JMAP server running on the host, so that it doesn't have to be provisioned within the VM.

## Phase 7

Install script that installs the latest build into MacOS's Applications.

Log into a file (standard MacOS location) actions, like server sync, user actions, like moving emails around and anything else useful for monitoring and debugging the application under real use. Should be colored and viewable by `script/watch-log` (automatically follows). Include reasonable logrotate (whatever is macos or rust idiomatic) so the file doesn't grow too large over time.

## Phase 7.1

Remove the "Show original" button from emails. The keyboard shortcut should still work.

HTML mockups on rendering a forwarded message as another message in the thread, connected to the message it came from, with it's own style. Variations on it being connected to the message it came with, memo style.

Implement macos dock icon badge with the count of unread messages in Sort through. New senders are not counted.

## Phase 7.2

Make my Logitech MX Master side buttons work for back and forth for navigating the app, just like they do in Google Chrome.

## Phase 7.3

Change cmd+1/2/3 to shift+1/2/3 to navigate between top menu items.

In email threads, the popup contact card should only show the email address of the contact where the email came from, not all the other emails. This should apply everywhere where the entity the contact is displayed next to comes from a specific email address of that contact.

The app should remember it's window size and position.

## Phase 7.4

Remove "primary" from contacts email addresses. We should just be able to reorder them when editing a contact. They display in that order in the contacts popup in the To:, Cc:, Bcc: fields when search for a contact.

The contacts popup when writing an email: Every row should be the same, i.e. picture, name, email address, including all the rows for the same contact. Increase the font size of this popup.

## Phase 7.5

Remove any optionals from `doc/remote-sync.md`, confirming all the decision with the operator and implement it. Integrate changes from Phase 7.4 in the doc.

## Phase 7.6

Hover on "you" in the memo section should show my contact card.

shift+v should deselect the currently selected email.

## Phase 7.7

Attachments, as [doc/attachments.md](doc/attachments.md) designs them: what a message lists (a photo in its text that names its file, an image that fails to load, the same whether its images load or not) and a double-click on a drawn photo; a reply's quote without references to parts it doesn't have; forwards that carry the original's files and inline images; and attaching files while writing, with the box, uploads and the message's structure on the server. Start with the mockup of the box while writing, and go through the doc's open questions with me first.

## Phase 7.8

Import email from HEY archive. It should properly create the Wavelope entities, put the mail from Paper Trail to Archive, Blocked contacts and contacts that go to News. It should be idempotent, i.e. I can import an older archive, then a newer one on top and only the new stuff gets inserted and updated.

First analyze the content in `references/mail`, create the import script and launch a preview with all the email imported in that preview, ensuring the preview doesn't connect to the real servers like the installed app does.

Also compare this solution for migrating from HEY to Fastmail vs importing the HEY archive at Fastmail itself. Would it categorize the stuff as we need it to? In which case the import script here isn't necessary.

## Phase 7.9

Settings page: Integer field, that is populated with a value, to ignore square images equal or smaller than X pixels, with some grace so it doesn't have to be an exact square. Useful to disable displaying such images, together with their parent links and other elements that just include that image, because some emails are polluted with things like social icons. Right click on an image in email should have another option: "Ignore images this size and smaller".

Contact merging: use the currently selected contact (golden dot) for the preferred name, profile picture and email destination (and other fields like that).

## Phase 7.10  

Inbox > Spam: Permanently delete all spam button. Doing it should prevent an edge case scenario where I press the button and a few seconds before or after a new message arrives into Spam, which I might have not noticed, and wanted to review before permanently deleting. So probably it should delete only records that exist in the DB for at least 30 seconds or so.

## Phase 7.11

Redesign and align all confirmation popups. HTML mockup with variations, that display all confirmation modals we use.

Let's include a variation, where the confirmation is almost like a text bubble next to or on top of the item it concerns in the UI.

With that, let's also come up with unified style for all the buttons. I want more of a pill design, and let's review the colors for each style. HTML mockup first.

Redesign the "Marking as read" count down. It should not make the email paper have extra margin due to it. HTML mockup for it being centered, in a pill, that fills up and in center bottom, vertically centered and floating over the paper edge.

## Phase 8

**Make the core a crate of its own:** the store, sync, parsing, rich text, spelling and addresses. It's needed for any iPhone app, it changes nothing on the Mac, and it commits to neither framework (GPUI/Rune?). Adjust agent instructions to build in this way going forward. The frontend is decoupled, so that functionality can be shared in the future between iOS app, or possibly a refactoring to [Rune](https://github.com/anomalyco/rune).

## Phase 8.1

Merging contacts should give the user a choice what name and picture to use, if merged contacts have different ones and any other conflicting fields.

## Phase 8.2

Sticky thread title/subject. As content is scrolled past it, it decreases in font size and sticks to the top. When confirmation dialogs, like "delete this thread?" are open, they point to the thread subject. Start with a HTML mockup.

## Phase 8.3

Review automatic fetching of contact profile pictures, for approved contacts. Gravatar and the DNS standard for this. We want some reasonable periodic check for updated profile pictures.

For later consideration: planned, not built. The plan is in [doc/contact-logos.md](doc/contact-logos.md), with company logos from DNS (BIMI) only, no Gravatar.

## Misc ideas

### Attachment security

Scan attachments before they're opened or saved, and refuse to open what could run code, as [doc/attachment-security.md](doc/attachment-security.md) recommends.

### CLI (for agents) and URI scheme

Out of the box CLI support, with a skill so that agents can use the mail fully, like for example telling my agent "find me an email that mentions Vitamin C". Or "find these contacts, merge them and find a profile picture and set it".

With that it would be useful to have a wavelope:// link scheme supported on the mac, so that the agent can give me links the app can open, like to an email or draft. A link icon can be in the top right corner of the app, upon clicking it, the wavelope:// link for the current screen is copied to the clipboard.

When running in preview mode, or with different database, the link should carry that information, maybe as URL parameters, so agents can clearly identify exactly what it refers to.

Clicking on such link in macos and from the terminal should open the app on that page.

The first iteration of the CLI should now allow emailing sending, only writing drafts.

The agent should be able to get to all email raw details (headers, etc.) to be able to debug/analyze a spam email, etc.

### Local AIs

Write to or forward messages to AI agents, configured in contacts. Only available to be done locally on the same machine as the AI. Stuff like, "improve this email for me", draft a response to this "...".

## Peak

Howering over top menu items brings up a few latest messages in some sort of a fan out list. Useful for quickly checking on News or jumping to recent email.

## IMAP and STMP integration and multi account support

Use case: I want to connect my Gmail account. The advantage to just getting it forwarded to my main account I already use with Wavelope is that I'll also see the spam folder. Plus this greatly expands the usefulness of this app to other people. Initially go with plain server/username/password authentication via https://myaccount.google.com/apppasswords

Initially we can just receive all email into a single inbox.

We should also allow to select the sender when writing or replying to emails.

Planned, not built: [doc/imap.md](doc/imap.md).

## Non-editable and styled forwards

When forwarding a message in the editor it should not be editable, rather rendered in the same way as when receiving a forwarded message. Start with HTML mockup first.

## RSS integration into the News (and possibly rename News into Feed)

TODO

## Top menu badges/dots

In a new branch, implement top menu dot notifications: Yellow (sort through based color) dot on next to Inbox (right side) if there is any unread email in Sort through. Red dot if there is any in Get back to. There can be multiple dots next to a top menu item. News item - this behaves differently. A blue dot if there is any new email I haven't read from the last time I opened that section for at least 3 seconds. Change the "Latest news" underline to blue.

---
name: wavelope-ui
description: Implement or review Wavelope's gpui views, keyboard and mouse handling, navigation, composition, typography and animations.
---

# Change Wavelope's UI

Use `doc/guide.md` under Keyboard and `doc/development.md` under Code to locate the behavior. For gpui details read the Zed revision in Cargo.lock under `~/.cargo/git/checkouts/zed-*/<rev>/crates/{gpui,gpui_macos}`. Use the wavelope-ui-tests skill for verification. Views are in `src/`. What they show and do is decided in `core/` (AGENTS.md, Keep the core apart from the screens): reach the database with `cx.store()` (`StoreContext`), and give a type of the core's a wrapper of ours to make it a global, as `src/spelling.rs` does.

## Input and focus

- Wire mail actions once in `keys::on_mail_actions` for both windows. Keep the plain and ⌘ contexts in `src/keys.rs`. Negation checks the entire context stack. Protect typing, compose and modal questions. Keep mail actions out of menus to avoid intercepting letters. While a question is open, check Edit → Undo too. Unhandled keys can reach the menu bar.
- Bindings need focus. Restore page focus when the focused view disappears. At equal depth the later binding wins, so register compose after text fields. Use `cx.propagate()` for fallbacks such as Escape after the spelling menu or ⌘C with no selection. Read-only fields use `SelectableText` so mail keys still work.
- Check `Root::number_row` before binding digits. It handles physical positions across layouts, including list counts and the menu on a leading zero. Keep tab shortcuts in `Tab::ALL` order. macOS's text system can swallow keys with no character and neither ⌘ nor ⌃. See `keys::let_shift_option_tab_through` and test such bindings in the VM.
- Mouse-down bubbles. A text field takes focus and stops propagation. Use `prevent_default` on toolbar controls to preserve focus. For drags beyond an element, register window mouse events during paint. For window-wide keys use `cx.observe_keystrokes`.
- Use `HoverListenerMode::InputModalityIndependent` for hover that must survive a key. Dismiss per-window hover cards on page changes even without a mouse exit. Defer opening or editing contacts in the main window to avoid a nested update. Invalidate saved pictures via `avatars::forget`.

## Lists, reading and writing

- Keep selection, marks and undo landings tied to the thread as its representative message changes. Lists normally show the oldest unread or newest read message. Search uses the best match and Drafts shows individual drafts. A row's read toggle acts on the thread.
- Each message must be a direct child of the scrolling column for item scrolling. Keys act on the current message. Buttons in the sender band make their message current first. Start the read timer only when the current sheet's countdown clears the drawers (`EmailView::end_shown`). Automatic `Mail::mark_seen` stays out of undo.
- Save nonempty drafts on every exit, including release. Keep both recipient pills and text being typed. Store and send `Address::header`, including in quotes. Closing a standalone draft kept under Writings selects it in Drafts. Sending returns to the previous page. Inline replies stay in the thread and preserve space until the glide to them.
- The thread's subject is the column's at rest and the window's on its way up and in the toolbar (`email_view/subject.rs`, `Rising`), as the page is cut off at the toolbar. Where it is goes by the scrolling alone. The toolbar is built before the column scrolls in a frame, so what goes by the subject there passes `toolbar_risen` for another frame when that's changed.
- Use `Tab::drawer_row` for mailboxes and contact groups. Reserve `ui::DRAWERS_HEIGHT` under the last row or sheet where drawers overlay it. News has three, as the inbox does; Writings', News's and Contacts' show the keys that open them (`drawers::keys`). When sorting moves a message away, follow `Root::go_on` and restore the page on undo only if the user hasn't moved on. A separate message window closes instead.

## Drawing and motion

- Open windows through `crate::place_window`. Guard external effects (network, pasteboard, browser, file panels, input sources) with `crate::off_screen()`. Use `crate::now(cx)` for onscreen time so off-screen tests control it.
- Reuse `fold::Folds` across views and `fold::sheet` for the cut corner and shadow. Respect Reduce Motion. Use `Done::to` for flights and hide `flight::Landing` until undo lands. Rows going together gather into one envelope and split from it on undo (`Flight::others`, `MailList::land_with`), so keep both directions on the same moves. Decide whether to raise a missing drawer on the first flight frame only. Cancel the visit when the tab or drawer set changes. Wait for `Visit::up_at` before flying back out.
- A contact's move flies `Cargo::Picture` to `Drawer::Contacts`. Its card folds onto the picture with `flight::card` and `render_fold`: on the index through `ContactList::send_off` and `land`, and on their page through `MailList::fold_card`. Keep the picture's lift where the card draws it. Several contacts' pictures gather and split as envelopes do (`flight::Other`).
- Interface links (text that acts, such as "Save all to Downloads" or "Wrote in") have no hover effect: nothing underlined, recolored or filled under the mouse, only the pointing hand. Add one only when the operator asks for it.
- Define colors in `theme.rs` with `color::oklch`. The window interprets raw RGB as Display P3. Use `theme::SANS`, also for addresses (`Name <email>`), `theme::MONO` only for code, and `email_view::BODY_SIZE` and `BODY_LINE_HEIGHT` for message bodies, including compose. Use `theme::ui_px` for interface text and line heights, `theme::scale_window` for rems and plain `px` for gaps and padding.

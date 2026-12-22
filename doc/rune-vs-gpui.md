# Rune or gpui for Waterway

Should all of Waterway move from gpui to [Rune](https://github.com/anomalyco/rune), with an iPhone app coming? To find out, the message editor and the message animations were built again in Rune: [rune-poc/](../rune-poc/README.md). [rune.md](rune.md) has what the iPhone proof of concept showed before it. Rune is at `24916ef` here, gpui at the revision `Cargo.lock` has (`9fa23a0`), on 22 December 2026.

## The answer

**Don't move the Mac app. Share its core instead, and keep Rune for the iPhone app's screens.**

- Rune is good enough. The editor and the motion came out close to the Mac app's, in much less code, and typing in it is no slower. Nothing found rules it out technically.
- A move buys the Mac app little. Its editor, folds and flights are written, tested and fast enough. About 56,000 of the 80,000 lines outside the tests' own files are in files that use gpui, and so are the off-screen scenarios.
- The iPhone isn't a reason to move it. An iPhone app needs its own screens whichever framework draws them. What it can share is the store, the sync, the parsing and the rich text, and most of that doesn't use gpui.
- gpui has an iOS backend as well. That was new to these notes, and it takes away "only Rune can do both".
- Rune is two months old, with no release. The two commits this repository pins, three days apart, have 1,009 commits between them.

## What was built

The editor: recipients as pills with suggestions, Cc and Bcc, rich text with its keys and toolbar, lists and quotes as they're typed, the link popup, English and Slovak spellchecking, `⌘S` through the misspellings, diacritics as you type, the reply's hidden quote, files, drafts, discarding with undo, and sending. The motion: unread corners that fold and unfold, a message filed or sent that becomes an envelope and flies into its drawer, the list closing up behind it, undo flying it back, the next message sliding up, and Reduce Motion.

Left out, so not proven:

- the keyboard's layout following the message's language
- a pill's × and picture, and the card over it
- inline pictures in the text, forwards, and uploads with their progress
- file rows by keyboard
- the store and the sync: mail and drafts are in memory
- running the editor on an iPhone. Its library builds for the simulator, and that's all that was tried

## Side by side

| | gpui, as Waterway has it | Rune, the proof of concept |
|---|---|---|
| Editor, lines without tests | 10,910 | 2,877 |
| of which the text field itself | 5,917 | none: `TextEdit` is Rune's |
| Folds and flights, lines without tests | 1,961 | 489 |
| A key and its frame, 3 lines of text (median) | 0.51 ms | 0.14 ms |
| the same, 100 lines | 1.19 ms | 0.56 ms |
| the same, 300 lines | 1.96 ms | 1.36 ms |
| Release binary, stripped | 29.5 MB, the whole app | 46.6 MB, the editor and a list |
| Crates it depends on | 318, the whole app | 55, most of them Rune's own |

How to read it:

- **Lines.** The Mac editor does more: the list above, saving to the store, and errors from it. The gap would narrow in a full port. The text field is the part that wouldn't come back.
- **Times.** Release builds on this Mac, 205 keys, spellchecking on, CPU only: handling the key and building the frame, without the GPU's part. gpui drew Waterway's whole window and Rune a page alone, so part of the difference is that. A frame at 120 Hz has 8.3 ms: nobody would feel either.
- The Rune figures come from `cargo test --release --lib measure -- --ignored --nocapture` in `rune-poc/`. gpui's came from the same measurement in a temporary off-screen scenario, not kept.

## Where Rune is better

- **Text editing is built in:** rich text, lists, undo, selection, pills, composed characters and the clipboard with its HTML. In gpui all of it is ours to write and keep up.
- **State is plain.** The view is a function of one struct and a handler changes the struct. There are no entities, subscriptions or focus handles to keep in step.
- **Motion takes less.** A shape's shadow follows its outline, so a folded corner is a shape with a shadow. gpui only blurs boxes, so `fold/paper.rs` draws the shadow around the corner itself.
- **Tests are quicker to write and run.** `App::headless_runtime` gives the whole app to a normal `cargo test`: all 52 tests take 2 seconds, and they need no window. Debug builds also take pictures and play scripts of keys (`--snap`, `--script`, `--strip`).
- **Hunspell is included,** and agrees with ours on all 73,532 words compared, English and Slovak, leaving out eight that end in a full stop, which the app never asks about. Its suggestions are usually as good and faster.

## Where gpui is better, or Rune falls short

- **Rich text is flatter in Rune.** A block is one of a paragraph, a heading, a list item or a quote. So there are no quotes in quotes, no lists in quotes, no tables and no alignment, and lists go three levels under the first rather than our four. Mail has all of these. The reply's quote would lose them, or need our own editor again. A table is damaged, not only flattened: its cells run together, so `Item`, `Price`, `Chair`, `40` come back as `ItemPriceChair40` (tried at `cdd4e5f`).
- **Spellchecking had to be ours.** Rune's own uses macOS's checker and can't be told a field's language. Ours goes over its engine, as in the Mac app.
- **A few suggestions rank lower.** `stretnute` has the word meant 8th, where `spellbook` has it 3rd.
- **No place for a range of text.** Only the focused field says where its selection is drawn, so the link popup remembers where its words were. A function for it is proposed, with a patch, in [#9625](https://github.com/anomalyco/rune/issues/9625), where we said what we need.
- **Shortcuts on the number row** go by the character typed, not the key. `⌘⇧8` on a Slovak layout isn't sure to arrive. The Mac app handles this in `keys.rs`.
- **It moves fast and much of what's needed is hidden from its docs** (`#[doc(hidden)]`), so names are found by reading its source. In a release build `--snap` is silently ignored and the app opens a window.

## The iPhone

Rune is ahead there. The proof of concept in `ios/` has run on a phone, with swipes, haptics and the back gesture.

gpui's own backend, `gpui_ios`, is 3,500 lines in Zed's repository: touch, UIKit text input, the safe area, a back gesture. Its example was built at our locked revision and ran in the simulator. File pickers aren't written yet. How it scrolls, selects text by touch and feels on a phone wasn't tried.

What the framework doesn't decide: background sync, notifications and signing are native work with either.

## What Rune's makers say

Rune takes no pull requests, only issues. A full document editor, with nested quotes and tables, was asked for in [#7435](https://github.com/anomalyco/rune/issues/7435) and turned down on 15 December 2026: `TextEdit` is meant to stay flat, and a richer editor belongs in a crate of its own on top of Rune. They do welcome small requests for what an app can't add from outside.

Ours is [#11725](https://github.com/anomalyco/rune/issues/11725), opened on 22 December 2026, in three parts that don't depend on each other: a table's cells kept apart as it's read, a quote depth for each line, and simple table rows. If the last two are turned down as well, moving the Mac app means writing our own editor on Rune, and most of what `TextEdit` saves is gone.

## What to do next

1. **Make the core a crate of its own:** the store, sync, parsing, rich text, spelling and addresses. It's needed for any iPhone app, it changes nothing on the Mac, and it commits to neither framework. Three of the project's files compiled in the proof of concept unchanged: `address.rs`, `languages.rs` and the iPhone's `theme.rs`.
2. **Write mail on the phone in Rune.** Put this editor in `ios/` and try it on a real iPhone: the keyboard, autocorrect, dictation, selecting by touch, VoiceOver. It's still the biggest unknown.
3. **If that disappoints, try the same screen in `gpui_ios`** before choosing. The Mac's own text field might come along.

Look at moving the Mac app again when all of these hold: Rune has releases, two or three updates of the pinned commit have gone by without trouble, its rich text can hold a real reply's quote (#11725, or an editor crate someone else keeps up), and the iPhone app has made keeping two sets of screens a cost that's felt.

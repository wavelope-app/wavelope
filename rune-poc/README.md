# Wavelope's editor and animations in Rune, a proof of concept

The Mac app's message editor and message animations built in [Rune](https://github.com/anomalyco/rune), to compare with gpui: [doc/rune-vs-gpui.md](../doc/rune-vs-gpui.md) has the result. The mail is a sample, in memory. Nothing is sent, synced or saved to disk, and quitting forgets it all.

## Running

```sh
cd rune-poc
cargo run                                          # from the list
cargo run -- --scene written                       # or list, message, compose, reply, folding
cargo run -- --scene written --snap /tmp/page.png  # a picture, with no window (--theme dark or light)
```

It's a workspace of its own: the Mac app's builds and checks don't include it. It compiles three files from outside its folder (`core/src/address.rs`, `core/src/languages.rs` and `ios/src/theme.rs`), so a change to them can stop it building, and never the other way round. It can be left to break, or deleted, without touching the app. The first build takes a couple of minutes. Pictures and scripts work in debug builds only.

## What to try

- **Folding.** `m` marks the message at the keys (`j` and `k` move) read or unread, and its corners unfold or fold. Pressed again halfway, they turn back. An open message is marked as read after a moment.
- **Flying.** `a`, `s`, `d` and `x` file the message at the keys, in the list or open: it becomes an envelope and flies into its drawer. `⌘Z` flies it back.
- **Writing.** `w` starts a message or goes on with the draft, and `r` replies. Escape closes it and keeps the draft.
  - Type `jana` in To and press Return. The message turns Slovak, as her address is.
  - Type `napriklad ` in the text: the diacritics go on, and `⌘Z` takes them off.
  - Type a misspelled word and press `⌘S`, then a number. A right-click opens the same menu.
  - `- `, `1. ` and `> ` start lists and quotes. `⌘K` makes a link.
  - Drop a file on the page. Then `⌘Return` sends, and the page flies to Sent.
- **Reduce Motion** in macOS's settings turns the folding and the flying off.

The other shortcuts are the Mac app's ([Writing](../doc/guide.md#writing-1)).

## Code

| File | |
|---|---|
| `lib.rs` | the app's state, its keys, the scenes |
| `pages.rs` | the list, a message, the drawers, the envelope over them |
| `compose.rs` | writing: what each key and change does, drafts, sending |
| `compose/view.rs`, `compose/band.rs` | the page written on, and the band under it |
| `recipients.rs`, `links.rs` | pills and suggestions; URLs typed |
| `spelling.rs`, `walk.rs` | spellchecking and diacritics over Rune's Hunspell; `⌘S` through the misspellings |
| `fold.rs`, `flight.rs` | the corners' geometry, the envelope's way |
| `look.rs`, `icons.rs`, `mail.rs` | sizes and buttons, icons, the sample mail |
| `tests.rs`, `tests/` | the app driven by keys and clicks |

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo test --release --lib measure -- --ignored --nocapture  # how long a key and a frame take
```

The tests drive the whole app through Rune's headless runtime, frame by frame on a clock of their own.

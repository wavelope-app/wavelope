<div align="center">

<img src="assets/app-icon/Wavelope-1024.png" width="128" height="128" alt="Wavelope app icon: an envelope riding a wave">

# Wavelope

[![CI](https://github.com/wavelope-app/wavelope/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/wavelope-app/wavelope/actions/workflows/ci.yml?query=branch%3Amain)

</div>

Wavelope is a mail app for the Mac, at home on the keyboard. One key archives a thread, puts it aside to get back to, or sends a newsletter's mail to a tab of its own. Mail from someone new is marked until you approve or block them, and nothing remote loads from it before that. The text of all your mail is on your Mac, so it opens at once, online or not.

![Wavelope's inbox with sample mail: a list of threads on paper sheets, unread ones with a folded blue corner, and drawers for the archive, Sort through and Get back to along the bottom](doc/sort-through.png)

It's native, written in Rust with [gpui](https://www.gpui.rs), and syncs over JMAP, with [Fastmail](https://www.fastmail.com) or another server that speaks it. It needs macOS 12 or newer.

## Before you use it

Wavelope is made by one person for their own mail, and it's young. It has been used with Fastmail, and tested with [Stalwart](https://stalw.art). It works on the mail on your server: what you archive, move or delete here is archived, moved or deleted there, what has been in the Trash or Spam for 30 days is deleted for good, and approved senders become cards in your address book. Have a backup of mail you can't lose. It spellchecks English and Slovak only.

## Install

There is no download: build it from source, with [Rust](https://rustup.rs) and Xcode's command line tools.

```sh
script/install
```

This puts `Wavelope.app` in `/Applications`; `script/install --to DIR` puts it elsewhere, and `script/bundle` only builds `target/release/bundle.noindex/Wavelope.app`.

Then open Settings (`⌘,`) and, under Account, enter the server, your username and an API token. Fastmail makes tokens under **Settings → Privacy & Security**. Give it access to email, sending and contacts. Wavelope keeps it in your Keychain, never in a file.

`script/install` signs with the first code-signing certificate in your Keychain, so that Always Allow for the token carries over to the next build. Without a certificate the signature is ad hoc, and macOS asks again after each build. Don't share a build signed with your certificate, which can hold your name or email address; `script/bundle` always signs ad hoc.

To look around first, with sample mail and no account:

```sh
cargo run -- --db /tmp/mail.db
```

## Use

[The guide](doc/guide.md) has everything Wavelope does, and [every key](doc/guide.md#keyboard). `⌘/` shows the keys in the app.

### Sorting

New mail lands in **Sort through** and stays there, read or not, until you put it somewhere. A key acts on the whole thread, and `⇧` with the same key opens that drawer.

| Key | |
|---|---|
| `j` / `k`, Return, Escape | The next, previous row; open it; go back |
| `a` | Archive |
| `d` | Get back to |
| `s` | Sort through, from anywhere else |
| `x` | Spam |
| `⌫` | To the Trash |
| `⌘Z` / `⇧⌘Z` | Undo, redo |
| `v` | Mark rows, for a key to act on them all |

### Senders

There's no screener. A new sender's name is purple, with a question mark, until you approve them with `q` or block them with `e`. `⇧N` sends a sender's mail to **News** from now on. Remote images load only in mail from senders you approved.

### Reading

A thread is one page, every message in full, in the app's own font and colors. `⇧O` opens a message as it was designed, without JavaScript. A message is marked read 3 seconds after you've seen its end.

### Writing

`w` starts a message, `r` replies to everyone and `f` forwards. Text is rich, with no markers to type. The language of a message follows who it's to, and with it the spellchecker, the keyboard and your signature. Drafts are saved as you write, and what you send offline goes once you're back online.

### Searching

`/` searches all mail and ignores diacritics: `apple (invoice OR "payment received")`. `⌘F` finds in the open thread.

### Going back

Every change to Wavelope's database is kept for 30 days, so it can be [put back as it was](doc/guide.md#going-back-to-an-earlier-state) at any moment since.

## Log

Wavelope logs what it does, and why, to `~/Library/Logs/Wavelope/Wavelope.log`. The log has addresses and attachment names, but never a message's text or subject, a search, a token or a link. Follow it live, in color, or look only for trouble:

```sh
script/watch-log
script/watch-log --problems
```

## Development

```sh
script/preview    # build the app and open it on a scratch database with sample mail
cargo test        # unit tests
script/ui-test    # the UI, off screen
script/vm/e2e     # end-to-end tests, in a macOS virtual machine
```

The store, sync and parsing are a crate of their own in `core/`, with no UI framework; `src/` is the Mac app. [doc/development.md](doc/development.md) has the source tree, how mail is stored and what each test covers. `ios/` and `rune-poc/` are proofs of concept.

## License

[MIT](LICENSE). The bundled [fonts](assets/fonts/OFL.txt), [icons](assets/icons/LICENSE.md) and dictionaries ([English](dictionaries/LICENSE_en_US.txt), [Slovak](dictionaries/README_sk_SK.txt)) have licenses of their own, and the Slovak word frequencies are from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) (CC BY-SA 4.0).

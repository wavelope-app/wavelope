# Waterway for iPhone, a proof of concept

The screens of `references/ios-poc.html` built in [Rune](https://github.com/anomalyco/rune), a Rust framework that draws everything itself (Metal, its own layout, text and springs). It's the Mac app's page made narrow: a drawer's list, a thread's page and the three drawers along the bottom, in Linen or Warm graphite as the phone is light or dark. The mail is the mockup's sample, in SQLite on the phone. Nothing syncs.

[doc/rune.md](../doc/rune.md) has what building it showed about Rune: what worked, where it pushed back, and what to test before going further with it.

## What to try

- **Sort through, Archive, Get back to.** A tap on a drawer along the bottom opens its list; Sort through and Get back to count their threads, a green check when empty. Each list's name has its line drawn in under it as it opens.
- **A row dragged sideways** goes toward a drawer: left to the leftmost of the other two, right to the rightmost (in Sort through, left is Archive, right is Get back to). Past 38% of the row it's armed (a tick, the drawer lifting); let go, it shrinks into an envelope that flies into the drawer, which swallows it and counts it. Short of that, it springs back. Undo, for 5 seconds over the drawers, puts it back.
- **A tap on a row** opens its thread, sliding in from the right, at its oldest unread message. The back button, or a drag from the screen's left edge, goes back.
- **Reading.** An unread message's corners are folded. Once its end has been on the screen for 3 seconds ("Marking as read", a ring filling), it's read and the corners unfold. A tap on a drawer files the thread there, and the next thread of the list rises into its place (the drawer it's in goes back to the list).
- **A new sender** (Emma from TalentHub, Lukas Berger) has a purple band: Approve folds it away; Block files their mail in Blocked and goes on.
- **The quote** at the end of a reply is folded behind the round button.
- **Putting the mail back:** a long press on a list's name brings the sample mail back as it came.

Reduce Motion turns the motion off: pages change in place and a filed thread doesn't fly.

## On the Simulator

```sh
ios/script/sim               # builds, installs and opens it on the booted simulator (or the newest iPhone Pro)
ios/script/sim "iPhone 17"   # on that one
```

The simulator shows in Xcode's Device Hub (Simulator.app before Xcode 27). Quitting the Device Hub shuts its simulators down; `script/sim` boots one again.

It needs Xcode (the scripts use `/Applications/Xcode.app` when `xcode-select` points at the Command Line Tools) and Rust: `rust-toolchain.toml` pins the toolchain and its two iOS targets, which rustup installs on the first build.

## On an iPhone

Once:

1. Open Xcode › Settings › Accounts, + › Apple Account, and sign in. A free account will do: its apps open for 7 days, then they need installing again (a paid developer account's, for a year). Then select its team, click Manage Certificates…, + and Apple Development: Xcode 27 keeps the team's ID nowhere else `script/device` can read it. If the certificate isn't valid on this Mac (`security find-identity -v -p codesigning` lists none), Apple's intermediate for it, WWDR G3, is missing; `script/device` says how to add it.
2. Connect the iPhone with a cable, unlock it and tap Trust.
3. Turn on Developer Mode on the iPhone: Settings › Privacy & Security › Developer Mode, then restart it and confirm. (The switch shows up once the iPhone has been connected to a Mac with Xcode; if it isn't there, open Xcode › Window › Devices and Simulators with the iPhone connected.)

Then:

```sh
ios/script/device                    # the iPhone connected, signed with the team Xcode knows
ios/script/device --team ABCDE12345  # with that team, if Xcode knows more than one
```

It finds the team, writes it and a bundle identifier of its own to `xcode/Local.xcconfig` (not in Git), builds for the iPhone with automatic signing (registering the iPhone with the team), installs it and opens it. The first time, with a free account, iOS won't open an app from an unknown developer: on the iPhone open Settings › General › VPN & Device Management, tap your Apple Account under Developer App, and Trust it. Then open Waterway from the Home Screen. After the first time, the iPhone can be on the same Wi-Fi instead of the cable.

Or with Xcode itself: open `xcode/Waterway.xcodeproj`, pick your team under the Waterway target's Signing & Capabilities (and a bundle identifier of your own, as they're unique across all teams), pick the iPhone in the toolbar and Run.

## How it's built

`xcode/Waterway.xcodeproj` is an app target with no sources of its own: its Build Rust phase (`script/xcode-rust`) builds the `waterway-ios` binary with Cargo for the simulator or the iPhone and puts it in the bundle, then the asset catalog (the app icon) is added and Xcode signs it. Rune's iOS host starts it (`UIApplicationMain`, the scene delegate named in `xcode/Info.plist`). The crate has its own workspace, apart from the Mac app's.

| File | |
|---|---|
| `src/lib.rs` | the state (the page, the one going, a row dragged, the envelope, Undo, read-when-read), what each action does, the frame's `poll` (timers, the envelope's flight, the 3 seconds), the root view (pages, drawers, Undo, the envelope), fonts, the database's place, headless scenes, touch tests |
| `src/list.rs` | a drawer's list: its name and line, the rows and their sheet, a row dragged sideways, the empty drawer |
| `src/thread.rs` | a thread's page: the subject, a new sender's band, writers and sheets, the memo, the text and its links, the quote's button, attachments, "Marking as read", the back button and the edge |
| `src/chrome.rs` | the drawers along the bottom, Undo, the envelope flying |
| `src/mail.rs` | the SQLite database (a subset of the Mac's tables), the sample mail, moving, reading, approving, blocking |
| `src/body.rs`, `src/when.rs` | a message's text cut into paragraphs, lists, its signature and its quote; times and sizes |
| `src/art.rs`, `src/theme.rs` | Lucide's icons, faces, the folded corner, the line under a name, the empty drawers' drawings, the envelope's flap; the colours and shadows |

The database is `Library/Application Support/waterway-poc.sqlite` in the app's own folder on the phone. On the Mac, `cargo run` opens the app in a window on a scratch file in the temporary folder (`-- --db PATH` for another), and headless runs start from the sample each time.

## Checks

```sh
cd ios
cargo test                                                     # the mail, the text, and touch on the screens
cargo run -- --scene list --snap /tmp/list.png --size 402x874  # a screen, headless (--list-scenes, --theme dark)
cargo run -- --script flow.json --snap /tmp/at.png --at 2      # after input ({"t", "type": "tap"|"drag", "x", "y" or "key"})
```

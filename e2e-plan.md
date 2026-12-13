# The e2e tests: input that gets there, and a suite that's quick

This is the original plan for the end-to-end tests. Its references to WORK.md and AGENTS.md
describe those files at the time. See [Tests](README.md#tests) and the
[UI testing skill](.claude/skills/waterway-ui-tests/SKILL.md) for the current workflow.

## Today

- `script/e2e/run` is one long scenario: 44 steps, 548 checks, about 290 keys and clicks, 160
  `sleep`s (84 s in all). Each step starts from where the one before left the app.
- Each key starts a process (`uihelper key`, Swift), which posts at the HID tap (`.cghidEventTap`)
  at a hand's pace. The key is held for 10 ms, a modifier goes down 20 ms before its key, and the
  helper waits 50–250 ms after, then 60 ms before it exits: events a process posts just before it
  exits get lost. Each click is a `cliclick` process.
- The app logs a key only after gpui has dispatched it (`keys::log_keystrokes`: `key j:
  mail_list::SelectNext`). It logs nothing for a click.
- A lost key or click fails every check after it, each one waiting out its 3 s. A clean run takes
  about 5–6 minutes, and a cascade 11–13. On 2026-12-11, one lost `s` failed 218 of 553 checks,
  and in the same run a date click was lost too. `key_sure` presses one Return again if the app
  hasn't logged it within 2 s. It's the only retry.
- Where the input is lost isn't known. In Self, an `NSEvent` local monitor never saw a lost Escape,
  so it was lost before the app. Losses come back at the same steps (WORK.md: the Return before the
  contract's thread, Tab between drawers, the `e` in Sort through, the Escape after a search). That
  isn't chance: often a page has just changed or something is animating. During a run the VM (8
  cores) sits at a load of about 5, with ffmpeg recording the screen at 30 fps.

## Goals

- A lost input is noticed at once and sent again, and arrives exactly once: no more cascades
  from the VM.
- A failure costs its scenario, not the rest of the run.
- The everyday run takes about 2 minutes. The full one runs before a phase is merged.
- Most of the checks run without the VM.

## 1. Find out where input is lost

This comes first, because it decides how much of the rest is needed. It's a short spike: a branch
that's measured, not merged.

- Tag every posted event with a sequence number in its `eventSourceUserData` field
  (`CGEventField.eventSourceUserData`, an `Int64`). Tools like Karabiner tag their own events
  this way to recognize them later.
- Log the tag at each layer:
  1. The driver: a listen-only `CGEventTap` at the session tap (`.cgSessionEventTap`), for events
     that got through the HID system.
  2. The app: an `NSEvent` local monitor (`addLocalMonitorForEventsMatchingMask:handler:`, under
     `WATERWAY_DEBUG`) for key down and up, flags changed, and mouse down and up. It logs
     `input 1234 key-down 36` as the app takes the event off its queue, before gpui and macOS's
     text system see it. `keys.rs` already uses `NSEvent` through `objc2-app-kit`.
  3. gpui's keystroke observer, as now, matched to the monitor's lines by order.
- Run the suite 3–5 times, once without the recording and once at a higher load, and count the
  losses at each layer. That tells where they happen:
  - Before the session: the HID system or the window server.
  - Between the session and the app: the window server sending the event to whatever window has
    focus, with focus changing.
  - In the app: the keys lost most (Return, Tab, Escape) are the ones gpui passes to macOS's text
    system first (`interpretKeyEvents`), and it dispatches them only if that returns a command.
- Check two assumptions as well:
  - The tag survives into the app (`NSEvent.cgEvent`).
  - Events posted one after the other arrive in that order (section 2's fence relies on it).

## 2. Every input acknowledged, or sent again

This is the core of the plan: the app logs each input as early as it can, and the driver sends
again what doesn't arrive, once.

- **One driver for the whole run.** `uihelper serve` is a long-lived process. The script writes
  commands to a FIFO (`key 36 cmd`, `click 120 300`, `type Dobrý deň`) and reads one line back
  for each. With no process per key, there's no start-up time and no events lost as a process
  exits. Clicks move into it too, and `cliclick` goes.
- **Acknowledgment.** The app's monitor (1.2) logs `input N …` as it receives the event, and the
  driver follows the log in its own process, every few ms (not a 100 ms `grep`). If that's too
  slow, the app writes the line to a socket instead.
- **Heartbeat.** With `WATERWAY_DEBUG`, a timer on the app's main thread writes `tick N` every
  50 ms. These go to a file of their own, to keep `app.log` readable: 20 lines a second is about
  12k per run. The driver treats an input as lost when the app has ticked 3 times since it was
  posted with no acknowledgment: the run loop turned and took everything off its queue. If the
  app stops ticking (a slow frame, a modal loop), the driver waits up to 10 s. Then it fails the
  run with "the app stopped ticking" rather than letting checks cascade.
- **Fence, if order holds (1).** After each input, the driver posts a no-op: the key-up of an
  unbound key, or the mouse moved to where it already is, with the next tag. If the fence arrives
  without the input before it, that input was lost. This doesn't depend on timing at all, and
  the heartbeat then only covers the case where nothing arrives.
- **Exactly once.** A retry carries the same tag, and the app's monitor drops any tag it has seen
  already (returning nil from the monitor; only under `WATERWAY_DEBUG`). So a late
  acknowledgment never means a key pressed twice. Key down and key up are tagged apart, and a
  lost key-up is sent again on its own, so no key is left held.
- **Stop and wait.** The driver posts the next input only once the one before has been
  acknowledged, so a retry never overtakes it, and typed text keeps its order. The
  acknowledgment is the only wait: the fixed delays go (`keyHeld`, `modifierLead`,
  `betweenCharacters`, `settle`), and so do the `sleep`s that only wait for a key to land.
  Modifiers stay real key down and up events: Self found that flags alone leave ⌘ latched.
- **Before posting.** The driver checks that the app is frontmost and its window is key. If not,
  it stops with "something else has the keyboard": that's the permission dialog that today makes
  every key go nowhere.
- **The driver reports.** It prints the input, its tries, and how long the acknowledgment took
  (`key s: 2 tries, 38 ms`), with a total at the end of the run.
- The checks keep their meaning, with less in it. The driver makes sure the input arrived; a
  check's `wait_for` waits only for what the app does with it. A failure is the app's, not the
  VM's.

## 3. Other ways to get input into the app

These are the alternatives looked at, each with a verdict, best first.

- **gpui's own test context, off screen, on this Mac: recommended for most of the suite.** gpui at
  the pinned revision has `VisualTestAppContext` (`crates/gpui/src/app/visual_test_context.rs`).
  - What it gives:
    - The real macOS platform and Metal renderer.
    - Windows opened off screen (at -10000, -10000).
    - Deterministic scheduling: `run_until_parked`, `advance_clock`.
    - Input through gpui's own dispatch: `simulate_keystrokes`, `simulate_input`,
      `simulate_click`, `dispatch_action`.
    - Screenshots read back from the renderer (`capture_screenshot`), which need no Screen
      Recording permission and show nothing on screen.
  - Zed runs its visual regression tests this way, in a binary of their own
    (`crates/zed/src/visual_test_runner.rs`, `--features visual-tests`).
  - With no posted events, there's nothing to lose or retry. It runs on this Mac in seconds,
    without the VM.
  - What it skips is macOS's event pipeline (the text system, keyboard layouts, input sources).
    The VM keeps that.
  - To find out first:
    - Whether it activates the app or shows a Dock icon over the operator's work. AGENTS.md keeps
      the e2e tests off this Mac: ask before running it here, even though nothing shows.
    - Whether the app's timers and animations run under it. They read `Instant::now()` (the 3 s
      countdown, the flights): either wait in real time, or move them to gpui's clock so
      `advance_clock` makes them instant.
    - Whether WKWebView (the original) and NSSpellChecker work in it.
- **`CGEventPostToPid`: try it in step 1.** It's a one-line change in the driver
  (`CGEvent.postToPid`). The event goes straight onto the app's queue, not through the HID tap
  and the window server's routing to whatever has focus. If the losses are in that routing, this
  ends them, and the app doesn't even need to be frontmost. Check that the Slovak keyboard still
  types ľ š č: the app turns key codes into characters with its own input source.
- **A channel into the real app (debug only).** The script sends `key j` over a socket, and the
  app calls `Window::dispatch_keystroke` or `dispatch_event`. That's the real app in a real
  window, with nothing lost. But it skips the same layers as the off-screen context, which needs
  no VM. Use it only for what that context can't do.
- **A virtual HID keyboard and mouse.** Karabiner-DriverKit-VirtualHIDDevice is open source, used
  by Karabiner-Elements and kanata.
  - The VM sees a real USB keyboard, and the input takes the exact path a person's typing does:
    IOHIDSystem, key repeat, layouts.
  - It needs a DriverKit system extension installed and approved in the VM once, its daemon, and
    a client: its C++ example, or kanata's Rust crate `karabiner-driverkit`.
  - Worth it only if step 1 shows that posted events are lost where real ones aren't.
- **Input from the host, into the VM's virtual hardware.** Virtualization.framework has a virtual
  keyboard and trackpad, but no public way to send them events. Lima runs the VM in its own
  process and has no input API. Tart's VNC server, which uses Virtualization.framework's private
  API, types into the virtual keyboard from outside, and Packer types boot commands through it
  with 100 ms between keys. That means a different VM manager on a private API: not now.
- **macOS Screen Sharing in the VM, driven from the host by a VNC client (vncdotool).** The input
  is posted inside the VM by `screensharingd`, the same path as ours, only from a daemon that
  keeps running. Little to gain.
- **XCUITest** (`XCUIApplication(bundleIdentifier:)`, `typeKey`, `click`). This is Apple's UI
  testing. It works with any app and waits for the app to be idle before each event. But:
  - It needs Xcode in the VM (it has only the Command Line Tools), a test bundle, and
    `xcodebuild` for every run.
  - gpui exposes little to accessibility, so the tests would be keys and coordinates only.
  - Its idle wait may never settle on a window that's animating.

  Appium's Mac2 driver is the same thing underneath. It's heavy for what it adds over section 2.
- **Less load.** Make the recording optional (`--record`, with screenshots kept either way): it's
  the biggest thing running besides the app (about 600 MB, Self found). Check the load before
  starting (Self: under about 2.5). Step 1 shows whether losses follow the load.

## 4. A suite that targets what matters

- **Scenarios.** Each scenario is a function that starts from a fresh database with the sample
  mail (a relaunch, about 2 s), with no state passed between scenarios. A failure, or a lost
  input before section 2 lands, then costs only its scenario. `script/e2e/run [scenario…]` runs
  some of them, and `script/vm/e2e flights` runs the ones a change touches.
- **Fail fast.** A scenario stops at its first failed check, saving a screenshot and the log's
  tail, and the next one starts.
- **Two tiers.** `core` runs on every UI change. `full` runs before a phase is merged.
- **Out of the VM.** A check that a key runs an action in its context, and the store then says so,
  becomes an off-screen gpui test on this Mac (section 3). The positions the script reads from the
  log (margins, labels, drawers) can be checked there through the same `layout::log_position`
  calls, or from the elements' bounds.

Where today's steps go:

| Where | Steps |
| --- | --- |
| VM, `core` | Launch on a new database. A new sender's band, with remote content blocked. Read through new mail (the countdown marks it read). Archiving from its page and ⌘Z (the flights). A row sorted out of a list and back (D, S). Sorted from its page, the next one slides up. A reply in Slovak (the keyboard switched and restored). The Slovak number row. ⇧⌥Tab (macOS's text system). A new message, its language and draft. The HTML newsletter with images. Dark mode. Quit and relaunch. |
| VM, `full` | Selecting text and copying it (a double-click, `pbpaste`). Attachments opened. A sent reply in its thread, and the mouse over another message. A message in its own window, archived there. Search typed and cleared. Dragging the toolbar. ⌃U/⌃D gliding through a thread. Settings and shortcuts (screenshots). |
| gpui, off screen | j/k, g/G, h/l in lists and threads. `c` copies. Spam showing whole addresses. Held out of a thread. Tab/⇧Tab, ⇧ plus a key, ⌥Tab and the digits. In a thread, `a` archives all of it. `m`. `e` blocks. ⇧N. `x` and `e` asking first. Delete and the Trash. A thread deleted for good, and the Trash emptied. Drafts' drawers, and discarding. News in Get back to. The archive's pages. Long messages placed by j/k. ⌃D/⌃U in a list. The ⋮ menu by keyboard. |
| unit tests (most of it already) | Search ranking and diacritics. The 30 days in the Trash. Thread state. |

That leaves the VM about 13 scenarios and 150 checks in `core`: about 2 minutes with section 2,
and with fixed sleeps kept only before screenshots of motion. Frames of motion come from the
recording when it's on (`shots.txt` says when each screenshot was taken).

## Order of work (branch `e2e-input`)

1. **Measure** (section 1): tags, the app's monitor, the driver's tap, and the `CGEventPostToPid`
   experiment. Write the findings in WORK.md, and stop here if postToPid alone ends the losses.
2. **The driver** (section 2): `uihelper serve`; acknowledgments, the heartbeat, retries, the
   app dropping duplicates; clicks and typing through it; the frontmost check. The fixed delays
   and `key_sure` go.
3. **Scenarios** (section 4): fresh state for each, fail fast, running a subset, the recording
   optional.
4. **The off-screen runner** (section 3). First a spike: the main window off screen on the sample
   database, `j` pressed, a screenshot. Then the gpui steps move over one area at a time, each
   deleted from the VM script in the same commit.
5. **Trim** the VM suite into `core` and `full`. Update AGENTS.md (Build and test, the log lines
   under Invariants, the VM's quirks) and README's section on testing.

## Done when

- The `core` suite passes 10 runs in a row with no failure from lost input. The driver's totals
  say how many inputs needed retrying.
- `core` takes about 2 minutes in the VM, and the gpui tests under a minute on this Mac.
- The log says, for every input, when it was posted, any retries, and when it arrived.

## Risks

- The tag might not reach the app. Then the monitor matches inputs by order and kind, and the
  driver's tap by tag.
- Dropping duplicates in the app must happen only under `WATERWAY_DEBUG`, never in a release.
- A Return that was lost because macOS's text system swallowed it, not the VM, would arrive (the
  monitor sees it) but do nothing. A retry wouldn't help: that's a bug in the app (or gpui) to fix,
  and the layered log shows it.
- The off-screen context may differ from a real window in focus and activation, and in timing.
  Anything that depends on those stays in the VM.

## Sources

- gpui at the pinned revision: `crates/gpui/src/app/visual_test_context.rs`,
  `crates/gpui/src/window.rs` (`dispatch_keystroke`, `dispatch_event`), and
  `crates/zed/src/visual_test_runner.rs`, in `~/.cargo/git/checkouts/zed-*/9fa23a0`.
- Self's AGENTS.md: the VM's lost input, the `NSEvent` monitor, load and memory.
- [Karabiner-DriverKit-VirtualHIDDevice](https://github.com/pqrs-org/Karabiner-DriverKit-VirtualHIDDevice);
  [kanata's macOS backend](https://docs.rs/crate/kanata/1.11.0/source/src/oskbd/macos.rs);
  [karabiner-driverkit crate](https://lib.rs/crates/karabiner-driverkit).
- [Sending events to VZVirtualMachineView](https://developer.apple.com/forums/thread/766014)
  (no public API to send events to the virtual keyboard);
  [VZMacKeyboardConfiguration](https://developer.apple.com/documentation/virtualization/vzmackeyboardconfiguration).
- [Packer's Tart builder](https://developer.hashicorp.com/packer/integrations/cirruslabs/tart/v1.14.0/components/builder/tart)
  (boot commands typed over VNC).
- [Lima: macOS guests on vz](https://lima-vm.io/docs/config/vmtype/vz/).
- [XCUIApplication(bundleIdentifier:)](https://developer.apple.com/documentation/xcuiautomation/xcuiapplication);
  [automating an app without its source](https://developer.apple.com/forums/thread/67037).

# Rune, after building the iPhone proof of concept

What building `ios/` in [Rune](https://github.com/anomalyco/rune) (pinned at `efabe33`, its `dev` branch) showed about the framework, in one session: from `references/ios-poc.html` to the app on an iPhone 16e. An impression from use, not a review of all of Rune.

## What worked well

- **The mockup's CSS carried over almost line for line.** Flexbox layout, stacked box shadows, linear gradients, clipping, transitions and oklch colours are all built in, so the work was matching the design rather than fighting the framework. Wavelope's theme is in oklch already.
- **Motion and touch are first-class.** Springs, timed curves, enter and exit transitions (asymmetric, offset, scale), `animated_height`, press scaling, drag phases, haptics, the safe area and Reduce Motion are all there. The trickiest touch problem, a row that swipes sideways inside a list that scrolls vertically, took one call: `claims_drag_axis(true)` on the row. The swipe back from the screen's left edge is `on_edge_drag`.
- **The testing tools are the best part.** Debug builds take `--snap` (a headless screenshot at a given time), `--scene` (a named starting state), `--script` (timed taps and drags), `--tree` (the element tree with its animated values as JSON). Rune's test `Runtime` takes real touch events (`rt.touch(id, phase, x, y, time)`), so the swipes, the edge drag and the drawer taps were checked in `cargo test` before the app was ever on a phone. `docs/api-index.md` in Rune's repo, one line per function, is easy to search.
- **It ran on iOS the first time.** Rune's iOS host does `UIApplicationMain`, the scene delegate, Metal and the status bar; the app only names the delegate in its Info.plist. Frames took well under a millisecond headless on the Mac, with a few hundred layout nodes.

## Where it pushed back

- **It's young and changes fast.** There's no release to depend on, only a commit of the development branch, so expect breakage when updating. Much of the API is `#[doc(hidden)]`, and several guessed names were wrong: `pin` and not `absolute_right`, `border_sides` and not `border_left`, `shrink()` with no argument, `Anim::new` taking a `Curve` (a `Spring` goes through `Anim::from`).
- **Some behaviour surprised.**
  - What changes in `poll` lands at once unless it calls `tx.animated()`.
  - Everything mounted after the first frame fades in (`Transition::opacity()`) unless it opts out with `Transition::none()`.
  - The `delay` of the `Anim` given to `animated_height` was ignored; the rows closing behind a filed thread are started from the clock instead (`ios/src/list.rs`).
  - Reduce Motion can only be read in the view (`Cx::is_reduced_motion`), not from a handler's `Tx` or from `poll`. The app keeps it in its state through an element keyed by the setting, whose `on_mount` records it (`motion_preference` in `ios/src/lib.rs`).
  - Scripts silently ignored an `"at": [x, y]` position (they want `"x"` and `"y"`), tapping nothing, and they can't send touches.
- **Custom animations are coarse.** The envelope's arc into its drawer is drawn from the clock: `poll` asks for every frame and the whole view is built again each time. Fine at this size; it wouldn't scale to heavier screens. The countdown to read does the same.
- **Packaging is up to you.** The Xcode project, the Info.plist and the step that builds the crate with Cargo were written by hand, and Xcode's environment (its `SDKROOT`) had to be kept from the Rust build's host scripts (`ios/script/xcode-rust`). Rune's own `scripts/ios-app` is an alternative not tried here.
- **The release binary is about 46 MB**, heavy next to a native app.

## What it means for Wavelope

The big win would be sharing more than the UI. The SQLite store, JMAP sync and message parsing are all Rust, so they could be shared by the gpui Mac app and a Rune iPhone app. They have been a crate of their own since Phase 8 ([`core/`](development.md#code)), and it builds for an iPhone. The proof of concept is from before that: it has its own small store (`ios/src/mail.rs`) and rewrote the theme, faces, folded corners, the line under a name and the empty drawers' drawings. Rune runs on macOS too, so one UI codebase for both is conceivable, but that's a big decision to leave for later.

Before committing to it, test what the proof of concept didn't touch:

- Writing mail: Rune's text fields with the iOS keyboard, autocorrect, dictation and selection.
- VoiceOver. The screens set roles and labels, unchecked.
- Performance on the phone itself, while a message counts down and an envelope flies.
- Background sync and notifications, which likely need native code.

If writing mail feels right, keep going with Rune.

The message editor and the animations have since been built in Rune on the Mac, and compared with gpui: [rune-vs-gpui.md](rune-vs-gpui.md).

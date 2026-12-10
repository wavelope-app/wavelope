// Input and window helper for the end-to-end test (cliclick can't scroll or type Unicode).
//   uihelper window <pid> [front]       "x y w h" of the process's main (largest) window, in
//                                       points; with front, of its window in front
//   uihelper windows                    "pid owner" of each window on screen, front to back
//   uihelper count <pid>                how many windows the process has on screen
//   uihelper scroll <pixels> [n] [ms]   n scroll-wheel events; negative scrolls down
//   uihelper type <text>                types text, including characters like ď ľ ô
//   uihelper key <code> [cmd|shift|...] presses a key by virtual key code (48 = Tab)
//   uihelper screen                     "w h scale" of the main display: points, and pixels per point
//   uihelper keyboard [id]              "id language" of the current keyboard input source;
//                                       with an id, selects that one instead
//   uihelper permissions [--request]    "accessibility yes|no screen-recording yes|no" for the app
//                                       this runs in; --request asks macOS for the missing ones
import ApplicationServices
import Carbon
import CoreGraphics
import Foundation

let args = CommandLine.arguments
func post(_ event: CGEvent?) { event?.post(tap: .cghidEventTap) }
// At a hand's pace: a key is held a moment, a modifier goes down a moment before the key it
// modifies and comes up a moment after, and a typed character waits a little for the one before.
// All at once, the VM dropped some: typed characters ("mlie" for "mlieko") and ⇧ from ⇧⌥Tab.
let keyHeld: useconds_t = 10_000
let modifierLead: useconds_t = 20_000
let betweenCharacters: useconds_t = 60_000
// Events still on their way when the process exits can be lost: the end of what was typed went
// missing in the VM ("mlie" for "mlieko", "peter@horvath.s"), the last 60 ms or so of it. So the
// helper waits before it exits, after typing, and a little after a key (a key-up lost would leave
// the key held).
let settle: useconds_t = 250_000
let keySettle: useconds_t = 50_000
/// The process's ordinary windows on screen, front to back.
func appWindows(_ pid: Int32) -> [CGRect] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return list
        .filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }
        .compactMap { ($0[kCGWindowBounds as String] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) } }
}

switch args.count > 1 ? args[1] : "" {
case "window":
    let all = appWindows(Int32(args[2])!)
    let bounds = args.count > 3 && args[3] == "front"
        ? all.first
        : all.max { $0.width * $0.height < $1.width * $1.height }
    guard let b = bounds else { exit(1) }
    print("\(Int(b.minX)) \(Int(b.minY)) \(Int(b.width)) \(Int(b.height))")
case "count":
    print(appWindows(Int32(args[2])!).count)
case "windows":
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for window in list {
        let pid = window[kCGWindowOwnerPID as String] as? Int32 ?? 0
        print("\(pid) \(window[kCGWindowOwnerName as String] as? String ?? "")")
    }
case "scroll":
    let pixels = Int32(args[2])!
    let times = args.count > 3 ? Int(args[3])! : 1
    let delay = args.count > 4 ? UInt32(args[4])! : 16
    for _ in 0..<times {
        post(CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: pixels, wheel2: 0, wheel3: 0))
        usleep(delay * 1000)
    }
case "screen":
    let display = CGMainDisplayID()
    let bounds = CGDisplayBounds(display)
    let scale = CGDisplayCopyDisplayMode(display).map { $0.pixelWidth / max($0.width, 1) } ?? 1
    print("\(Int(bounds.width)) \(Int(bounds.height)) \(scale)")
case "type":
    let source = CGEventSource(stateID: .hidSystemState)
    for character in args[2] {
        if character == "\n" {
            post(CGEvent(keyboardEventSource: source, virtualKey: 36, keyDown: true))
            usleep(keyHeld)
            post(CGEvent(keyboardEventSource: source, virtualKey: 36, keyDown: false))
        } else {
            let units = Array(String(character).utf16)
            for down in [true, false] {
                let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
                event?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
                post(event)
                if down { usleep(keyHeld) }
            }
        }
        usleep(betweenCharacters)
    }
    usleep(settle)
case "key":
    // Like a keyboard: modifier keys go down, the key is pressed, modifiers come back up
    // (so no modifier stays latched for later events).
    let source = CGEventSource(stateID: .hidSystemState)
    let code = CGKeyCode(args[2])!
    let modifierKeys: [String: (CGKeyCode, CGEventFlags)] = [
        "cmd": (55, .maskCommand), "shift": (56, .maskShift),
        "alt": (58, .maskAlternate), "ctrl": (59, .maskControl),
    ]
    let modifiers = args.dropFirst(3).compactMap { modifierKeys[$0] }
    var flags: CGEventFlags = []
    for (key, flag) in modifiers {
        flags.insert(flag)
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true)
        event?.flags = flags
        post(event)
        usleep(modifierLead)
    }
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.flags = flags
        post(event)
        if down { usleep(keyHeld) }
    }
    if !modifiers.isEmpty { usleep(modifierLead) }
    for (key, flag) in modifiers.reversed() {
        flags.remove(flag)
        let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false)
        event?.flags = flags
        post(event)
    }
    usleep(keySettle)
case "keyboard":
    func property<T>(_ source: TISInputSource, _ key: CFString) -> T? {
        TISGetInputSourceProperty(source, key).map { Unmanaged<AnyObject>.fromOpaque($0).takeUnretainedValue() as! T }
    }
    if args.count > 2 {
        let filter = [kTISPropertyInputSourceID as String: args[2]] as CFDictionary
        let sources = TISCreateInputSourceList(filter, false)?.takeRetainedValue() as? [TISInputSource] ?? []
        guard let source = sources.first, TISSelectInputSource(source) == noErr else { exit(1) }
    } else {
        let source = TISCopyCurrentKeyboardInputSource().takeRetainedValue()
        let id: String = property(source, kTISPropertyInputSourceID) ?? "?"
        let languages: [String] = property(source, kTISPropertyInputSourceLanguages) ?? []
        print("\(id) \(languages.first ?? "?")")
    }
case "permissions":
    // The grants belong to the app this runs under (Terminal), not to this helper.
    let request = args.count > 2 && args[2] == "--request"
    let accessibility = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: request] as CFDictionary)
    var screenRecording = CGPreflightScreenCaptureAccess()
    if request && !screenRecording { screenRecording = CGRequestScreenCaptureAccess() }
    print("accessibility \(accessibility ? "yes" : "no") screen-recording \(screenRecording ? "yes" : "no")")
default:
    FileHandle.standardError.write("usage: uihelper window <pid> [front] | windows | count <pid> | scroll <pixels> [n] [ms] | type <text> | key <code> [modifiers] | screen | keyboard [id] | permissions [--request]\n".data(using: .utf8)!)
    exit(2)
}

// Events posted just before this process exits can get dropped; give them time to arrive.
usleep(60_000)

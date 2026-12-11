// Input and window helper for the end-to-end test (cliclick can't scroll or type Unicode).
//   uihelper window <pid> [front]       "x y w h" of the process's main (largest) window, in
//                                       points; with front, of its window in front
//   uihelper windows                    "pid owner" of each window on screen, front to back
//   uihelper count <pid>                how many windows the process has on screen
//   uihelper scroll <pixels> [n] [ms]   n scroll-wheel events; negative scrolls down
//   uihelper type <text>                types text, including characters like ď ľ ô
//   uihelper key <code> [cmd|shift|...] presses a key by virtual key code (48 = Tab)
//   uihelper release                    lets go of ⌘ ⇧ ⌥ ⌃, in case one's held
//   uihelper click <x> <y> [2]          clicks at a point on screen (2: a double-click)
//   uihelper move <x> <y>...            moves the mouse to each point in turn
//   uihelper drag <x> <y> <x> <y>...    presses at the first point, drags through the rest, and
//                                       lets go at the last
//   uihelper watch <file>               until killed, writes each key, click and scroll that
//                                       gets through the HID system (a session event tap) to
//                                       <file>, with the tag it carries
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
let environment = ProcessInfo.processInfo.environment

// MARK: Tags

// With UIHELPER_LOG set (the e2e test's input.log), every event posted carries a tag, a number
// counting up through the run, in its eventSourceUserData field (as Karabiner marks its own), and
// gets a line in that file: when, its tag, what it is. The app logs the tag as it takes the event
// (`input 17 key-down 36`, input_log.rs), and `watch` as it gets through the HID system, so the
// three logs say where an event that never arrived was lost. The next tag is kept in
// <log>.next.
let inputLog = environment["UIHELPER_LOG"]
var nextTag: Int64 = inputLog
    .flatMap { try? String(contentsOfFile: "\($0).next", encoding: .utf8) }
    .flatMap { Int64($0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? 1
func now() -> String { String(format: "%.3f", Date().timeIntervalSince1970) }
func append(_ line: String, to path: String) {
    guard let handle = FileHandle(forWritingAtPath: path) ?? {
        FileManager.default.createFile(atPath: path, contents: nil)
        return FileHandle(forWritingAtPath: path)
    }() else { return }
    handle.seekToEndOfFile()
    handle.write((line + "\n").data(using: .utf8)!)
    handle.closeFile()
}
// What each kind of event is called in the logs, the app's too.
func name(_ type: CGEventType) -> String {
    switch type {
    case .keyDown: return "key-down"
    case .keyUp: return "key-up"
    case .flagsChanged: return "flags"
    case .leftMouseDown: return "mouse-down"
    case .leftMouseUp: return "mouse-up"
    case .rightMouseDown: return "right-mouse-down"
    case .rightMouseUp: return "right-mouse-up"
    case .leftMouseDragged: return "mouse-dragged"
    case .mouseMoved: return "mouse-moved"
    case .scrollWheel: return "scroll"
    default: return "type-\(type.rawValue)"
    }
}
func describe(_ event: CGEvent) -> String {
    switch event.type {
    case .keyDown, .keyUp, .flagsChanged:
        return "\(name(event.type)) \(event.getIntegerValueField(.keyboardEventKeycode))"
    default:
        return "\(name(event.type)) \(Int(event.location.x)),\(Int(event.location.y))"
    }
}
// Each command that posts events, above them.
let posting = ["key", "type", "release", "click", "move", "drag", "scroll"]
if let inputLog, args.count > 1, posting.contains(args[1]) {
    append("\(now()) - \(args.dropFirst().joined(separator: " "))", to: inputLog)
}

// With UIHELPER_POST_TO set to a process id, keys and typing go straight to that process
// (CGEventPostToPid), not through the HID system and the window server's routing to whatever has
// the keyboard. Clicks and scrolls go the usual way.
let postTo = environment["UIHELPER_POST_TO"].flatMap { pid_t($0) }

func post(_ event: CGEvent?) {
    guard let event else { return }
    if let inputLog {
        let tag = nextTag
        nextTag += 1
        event.setIntegerValueField(.eventSourceUserData, value: tag)
        append("\(now()) \(tag) \(describe(event))", to: inputLog)
        try? "\(nextTag)\n".write(toFile: "\(inputLog).next", atomically: true, encoding: .utf8)
    }
    let keyboard = [.keyDown, .keyUp, .flagsChanged].contains(event.type)
    if let postTo, keyboard {
        event.postToPid(postTo)
    } else {
        event.post(tap: .cghidEventTap)
    }
}

// The event tap `watch` makes, and its file: a C callback can't capture them.
var watchTap: CFMachPort?
var watchPath: String?

// MARK: The mouse

func mouse(_ type: CGEventType, _ point: CGPoint, clicks: Int64 = 1) {
    let event = CGEvent(mouseEventSource: CGEventSource(stateID: .hidSystemState), mouseType: type,
                        mouseCursorPosition: point, mouseButton: .left)
    if type != .mouseMoved { event?.setIntegerValueField(.mouseEventClickState, value: clicks) }
    post(event)
}
/// The points in the arguments from `from` on, "x y" pairs.
func points(from index: Int) -> [CGPoint] {
    stride(from: index, to: args.count - 1, by: 2).map { CGPoint(x: Double(args[$0])!, y: Double(args[$0 + 1])!) }
}
// As cliclick does, which the e2e test used before: a mouse moved to the point first, a moment
// for it to get there, a button held a moment.
let mouseLead: useconds_t = 15_000
let buttonHeld: useconds_t = 10_000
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
case "release":
    let source = CGEventSource(stateID: .hidSystemState)
    for key: CGKeyCode in [55, 56, 58, 59] {
        post(CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false))
    }
case "click":
    let point = points(from: 2)[0]
    let times = args.count > 4 ? Int64(args[4])! : 1
    mouse(.mouseMoved, point)
    usleep(mouseLead)
    for click in 1...times {
        mouse(.leftMouseDown, point, clicks: click)
        usleep(buttonHeld)
        mouse(.leftMouseUp, point, clicks: click)
        if click < times { usleep(buttonHeld) }
    }
case "move":
    for point in points(from: 2) {
        mouse(.mouseMoved, point)
        usleep(mouseLead)
    }
case "drag":
    let path = points(from: 2)
    mouse(.mouseMoved, path[0])
    usleep(mouseLead)
    mouse(.leftMouseDown, path[0])
    for point in path.dropFirst() {
        usleep(mouseLead)
        mouse(.leftMouseDragged, point)
    }
    usleep(mouseLead)
    mouse(.leftMouseUp, path.last!)
case "watch":
    // Listening needs Input Monitoring, which the VM's Terminal may not have; a tap that passes
    // every event on as it came needs only Accessibility, which it does. Never ask for it: a
    // dialog in the VM would take the keyboard from the test.
    let path = args[2]
    FileManager.default.createFile(atPath: path, contents: nil)
    let types: [CGEventType] = [.keyDown, .keyUp, .flagsChanged, .leftMouseDown, .leftMouseUp,
                                .rightMouseDown, .rightMouseUp, .leftMouseDragged, .mouseMoved,
                                .scrollWheel]
    let mask = types.reduce(CGEventMask(0)) { $0 | (1 << $1.rawValue) }
    let listening = CGPreflightListenEventAccess()
    let callback: CGEventTapCallBack = { _, type, event, _ in
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            append("\(now()) - tap disabled (\(type.rawValue)), enabled again", to: watchPath!)
            CGEvent.tapEnable(tap: watchTap!, enable: true)
        } else {
            let tag = event.getIntegerValueField(.eventSourceUserData)
            if tag != 0 || ![.mouseMoved, .leftMouseDragged].contains(type) {
                append("\(now()) \(tag) \(describe(event))", to: watchPath!)
            }
        }
        return Unmanaged.passUnretained(event)
    }
    watchPath = path
    guard let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap,
                                      options: listening ? .listenOnly : .defaultTap,
                                      eventsOfInterest: mask, callback: callback, userInfo: nil)
    else {
        append("\(now()) - no event tap: no permission to listen", to: path)
        exit(1)
    }
    watchTap = tap
    append("\(now()) - watching (\(listening ? "listening" : "passing on"))", to: path)
    let source = CFMachPortCreateRunLoopSource(nil, tap, 0)
    CFRunLoopAddSource(CFRunLoopGetCurrent(), source, .commonModes)
    CGEvent.tapEnable(tap: tap, enable: true)
    CFRunLoopRun()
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
    FileHandle.standardError.write("usage: uihelper window <pid> [front] | windows | count <pid> | scroll <pixels> [n] [ms] | type <text> | key <code> [modifiers] | release | click <x> <y> [2] | move <x> <y>... | drag <x> <y> <x> <y>... | watch <file> | screen | keyboard [id] | permissions [--request]\n".data(using: .utf8)!)
    exit(2)
}

// Events posted just before this process exits can get dropped; give them time to arrive.
usleep(60_000)
if let inputLog, args.count > 1, posting.contains(args[1]) {
    append("\(now()) - exit", to: inputLog)
}

// Input and window helper for a macOS app's end-to-end test (the macos-vm-e2e skill's kit: edit it
// there, never in a project's copy, and vendor it again).
//
//   uihelper serve <prefix> <ticks> <session log>
//                                       the test's driver, for the whole run: commands on stdin,
//                                       a line each, and a line back for each (see The driver);
//                                       <prefix> starts the app's log lines (`[waterway]`)
//   uihelper key <code> [cmd|shift|...] presses a key by virtual key code (48 = Tab)
//   uihelper type <text>                types text, including characters like ď ľ ô
//   uihelper click <x> <y> [2]          clicks at a point on screen (2: a double-click)
//   uihelper rightclick <x> <y>         clicks there with the right button
//   uihelper sidebutton back|forward <x> <y>
//                                       presses the mouse's back or forward side button there
//                                       (buttons 4 and 5, as an MX Master's come)
//   uihelper move <x> <y>...            moves the mouse to each point in turn
//   uihelper drag <x> <y> <x> <y>...    presses at the first point, drags through the rest, and
//                                       lets go at the last
//   uihelper scroll <pixels> [n] [ms]   n scroll-wheel events; negative scrolls down
//   uihelper release                    lets go of ⌘ ⇧ ⌥ ⌃, in case one's held
//   uihelper watch <file>               until killed, writes each key, click and scroll that
//                                       gets through the HID system (a session event tap) to
//                                       <file>, with the tag it carries
//   uihelper window <pid> [front]       "x y w h" of the process's main (largest) window, in
//                                       points; with front, of its window in front
//   uihelper windows                    "pid owner layer N w×h title" of each window on screen,
//                                       front to back
//   uihelper count <pid>                how many windows the process has on screen
//   uihelper screen                     "w h scale" of the main display: points, and pixels per point
//   uihelper keyboard [id]              "id language" of the current keyboard input source;
//                                       with an id, selects that one instead
//   uihelper permissions [--request]    "accessibility yes|no screen-recording yes|no" for the app
//                                       this runs in; --request asks macOS for the missing ones
//
// The commands that post (key to release) do it at a hand's pace on their own, and wait a little
// before they exit. The driver posts the same events, each once the one before has arrived.
//
// The app's side of it is in the skill's app-contract.md: under its debug variable, a line for
// each event it takes (`[app] input 17 key-down 36 t=…`), each tag taken once, and a tick every
// 50 ms.
import ApplicationServices
import Carbon
import CoreGraphics
import Foundation

let args = CommandLine.arguments
let environment = ProcessInfo.processInfo.environment
/// The kit's version (its VERSION file): the driver answers `hello <version>` with ok only for its
/// own, so a helper built from another copy of the kit says so before the run starts.
let kitVersion = "2"

// MARK: Logs

func seconds() -> Double { Date().timeIntervalSince1970 }
func now() -> String { String(format: "%.3f", seconds()) }
func append(_ line: String, to path: String?) {
    guard let path, let handle = FileHandle(forWritingAtPath: path) ?? {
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
    case .otherMouseDown: return "other-mouse-down"
    case .otherMouseUp: return "other-mouse-up"
    case .leftMouseDragged: return "mouse-dragged"
    case .mouseMoved: return "mouse-moved"
    case .scrollWheel: return "scroll"
    default: return "type-\(type.rawValue)"
    }
}
func isKeyboard(_ event: CGEvent) -> Bool { [.keyDown, .keyUp, .flagsChanged].contains(event.type) }
func describe(_ event: CGEvent) -> String {
    isKeyboard(event)
        ? "\(name(event.type)) \(event.getIntegerValueField(.keyboardEventKeycode))"
        : "\(name(event.type)) \(Int(event.location.x)),\(Int(event.location.y))"
}

// MARK: Tags

// With UIHELPER_LOG set (the e2e test's input.log), every event posted carries a tag, a number
// counting up through the run, in its eventSourceUserData field (as other tools mark their own),
// and gets a line in that file: when, its tag, what it is. The app logs the tag as it takes the
// event (`input 17 key-down 36`, app-contract.md), and the session tap as it gets through the HID
// system, so the logs say where an event that never arrived was lost. The next tag is kept in
// <log>.next.
//
// In the field, the tag is under a marker, 0x7E2E in the top 16 bits: the app takes a field
// without it (a person's typing, 0, or another tool's mark) as no tag, never dropping it as one
// it has taken already. The logs have the tag alone.
let tagMarker: Int64 = 0x7E2E << 48
/// What the field holds for a tag.
func marked(_ tag: Int64) -> Int64 { tagMarker | tag }
/// The tag in a field, or 0: none, or not ours.
func unmarked(_ field: Int64) -> Int64 { field >> 48 == 0x7E2E ? field & 0xFFFF_FFFF_FFFF : 0 }
let inputLog = environment["UIHELPER_LOG"]
var nextTag: Int64 = inputLog
    .flatMap { try? String(contentsOfFile: "\($0).next", encoding: .utf8) }
    .flatMap { Int64($0.trimmingCharacters(in: .whitespacesAndNewlines)) } ?? 1
func takeTag() -> Int64 {
    let tag = nextTag
    nextTag += 1
    if let inputLog {
        try? "\(nextTag)\n".write(toFile: "\(inputLog).next", atomically: true, encoding: .utf8)
    }
    return tag
}

// MARK: Events

/// Where an event's arrival is seen: in the app (its `input N` line); for a move of the mouse and
/// what a window's drag takes from it, at the session tap; or nowhere, for what goes to another
/// process's window (`session`), taken as arrived once it's posted.
enum Ack { case app, session, posted }
/// An event, how long a hand would wait after it, and where it's seen to arrive. A scroll and a
/// drag keep their pace with the driver too.
struct Step {
    let event: CGEvent
    let pause: useconds_t
    let ack: Ack
    var paced = false
}

// At a hand's pace: a key is held a moment, a modifier goes down a moment before the key it
// modifies and comes up a moment after, and a typed character waits a little for the one before.
// All at once, the VM dropped some: typed characters ("mlie" for "mlieko") and ⇧ from ⇧⌥Tab.
let keyHeld: useconds_t = 10_000
let modifierLead: useconds_t = 20_000
let betweenCharacters: useconds_t = 60_000
// As cliclick did: the mouse moved to the point first, a moment for it to get there, a button
// held a moment.
let mouseLead: useconds_t = 15_000
let buttonHeld: useconds_t = 10_000
// A helper that exits with its events still on their way loses them, at times: the end of what
// was typed went missing in the VM ("mlie" for "mlieko"), and under load whole keys. So
// it waits before it exits, after typing, and a little after a key. The driver never exits.
let settle: useconds_t = 250_000
let keySettle: useconds_t = 50_000

let source = CGEventSource(stateID: .hidSystemState)
let modifierKeys: [String: (CGKeyCode, CGEventFlags)] = [
    "cmd": (55, .maskCommand), "shift": (56, .maskShift),
    "alt": (58, .maskAlternate), "ctrl": (59, .maskControl),
]

func key(_ code: CGKeyCode, down: Bool, flags: CGEventFlags = [], text: String? = nil) -> CGEvent {
    let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)!
    event.flags = flags
    if let text {
        let units = Array(text.utf16)
        event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
    }
    return event
}
func mouse(_ type: CGEventType, _ point: CGPoint, clicks: Int64 = 1,
           button: CGMouseButton = .left) -> CGEvent {
    let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point,
                        mouseButton: button)!
    if type != .mouseMoved { event.setIntegerValueField(.mouseEventClickState, value: clicks) }
    return event
}

/// The events of a command that posts (`key 36 cmd`: `command` is "key", `rest` "36 cmd"), or nil
/// for another command.
func steps(_ command: String, _ rest: String) -> [Step]? {
    // `session <command>`: for another process's window (a system dialog), which the app never
    // sees. Not even the session tap sees keys typed into a password field (secure input hides
    // them from every event tap): they're posted once, at a hand's pace, and taken as arrived.
    // Posted again as lost, a password was typed five times over.
    if command == "session" {
        let (inner, innerRest) = split(rest)
        return steps(inner, innerRest)?.map {
            Step(event: $0.event, pause: $0.pause, ack: .posted, paced: true)
        }
    }
    let words = rest.split(separator: " ").map(String.init)
    // For the mouse's commands: "x y" pairs.
    var points: [CGPoint] {
        stride(from: 0, to: words.count - 1, by: 2).map {
            CGPoint(x: Double(words[$0])!, y: Double(words[$0 + 1])!)
        }
    }
    switch command {
    case "key":
        // Like a keyboard: modifier keys go down, the key is pressed, modifiers come back up (so
        // none stays latched for later events).
        let code = CGKeyCode(words[0])!
        let modifiers = words.dropFirst().compactMap { modifierKeys[$0] }
        var flags: CGEventFlags = []
        var steps: [Step] = []
        for (modifier, flag) in modifiers {
            flags.insert(flag)
            steps.append(Step(event: key(modifier, down: true, flags: flags), pause: modifierLead, ack: .app))
        }
        steps.append(Step(event: key(code, down: true, flags: flags), pause: keyHeld, ack: .app))
        steps.append(Step(event: key(code, down: false, flags: flags),
                          pause: modifiers.isEmpty ? 0 : modifierLead, ack: .app))
        for (modifier, flag) in modifiers.reversed() {
            flags.remove(flag)
            steps.append(Step(event: key(modifier, down: false, flags: flags), pause: 0, ack: .app))
        }
        return steps
    case "type":
        return rest.flatMap { character -> [Step] in
            let (code, text): (CGKeyCode, String?) = character == "\n" ? (36, nil) : (0, String(character))
            return [Step(event: key(code, down: true, text: text), pause: keyHeld, ack: .app),
                    Step(event: key(code, down: false, text: text), pause: betweenCharacters, ack: .app)]
        }
    case "release":
        // Nothing may change in the app: seen at the session tap.
        return [55, 56, 58, 59].map { Step(event: key($0, down: false), pause: 0, ack: .session) }
    case "click":
        let times = words.count > 2 ? Int64(words[2])! : 1
        let point = points[0]
        var steps = [Step(event: mouse(.mouseMoved, point), pause: mouseLead, ack: .session)]
        for click in 1...times {
            steps.append(Step(event: mouse(.leftMouseDown, point, clicks: click), pause: buttonHeld, ack: .app))
            steps.append(Step(event: mouse(.leftMouseUp, point, clicks: click),
                              pause: click < times ? buttonHeld : 0, ack: .app))
        }
        return steps
    case "rightclick":
        let point = points[0]
        return [Step(event: mouse(.mouseMoved, point), pause: mouseLead, ack: .session),
                Step(event: mouse(.rightMouseDown, point, button: .right), pause: buttonHeld, ack: .app),
                Step(event: mouse(.rightMouseUp, point, button: .right), pause: 0, ack: .app)]
    case "sidebutton":
        // A mouse's back and forward buttons, on its side: buttons 4 and 5, numbered 3 and 4 from
        // the left button's 0, as a Logitech MX Master's come with nothing remapping them (and as
        // Chrome takes them). Moved there first, as for a click.
        let number: Int64 = words[0] == "forward" ? 4 : 3
        let point = CGPoint(x: Double(words[1])!, y: Double(words[2])!)
        let press = { (type: CGEventType) -> CGEvent in
            let event = mouse(type, point, button: .center)
            event.setIntegerValueField(.mouseEventButtonNumber, value: number)
            return event
        }
        return [Step(event: mouse(.mouseMoved, point), pause: mouseLead, ack: .session),
                Step(event: press(.otherMouseDown), pause: buttonHeld, ack: .app),
                Step(event: press(.otherMouseUp), pause: 0, ack: .app)]
    case "move":
        return points.map { Step(event: mouse(.mouseMoved, $0), pause: mouseLead, ack: .session) }
    case "drag":
        // A drag on the toolbar moves the window from the first drag the app sees (gpui's
        // start_window_move): then the window server takes the rest of it, and the app sees
        // neither the drags nor the button let go. At a hand's pace from there: all at once, the
        // button was let go before the window server had the drag, and the window stayed.
        let path = points
        return [Step(event: mouse(.mouseMoved, path[0]), pause: mouseLead, ack: .session),
                Step(event: mouse(.leftMouseDown, path[0]), pause: mouseLead, ack: .app)]
            + path.dropFirst().enumerated().map {
                Step(event: mouse(.leftMouseDragged, $1), pause: mouseLead, ack: $0 == 0 ? .app : .session,
                     paced: true)
            }
            + [Step(event: mouse(.leftMouseUp, path.last!), pause: 0, ack: .session)]
    case "scroll":
        let pixels = Int32(words[0])!
        let times = words.count > 1 ? Int(words[1])! : 1
        let delay = words.count > 2 ? useconds_t(words[2])! : 16
        return (0..<times).map { _ in
            let event = CGEvent(scrollWheelEvent2Source: source, units: .pixel, wheelCount: 1,
                                wheel1: pixels, wheel2: 0, wheel3: 0)!
            return Step(event: event, pause: delay * 1000, ack: .app, paced: true)
        }
    default:
        return nil
    }
}

// MARK: The driver

/// What the driver has seen arrive: at its session tap, in the app's log, and the app's ticks.
final class Arrivals {
    struct State {
        var atSession = false
        var inApp = false
        var ticks = 0
        var lastTick = 0.0
    }
    private let lock = NSLock()
    private var session: Set<Int64> = []
    private var app: Set<Int64> = []
    private var ticks = 0
    private var lastTick = seconds()

    func atSession(_ tag: Int64) { lock.lock(); session.insert(tag); lock.unlock() }
    func inApp(_ tag: Int64) { lock.lock(); app.insert(tag); lock.unlock() }
    func ticked(_ count: Int) { lock.lock(); ticks += count; lastTick = seconds(); lock.unlock() }
    /// A new app: it hasn't ticked yet, and has 10 s to start.
    func newApp() { lock.lock(); lastTick = seconds(); lock.unlock() }
    func state(of tag: Int64) -> State {
        lock.lock()
        defer { lock.unlock() }
        return State(atSession: session.contains(tag), inApp: app.contains(tag), ticks: ticks,
                     lastTick: lastTick)
    }
}
let arrivals = Arrivals()

/// The app's log, which the driver follows for each event's arrival: a scenario's own, named with
/// the app (`app <pid> <log>`), read on the run loop's thread.
final class AppLog {
    private let lock = NSLock()
    private var follower: Follower?
    func follow(_ path: String) {
        lock.lock()
        if follower?.path != path { follower = Follower(path) }
        lock.unlock()
    }
    func lines() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return follower?.lines() ?? []
    }
}
let appLog = AppLog()

/// The lines added to a file since it was last read.
final class Follower {
    let path: String
    private var handle: FileHandle?
    private var rest = Data()
    init(_ path: String) { self.path = path }
    func lines() -> [String] {
        if handle == nil { handle = FileHandle(forReadingAtPath: path) }
        guard let handle else { return [] }
        let data = handle.availableData
        guard !data.isEmpty else { return [] }
        rest.append(data)
        guard let end = rest.lastIndex(of: 10) else { return [] }
        let complete = rest[rest.startIndex..<end]
        rest = Data(rest[(end + 1)...])
        return String(decoding: complete, as: UTF8.self).split(separator: "\n").map(String.init)
    }
}

// The session tap's, for its C callback, which can't capture.
var tap: CFMachPort?
var sessionLog: String?
let watched: [CGEventType] = [.keyDown, .keyUp, .flagsChanged, .leftMouseDown, .leftMouseUp,
                              .rightMouseDown, .rightMouseUp, .otherMouseDown, .otherMouseUp,
                              .leftMouseDragged, .mouseMoved, .scrollWheel]
/// A tap at the session level, where an event is once it's through the HID system, logging each
/// with its tag to `log`. Listening needs Input Monitoring, which the VM's Terminal may not have; a
/// tap that passes every event on as it came needs only Accessibility, which it does. Never ask
/// for it: a dialog in the VM would take the keyboard from the test.
func startSessionTap(log: String) -> Bool {
    sessionLog = log
    FileManager.default.createFile(atPath: log, contents: nil)
    let mask = watched.reduce(CGEventMask(0)) { $0 | (1 << $1.rawValue) }
    let listening = CGPreflightListenEventAccess()
    let callback: CGEventTapCallBack = { _, type, event, _ in
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            append("\(now()) - tap disabled (\(type.rawValue)), enabled again", to: sessionLog)
            CGEvent.tapEnable(tap: tap!, enable: true)
        } else {
            let tag = unmarked(event.getIntegerValueField(.eventSourceUserData))
            if tag != 0 { arrivals.atSession(tag) }
            if tag != 0 || ![.mouseMoved, .leftMouseDragged].contains(type) {
                append("\(now()) \(tag) \(describe(event))", to: sessionLog)
            }
        }
        return Unmanaged.passUnretained(event)
    }
    tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap,
                            options: listening ? .listenOnly : .defaultTap,
                            eventsOfInterest: mask, callback: callback, userInfo: nil)
    guard let tap else {
        append("\(now()) - no event tap: no permission to listen", to: log)
        return false
    }
    append("\(now()) - watching (\(listening ? "listening" : "passing on"))", to: log)
    CFRunLoopAddSource(CFRunLoopGetCurrent(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
    CGEvent.tapEnable(tap: tap, enable: true)
    return true
}

var appPid: pid_t?
func appAlive() -> Bool { appPid.map { kill($0, 0) == 0 } ?? false }

/// What has the keyboard: the owner of the window in front, or of a dialog over it.
func inFront() -> (pid: pid_t, owner: String)? {
    let dialogs = ["UserNotificationCenter", "CoreServicesUIAgent", "SecurityAgent",
                   "universalAccessAuthWarn"]
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                          kCGNullWindowID) as? [[String: Any]] ?? []
    for window in list {
        let owner = window[kCGWindowOwnerName as String] as? String ?? ""
        let pid = window[kCGWindowOwnerPID as String] as? pid_t ?? 0
        if dialogs.contains(owner) || (window[kCGWindowLayer as String] as? Int) == 0 {
            return (pid, owner)
        }
    }
    return nil
}
/// Waits up to 3 s for the app to have the keyboard; or what has it instead.
func waitForKeyboard() -> String? {
    guard let pid = appPid, appAlive() else { return nil }
    let deadline = seconds() + 3
    while inFront()?.pid != pid {
        if seconds() > deadline { return "something else has the keyboard: \(inFront()?.owner ?? "nothing")" }
        usleep(20_000)
    }
    return nil
}

enum Delivery { case arrived(tries: Int), lost(String) }
let ticksToWait = 10
/// Posts an event and waits for it to arrive, posting it again (with the same tag, which the app
/// takes once) when it looks lost: when the app's run loop has turned 10 times (`tick`s, 500 ms)
/// since it got through the HID system without taking it; or when it hasn't got through the HID
/// system in 2 s. After 3 ticks, all of the 10 events posted again in a run got there twice: the
/// app had them late (modifiers most).
func deliver(_ step: Step) -> Delivery {
    let tag = takeTag()
    step.event.setIntegerValueField(.eventSourceUserData, value: marked(tag))
    for attempt in 1...5 {
        append("\(now()) \(tag) \(describe(step.event))\(attempt > 1 ? " again" : "")", to: inputLog)
        let posted = seconds()
        var ticksAtSession: Int?
        step.event.timestamp = CGEventTimestamp(clock_gettime_nsec_np(CLOCK_UPTIME_RAW))
        step.event.post(tap: .cghidEventTap)
        if step.ack == .posted { return .arrived(tries: 1) }
        waiting: while true {
            usleep(1_000)
            let alive = appAlive()
            let state = arrivals.state(of: tag)
            // An app that's quit (⌘Q) takes nothing more: what gets through the HID system is it.
            let wantsApp = step.ack == .app && alive
            if state.inApp || (!wantsApp && state.atSession) { return .arrived(tries: attempt) }
            if state.atSession {
                if ticksAtSession == nil { ticksAtSession = state.ticks }
                if state.ticks - ticksAtSession! >= ticksToWait { break waiting }
            } else if seconds() - posted > 2 {
                break waiting
            }
            if seconds() - max(state.lastTick, posted) > 10 {
                return .lost("the app stopped ticking: nothing for 10 s")
            }
        }
    }
    return .lost("never arrived, in 5 tries: \(describe(step.event))")
}

/// A command's first word, and the rest.
func split(_ line: String) -> (String, String) {
    line.firstIndex(of: " ").map {
        (String(line[..<$0]), String(line[line.index(after: $0)...]))
    } ?? (line, "")
}

/// Reads commands, one a line, and answers each with a line: `ok <sent again> <ms>` once all its
/// events have arrived, or `fail <why>`. `hello <version>` is answered ok only for the kit's own
/// version; `app <pid> <log>` names the app that takes them and the log it writes (each time it's
/// launched). At the end of the input it writes its totals to the input log and stderr.
func drive() {
    var commands = 0, events = 0, again = 0
    while let line = readLine() {
        let (command, rest) = split(line)
        var reply: String
        if command == "hello" {
            reply = rest == kitVersion ? "ok \(kitVersion)"
                : "fail the driver is the kit's version \(kitVersion), the script \(rest): vendor the kit again"
        } else if command == "app" {
            let words = rest.split(separator: " ", maxSplits: 1).map(String.init)
            appPid = words.first.flatMap { pid_t($0) }
            if words.count > 1 { appLog.follow(words[1]) }
            arrivals.newApp()
            reply = "ok 0 0"
        } else if let steps = steps(command, rest) {
            commands += 1
            // What's typed into another process's window (a password, into a system dialog) stays
            // out of the log.
            let secret = command == "session" && rest.hasPrefix("type ")
            append("\(now()) - \(secret ? "session type (\(rest.count - 5) characters)" : line)", to: inputLog)
            let started = seconds()
            var tries = 0
            var failure: String?
            if ["key", "type"].contains(command) { failure = waitForKeyboard() }
            for step in steps where failure == nil {
                switch deliver(step) {
                case .arrived(let count): tries += count
                case .lost(let why): failure = why
                }
                if step.paced { usleep(step.pause) }
            }
            events += steps.count
            again += max(0, tries - steps.count)
            reply = failure.map { "fail \($0)" }
                ?? "ok \(tries - steps.count) \(Int((seconds() - started) * 1000))"
            append("\(now()) = \(reply)", to: inputLog)
        } else {
            reply = "fail no command \(command)"
        }
        print(reply)
        fflush(stdout)
    }
    let totals = "driver: \(commands) commands, \(events) events, \(again) sent again"
    append("\(now()) = \(totals)", to: inputLog)
    FileHandle.standardError.write("\(totals)\n".data(using: .utf8)!)
    exit(0)
}

// MARK: Commands

/// The process's ordinary windows on screen, front to back.
func appWindows(_ pid: Int32) -> [CGRect] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return list
        .filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }
        .compactMap { ($0[kCGWindowBounds as String] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) } }
}

let command = args.count > 1 ? args[1] : ""
// The text `type` takes is one argument, as it is.
if let steps = steps(command, args.dropFirst(2).joined(separator: " ")) {
    append("\(now()) - \(args.dropFirst().joined(separator: " "))", to: inputLog)
    for step in steps {
        if inputLog != nil {
            let tag = takeTag()
            step.event.setIntegerValueField(.eventSourceUserData, value: marked(tag))
            append("\(now()) \(tag) \(describe(step.event))", to: inputLog)
        }
        step.event.post(tap: .cghidEventTap)
        usleep(step.pause)
    }
    usleep(command == "type" ? settle : command == "key" ? keySettle : 0)
    // Events posted just before this process exits can get dropped; give them time to arrive.
    usleep(60_000)
    append("\(now()) - exit", to: inputLog)
    exit(0)
}

switch command {
case "serve":
    guard args.count > 4 else { exit(2) }
    let inputLine = "\(args[2]) input "
    let ticks = Follower(args[3])
    _ = startSessionTap(log: args[4])
    // The app's log and its ticks, read every 2 ms on this thread, the commands on another.
    let timer = CFRunLoopTimerCreateWithHandler(nil, CFAbsoluteTimeGetCurrent(), 0.002, 0, 0) { _ in
        for line in appLog.lines() where line.hasPrefix(inputLine) {
            let words = line.split(separator: " ")
            if words.count > 2, let tag = Int64(words[2]), tag != 0 { arrivals.inApp(tag) }
        }
        let ticked = ticks.lines().filter { $0.hasPrefix("tick") }.count
        if ticked > 0 { arrivals.ticked(ticked) }
    }
    CFRunLoopAddTimer(CFRunLoopGetCurrent(), timer, .commonModes)
    Thread { drive() }.start()
    CFRunLoopRun()
case "watch":
    guard startSessionTap(log: args[2]) else { exit(1) }
    CFRunLoopRun()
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
        let layer = window[kCGWindowLayer as String] as? Int ?? 0
        let bounds = (window[kCGWindowBounds as String] as? NSDictionary)
            .flatMap { CGRect(dictionaryRepresentation: $0) } ?? .zero
        let name = window[kCGWindowName as String] as? String ?? ""
        print("\(pid) \(window[kCGWindowOwnerName as String] as? String ?? "") layer \(layer) "
              + "\(Int(bounds.width))×\(Int(bounds.height)) \(name)")
    }
case "screen":
    let display = CGMainDisplayID()
    let bounds = CGDisplayBounds(display)
    let scale = CGDisplayCopyDisplayMode(display).map { $0.pixelWidth / max($0.width, 1) } ?? 1
    print("\(Int(bounds.width)) \(Int(bounds.height)) \(scale)")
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
    FileHandle.standardError.write("usage: uihelper serve <prefix> <ticks> <session log> | key <code> [modifiers] | type <text> | click <x> <y> [2] | rightclick <x> <y> | sidebutton back|forward <x> <y> | move <x> <y>... | drag <x> <y> <x> <y>... | scroll <pixels> [n] [ms] | release | watch <file> | window <pid> [front] | windows | count <pid> | screen | keyboard [id] | permissions [--request]\n".data(using: .utf8)!)
    exit(2)
}

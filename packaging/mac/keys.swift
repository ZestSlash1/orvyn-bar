// Uses the running bar as a person would: opens the settings with the pointer and the keys, and writes in a server.
//   swift packaging/mac/keys.swift <file for a picture>
import CoreGraphics
import Foundation

func wait(_ s: Double) { Thread.sleep(forTimeInterval: s) }

func click(_ x: Double, _ y: Double) {
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
        wait(0.15)
    }
}

func key(_ code: CGKeyCode, _ text: String? = nil, _ held: CGEventFlags = []) {
    for down in [true, false] {
        guard let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { continue }
        if let text { e.keyboardSetUnicodeString(stringLength: text.utf16.count, unicodeString: Array(text.utf16)) }
        e.flags = held
        e.post(tap: .cghidEventTap)
        wait(0.04)
    }
}

func type(_ text: String) { text.forEach { key(0, String($0)) } }

let (tab, enter, escape, left, up): (CGKeyCode, CGKeyCode, CGKeyCode, CGKeyCode, CGKeyCode) = (48, 36, 53, 123, 126)
print("may press keys: \(CGPreflightPostEventAccess())")
click(16, 12)
wait(1)
// The control centre is two panels to the left of the Orb, and its last button leads to the settings.
for k in [left, left, up, enter] { key(k); wait(0.8) }
for k in [tab, tab, tab, enter, up, enter] { key(k); wait(0.4) }
type("Website")
key(enter)
wait(0.4)
// Written over what Command and A selected, to see that shortcuts arrive as well.
type("wrong")
key(0, "a", .maskCommand)
wait(0.2)
type("https://example.com:8443/status")
wait(0.4)
let shot = Process()
shot.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
shot.arguments = ["-x", "-m", CommandLine.arguments[1]]
try? shot.run()
shot.waitUntilExit()
key(enter)
wait(1)
key(escape)
wait(1)

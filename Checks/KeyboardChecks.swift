import AppKit

/// The rail's panel leaves the keyboard with the app you're typing in: not made key as Pulse finishes launching (AppKit
/// makes a key window then), nor by a click on it, until a card asks for the keyboard. AppKit's own launch runs here
/// (`NSApp.run`; `finishLaunching` alone doesn't make a key window), the panel ordered in before it finishes, as
/// Pulse's is, and far off every screen; with the fix it never becomes key, so the check takes no keys.
@main enum KeyboardChecks {
    @MainActor static let panel = OverlayPanel(contentRect: NSRect(x: -30000, y: -30000, width: 68, height: 148),
                                               styleMask: [.nonactivatingPanel, .fullSizeContentView, .borderless],
                                               backing: .buffered, defer: false)

    final class Launch: NSObject, NSApplicationDelegate {
        func applicationWillFinishLaunching(_ notification: Notification) {
            KeyboardChecks.panel.contentView = NSView()
            KeyboardChecks.panel.orderFront(nil)
        }
        func applicationDidFinishLaunching(_ notification: Notification) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { KeyboardChecks.afterLaunch() }
        }
    }

    @MainActor static func afterLaunch() {
        assert(!panel.isKeyWindow, "the launch made the rail's panel key")

        func click(_ type: NSEvent.EventType) {
            panel.sendEvent(NSEvent.mouseEvent(with: type, location: NSPoint(x: 10, y: 10), modifierFlags: [],
                                               timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber,
                                               context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!)
        }
        click(.leftMouseDown)
        click(.leftMouseUp)
        assert(!panel.isKeyWindow, "a click made the rail's panel key")
        assert(!panel.becomesKeyOnlyIfNeeded, "the click's setting outlived it")

        assert(!panel.canBecomeKey)
        panel.keyboardWanted = true   // a card asks for it (`takeKeyboard`)
        assert(panel.canBecomeKey)
        panel.orderOut(nil)
        print("Keyboard checks passed: the rail's panel not key at launch or after a click, key only when a card asks")
        exit(0)
    }

    @MainActor static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)   // as Pulse runs: no Dock icon
        let launch = Launch()
        app.delegate = launch
        app.run()
    }
}

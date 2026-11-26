import AppKit

/// The rail's panel. It takes the keyboard only while a card asks for it (`keyboardWanted`, set by `takeKeyboard`): the
/// pet's composer, or the agents card its shortcut opened. Otherwise keys stay with the app you're typing in, at launch
/// too, where AppKit makes the first window that can become key the key window (`_sendFinishLaunchingNotification`).
final class OverlayPanel: NSPanel {
    var keyboardWanted = false
    override var canBecomeKey: Bool { keyboardWanted }
    /// AppKit makes a nonactivating panel key on a mouse-down before it asks `canBecomeKey` (seen in a real-window test),
    /// so a click while no card wants the keyboard makes the panel key only for a view that needs it, which none does.
    override func sendEvent(_ event: NSEvent) {
        let keep = [.leftMouseDown, .rightMouseDown, .otherMouseDown].contains(event.type) && !isKeyWindow && !keyboardWanted
        if keep { becomesKeyOnlyIfNeeded = true }
        super.sendEvent(event)
        if keep { becomesKeyOnlyIfNeeded = false }
    }
    /// AppKit keeps a window's top below the menu bar. A glide's box and a rail tucked into the top must pass it: what
    /// lies past the usable screen is masked instead (the panel was held 274 pt short mid-glide before).
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

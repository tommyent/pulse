import SwiftUI
import Carbon.HIToolbox
import Combine
import os
#if canImport(PulseCore)
import PulseCore
#endif
/// One line per drop and per landing: how a drag went, read with
/// `/usr/bin/log show --last 5m --predicate 'subsystem == "io.github.tommyent.pulse" AND category == "rail"'`.
private let railLog = Logger(subsystem: "io.github.tommyent.pulse", category: "rail")
private func describe(_ f: CGRect) -> String { String(format: "(%.0f,%.0f %.0fx%.0f)", f.minX, f.minY, f.width, f.height) }

extension Bundle {
    /// Packaged app keeps Pulse_Pulse.bundle in Contents/Resources, where SPM's
    /// generated Bundle.module accessor never looks; .module still covers dev builds.
    static let pulseResources: Bundle =
        Bundle.main.resourceURL.flatMap { Bundle(url: $0.appendingPathComponent("Pulse_Pulse.bundle")) } ?? .module
}

@MainActor private final class LaunchDelegate: NSObject, NSApplicationDelegate {
    private static let oldestTested = OperatingSystemVersion(majorVersion: 14, minorVersion: 6, patchVersion: 1)
    private static let warningKey = "dismissedUnsupportedMacOSWarning"

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard !ProcessInfo.processInfo.isOperatingSystemAtLeast(Self.oldestTested),
              !UserDefaults.standard.bool(forKey: Self.warningKey) else { return }
        RunLoop.main.perform(inModes: [.default]) {
            MainActor.assumeIsolated {
                let alert = NSAlert()
                let version = Self.oldestTested
                alert.messageText = "Unsupported macOS version"
                alert.informativeText = "The oldest macOS version tested with this build is \(version.majorVersion).\(version.minorVersion).\(version.patchVersion). You can continue using Pulse."
                alert.addButton(withTitle: "Continue")
                NSApp.activate()
                alert.runModal()
                UserDefaults.standard.set(true, forKey: Self.warningKey)
            }
        }
    }
}

@main
struct PulseApp: App {
    @NSApplicationDelegateAdaptor(LaunchDelegate.self) private var launchDelegate
    @StateObject private var state: AppState
    private let overlay: OverlayController
    private let batteryAlerts: BatteryAlerts

    static let menuBarIcon: NSImage? = PulseMenuBarIcon.make(from: Bundle.pulseResources)

    init() {
        let replaceBundleID: String
        switch PulseLaunchPolicy.evaluate(bundleIdentifier: Bundle.main.bundleIdentifier) {
        case let .run(id):
            replaceBundleID = id
        case let .refuseInert(message):
            fputs("\(message)\n", stderr)
            Foundation.exit(1)
        }
        // Set the application so AppKit panels and SwiftUI presentations share one appearance.
        NSApplication.shared.appearance = NSAppearance(named: .darkAqua)
        // A write to a Codex child that just exited raises SIGPIPE, which would kill Pulse silently.
        // Ignored, the write throws EPIPE instead and the existing error paths report it.
        signal(SIGPIPE, SIG_IGN)
        // single instance: a new launch replaces only a running instance with the exact same bundle ID
        for app in NSWorkspace.shared.runningApplications
        where app.bundleIdentifier == replaceBundleID
            && app.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            app.forceTerminate()
        }
        let state = AppState()
        _state = StateObject(wrappedValue: state)   // the pet's folder waits for its first use: no Documents prompt at launch
        ThemeStore.shared.start(state)
        overlay = OverlayController(state: state)
        batteryAlerts = BatteryAlerts(state: state)
        BreakController.shared.attach(state)
        AgentsMonitor.shared.attach(state)
        InboxMonitor.shared.attach(state)
        Updates.shared.startIfAllowed()
        NSApplication.shared.setActivationPolicy(.accessory)   // no Dock icon
    }

    var body: some Scene {
        MenuBarExtra {
            menuBarPopover.pulsePresentation(state, hidesWindowShadow: true)
        } label: {
            MenuBarIcon(overlay: overlay)
        }
        .menuBarExtraStyle(.window)
        // The panel's window follows its content both ways. Left to itself it only grows: rows that got shorter (a Groove
        // theme to Gloss, a finish, an account turned off) left the panel floating in a window as tall as before.
        .windowResizability(.contentSize)

        Settings {
            settings.pulsePresentation(state)
        }
        .defaultSize(width: SettingsPane.sidebarWidth + 1 + SettingsPane.paneWidth, height: SettingsPane.initialHeight)
        .windowResizability(.contentMinSize)
    }

    @ViewBuilder private var menuBarPopover: some View {
        let popover = MenuBarPopover(state: state)
        if #available(macOS 15, *) {
            popover.containerBackground(.clear, for: .window)
        } else {
            popover
        }
    }

    @ViewBuilder private var settings: some View {
        let settings = SettingsView(state: state)
        if #available(macOS 15, *) {
            settings.windowResizeBehavior(.enabled)
                .containerBackground(for: .window) { SettingsBackground(state: state) }
        } else {
            settings.background { SettingsBackground(state: state) }
        }
    }
}

/// The menu bar icon. It also hands its right-click menu (`OverlayController.iconMenu`) the way to Settings, which only
/// a view has.
private struct MenuBarIcon: View {
    @Environment(\.openSettings) private var openSettings
    let overlay: OverlayController

    var body: some View {
        Group {
            if let icon = PulseApp.menuBarIcon {
                Image(nsImage: icon)
                    .renderingMode(PulseStorage.isPreview ? .original : .template)
            } else {
                Image(systemName: "waveform.path.ecg")
            }
        }
        .onAppear { overlay.openSettings = { showSettings(openSettings) } }
    }
}

/// The panel is rarely key, and a first click on a non-key window only makes it key: the rail's drag would need a
/// second click. Accepting the first mouse lets that first click reach the overlay too.
final class OverlayHostingView: NSHostingView<AnyView> {
    convenience init<Content: View>(rootView: Content) {
        self.init(rootView: AnyView(rootView))
    }

    required init(rootView: AnyView) {
        // Set the hosting presentation, so default text and AppKit-backed semantic colors agree.
        super.init(rootView: AnyView(rootView.modifier(ThemeScheme())))
    }

    required init?(coder: NSCoder) {
        super.init(coder: coder)
        rootView = AnyView(rootView.modifier(ThemeScheme()))
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

/// A menu item that runs a closure. The item holds it (as its represented object): its target is weak.
@MainActor private final class MenuAction: NSObject {
    private let run: () -> Void
    private init(_ run: @escaping () -> Void) { self.run = run }
    @objc private func fire() { run() }

    static func item(_ title: String, _ run: @escaping () -> Void) -> NSMenuItem {
        let action = MenuAction(run)
        let item = NSMenuItem(title: title, action: #selector(fire), keyEquivalent: "")
        item.target = action
        item.representedObject = action
        return item
    }

    static var quit: NSMenuItem { item("Quit \(PulseStorage.appName)") { NSApp.terminate(nil) } }
}

/// CADisplayLink calls an Objective-C selector; this hands each frame to a closure.
private final class FrameTicker: NSObject {
    var onFrame: (CADisplayLink) -> Void = { _ in }
    @objc func frame(_ link: CADisplayLink) { onFrame(link) }
}

@MainActor
final class OverlayController {
    private let panel: OverlayPanel
    private let state: AppState
    private var cancellables: Set<AnyCancellable> = []
    private var pinned: CGPoint?
    private var dockScreen: NSScreen?
    private var contentSize = CGSize(width: 68, height: 148)
    private var dragStart: (mouse: CGPoint, origin: CGPoint)?
    private var throwing = ThrowTracker()
    /// While a drop glides, SwiftUI moves the rings into the new layout and the panel is a box that fits both layouts,
    /// the content centred in it.
    private var flight: (glide: RailGlide, box: CGSize, time: CFTimeInterval?)?
    private var flightLink: CADisplayLink?
    /// While a hover grows or shrinks the rail, or a break's countdown comes or goes, the panel is a box with room for
    /// both sizes and SwiftUI animates the content inside it; the panel fits the content again once the spring is done.
    private let morph = MorphPlacement()
    private var morphEnd: DispatchWorkItem?
    private var morphUntil = DispatchTime.now()
    private var dropping = false   // a drop's own collapse rides its glide, not a morph
    private var peekWatch: Timer?
    private let ticker = FrameTicker()
    private var railFrame = CGRect.zero
    private var cardFrame = CGRect.zero
    private var pillFrame = CGRect.zero   // a break's countdown; stale once it ends, so read only during one
    private var localClickMonitor: Any?
    private var globalClickMonitor: Any?
    var openSettings: (() -> Void)?   // from the menu bar icon's view
    private var voiceKey: HotKey?
    private var voiceGesture = VoiceShortcutGesture()
    private var agentsKey: HotKey?
    private var cardKeyMonitor: Any?   // ↑ ↓ Return Esc while the agents card's shortcut has it open
    private var keyboardLender: NSRunningApplication?   // the app in front when that shortcut took the keyboard

    /// The agents card's shortcut. A combination that can't be registered is said in Settings › Agents, not in an alert:
    /// the ring and its card work without it.
    private func bindAgentsKey(_ combo: HotKeyCombo?, note: String?) {
        agentsKey = nil   // unregister before registering its replacement
        guard PulseFlavor.current.isRealApp else { AgentsMonitor.shared.shortcutNote = nil; return }
        AgentsMonitor.shared.shortcutNote = note
        guard let combo else { return }
        agentsKey = HotKey(combo)
        agentsKey?.onPress = { [weak self] in self?.state.toggleAgentsCard() }
        if agentsKey == nil {
            AgentsMonitor.shared.shortcutNote = "Pulse couldn't register \(combo.label). Another app may be using it. Choose another one here."
        }
    }

    /// A card takes the keyboard: the pet's composer, or the agents card its shortcut opened. Pulse becomes the active
    /// app (an accessory app activating shows no Dock or menu change) and the panel the key window. The app that was
    /// in front is noted, so the keyboard can go back to it.
    private func takeKeyboard() {
        let front = NSWorkspace.shared.frontmostApplication
        if front != .current { keyboardLender = front }   // Pulse already in front: the app noted before stands
        panel.keyboardWanted = true
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
    }

    /// That card closed: the keyboard goes back (`keyboardAfterCard`). `otherCardHolds`: the other such card is open
    /// and keeps it.
    private func returnKeyboard(otherCardHolds: Bool) {
        let lender = keyboardLender
        if !otherCardHolds {
            keyboardLender = nil
            panel.keyboardWanted = false
        }
        switch keyboardAfterCard(pulseActive: NSApp.isActive, otherCardHolds: otherCardHolds,
                                 ownWindowIsKey: NSApp.keyWindow?.styleMask.contains(.titled) == true,
                                 lenderRunning: lender?.isTerminated == false) {
        case .nothing: break
        case .lender:
            panel.resignKey()
            if let lender {
                NSApp.yieldActivation(to: lender)
                lender.activate()
            }
        case .deactivate:
            panel.resignKey()
            NSApp.deactivate()
        }
    }

    /// The card its shortcut opened takes the keyboard, as the pet's composer does, without a text field: the four
    /// keys are read here. When it closes, the keyboard goes back to the app that had it.
    private func agentsCardKeyboard(_ on: Bool) {
        if let cardKeyMonitor { NSEvent.removeMonitor(cardKeyMonitor) }
        cardKeyMonitor = nil
        if on {
            takeKeyboard()
            cardKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
                let keys: [Int: AgentCardSelection.Key] = [kVK_UpArrow: .up, kVK_DownArrow: .down, kVK_Return: .enter,
                                                           kVK_ANSI_KeypadEnter: .enter, kVK_Escape: .escape]
                guard let key = keys[Int(event.keyCode)],
                      event.modifierFlags.intersection([.command, .control, .option]).isEmpty else { return event }
                MainActor.assumeIsolated { AgentsMonitor.shared.key(key) }
                return nil   // the card's own: not passed on
            }
        } else {
            returnKeyboard(otherCardHolds: state.petVisible)
        }
    }

    /// A held shortcut mutes only capture on release, so Codex can still answer aloud.
    private func bindVoiceKey(_ combo: HotKeyCombo?) {
        cancelVoiceKey()
        voiceKey = nil   // unregister before registering its replacement
        guard PulseFlavor.current.isRealApp else { state.petVisible = false; return }
        // Hidden, the pet's call ends, the shortcut is free for other apps and running work finishes without new work.
        CodexPetSession.shared.hidden = combo == nil
        guard let combo else {
            state.petVisible = false
            return
        }
        voiceKey = HotKey(combo)
        if voiceKey == nil {
            // Enter outside GCD's serial main queue so a modal cannot delay microphone mute.
            RunLoop.main.perform(inModes: [.default]) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self, self.voiceKey == nil, self.state.voiceHotKey == combo, self.state.showsPet else { return }
                    let alert = NSAlert()
                    alert.messageText = "Voice shortcut unavailable"
                    alert.informativeText = "Pulse couldn't register \(combo.label). Choose another shortcut in Settings → Codex pet. You can still use the waveform button to start or end a call."
                    alert.addButton(withTitle: "OK")
                    NSApp.activate(ignoringOtherApps: true)
                    alert.runModal()
                }
            }
        }
        voiceKey?.onPress = { [weak self] in
            guard let self else { return }
            let session = CodexPetSession.shared
            let action = voiceGesture.keyDown(at: ProcessInfo.processInfo.systemUptime,
                                               voiceActive: session.voiceState != .off, muted: session.muted)
            applyVoiceKey(action)
        }
        voiceKey?.onRelease = { [weak self] in
            guard let self else { return }
            applyVoiceKey(voiceGesture.keyUp(at: ProcessInfo.processInfo.systemUptime))
        }
    }

    private func applyVoiceKey(_ action: VoiceShortcutGesture.Action?) {
        let session = CodexPetSession.shared
        switch action {
        case .start, .unmute:
            session.muted = false
            if action == .start {
                state.cardVisible = false
                state.petVisible = true
                session.startVoice()
            }
        case .mute: session.muted = true
        case .end: session.stopVoice()
        case nil: break
        }
    }

    private func cancelVoiceKey() {
        // If a held call fails and auto-retries, capture stays muted until a new explicit press.
        if voiceGesture.cancel() { CodexPetSession.shared.muted = true }
    }

    private func mouseDown(_ event: NSEvent) {
        guard NSApp.modalWindow == nil else { return }   // a click in an approval alert is not a click away from the pet
        let point = CGPoint(x: event.locationInWindow.x, y: panel.frame.height - event.locationInWindow.y)
        if event.window === panel {
            if state.tuckedAway { return }   // the sliver and the band beside it are the handle: inside
            // a click on a peeking rail brings it out for good; one in a card it opened (the pet's) doesn't
            if state.peeking, railFrame.contains(point) { state.tuckedBinding.wrappedValue = false }
        }
        // a click on the countdown must not collapse the rail: the pill would move off the pointer before mouse-up
        if event.window !== panel || overlayClickIsOutside(point, in: CGRect(origin: .zero, size: panel.frame.size),
                                                          rail: railFrame, card: cardShown ? cardFrame : nil)
            && !(BreakController.shared.phase.isCountdown && pillFrame.contains(point)) {
            state.collapseOverlay()
        }
    }

    /// A right-click or Control-click on the menu bar icon opens Pulse's own menu, with Quit: SwiftUI's MenuBarExtra has
    /// no such click of its own. True when it took the click.
    private func iconMenu(_ event: NSEvent) -> Bool {
        guard event.type == .rightMouseDown || (event.type == .leftMouseDown && event.modifierFlags.contains(.control)),
              let window = event.window, window.className.contains("StatusBar"), let openSettings else { return false }
        let menu = NSMenu()
        menu.autoenablesItems = false   // or AppKit enables every item that has a target
        let show = MenuAction.item("Show rings on desktop") { [state] in state.persisted.showOverlay.toggle() }
        show.state = state.persisted.showOverlay ? .on : .off
        let tucked = state.tuckedBinding
        let minimize = MenuAction.item("Minimize rings to edge") { tucked.wrappedValue.toggle() }
        minimize.state = tucked.wrappedValue ? .on : .off
        minimize.isEnabled = state.persisted.showOverlay
        let updates = MenuAction.item("Check for Updates…") { Updates.shared.checkForUpdates() }
        updates.isEnabled = Updates.shared.canCheckForUpdates
        menu.items = [show, minimize, .separator(), MenuAction.item("Settings…", openSettings),
                      MenuAction.item("About \(PulseStorage.appName)") { AboutPulse.show() }, updates,
                      .separator(), MenuAction.quit]
        menu.popUp(positioning: nil, at: CGPoint(x: window.frame.minX, y: window.frame.minY - 4), in: nil)
        return true
    }

    /// A right-click or Control-click on the rail opens a menu with how much of it shows, pausing or resuming breaks, for
    /// when the cup isn't on it, and Quit. True when it took the click.
    private func railMenu(_ event: NSEvent) -> Bool {
        guard event.type == .rightMouseDown || (event.type == .leftMouseDown && event.modifierFlags.contains(.control)),
              event.window === panel, NSApp.modalWindow == nil, !state.tuckedAway, !state.dragging else { return false }
        let point = CGPoint(x: event.locationInWindow.x, y: panel.frame.height - event.locationInWindow.y)
        guard railFrame.contains(point) else { return false }
        let menu = NSMenu()
        for (title, view) in RailView.choices {
            let item = MenuAction.item(title) { [state] in state.persisted.railView = view }
            item.state = state.persisted.railView == view ? .on : .off
            menu.addItem(item)
        }
        let breaks = BreakController.shared
        if breaks.settings.enabled {
            menu.addItem(.separator())
            if let until = breaks.pausedUntil, until > Date() {
                menu.addItem(.sectionHeader(title: "Breaks paused until \(pauseEnd(until))"))
                menu.addItem(MenuAction.item("Resume breaks") { breaks.pauseBreaks(for: nil) })
            } else {
                let pause = NSMenuItem(title: "Pause breaks", action: nil, keyEquivalent: ""), lengths = NSMenu()
                addPauses(to: lengths)
                pause.submenu = lengths
                menu.addItem(pause)
            }
        }
        menu.addItem(.separator())
        menu.addItem(MenuAction.quit)
        open(menu, beside: CGRect(origin: point, size: .zero))
        return true
    }

    /// A card, or the agents pop-up, is beside the rail: its frame is inside for clicks and hover.
    private var cardShown: Bool { state.cardVisible || state.petVisible || !AgentsMonitor.shared.popup.isEmpty }

    /// Content grows away from the selected edge; never move it under an active drag.
    private func contentSized(_ size: CGSize) {
        guard size.width > 1, size.height > 1 else { return }
        contentSize = size
        guard let frame = restingFrame() else { return }
        if let box = morph.dock?.box {
            guard !box.contains(frame) else { return }   // the box has room: SwiftUI puts it at its spot
            return endMorph()   // grown past it (a card opened mid-morph): fit the panel now
        }
        if var f = flight {   // the glide lands on it; the box keeps room for the old layout too
            f.glide.target = frame
            f.glide.slack = state.tuckedAway ? 0 : 16   // a tuck stops at its spot: further in, the sliver would vanish
            f.box = CGSize(width: max(f.box.width, frame.width + 32), height: max(f.box.height, frame.height + 32))
            flight = f
            return
        }
        guard panel.frame != frame else { return }
        place(frame, display: false)
    }

    /// Where the panel rests for the current content: docked at its edge, or tucked past it. nil while dragging.
    private func restingFrame() -> CGRect? {
        let screenID = dockScreen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber
        let liveScreen = NSScreen.screens.first {
            ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber) == screenID
        }
        guard !state.dragging, let screen = liveScreen ?? panel.screen ?? NSScreen.main else { return nil }
        dockScreen = screen
        let bounds = screen.visibleFrame
        // `pinned` stays where the rail was dropped: read back from a frame the screen's end had clamped, it would move
        // a rail in a corner out of it once a hover or card grew it
        let frame = state.dock.frame(size: contentSize,
                                     anchor: pinned ?? CGPoint(x: bounds.midX, y: bounds.midY),
                                     in: bounds)
        return state.tuckedAway ? state.dock.tucked(frame, in: bounds) : frame
    }

    /// Moves the panel. Whatever lies past the screen's usable area (a tucked rail, a glide pressing on the edge) is masked
    /// away, so it never shows under the transparent menu bar, through the Dock or on a neighbouring display.
    private func place(_ target: CGRect, display: Bool = true) {
        if panel.frame != target { panel.setFrame(target, display: display) }
        let frame = panel.frame   // what the window really got
        guard let view = panel.contentView, let screen = dockScreen ?? panel.screen else { return }
        // dragged freely it may cross onto another display; at rest, tucked or gliding it belongs to its docking one
        let areas = state.dragging ? NSScreen.screens.map(\.visibleFrame) : [screen.visibleFrame]
        guard let parts = visibleParts(of: frame, in: areas) else { view.layer?.mask = nil; return }
        let mask = view.layer?.mask as? CAShapeLayer ?? CAShapeLayer()
        let path = CGMutablePath()
        for part in parts { path.addRect(flippedRect(of: part, in: frame)) }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mask.frame = CGRect(origin: .zero, size: frame.size)   // not view.bounds: see flippedRect
        mask.path = path   // empty when the panel is off its display altogether: hidden, not unmasked
        CATransaction.commit()
        view.layer?.mask = mask
    }

    /// Where the pointer counts as on the rail, for hover exits, the peek watch and a landing alike: the panel, plus while
    /// peeking the 4 pt between it and the screen's edge, where the sliver was.
    private var peekArea: CGRect { state.peeking ? visiblePanel.insetBy(dx: -6, dy: -6) : visiblePanel.insetBy(dx: 1, dy: 1) }

    /// While peeking, the pointer is watched rather than hover events trusted: exits are ignored mid-glide, and a pointer
    /// resting where the sliver was may never enter the peeked panel at all.
    private func watchPeek(_ peeking: Bool) {
        peekWatch?.invalidate()
        peekWatch = nil
        guard peeking else { return }
        peekWatch = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                // a card the keyboard opened has no pointer on it: it ends with the card, like the pet's
                guard let self, !self.state.gliding, !self.state.dragging, !self.state.petVisible, !self.state.agentsByKeyboard else { return }
                if !self.peekArea.contains(NSEvent.mouseLocation) { self.state.collapseOverlay() }   // ends the peek
            }
        }
    }

    /// The part of the panel on screen, where the pointer can be on it.
    private var visiblePanel: CGRect {
        // mid-morph the panel is a box with room to spare: the content is where it rests
        let shown = morph.shown(contentSize, panel: panel.frame)
        guard let screen = dockScreen ?? panel.screen else { return shown }
        let visible = shown.intersection(screen.visibleFrame)
        return visible.isNull ? shown : visible
    }

    /// A hover or a break's countdown changed: make the panel a box the content can grow or shrink in, at the spot it
    /// rests at, for `seconds`. Runs as the change is made (the publisher fires before SwiftUI applies it), so the box is
    /// laid out before the animation starts.
    private func beginMorph(for seconds: Double = hoverSeconds() * 1.3 + 0.05) {
        guard !dropping, !state.dragging, flight == nil, state.persisted.tucked != true, !state.peeking,
              !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let screen = dockScreen ?? panel.screen else { return }
        if morph.dock == nil {
            let bounds = screen.visibleFrame, anchor = pinned ?? CGPoint(x: bounds.midX, y: bounds.midY)
            // the whole edge's length, and room past the widest card beside the rail
            let room = state.dock.isVertical ? CGSize(width: panel.frame.width + 420, height: bounds.height)
                                             : CGSize(width: bounds.width, height: panel.frame.height + 420)
            let box = state.dock.frame(size: room, anchor: anchor, in: bounds)
            guard box.contains(panel.frame) else { return }   // not at its spot (mid-glide, pulled out): as before
            morph.dock = (state.dock, anchor, bounds, box)
            (panel.contentView as? OverlayHostingView)?.sizingOptions = []
            place(box)
            panel.contentView?.layoutSubtreeIfNeeded()   // the content at its spot in the box before anything draws
        }
        guard morph.dock != nil else { return }   // ended during that layout
        // a shorter change meanwhile (the hover ending as the × takes the countdown away) doesn't cut a longer one short
        morphUntil = max(morphUntil, .now() + seconds)
        let end = DispatchWorkItem { [weak self] in self?.endMorph() }
        morphEnd?.cancel()   // only now: a hover that the layout set off may have scheduled its own, shorter end
        morphEnd = end
        DispatchQueue.main.asyncAfter(deadline: morphUntil, execute: end)
    }

    /// The cup's menu: pause breaks for a while or indefinitely, or resume them.
    private func showBreakMenu(at cup: CGRect, openSettings: @escaping () -> Void) {
        let breaks = BreakController.shared, menu = NSMenu()
        menu.autoenablesItems = false
        if let until = breaks.pausedUntil, until > Date() {
            menu.addItem(.sectionHeader(title: "Breaks paused until \(pauseEnd(until))"))
            menu.addItem(MenuAction.item("Resume breaks") { breaks.pauseBreaks(for: nil) })
            menu.addItem(.separator())
            menu.addItem(.sectionHeader(title: "Pause from now"))
        } else {
            menu.addItem(.sectionHeader(title: "Pause breaks"))
        }
        addPauses(to: menu)
        menu.addItem(.separator())
        menu.addItem(MenuAction.item("Break settings…", openSettings))
        open(menu, beside: cup)
    }

    private func addPauses(to menu: NSMenu) {
        for (title, seconds) in [("30 minutes", 1800.0), ("1 hour", 3600), ("2 hours", 7200), ("Indefinitely", .infinity)] {
            menu.addItem(MenuAction.item(title) { BreakController.shared.pauseBreaks(for: seconds) })
        }
    }

    /// Opens a menu beside `item`, a spot on the rail, into the screen. The rail stays open while it's up (the pointer
    /// leaves the panel to reach it), and Pulse isn't activated, so the app being typed in keeps the keyboard.
    private func open(_ menu: NSMenu, beside item: CGRect) {
        // The menu's top-left on screen: clear of the rail, lined up with the item along it. Both frames are in the
        // panel's flipped coordinates.
        func onScreen(_ r: CGRect) -> CGRect {
            CGRect(x: panel.frame.minX + r.minX, y: panel.frame.maxY - r.maxY, width: r.width, height: r.height)
        }
        let c = onScreen(item), rail = onScreen(railFrame), size = menu.size
        let corner = switch state.dock {
        case .right: CGPoint(x: rail.minX - size.width - 6, y: c.maxY)
        case .left: CGPoint(x: rail.maxX + 6, y: c.maxY)
        case .top: CGPoint(x: c.maxX - size.width, y: rail.minY - 6)
        case .bottom: CGPoint(x: c.maxX - size.width, y: rail.maxY + 6 + size.height)
        }
        state.menuOpen = true
        menu.popUp(positioning: nil, at: corner, in: nil)   // returns once the menu closes
        state.menuOpen = false
        // after the chosen item has run: if the pointer left the rail meanwhile, it collapses as it would have
        DispatchQueue.main.async { [weak self] in
            guard let self, !self.state.petVisible, !self.state.agentsByKeyboard, !self.peekArea.contains(NSEvent.mouseLocation) else { return }
            self.state.collapseOverlay()
        }
    }

    /// The panel fits its content again, which sits exactly where it was: nothing moves on screen. `frame` is where it
    /// fits now; by default where it rests.
    private func endMorph(at frame: CGRect? = nil) {
        morphEnd?.cancel()
        morphEnd = nil
        morphUntil = .now()
        guard morph.dock != nil else { return }
        morph.dock = nil
        if let frame = frame ?? restingFrame() { place(frame) }
        panel.contentView?.layoutSubtreeIfNeeded()
        (panel.contentView as? OverlayHostingView)?.sizingOptions = .standardBounds
    }

    /// The pointer in screen coordinates; the gesture's own locations move with the panel, which a landing resizes.
    private func drag() {
        let mouse = NSEvent.mouseLocation
        if dragStart == nil {
            endMorph()   // picked up mid-growth: the panel fits the rail before it follows the pointer
            if let flight { land(CGRect(x: flight.glide.center.first - contentSize.width / 2, y: flight.glide.center.second - contentSize.height / 2,
                                        width: contentSize.width, height: contentSize.height), caught: true) }   // caught mid-glide
            dragStart = (mouse, panel.frame.origin)
            state.dragging = true
        }
        guard let start = dragStart else { return }
        throwing.add(mouse, at: ProcessInfo.processInfo.systemUptime)
        // a tucked rail pulled out by its sliver comes out with the pointer; it stays tucked in state until the drop
        place(CGRect(origin: CGPoint(x: start.origin.x + mouse.x - start.mouse.x, y: start.origin.y + mouse.y - start.mouse.y),
                     size: panel.frame.size))
    }

    private func drop() {
        guard dragStart != nil else { return }
        let mouse = NSEvent.mouseLocation
        dockScreen = NSScreen.screens.first { $0.frame.contains(mouse) } ?? panel.screen ?? NSScreen.main
        throwing.add(mouse, at: ProcessInfo.processInfo.systemUptime)
        let velocity = throwing.velocity(at: ProcessInfo.processInfo.systemUptime)
        var edge = state.dock, tuck = false
        if let screen = dockScreen {
            let landing = DockEdge.landing(from: mouse, velocity: velocity, current: state.dock, in: screen.visibleFrame,
                                           display: screen.frame)
            pinned = landing.point
            edge = landing.edge
            tuck = landing.tuck
            UserDefaults.standard.set([landing.point.x, landing.point.y], forKey: "railAnchor")
        }
        railLog.notice("drop at \(String(format: "%.0f,%.0f", mouse.x, mouse.y), privacy: .public) v \(String(format: "%.0f,%.0f", velocity.dx, velocity.dy), privacy: .public) \(self.state.dock.rawValue, privacy: .public) -> \(edge.rawValue, privacy: .public)\(tuck ? " tucked" : "", privacy: .public)")
        dragStart = nil
        throwing = ThrowTracker()
        // Keep ring clicks suppressed until the mouse-up event has finished dispatching.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.state.dragging = false
            let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion   // a plain, immediate move
            self.dropping = true
            withAnimation(still ? nil : .spring(morphSpring)) {
                self.state.persisted.dock = edge
                self.state.collapseOverlay()
                self.state.tuckedBinding.wrappedValue = tuck
            }
            self.dropping = false
            self.settle(velocity: velocity, spring: tuck ? tuckSpring : railSpring())
        }
    }

    /// Moves the rail to where it rests now: docked, or tucked into its edge. On `spring` (a drop's is the bouncy
    /// one), starting at `velocity`; under Reduce Motion at once (a drop) or with a crossfade (`fade`: tucking, peeking).
    private func settle(velocity: CGVector = .zero, fade: Bool = false, spring: Spring = tuckSpring) {
        guard !state.dragging else { return }   // the drop settles it
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, flight == nil {
            guard let target = restingFrame(), target != panel.frame else { return }   // a drop already moved it
            guard fade else {
                contentSized(contentSize)
                panel.saveFrame(usingName: "PulseOverlay")
                return
            }
            NSAnimationContext.runAnimationGroup({ $0.duration = 0.1; panel.animator().alphaValue = 0 }) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.contentSized(self.contentSize)
                    self.panel.saveFrame(usingName: "PulseOverlay")
                    NSAnimationContext.runAnimationGroup { $0.duration = 0.1; self.panel.animator().alphaValue = 1 }
                }
            }
            return
        }
        if flight == nil {
            // mid-morph (a countdown's hold) the panel is the box: let it go at the rail's own spot first, or the glide
            // would start from the box, keep it as its target and land back on it, untucked
            if morph.dock != nil { endMorph(at: morph.shown(contentSize, panel: panel.frame)) }
            let start = panel.frame
            // the fastest flicks (9000 pt/s in recorded drags) only overshoot further: 3200 pt/s already feels immediate
            let cap = min(1, 3200 / max(1, hypot(velocity.dx, velocity.dy)))
            flight = (RailGlide(center: AnimatablePair(start.midX, start.midY), velocity: AnimatablePair(velocity.dx * cap, velocity.dy * cap),
                                target: start, edge: state.dock, spring: spring, slack: state.tuckedAway ? 0 : 16),
                      CGSize(width: start.width + 32, height: start.height + 32), nil)
            // only the glide sizes the panel meanwhile: no window resize from Auto Layout before the box catches up
            (panel.contentView as? OverlayHostingView)?.sizingOptions = []
            // the landing display's clock: the panel's own link never fires while it is off every display, where a drag
            // can leave it, and then the rail would never land
            flightLink = (dockScreen ?? panel.screen ?? NSScreen.main)?.displayLink(target: ticker, selector: #selector(FrameTicker.frame(_:)))
            flightLink?.add(to: .main, forMode: .common)
            state.gliding = true   // hover waits: the box sliding under a still pointer would expand the rail mid-flight
        }
        contentSized(contentSize)   // a first target; a new layout's size moves it when it arrives
    }

    private func glide(_ link: CADisplayLink) {
        guard var f = flight else { return }
        let dt = f.time.map { min(link.timestamp - $0, 1.0 / 30) } ?? 0
        f.time = link.timestamp
        guard !f.glide.step(dt) else { return land(f.glide.target) }
        flight = f
        place(CGRect(x: f.glide.center.first - f.box.width / 2, y: f.glide.center.second - f.box.height / 2,
                     width: f.box.width, height: f.box.height))
    }

    private func land(_ frame: CGRect, caught: Bool = false) {
        railLog.notice("land \(describe(frame), privacy: .public) after \(String(format: "%.2f", self.flight?.glide.elapsed ?? 0), privacy: .public) s from \(describe(self.panel.frame), privacy: .public)")
        state.gliding = false
        flight = nil
        flightLink?.invalidate()
        flightLink = nil
        place(frame)
        (panel.contentView as? OverlayHostingView)?.sizingOptions = .standardBounds
        panel.saveFrame(usingName: "PulseOverlay")
        guard !caught else { return }   // the drag that caught it decides the rest
        switch hoverAfterLanding(pointerInside: peekArea.contains(NSEvent.mouseLocation), tuckedAway: state.tuckedAway,
                                 keyboardCard: state.petVisible || state.agentsByKeyboard) {
        case .collapse: state.collapseOverlay()   // ends a peek the pointer left mid-glide
        case .hover: state.hoveringOverlay = true
        case .leave: break
        }
    }

    init(state: AppState) {
        self.state = state
        panel = OverlayPanel(
            contentRect: NSRect(x: 0, y: 0, width: 68, height: 148),
            styleMask: [.nonactivatingPanel, .fullSizeContentView, .borderless],
            backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.isMovableByWindowBackground = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        let hosting = OverlayHostingView(rootView: OverlayView(state: state,
            onSize: { [weak self] size in self?.contentSized(size) },
            onDrag: { [weak self] in self?.drag() },
            onDrop: { [weak self] in self?.drop() },
            onRailFrame: { [weak self] in self?.railFrame = $0 },
            onCardFrame: { [weak self] in self?.cardFrame = $0 },
            onPillFrame: { [weak self] in self?.pillFrame = $0 },
            onBreakMenu: { [weak self] cup, openSettings in self?.showBreakMenu(at: cup, openSettings: openSettings) },
            // the same area the peek watch and a landing use, so no path ends a peek the others would keep
            pointerInside: { [weak self] in self.map { $0.peekArea.contains(NSEvent.mouseLocation) } ?? false },
            morph: morph))
        panel.contentView = hosting
        hosting.wantsLayer = true   // the mask that hides what lies past the screen edge
        ticker.onFrame = { [weak self] link in MainActor.assumeIsolated { self?.glide(link) } }
        // The saved frame itself: the panel takes only its origin now, keeping its 68×148 placeholder size until its content
        // is laid out, and a spot read off that would sit half the difference away (120 pt for a 308 pt top rail).
        let saved = UserDefaults.standard.string(forKey: "NSWindow Frame PulseOverlay")?.split(separator: " ").compactMap { Double($0) } ?? []
        if panel.setFrameUsingName("PulseOverlay"), saved.count >= 4, saved[2] > 50 {
            let frame = CGRect(x: saved[0], y: saved[1], width: saved[2], height: saved[3])
            // where it was dropped; the frame's own spot is off if Pulse quit while the rail was grown (or mid-morph)
            let dropped = UserDefaults.standard.array(forKey: "railAnchor") as? [Double] ?? []
            pinned = dropped.count == 2 ? CGPoint(x: dropped[0], y: dropped[1]) : state.dock.anchor(of: frame)
            // the display the rail's own band is on: a tucked panel mostly hangs past its edge, maybe onto another display
            let band = state.dock.railPoint(of: frame)
            dockScreen = NSScreen.screens.first { $0.frame.contains(band) } ?? panel.screen
        }
        panel.setFrameAutosaveName("PulseOverlay")
        // A frame saved while a card widened the panel would otherwise keep the rail off its edge
        // until its size next changed: place it from the content's own size now.
        contentSized(hosting.fittingSize)

        let clicks: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .otherMouseDown]
        localClickMonitor = NSEvent.addLocalMonitorForEvents(matching: clicks) { [weak self] event in
            let taken = MainActor.assumeIsolated {
                self?.mouseDown(event)
                return self.map { $0.iconMenu(event) || $0.railMenu(event) } ?? false
            }
            return taken ? nil : event // Let the clicked control or window receive its event.
        }
        globalClickMonitor = NSEvent.addGlobalMonitorForEvents(matching: clicks) { [weak self] _ in
            MainActor.assumeIsolated { self?.state.collapseOverlay() }
        }

        // no receive(on:): the box has to be in place as the hover changes, before SwiftUI lays the change out
        state.$hoveringOverlay.removeDuplicates().dropFirst()
            .sink { [weak self] _ in self?.beginMorph() }
            .store(in: &cancellables)
        // the same as another view is picked in the rail's menu, and as a ring joins or leaves a rail of only what needs you
        state.$persisted.map(\.railView).removeDuplicates().dropFirst()
            .sink { [weak self] _ in self?.beginMorph() }
            .store(in: &cancellables)
        state.$railItems.removeDuplicates().dropFirst()
            .sink { [weak self] _ in if self?.state.persisted.railView == .needsYou { self?.beginMorph() } }
            .store(in: &cancellables)
        // the same as a break's countdown comes or goes: a leaving view stays where the panel last laid it out, so a
        // panel that shrank or moved at once would carry the pill off with it
        BreakController.shared.$phase.map(\.isCountdown).removeDuplicates().dropFirst()
            .sink { [weak self] _ in self?.beginMorph(for: countdownSpring.settlingDuration + 0.05) }
            .store(in: &cancellables)

        // while the pet card holds the keyboard Pulse is the active app; switching to another app closes it. The same
        // for the agents card its shortcut opened
        NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in
                guard let self, self.state.petVisible || self.state.agentsByKeyboard else { return }
                self.state.collapseOverlay()
            }
            .store(in: &cancellables)

        NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in
                guard let self else { return }
                self.contentSized(self.contentSize)
            }
            .store(in: &cancellables)

        // tucking from the menu, peeking out and back: the rail slides on the same spring
        state.$persisted.map(\.tucked).removeDuplicates()
            .combineLatest(state.$peeking.removeDuplicates())
            .dropFirst()   // both start with their current values; act on changes
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.settle(fade: true) }
            .store(in: &cancellables)
        state.$peeking.removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.watchPeek($0) }
            .store(in: &cancellables)
        // a card on a tucked rail (the voice shortcut opens the pet's) needs the rail out: it peeks until the card closes
        state.$petVisible.combineLatest(state.$cardVisible)
            .receive(on: RunLoop.main)
            .sink { [weak self] pet, card in
                guard let self, pet || card, self.state.tuckedAway else { return }
                self.state.peeking = true
            }
            .store(in: &cancellables)

        // the pet composer needs key status; a nonactivating panel gets it without activating Pulse
        state.$petVisible
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] visible in
                CodexPetSession.shared.cardOpen = visible   // closed, an idle Codex stops after a while
                guard let self else { return }
                // typing needs key status; closed, the keyboard goes back to whatever the user was in
                if visible { self.takeKeyboard() } else { self.returnKeyboard(otherCardHolds: self.state.agentsByKeyboard) }
            }
            .store(in: &cancellables)

        CodexPetSession.shared.$voiceState
            .removeDuplicates()
            .sink { [weak self] voice in
                if voice == .off { self?.cancelVoiceKey() }
            }
            .store(in: &cancellables)

        // before the voice shortcut's own binding below: a combination moved from this one to that one is free by then
        typealias Shortcut = (combo: HotKeyCombo?, note: String?)
        state.$persisted.combineLatest(AgentsMonitor.shared.$rexFound)
            .map { (saved: AppState.Persisted, rexFound: Bool) -> Shortcut in saved.agentsShortcut(rexFound: rexFound) }
            .removeDuplicates { (a: Shortcut, b: Shortcut) -> Bool in a.combo == b.combo && a.note == b.note }
            .receive(on: RunLoop.main)
            .sink { [weak self] (shortcut: Shortcut) in self?.bindAgentsKey(shortcut.combo, note: shortcut.note) }
            .store(in: &cancellables)
        state.$agentsByKeyboard
            .removeDuplicates()
            .dropFirst()   // nothing to hand back at launch
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.agentsCardKeyboard($0) }
            .store(in: &cancellables)

        state.$persisted
            .map { $0.showPet == false || !$0.showOverlay ? nil : $0.voiceHotKey ?? .voiceDefault }   // the rings column hides the pet too
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] combo in self?.bindVoiceKey(combo) }
            .store(in: &cancellables)

        state.$persisted
            .map { ($0.alwaysOnTop, $0.showOverlay) }
            .removeDuplicates(by: ==)
            .receive(on: RunLoop.main)
            .sink { [panel] alwaysOnTop, showOverlay in
                panel.level = alwaysOnTop ? .floating : .normal
                if showOverlay { panel.orderFront(nil) } else { panel.orderOut(nil) }
            }
            .store(in: &cancellables)
    }

    deinit {
        if let localClickMonitor { NSEvent.removeMonitor(localClickMonitor) }
        if let globalClickMonitor { NSEvent.removeMonitor(globalClickMonitor) }
        if let cardKeyMonitor { NSEvent.removeMonitor(cardKeyMonitor) }
        peekWatch?.invalidate()   // the run loop would keep a repeating timer after its controller is gone
    }
}

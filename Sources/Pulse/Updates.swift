import AppKit
import Combine
import Sparkle
import SwiftUI
#if canImport(PulseCore)
import PulseCore
#endif

/// Sparkle's standard updater: the feed and the public key are in Info.plist, and Sparkle asks on the second launch
/// whether to check automatically. Pulse has no Dock icon, so a scheduled update alert would open behind other
/// windows; while one is up Pulse joins the Dock with a badge (Sparkle's gentle reminders for background apps).
final class Updates: NSObject, SPUStandardUserDriverDelegate {
    static let shared = Updates()
    private var _controller: SPUStandardUpdaterController?

    var isStarted: Bool { _controller != nil }

    static func allowsUpdater(flavor: PulseFlavor = .current) -> Bool { PulseFlavor.current.isRealApp && flavor.isRealApp }

    /// Starts Sparkle only when allowed (real app bundle only). Returns true if started or already running.
    @discardableResult
    func startIfAllowed(flavor: PulseFlavor = .current) -> Bool {
        guard Self.allowsUpdater(flavor: flavor) else { return false }
        if _controller == nil {
            _controller = SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: nil,
                                                       userDriverDelegate: self)
        }
        return true
    }

    var canCheckForUpdatesPublisher: AnyPublisher<Bool, Never> {
        guard Self.allowsUpdater(), let updater = _controller?.updater else {
            return Just(false).eraseToAnyPublisher()
        }
        return updater.publisher(for: \.canCheckForUpdates).eraseToAnyPublisher()
    }

    var canCheckForUpdates: Bool { _controller?.updater.canCheckForUpdates ?? false }

    func checkForUpdates(flavor: PulseFlavor = .current) {
        guard Self.allowsUpdater(flavor: flavor), let controller = _controller else { return }
        controller.checkForUpdates(nil)
    }
    var supportsGentleScheduledUpdateReminders: Bool { true }

    func standardUserDriverWillHandleShowingUpdate(_ handleShowingUpdate: Bool, forUpdate update: SUAppcastItem,
                                                   state: SPUUserUpdateState) {
        NSApp.setActivationPolicy(.regular)
        if !state.userInitiated { NSApp.dockTile.badgeLabel = "1" }
    }

    func standardUserDriverDidReceiveUserAttention(forUpdate update: SUAppcastItem) {
        NSApp.dockTile.badgeLabel = ""
    }

    func standardUserDriverWillFinishUpdateSession() {
        NSApp.setActivationPolicy(.accessory)
    }
}

/// Version and build details for About Pulse and the Settings footer. Test builds carry their commit in Info.plist
/// (`PulseCommit`, written by package.sh), so two test builds of one version can be told apart.
enum AboutPulse {
    static func build(_ info: [String: Any]) -> String {
        let build = info["CFBundleVersion"] as? String ?? "?"
        return (info["PulseCommit"] as? String).map { "\(build), \($0)" } ?? build
    }

    static func line(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:], includeBuild: Bool = true,
                     preview: Bool = PulseStorage.isPreview) -> String {
        let app = info["CFBundleName"] as? String ?? (preview ? "Pulse Preview" : "Pulse")
        guard let version = info["CFBundleShortVersionString"] as? String else { return "\(app) (development build)" }
        let name = "\(app) \(version)"
        return includeBuild ? "\(name) (\(build(info)))" : name
    }

    static func bugReport(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:],
                          macOS: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion,
                          preview: Bool = PulseStorage.isPreview) -> String {
        "\(line(info, preview: preview)), macOS \(macOS.majorVersion).\(macOS.minorVersion).\(macOS.patchVersion)"
    }

    @MainActor static func show(preview: Bool = PulseStorage.isPreview) {
        NSApp.activate()   // an accessory app: without this the panel can open behind the front app
        var options: [NSApplication.AboutPanelOptionKey: Any] = [
            .applicationName: preview ? "Pulse Preview" : "Pulse",
            .version: build(Bundle.main.infoDictionary ?? [:]),
        ]
        if preview {
            options[.credits] = NSAttributedString(
                string: "Preview build — sample usage data only. Live accounts, updates, shortcuts, Pushover, and the Codex pet are off.")
        }
        NSApp.orderFrontStandardAboutPanel(options: options)
    }
}

/// Menu bar icon: monochrome template for Pulse; amber-tinted waveform with a small "P" badge for Pulse Preview
/// so the two menu bar items are unmistakable at a glance in both light and dark menu bars.
enum PulseMenuBarIcon {
    static let previewAmber = NSColor(srgbRed: 0.90, green: 0.49, blue: 0.0, alpha: 1.0)

    static func make(from bundle: Bundle, preview: Bool = PulseStorage.isPreview) -> NSImage? {
        guard let url = bundle.url(forResource: "Resources/pulse", withExtension: "svg"),
              let base = NSImage(contentsOf: url) else { return nil }
        return make(base: base, preview: preview)
    }

    static func make(base: NSImage, preview: Bool = PulseStorage.isPreview) -> NSImage {
        let size = NSSize(width: 18, height: 18)
        if !preview {
            base.isTemplate = true
            base.size = size
            return base
        }
        let marked = NSImage(size: size, flipped: false) { rect in
            // Draw the waveform slightly up-left so the bottom-right "P" badge never obscures the pulse peak.
            let iconRect = NSRect(x: 0, y: 1, width: 16, height: 16)
            let tinted = NSImage(size: iconRect.size, flipped: false) { r in
                base.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1)
                previewAmber.setFill()
                r.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: iconRect, from: .zero, operation: .sourceOver, fraction: 1)

            // Bottom-right amber "P" badge with crisp white letter.
            let badge = NSRect(x: 9.5, y: 0.5, width: 8, height: 8)
            let pill = NSBezierPath(roundedRect: badge, xRadius: 2.2, yRadius: 2.2)
            previewAmber.setFill()
            pill.fill()
            let attrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 6.5, weight: .bold),
                .foregroundColor: NSColor.white,
            ]
            let letter = NSString(string: "P")
            let textSize = letter.size(withAttributes: attrs)
            letter.draw(at: NSPoint(x: badge.midX - textSize.width / 2,
                                    y: badge.midY - textSize.height / 2 + 0.2),
                        withAttributes: attrs)
            return true
        }
        marked.isTemplate = false
        return marked
    }
}

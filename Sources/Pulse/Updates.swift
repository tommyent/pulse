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

    static func allowsUpdater(preview: Bool = PulseStorage.isPreview) -> Bool { !preview }

    /// Starts Sparkle only when allowed (never in Pulse Preview). Returns true if started or already running.
    @discardableResult
    func startIfAllowed(preview: Bool = PulseStorage.isPreview) -> Bool {
        guard Self.allowsUpdater(preview: preview) else { return false }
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

    func checkForUpdates(preview: Bool = PulseStorage.isPreview) {
        guard Self.allowsUpdater(preview: preview), let controller = _controller else { return }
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

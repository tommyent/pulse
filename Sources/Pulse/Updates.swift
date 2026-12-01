import AppKit
import Sparkle
import SwiftUI

/// Sparkle's standard updater: the feed and the public key are in Info.plist, and Sparkle asks on the second launch
/// whether to check automatically. Pulse has no Dock icon, so a scheduled update alert would open behind other
/// windows; while one is up Pulse joins the Dock with a badge (Sparkle's gentle reminders for background apps).
final class Updates: NSObject, SPUStandardUserDriverDelegate {
    static let shared = Updates()
    private(set) lazy var controller = SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: nil,
                                                                    userDriverDelegate: self)

    func checkForUpdates() { controller.checkForUpdates(nil) }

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

    static func line(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:], includeBuild: Bool = true) -> String {
        guard let version = info["CFBundleShortVersionString"] as? String else { return "Pulse (development build)" }
        let name = "Pulse \(version)"
        return includeBuild ? "\(name) (\(build(info)))" : name
    }

    static func bugReport(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:],
                          macOS: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion) -> String {
        "\(line(info)), macOS \(macOS.majorVersion).\(macOS.minorVersion).\(macOS.patchVersion)"
    }

    @MainActor static func show() {
        NSApp.activate()   // an accessory app: without this the panel can open behind the front app
        NSApp.orderFrontStandardAboutPanel(options: [.version: build(Bundle.main.infoDictionary ?? [:])])
    }
}

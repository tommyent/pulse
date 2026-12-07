import AppKit
import Combine
import SwiftUI
import SystemConfiguration
import UniformTypeIdentifiers
import os
#if canImport(PulseCore)
import PulseCore
#endif
private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "battery")

/// Low and critical battery alerts: Pulse's own panel and sound, never Notification Center, where they get lost.
@MainActor
final class BatteryAlerts {
    private let state: AppState
    private var latch = BatteryAlertLatch()
    private var panel: NSPanel?
    private var sound: NSSound?
    private var cancellables: Set<AnyCancellable> = []

    init(state: AppState) {
        self.state = state
        BatteryMonitor.shared.$reading
            .combineLatest(state.$persisted.map(\.battery).removeDuplicates())
            .receive(on: DispatchQueue.main)
            .sink { [weak self] reading, settings in self?.update(reading, settings) }
            .store(in: &cancellables)
    }

    private func update(_ reading: BatteryReading?, _ settings: BatterySettings) {
        if reading?.onAC != false || !settings.alerts { close() }   // plugged in: the alert has done its job
        guard let level = latch.update(reading, settings), settings.alerts, let reading else { return }
        show(level, reading, settings)
    }

    private func show(_ level: BatteryLevel, _ reading: BatteryReading, _ settings: BatterySettings) {
        close()
        let critical = level == .critical
        log.notice("alert: \(critical ? "critical" : "low", privacy: .public) at \(reading.percent)%\(reading.simulated ? " (simulated)" : "", privacy: .public)")
        let title = Self.title(level, reading)
        panel = AlertPanel.show(BatteryAlertView(level: level) { [weak self] in self?.close() }, announcing: title, state: state)

        sound = BatterySounds.sound(critical ? settings.criticalSound : settings.lowSound)
        sound?.loops = critical ? settings.criticalLoops : settings.lowLoops
        sound?.play()

        if critical, settings.pushover, Pushover.configured {
            let message = "\(SCDynamicStoreCopyComputerName(nil, nil) as String? ?? "Your Mac") is at \(reading.percent)%"
                + (reading.minutesLeft.map { " with about \(batteryTimeLeft($0)) left" } ?? "") + ". Plug it in."
            Task { if let error = await Self.push(title: title, message: message) { log.error("pushover: \(error, privacy: .public)") } }
        }
    }

    private func close() {
        sound?.stop()
        sound = nil
        panel?.close()   // orderOut alone would keep it in the app's window list
        panel = nil
    }

    static func title(_ level: BatteryLevel, _ reading: BatteryReading) -> String {
        "Battery \(level == .critical ? "critical" : "low"): \(reading.percent)%"
    }

    /// nil when Pushover took it; otherwise why not. Never includes the keys.
    static func push(
        title: String,
        message: String,
        flavor: PulseFlavor = .current,
        readEnv: () -> String? = { try? String(contentsOf: Pushover.envFile, encoding: .utf8) },
        send: (URLRequest) async -> (Data, URLResponse)? = { try? await ProviderHTTP.session.data(for: $0) }
    ) async -> String? {
        guard PulseFlavor.current.isRealApp && flavor.isRealApp else { return flavor.isPreview ? "Pushover is off in Pulse Preview" : "Pushover is off outside Pulse" }
        guard let text = readEnv(),
              let req = Pushover.request(title: title, message: message, keys: Pushover.keys(from: text))
        else { return "No PUSHOVER_USER and PUSHOVER_TOKEN in ~/.config/pushover.env" }
        guard let (data, resp) = await send(req), let http = resp as? HTTPURLResponse
        else { return "Couldn't reach Pushover" }
        if http.statusCode == 200 { return nil }
        let errors = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["errors"] as? [String]
        return "Pushover said \(errors?.joined(separator: "; ") ?? "HTTP \(http.statusCode)")"
    }
}

/// macOS's alert sounds, ~/Library/Sounds, and files imported into Pulse's own folder.
enum BatterySounds {
    static let folder = (PulseStorage.appDirectory() ?? FileManager.default.temporaryDirectory.appending(path: "pulse-inert")).appending(path: "Sounds")
    private static let folders: [URL] = {
        if PulseFlavor.current.isInert {
            return [folder, URL(filePath: "/System/Library/Sounds")]
        }
        return [folder, FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Sounds"),
                URL(filePath: "/System/Library/Sounds")]
    }()

    /// By name, imported ones first, so an import named like a system sound replaces it.
    static func all() -> [(name: String, url: URL)] {
        var seen = Set<String>()
        return folders.flatMap { dir in
            ((try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? [])
                .filter { UTType(filenameExtension: $0.pathExtension)?.conforms(to: .audio) == true }
                .map { (name: $0.deletingPathExtension().lastPathComponent, url: $0) }
        }
        .filter { seen.insert($0.name).inserted }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// A sound that went missing falls back to the default, so a critical alert is never silent by accident.
    static func sound(_ name: String?) -> NSSound? {
        guard let name else { return nil }
        let sounds = all()
        let url = sounds.first { $0.name == name }?.url ?? sounds.first { $0.name == BatterySettings().criticalSound }?.url
        return url.flatMap { NSSound(contentsOf: $0, byReference: true) }
    }

    struct ImportResult: Equatable {
        var added: [String] = []
        var replaced: [String] = []
        var rejected: [String] = []

        var message: String {
            var parts: [String] = []
            if !added.isEmpty { parts.append("Added \(added.joined(separator: ", "))") }
            if !replaced.isEmpty { parts.append("Replaced \(replaced.joined(separator: ", "))") }
            var text = parts.isEmpty ? "" : parts.joined(separator: "; ") + ". Choose under Low sound or Critical sound."
            if !rejected.isEmpty {
                let bad = "Couldn't import \(rejected.joined(separator: ", "))."
                text = text.isEmpty ? bad : "\(text) \(bad)"
            }
            return text
        }
    }

    /// Copies the chosen files in; reports added, replaced, and unplayable files.
    static func importFiles(_ urls: [URL], into directory: URL = folder, appSupport: URL? = nil) -> ImportResult {
        guard PulseFlavor.current.isRealApp || !PulseStorage.isInRealFolder(directory, appSupport: appSupport) else {
            return ImportResult(rejected: urls.map(\.lastPathComponent))
        }
        let fm = FileManager.default
        try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
        var result = ImportResult()
        for url in urls {
            let target = directory.appending(path: url.lastPathComponent)
            let soundName = target.deletingPathExtension().lastPathComponent
            if url.standardizedFileURL == target.standardizedFileURL {
                result.replaced.append(soundName)
                continue
            }
            guard NSSound(contentsOf: url, byReference: true) != nil else {
                result.rejected.append(url.lastPathComponent)
                continue
            }
            let existed = fm.fileExists(atPath: target.path)
            if existed { try? fm.removeItem(at: target) }   // re-importing a name replaces the old copy
            if (try? fm.copyItem(at: url, to: target)) != nil {
                if existed { result.replaced.append(soundName) } else { result.added.append(soundName) }
            } else {
                result.rejected.append(url.lastPathComponent)
            }
        }
        return result
    }

    private static var preview: NSSound?
    /// Plays once; a second press stops it.
    static func togglePreview(_ name: String?) {
        if preview?.isPlaying == true { preview?.stop(); preview = nil; return }
        preview = sound(name)
        preview?.play()
    }
}

struct BatteryAlertView: View {
    @ObservedObject private var battery = BatteryMonitor.shared
    let level: BatteryLevel
    let dismiss: () -> Void

    var body: some View {
        let reading = battery.reading
        AlertCard(help: "Closes this alert and stops its sound. It also closes when the Mac is plugged in.", dismiss: dismiss) {
            Image(systemName: level == .critical ? "battery.0percent" : "battery.25percent")
                .font(.system(size: 40, weight: .medium))
                .foregroundStyle(level.color)
                .accessibilityHidden(true)
            Text(level == .critical ? "Battery critical" : "Battery low")
                .font(.title2.weight(.semibold))
                .foregroundStyle(Color.primary)
            Text(reading.map { "\($0.percent)%" } ?? "—")
                .font(.system(size: 44, weight: .bold).monospacedDigit())
                .foregroundStyle(level == .critical ? Color.red : Color.primary)
            Text((reading?.minutesLeft.map { "About \(batteryTimeLeft($0)) left. " } ?? "")
                 + "Plug in your Mac before it goes to sleep.")
                .font(.body)
                .multilineTextAlignment(.center)
                .foregroundStyle(.pulseSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

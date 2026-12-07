// Run from the project:
// SPARKLE=.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-arm64_x86_64
// swiftc -F "$SPARKLE" -Xlinker -rpath -Xlinker "$SPARKLE" Sources/PulseCore/*.swift \
//   $(find Sources/Pulse -name "*.swift" ! -name PulseApp.swift) Checks/PreviewChecks.swift -o /tmp/pulse-preview-check && /tmp/pulse-preview-check
import AppKit
import Foundation
import ServiceManagement
import SwiftUI

extension Bundle {
    static let pulseResources = Bundle(path: URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .appending(path: "Sources/Pulse").path)!
}

final class OverlayHostingView<Content: View>: NSHostingView<Content> {}

@main enum PreviewChecks {
    static func main() async {
        await MainActor.run {
            _ = NSApplication.shared
            checkFlavorAndPaths()
            checkLaunchPolicy()
            checkInertOutsideBundle()
            checkMicrophoneOff()
            checkHotKeyAndShortcuts()
            checkUpdaterOff()
            checkLoginItemOff()
            checkRexOffAndSimulatedQuiet()
            checkFreshStartDefaults()
            checkFolderStoresRefuseRealRoot()
            checkVisualMarks()
        }
        await checkRealCallerAuthorityAndRefusal()
        await checkProvidersAndPushoverOff()
        await checkInertProvidersAndKeychainOff()
        await checkDirectAdaptersAndPetOff()
        print("Preview checks passed: three-state flavor (real/preview/inert), launch policy, process-bound real-folder refusal, fresh-start defaults, folder-store guards, direct adapter/pet/voice refusal, inert bare-binary guards (paths, save, fetch/keychain, poll, mic), isolated Application Support path, mock providers, quiet stand-in agents, Sparkle/LoginItem/HotKey/Pushover off, and amber icon/About marks")
    }

    // Requirements 1, 2, 6: single three-state bundle-ID flavor check and shared Application Support path helper.
    @MainActor static func checkFlavorAndPaths() {
        assert(Bundle.main.bundleIdentifier == nil, "PreviewChecks must run as an unbundled binary")
        assert(PulseStorage.realBundleIdentifier == "io.github.tommyent.pulse")
        assert(PulseStorage.previewBundleIdentifier == "io.github.tommyent.pulse.preview")
        assert(PulseFlavor.current == .inert, "unbundled binary must resolve to .inert, got \(PulseFlavor.current)")
        assert(PulseFlavor.resolve(bundleIdentifier: "io.github.tommyent.pulse") == .real,
               "real bundle ID must resolve to .real")
        assert(PulseFlavor.resolve(bundleIdentifier: "io.github.tommyent.pulse.preview") == .preview,
               "preview bundle ID must resolve to .preview")
        assert(PulseFlavor.resolve(bundleIdentifier: nil) == .inert,
               "nil bundle ID must resolve to .inert")
        assert(PulseFlavor.resolve(bundleIdentifier: "com.example.other") == .inert,
               "unrelated bundle ID must resolve to .inert")
        assert(PulseStorage.isPreview(bundleIdentifier: "io.github.tommyent.pulse.preview") == true,
               "preview bundle ID must be recognized as preview")
        assert(PulseStorage.isPreview(bundleIdentifier: "io.github.tommyent.pulse") == false,
               "real bundle ID must not be recognized as preview")
        assert(PulseStorage.isPreview(bundleIdentifier: nil) == false,
               "nil bundle ID must not be recognized as preview")
        assert(PulseStorage.isPreview(bundleIdentifier: "com.example.other") == false,
               "unrelated bundle ID must not be recognized as preview")

        let base = URL(filePath: "/tmp/pulse-app-support-check")
        let realAppDir = PulseStorage.appDirectory(flavor: .real, appSupport: base)
        let previewAppDir = PulseStorage.appDirectory(flavor: .preview, appSupport: base)
        let inertAppDir = PulseStorage.appDirectory(flavor: .inert, appSupport: base)
        assert(realAppDir?.path == "/tmp/pulse-app-support-check/Pulse",
               "real appDirectory must be 'Pulse', got: \(String(describing: realAppDir?.path))")
        assert(previewAppDir?.path == "/tmp/pulse-app-support-check/Pulse Preview",
               "preview appDirectory must be 'Pulse Preview', got: \(String(describing: previewAppDir?.path))")
        assert(inertAppDir == nil,
               "inert appDirectory must be nil so unbundled code never targets Application Support/Pulse, got: \(String(describing: inertAppDir?.path))")

        // PulseCLI still resolves the real folder via PulseStorage.directory(preview: false).
        let previewDir = PulseStorage.directory(preview: true, appSupport: base)
        let realDir = PulseStorage.directory(preview: false, appSupport: base)
        assert(previewDir.path == "/tmp/pulse-app-support-check/Pulse Preview",
               "preview directory must be 'Pulse Preview', got: \(previewDir.path)")
        assert(realDir.path == "/tmp/pulse-app-support-check/Pulse",
               "real directory must be 'Pulse', got: \(realDir.path)")
        assert(previewDir != realDir, "preview and real Application Support directories must differ")
    }
    // Item 2 (Finding 3): PulseApp.init replaces only exact matching recognized bundle IDs and refuses inert launches.
    @MainActor static func checkLaunchPolicy() {
        assert(PulseLaunchPolicy.evaluate(bundleIdentifier: "io.github.tommyent.pulse")
            == .run(replaceBundleIdentifier: "io.github.tommyent.pulse"),
               "real bundle ID must replace only real Pulse")
        assert(PulseLaunchPolicy.evaluate(bundleIdentifier: "io.github.tommyent.pulse.preview")
            == .run(replaceBundleIdentifier: "io.github.tommyent.pulse.preview"),
               "preview bundle ID must replace only Pulse Preview")
        assert(PulseLaunchPolicy.evaluate(bundleIdentifier: nil)
            == .refuseInert(message: PulseLaunchPolicy.inertMessage),
               "nil bundle ID must refuse inert launch and never fall back to real Pulse")
        assert(PulseLaunchPolicy.evaluate(bundleIdentifier: "com.example.other")
            == .refuseInert(message: PulseLaunchPolicy.inertMessage),
               "unknown bundle ID must refuse inert launch and never replace real Pulse")
    }

    // Item 3 (Finding 6): MicrophoneWatch.isCallActive/isAppRecording stay off outside .real without starting MicrophoneWatch.shared.
    @MainActor static func checkMicrophoneOff() {
        var micTouched = false
        assert(MicrophoneWatch.isCallActive(flavor: .preview, check: { micTouched = true; return true }) == false,
               "preview must report no call without touching MicrophoneWatch.shared")
        assert(MicrophoneWatch.isAppRecording(flavor: .preview, check: { micTouched = true; return true }) == false,
               "preview must report no recording without touching MicrophoneWatch.shared")
        assert(MicrophoneWatch.isCallActive(flavor: .inert, check: { micTouched = true; return true }) == false,
               "inert must report no call without touching MicrophoneWatch.shared")
        assert(MicrophoneWatch.isAppRecording(flavor: .inert, check: { micTouched = true; return true }) == false,
               "inert must report no recording without touching MicrophoneWatch.shared")
        assert(MicrophoneWatch.isCallActive(flavor: .real, check: { micTouched = true; return true }) == false,
               "caller .real must still report no call outside real app without touching MicrophoneWatch.shared")
        assert(MicrophoneWatch.isAppRecording(flavor: .real, check: { micTouched = true; return true }) == false,
               "caller .real must still report no recording outside real app without touching MicrophoneWatch.shared")
        assert(!micTouched, "MicrophoneWatch.shared must never be invoked outside .real")
        var settings = AgentSettings()
        settings.holdDuringCalls = true
        let hold = AgentHold.current(settings, now: .now, locked: false, onBreak: false, voiceCall: false,
                                     pausedUntil: nil,
                                     microphone: { MicrophoneWatch.isCallActive(flavor: .preview, check: { micTouched = true; return true }) })
        assert(hold == nil && !micTouched, "AgentsMonitor call-hold must act as no call in preview without touching MicrophoneWatch")
    }

    // Inert bare-binary guarantees: no real paths, no fs probe, cannot save, no poll, no Keychain/system hooks.
    @MainActor static func checkInertOutsideBundle() {
        let fm = FileManager.default
        let scratch = fm.temporaryDirectory.appending(path: "pulse-inert-save-check-\(UUID().uuidString)")
        try! fm.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: scratch) }

        // 1. Bare AppState() resolves no state/snapshots path, makes no fs probe, and schedules no poll.
        var bareFsProbed = false
        var barePollScheduled = false
        let bare = AppState(
            fileExists: { _ in bareFsProbed = true; return false },
            schedulePoll: { _ in barePollScheduled = true }
        )
        assert(bare.flavor == .inert, "bare AppState() must be .inert, got \(bare.flavor)")
        assert(bare.storageDirectory == nil && bare.stateURL == nil && bare.snapshotsURL == nil,
               "bare AppState() must resolve no real state or snapshots path: dir=\(String(describing: bare.storageDirectory)) state=\(String(describing: bare.stateURL)) snaps=\(String(describing: bare.snapshotsURL))")
        assert(!bareFsProbed, "bare AppState() must reject before any fileExists probe")
        assert(!ThemeStore.shared.folder.path.contains("Application Support/Pulse"),
               "ThemeStore.shared must never target Application Support/Pulse in a bare binary: \(ThemeStore.shared.folder.path)")
        assert(!BatterySounds.folder.path.contains("Application Support/Pulse"),
               "BatterySounds.folder must never target Application Support/Pulse in a bare binary: \(BatterySounds.folder.path)")
        assert(!barePollScheduled && bare.didStartPoll == false, "bare AppState() must never start the live poll")

        // 2. Writing to state.persisted cannot save anywhere; inert with explicit directory rejects BEFORE fileExists.
        bare.persisted.dock = .left
        bare.persisted.showOverlay = false
        assert(bare.saveCount == 0, "bare AppState() must never save when state.persisted changes (saveCount=\(bare.saveCount))")

        var inertDirFsProbed = false
        var inertPollScheduled = false
        let scratchInert = AppState(
            flavor: .inert,
            directory: scratch,
            fileExists: { _ in inertDirFsProbed = true; return false },
            schedulePoll: { _ in inertPollScheduled = true }
        )
        assert(!inertDirFsProbed, "inert AppState with a directory must reject before any fileExists probe")
        assert(scratchInert.storageDirectory == nil && scratchInert.stateURL == nil && scratchInert.snapshotsURL == nil,
               "inert AppState with a directory must resolve no storage URLs")
        scratchInert.persisted.dock = .left
        scratchInert.persisted.showOverlay = false
        let written = (try? fm.contentsOfDirectory(atPath: scratch.path)) ?? []
        assert(scratchInert.saveCount == 0 && written.isEmpty,
               "inert AppState must never write files anywhere (saveCount=\(scratchInert.saveCount), files=\(written))")
        assert(!inertPollScheduled && scratchInert.didStartPoll == false, "inert AppState must never start the live poll")

        // 3. Keychain, HotKey, Sparkle, LoginItem, and Pushover are all inert by default (fakes prevent real OS calls on regression).
        var claudeKeychainTouched = false
        let claudeCreds = ClaudeKeychain.shared.credentials(
            newestModified: { claudeKeychainTouched = true; return Date() },
            readSecret: { claudeKeychainTouched = true; return nil }
        )
        let claudeCredsForced = ClaudeKeychain.shared.credentials(
            flavor: .real,
            newestModified: { claudeKeychainTouched = true; return Date() },
            readSecret: { claudeKeychainTouched = true; return nil }
        )
        assert(!claudeKeychainTouched && claudeCreds == nil && claudeCredsForced == nil,
               "ClaudeKeychain.credentials must never touch Keychain in an unbundled binary (default or flavor: .real)")

        var pulseKeychainTouched = false
        let kcRead = Keychain.read("pulse-inert-probe", lookup: { _ in pulseKeychainTouched = true; return "leaked" })
        let kcSave = Keychain.save("pulse-inert-probe", "x", write: { _, _ in pulseKeychainTouched = true; return true })
        Keychain.delete("pulse-inert-probe", remove: { _ in pulseKeychainTouched = true })
        let kcReadForced = Keychain.read("pulse-inert-probe", flavor: .real, lookup: { _ in pulseKeychainTouched = true; return "leaked" })
        let kcSaveForced = Keychain.save("pulse-inert-probe", "x", flavor: .real, write: { _, _ in pulseKeychainTouched = true; return true })
        Keychain.delete("pulse-inert-probe", flavor: .real, remove: { _ in pulseKeychainTouched = true })
        assert(!pulseKeychainTouched && kcRead == nil && kcSave == false && kcReadForced == nil && kcSaveForced == false,
               "Keychain.read/save/delete must never touch Keychain in an unbundled binary (default or flavor: .real)")

        assert(HotKey(.voiceDefault) == nil && HotKey(.voiceDefault, flavor: .real) == nil,
               "HotKey must return nil in an unbundled binary (default or flavor: .real)")
        assert(Updates.allowsUpdater() == false && Updates.allowsUpdater(flavor: .real) == false,
               "Updates.allowsUpdater must be false in an unbundled binary (default or flavor: .real)")

        var pushoverEnvRead = false
        let pushoverConfigured = Pushover.configured(readEnv: {
            pushoverEnvRead = true
            return "PUSHOVER_USER=u\nPUSHOVER_TOKEN=t"
        })
        let pushoverForced = Pushover.configured(flavor: .real, readEnv: {
            pushoverEnvRead = true
            return "PUSHOVER_USER=u\nPUSHOVER_TOKEN=t"
        })
        assert(!pushoverEnvRead && pushoverConfigured == false && pushoverForced == false,
               "Pushover.configured must never read pushover.env in an unbundled binary (default or flavor: .real)")
        let inertLogin = LoginItemController()
        inertLogin.refresh()
        inertLogin.setEnabled(true)
        assert(inertLogin.flavor == .inert && inertLogin.status == .notRegistered && inertLogin.errorMessage == nil,
               "default LoginItemController must stay inert and never touch SMAppService in an unbundled binary")
    }

    // Item 1 & Item 5 (Findings 1 & 5): caller-forced `.real` outside the real app bundle, symlinked synthetic real folder refusal,
    // and injected non-real directory + fetch continuing to work for tests.
    static func checkRealCallerAuthorityAndRefusal() async {
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory.appending(path: "pulse-authority-check-\(UUID().uuidString)")
        let synthBase = tmp.appending(path: "AppSupport")
        let synthReal = synthBase.appending(path: "Pulse")
        let synthPreview = synthBase.appending(path: "Pulse Preview")
        let symlinkAlias = tmp.appending(path: "alias-to-real")
        let scratchDir = tmp.appending(path: "injected-scratch")
        try! fm.createDirectory(at: synthReal, withIntermediateDirectories: true)
        try! fm.createDirectory(at: scratchDir, withIntermediateDirectories: true)
        try! fm.createSymbolicLink(at: symlinkAlias, withDestinationURL: synthReal)
        defer { try? fm.removeItem(at: tmp) }

        // Write corrupt JSON into synthetic real folder to prove Persisted.load & AppState write ZERO unreadable backups there.
        let corruptBytes = Data("{corrupt-state".utf8)
        let synthStateURL = synthReal.appending(path: "state.json")
        try! corruptBytes.write(to: synthStateURL)

        // Canonical real-folder detection follows symlinks and nested paths.
        assert(PulseStorage.isInRealFolder(synthReal, appSupport: synthBase) == true,
               "synthetic real folder must be recognized as real folder")
        assert(PulseStorage.isInRealFolder(symlinkAlias, appSupport: synthBase) == true,
               "symlink to synthetic real folder must be recognized as real folder")
        assert(PulseStorage.isInRealFolder(symlinkAlias.appending(path: "nested/state.json"), appSupport: synthBase) == true,
               "non-existent child inside symlinked real folder must be recognized as real folder")
        assert(PulseStorage.isInRealFolder(synthPreview, appSupport: synthBase) == false,
               "synthetic preview folder must not be classified as real folder")
        // Predicate-only proof: a synthetic appSupport base adds to protected roots and never exempts the true real folder.
        let trueRealRoot = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appending(path: "Pulse")
        assert(PulseStorage.isInRealFolder(trueRealRoot, appSupport: synthBase) == true,
               "supplying a synthetic appSupport base must never exempt the true real Pulse folder")
        assert(PulseStorage.isInRealFolder(trueRealRoot.appending(path: "state.json"), appSupport: synthBase) == true,
               "supplying a synthetic appSupport base must never exempt a file inside the true real Pulse folder")

        // Neg 1a: caller passes flavor: .real in bare check binary with NO directory and NO fetch.
        let defaultFetchCalled = LockedFlag()
        let neg1a = await MainActor.run { () -> (AppState, Bool, Bool) in
            var fsProbed = false
            var pollScheduled = false
            let state = AppState(
                flavor: .real,
                appSupport: synthBase,
                fileExists: { _ in fsProbed = true; return false },
                defaultFetch: { id, _ in
                    defaultFetchCalled.set()
                    return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                           health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
                },
                schedulePoll: { _ in pollScheduled = true }
            )
            state.persisted.dock = .left
            return (state, fsProbed, pollScheduled)
        }
        await neg1a.0.refreshAll(manual: true)
        await MainActor.run {
            assert(neg1a.0.storageDirectory == nil && neg1a.0.stateURL == nil && neg1a.0.snapshotsURL == nil,
                   "caller .real with no directory outside real bundle must get no storage path")
            assert(!neg1a.1, "caller .real with no directory outside real bundle must not probe fileExists")
            assert(!neg1a.2 && neg1a.0.didStartPoll == false,
                   "caller .real outside real bundle must never schedule the live poll")
            assert(neg1a.0.saveCount == 0, "caller .real with no directory outside real bundle must never save")
        }
        assert(!defaultFetchCalled.value,
               "caller .real with no fetch outside real bundle must never reach default live fetch")

        // Neg 1b: Persisted.load & AppState refuse synthetic real folder (directly and via symlink) without writing any backup.
        await MainActor.run {
            let directLoad = AppState.Persisted.load(from: synthStateURL, appSupport: synthBase)
            let aliasLoad = AppState.Persisted.load(from: symlinkAlias.appending(path: "state.json"), appSupport: synthBase)
            let filesAfterLoad = (try? FileManager.default.contentsOfDirectory(atPath: synthReal.path)) ?? []
            assert(!directLoad.canReplace && !aliasLoad.canReplace,
                   "Persisted.load must refuse real folder and symlinked real folder outside real process")
            assert(filesAfterLoad == ["state.json"],
                   "Persisted.load must write zero unreadable backups in refused real folder: \(filesAfterLoad)")
        }
        for claimed: PulseFlavor in [.real, .preview] {
            let fetchSpy = LockedFlag()
            let refused = await MainActor.run { () -> (AppState, Bool) in
                var pollScheduled = false
                let state = AppState(
                    flavor: claimed,
                    directory: symlinkAlias,
                    appSupport: synthBase,
                    defaultFetch: { id, _ in
                        fetchSpy.set()
                        return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                               health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
                    },
                    schedulePoll: { _ in pollScheduled = true }
                )
                state.persisted.dock = .left
                return (state, pollScheduled)
            }
            await refused.0.refreshAll(manual: true)
            await MainActor.run {
                assert(refused.0.flavor == .inert,
                       "AppState(flavor: \(claimed)) with symlinked real folder must degrade to .inert, got \(refused.0.flavor)")
                assert(refused.0.storageDirectory == nil && refused.0.stateURL == nil && refused.0.snapshotsURL == nil,
                       "refused real-folder AppState must resolve nil URLs")
                assert(!refused.1 && refused.0.didStartPoll == false,
                       "refused real-folder AppState must never start a poll")
                assert(refused.0.saveCount == 0, "refused real-folder AppState must never save")
            }
            assert(!fetchSpy.value, "refused real-folder AppState must never reach live fetch")
            let files = (try? fm.contentsOfDirectory(atPath: synthReal.path)) ?? []
            let currentBytes = try? Data(contentsOf: synthStateURL)
            assert(files == ["state.json"] && currentBytes == corruptBytes,
                   "refused real-folder AppState must leave synthetic real folder untouched: files=\(files)")
        }

        // Positive check: tests injecting BOTH a non-real directory AND a fetch closure keep working.
        let injectedCalled = LockedFlag()
        let injected = await MainActor.run { () -> (AppState, Bool) in
            var pollScheduled = false
            let state = AppState(
                flavor: .real,
                directory: scratchDir,
                fetch: { id in
                    injectedCalled.set()
                    return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Test",
                                           health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
                },
                appSupport: synthBase,
                schedulePoll: { _ in pollScheduled = true }
            )
            state.persisted.dock = .left
            return (state, pollScheduled)
        }
        await injected.0.refreshAll(manual: true)
        await MainActor.run {
            assert(injected.0.storageDirectory == scratchDir, "injected non-real directory must be kept")
            assert(!injected.1 && injected.0.didStartPoll == false, "injected test AppState must not auto-start background poll")
            assert(injected.0.saveCount > 0 && FileManager.default.fileExists(atPath: scratchDir.appending(path: "state.json").path),
                   "injected non-real directory must still allow saving")
            assert(injected.0.snapshots[.claude]?.planLabel == "Test",
                   "injected fetch must populate snapshots on refreshAll")
        }
        assert(injectedCalled.value, "injected fetch closure must be invoked on refreshAll")
    }

    // Inert bare-binary provider fetch check: AppState.refreshAll and fetchSnapshot never invoke live fetch.
    static func checkInertProvidersAndKeychainOff() async {
        let called = LockedFlag()
        let pollFlag = LockedFlag()
        let state = await MainActor.run {
            AppState(
                fetch: { id in
                    called.set()
                    return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                           health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
                },
                schedulePoll: { _ in pollFlag.set() }
            )
        }
        let startedPoll = await MainActor.run { state.didStartPoll }
        assert(!pollFlag.value && !startedPoll, "AppState(fetch:) in an unbundled binary must never start the live poll")
        await state.refreshAll(manual: true)
        try? await Task.sleep(for: .milliseconds(50))
        assert(!called.value, "AppState.refreshAll in an unbundled binary must never reach a provider fetch")
        let snap = await fetchSnapshot(.claude) { id in
            called.set()
            return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                   health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
        }
        assert(!called.value && snap.source == .mock,
               "fetchSnapshot in an unbundled binary must never reach live provider fetch")
    }

    private final class LockedFlag: @unchecked Sendable {
        private let lock = NSLock()
        private var flag = false
        func set() { lock.lock(); flag = true; lock.unlock() }
        var value: Bool { lock.lock(); defer { lock.unlock() }; return flag }
    }

    // Requirement 3 & 5: never reaches a provider adapter; returns healthy sample snapshots well below 98%; Pushover off.
    static func checkProvidersAndPushoverOff() async {
        for id in AccountID.allCases {
            var liveCalled = false
            let snap = await fetchSnapshot(id, flavor: .preview) { calledID in
                liveCalled = true
                return AccountSnapshot(id: calledID, displayName: calledID.displayName, planLabel: "Live",
                                       health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
            }
            assert(!liveCalled, "provider adapter must NEVER be reached in preview for \(id)")
            assert(snap.id == id && snap.health == .ok && snap.source == .mock,
                   "preview snapshot for \(id) must be ok mock data: \(snap)")
            assert(!snap.windows.isEmpty, "preview snapshot for \(id) must have sample windows")
            var alerted: [String: Date] = [:]
            assert(snap.newlyNearLimit(alerted: &alerted).isEmpty,
                   "preview sample usage for \(id) must not trip near-limit alerts")
            for w in snap.windows {
                if let pct = w.percentUsed {
                    assert(pct >= 10 && pct < 80, "typical sample percentage expected for \(id).\(w.id): \(pct)")
                }
            }
        }
        await MainActor.run {
            for id in AccountID.allCases {
                assert(SettingsView.accountControl(for: id, enabled: true, snapshot: nil, preview: true) == .label("Sample data"),
                       "Accounts pane must show Sample data without Connect/Disconnect for \(id)")
            }
        }
        var previewEnvRead = false
        var previewHttpSent = false
        let previewConfigured = Pushover.configured(flavor: .preview, readEnv: {
            previewEnvRead = true
            return "PUSHOVER_USER=u\nPUSHOVER_TOKEN=t"
        })
        assert(!previewEnvRead && previewConfigured == false,
               "Pushover.configured must be false and never read pushover.env in preview")
        let pushResult = await BatteryAlerts.push(
            title: "Test",
            message: "Body",
            flavor: .preview,
            readEnv: {
                previewEnvRead = true
                return "PUSHOVER_USER=u\nPUSHOVER_TOKEN=t"
            },
            send: { _ in
                previewHttpSent = true
                return nil
            }
        )
        assert(!previewEnvRead && !previewHttpSent && pushResult == "Pushover is off in Pulse Preview",
               "Pushover push must refuse before reading env or sending HTTP in preview: \(String(describing: pushResult))")
        var forcedEnvRead = false
        var forcedHttpSent = false
        let forcedPushResult = await BatteryAlerts.push(
            title: "Test",
            message: "Body",
            flavor: .real,
            readEnv: {
                forcedEnvRead = true
                return "PUSHOVER_USER=u\nPUSHOVER_TOKEN=t"
            },
            send: { _ in
                forcedHttpSent = true
                return nil
            }
        )
        assert(!forcedEnvRead && !forcedHttpSent && forcedPushResult == "Pushover is off outside Pulse",
               "Pushover push with flavor: .real must refuse outside real app before reading env or sending HTTP: \(String(describing: forcedPushResult))")
    }

    // pulse-496: direct adapters, fetchLiveSnapshot, fetchSnapshot(flavor: .real), CodexAppServer, CodexPetSession, VoiceBridge.
    static func checkDirectAdaptersAndPetOff() async {
        for id in AccountID.allCases {
            var liveCalled = false
            let snapForced = await fetchSnapshot(id, flavor: .real) { calledID in
                liveCalled = true
                return AccountSnapshot(id: calledID, displayName: calledID.displayName, planLabel: "Live",
                                       health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
            }
            assert(!liveCalled && snapForced.source == .mock,
                   "fetchSnapshot(flavor: .real) must refuse outside real app for \(id)")
            let direct = await fetchLiveSnapshot(id)
            assert(direct.id == id && direct.source == .mock,
                   "fetchLiveSnapshot must return mock snapshot outside real app for \(id)")
        }

        let claude = await ClaudeAdapter.fetch()
        assert(claude.health == .needsAuth && claude.windows.isEmpty, "ClaudeAdapter.fetch must refuse outside real app")
        let claudeWeb = await MainActor.run { ClaudeWeb.shared }
        let webRes = await claudeWeb.fetchUsage()
        assert(webRes.usage == nil && webRes.pageLoaded == false, "ClaudeWeb.fetchUsage must refuse outside real app")
        await claudeWeb.clearSession()

        let codexDefault = await CodexAdapter.fetch()
        let codexPartial = await CodexAdapter.fetch(cliFound: true)
        assert(codexDefault.health == .needsAuth && codexDefault.windows.isEmpty, "CodexAdapter.fetch() must refuse outside real app")
        assert(codexPartial.health == .needsAuth && codexPartial.windows.isEmpty, "CodexAdapter.fetch with partial args must refuse outside real app")

        do {
            _ = try await GrokCLIAuth.shared.token()
            assertionFailure("GrokCLIAuth.token must throw .noCLIAuth outside real app")
        } catch GrokError.noCLIAuth {
            // expected
        } catch {
            assertionFailure("unexpected GrokCLIAuth.token error: \(error)")
        }
        do {
            _ = try await GrokAdapter.fetchCLI()
            assertionFailure("GrokAdapter.fetchCLI must throw .noCLIAuth outside real app")
        } catch GrokError.noCLIAuth {
            // expected
        } catch {
            assertionFailure("unexpected GrokAdapter.fetchCLI error: \(error)")
        }
        let grokSnap = await GrokAdapter.fetch()
        assert(grokSnap.health == .needsAuth && grokSnap.windows.isEmpty, "GrokAdapter.fetch must refuse outside real app")
        let grokCookie = await GrokAdapter.cookieHeader()
        assert(grokCookie == nil, "GrokAdapter.cookieHeader must return nil outside real app")
        let grokValid = await GrokAdapter.validate(cookieHeader: "sso=fake")
        assert(grokValid == false, "GrokAdapter.validate must return false outside real app")

        assert(AntigravityAdapter.sessionMarker(flavor: .real) == nil,
               "AntigravityAdapter.sessionMarker(flavor: .real) must return nil outside real app")
        let agySnap = await AntigravityAdapter.fetch()
        assert(agySnap.health == .missingClient && agySnap.windows.isEmpty, "AntigravityAdapter.fetch must refuse outside real app")

        // CodexAppServer, CodexPetSession, VoiceBridge
        do {
            try await CodexAppServer.shared.start()
            assertionFailure("CodexAppServer.start must throw .notInstalled outside real app without locateCodex")
        } catch CodexAppServer.Failure.notInstalled {
            // expected
        } catch {
            assertionFailure("unexpected CodexAppServer.start error: \(error)")
        }
        do {
            _ = try await MainActor.run { try CodexPetSession.petHome() }
            assertionFailure("CodexPetSession.petHome() must refuse outside real app")
        } catch CodexAppServer.Failure.notRunning {
            // expected
        } catch {
            assertionFailure("unexpected CodexPetSession.petHome error: \(error)")
        }
        let micAllowed = await CodexPetSession.microphoneAccess()
        assert(micAllowed == false, "default CodexPetSession.microphoneAccess must return false outside real app")
        await MainActor.run {
            let scratchWS = FileManager.default.temporaryDirectory.appending(path: "pulse-pet-ws-\(UUID().uuidString)")
            let suiteName = "pulse.pet.guard.check.\(UUID().uuidString)"
            let defaults = UserDefaults(suiteName: suiteName)!
            defer { defaults.removePersistentDomain(forName: suiteName) }
            let pet = CodexPetSession(workspace: scratchWS, defaults: defaults)
            pet.startVoice()
            assert(pet.voiceState == .off, "CodexPetSession(workspace:) without locateCodex & custom mic must not start voice")
            pet.send("hello")
            assert(pet.messages.isEmpty && !pet.thinking, "CodexPetSession(workspace:) without locateCodex must not send")
            pet.loadWorkModels()
            assert(pet.workModels.isEmpty, "CodexPetSession(workspace:) without locateCodex must not load models")
        }
        do {
            _ = try await VoiceBridge.shared.createOffer(muted: true)
            assertionFailure("VoiceBridge.createOffer must throw .notInstalled outside real app without locateCodex")
        } catch CodexAppServer.Failure.notInstalled {
            // expected
        } catch {
            assertionFailure("unexpected VoiceBridge.createOffer error: \(error)")
        }
    }

    // Requirement 4: HotKey is never created in preview/inert and agents shortcut is suppressed.
    @MainActor static func checkHotKeyAndShortcuts() {
        var fakeRegisterCalled = false
        assert(HotKey(.voiceDefault, flavor: .preview, register: { _, _ in fakeRegisterCalled = true; return {} }) == nil,
               "voice HotKey must never be created in preview")
        assert(!fakeRegisterCalled, "preview HotKey must refuse before calling register")
        assert(HotKey(.agentsDefault, flavor: .preview) == nil, "agents HotKey must never be created in preview")
        assert(HotKey(.voiceDefault, flavor: .real) == nil, "HotKey(flavor: .real) without fake must refuse outside real app")
        var persisted = AppState.Persisted()
        persisted.agents.showOnRail = true
        let shortcut = persisted.agentsShortcut(rexFound: true, preview: true)
        assert(shortcut.combo == nil && shortcut.note == nil,
               "agents shortcut must be nil in preview: \(shortcut)")
    }

    // Requirement 4: Sparkle updater is never started outside real app.
    @MainActor static func checkUpdaterOff() {
        assert(Updates.allowsUpdater(flavor: .preview) == false, "updater must not be allowed in preview")
        assert(Updates.allowsUpdater(flavor: .inert) == false, "updater must not be allowed in inert binary")
        assert(Updates.allowsUpdater(flavor: .real) == false, "updater(flavor: .real) must still be false outside real app")
        let updates = Updates()
        assert(updates.startIfAllowed(flavor: .preview) == false, "startIfAllowed(flavor: .preview) must return false")
        assert(updates.startIfAllowed(flavor: .inert) == false, "startIfAllowed(flavor: .inert) must return false")
        assert(updates.startIfAllowed(flavor: .real) == false, "startIfAllowed(flavor: .real) must return false outside real app")
        assert(!updates.isStarted, "Sparkle updater controller must not be instantiated outside real app")
    }

    // Requirement 4: Launch at login never calls SMAppService outside real app (including partial fakes & flavor: .real).
    @MainActor static func checkLoginItemOff() {
        var readCalled = false
        var setCalled = false
        let controller = LoginItemController(
            flavor: .preview,
            readStatus: { readCalled = true; return .enabled },
            setRegistered: { _ in setCalled = true }
        )
        controller.refresh()
        controller.setEnabled(true)
        controller.setEnabled(false)
        assert(!readCalled, "SMAppService.status must never be called in preview")
        assert(!setCalled, "SMAppService.register/unregister must never be called in preview")
        assert(controller.status == .notRegistered, "preview login item status must stay .notRegistered")

        var partialReadCalled = false
        let partial = LoginItemController(flavor: .real, readStatus: { partialReadCalled = true; return .enabled })
        partial.refresh()
        assert(!partialReadCalled && partial.status == .notRegistered,
               "LoginItemController with only one injected closure must refuse outside real app")
        let forcedReal = LoginItemController(flavor: .real)
        forcedReal.refresh()
        assert(forcedReal.status == .notRegistered, "LoginItemController(flavor: .real) must stay inert outside real app")
    }

    // Requirement 3 & 5: Rex is never invoked in preview or with flavor: .real outside real app; stand-ins are quiet.
    @MainActor static func checkRexOffAndSimulatedQuiet() {
        var findCalled = false
        let nonexistentScratchRex = FileManager.default.temporaryDirectory
            .appending(path: "pulse-nonexistent-rex-\(UUID().uuidString)/rex")
        let rex = RexAgents(flavor: .preview, find: {
            findCalled = true
            return nonexistentScratchRex
        })
        rex.want(true, for: "preview-check")
        assert(!findCalled, "Rex executable lookup must never be called in preview")
        assert(rex.agents.count == 3, "preview stand-in must supply 3 agents: \(rex.agents)")
        assert(rex.agents.allSatisfy { !$0.blocked && !$0.failed } && rex.agents.map(\.idle) == [false, false, true],
               "preview stand-in statuses must stay quiet (2 working, 1 idle): \(rex.agents)")
        let board = AgentBoard(rex.agents, dismissed: [:], now: .now)
        assert(board.needsYou == 0, "preview stand-in agents must not trigger alerts/sounds: \(board)")
        rex.want(false, for: "preview-check")

        let rexForced = RexAgents(flavor: .real)
        rexForced.want(true, for: "forced-real-check")
        assert(rexForced.agents.isEmpty, "RexAgents(flavor: .real) without find: must stay inert outside real app")
        rexForced.want(false, for: "forced-real-check")
    }
    // Fresh start (no state.json): Preview starts like a new install, with breaks off, battery alerts off,
    // and the rail docked on the left edge, and preserves user changes on later launches.
    @MainActor static func checkFreshStartDefaults() {
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory.appending(path: "pulse-fresh-preview-check-\(UUID().uuidString)")
        let synthBase = tmp.appending(path: "AppSupport")
        let freshDir = tmp.appending(path: "Pulse Preview")
        try! fm.createDirectory(at: freshDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tmp) }

        let fetchCalled = LockedFlag()
        var pollScheduled = false
        let first = AppState(
            flavor: .preview,
            directory: freshDir,
            appSupport: synthBase,
            defaultFetch: { id, _ in
                fetchCalled.set()
                return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                       health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
            },
            schedulePoll: { _ in pollScheduled = true }
        )
        assert(first.persisted.breaks.enabled == false, "fresh preview must start with breaks off")
        assert(first.persisted.battery.alerts == false, "fresh preview must start with battery alerts off")
        assert(first.persisted.dock == .left, "fresh preview must start docked on the left edge, got: \(String(describing: first.persisted.dock))")
        assert(first.persisted.themeChoice == ThemeChoice(), "fresh preview must use new-install theme defaults: \(first.persisted.themeChoice)")
        assert(first.persisted.glassLevel == nil && first.persisted.wallpaperLight == nil && first.persisted.wallpaperDark == nil,
               "fresh preview must use default finish and no custom wallpaper")
        assert(first.persisted.agents.showOnRail == false && first.persisted.battery.showInRail == true,
               "fresh preview must match new-install ring defaults")
        assert(!pollScheduled && first.didStartPoll == false && !fetchCalled.value,
               "fresh preview must never schedule live poll or reach live fetch")

        // Once Preview saves a state.json, a second launch keeps the owner's preview choices instead of resetting them.
        first.persisted.breaks.enabled = true
        first.persisted.dock = .right
        assert(fm.fileExists(atPath: freshDir.appending(path: "state.json").path), "preview change must save into its scratch folder")
        let second = AppState(
            flavor: .preview,
            directory: freshDir,
            appSupport: synthBase,
            defaultFetch: { id, _ in
                fetchCalled.set()
                return AccountSnapshot(id: id, displayName: id.displayName, planLabel: "Live",
                                       health: .ok, windows: [], fetchedAt: .now, source: .officialProtocol)
            },
            schedulePoll: { _ in pollScheduled = true }
        )
        assert(second.persisted.breaks.enabled == true && second.persisted.dock == .right,
               "later preview launch with an existing state.json must preserve saved preview settings")
        assert(!pollScheduled && !fetchCalled.value, "later preview launch must stay offline")
    }
    // pulse-496 item 5: folder-taking stores (ThemeStore/ThemeFolder, Wallpaper, BatterySounds) refuse real folder (via synthetic base + symlink).
    @MainActor static func checkFolderStoresRefuseRealRoot() {
        let fm = FileManager.default
        let tmp = fm.temporaryDirectory.appending(path: "pulse-store-guard-\(UUID().uuidString)")
        let synthBase = tmp.appending(path: "AppSupport")
        let synthReal = synthBase.appending(path: "Pulse")
        let alias = tmp.appending(path: "alias-to-real")
        let themesDir = alias.appending(path: "Themes")
        let wallpapersDir = alias.appending(path: "Wallpapers")
        let soundsDir = alias.appending(path: "Sounds")
        try! fm.createDirectory(at: synthReal.appending(path: "Themes"), withIntermediateDirectories: true)
        try! fm.createSymbolicLink(at: alias, withDestinationURL: synthReal)
        defer { try? fm.removeItem(at: tmp) }

        // 1. ThemeStore / ThemeFolder refuse writeExamples, scan, watch, importTheme, and trashTheme on protected root.
        let store = ThemeStore(folder: themesDir, appSupport: synthBase)
        assert(store.folderProtected, "ThemeStore must mark synthetic real folder as protected")
        assert(store.watch() == false, "ThemeStore.watch must refuse protected real folder")
        let existingTheme = synthReal.appending(path: "Themes/existing.json")
        try! ThemeStore.file(PulseThemeFile.builtIn[0].file).write(to: existingTheme)
        let srcTheme = tmp.appending(path: "new-theme.json")
        try! ThemeStore.file(PulseThemeFile.builtIn[0].file).write(to: srcTheme)
        _ = ThemeFolder.writeExamples(themesDir, appSupport: synthBase)
        let imported = ThemeFolder.importTheme(srcTheme, into: themesDir, appSupport: synthBase)
        if case .failed = imported.outcome {} else {
            assertionFailure("ThemeFolder.importTheme must fail on protected real folder: \(imported)")
        }
        var trashCalled = false
        let trashed = ThemeFolder.trashTheme(id: "existing", in: themesDir, appSupport: synthBase) { _ in trashCalled = true }
        if case .failure = trashed {} else {
            assertionFailure("ThemeFolder.trashTheme must fail on protected real folder")
        }
        assert(!trashCalled && fm.fileExists(atPath: existingTheme.path),
               "ThemeFolder.trashTheme must never invoke trash on protected real folder")
        let themeFiles = (try? fm.contentsOfDirectory(atPath: synthReal.appending(path: "Themes").path)) ?? []
        assert(themeFiles == ["existing.json"], "ThemeFolder must write zero files into protected real folder: \(themeFiles)")

        // 2. Wallpaper.copyIn refuses protected real Wallpapers folder.
        let srcImg = tmp.appending(path: "sample.png")
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 4, pixelsHigh: 4, bitsPerSample: 8,
                                   samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                   colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        try! rep.representation(using: .png, properties: [:])!.write(to: srcImg)
        var copyThrew = false
        do {
            _ = try Wallpaper.copyIn(srcImg, light: true, into: wallpapersDir, appSupport: synthBase)
        } catch {
            copyThrew = true
        }
        assert(copyThrew && !fm.fileExists(atPath: synthReal.appending(path: "Wallpapers").path),
               "Wallpaper.copyIn must refuse protected real folder without creating it")

        // 3. BatterySounds.importFiles refuses protected real Sounds folder.
        let srcSound = tmp.appending(path: "ping.aiff")
        try! Data("stub".utf8).write(to: srcSound)
        let soundRes = BatterySounds.importFiles([srcSound], into: soundsDir, appSupport: synthBase)
        assert(soundRes.added.isEmpty && soundRes.replaced.isEmpty && soundRes.rejected == ["ping.aiff"]
            && !fm.fileExists(atPath: synthReal.appending(path: "Sounds").path),
               "BatterySounds.importFiles must reject all files on protected real folder without creating it: \(soundRes)")
    }


    // Requirement 9: About text and amber P menu bar icon clearly distinguish Pulse Preview from Pulse.
    @MainActor static func checkVisualMarks() {
        let info: [String: Any] = ["CFBundleShortVersionString": "0.6.0", "CFBundleVersion": "15"]
        assert(AboutPulse.line(info, preview: true) == "Pulse Preview 0.6.0 (15)", AboutPulse.line(info, preview: true))
        assert(AboutPulse.line(info, preview: false) == "Pulse 0.6.0 (15)", AboutPulse.line(info, preview: false))

        let realIcon = PulseMenuBarIcon.make(from: Bundle.pulseResources, preview: false)!
        let previewIcon = PulseMenuBarIcon.make(from: Bundle.pulseResources, preview: true)!
        assert(realIcon.isTemplate == true, "real Pulse menu bar icon must stay a monochrome template")
        assert(previewIcon.isTemplate == false, "Pulse Preview menu bar icon must be non-template tinted")

        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 36, pixelsHigh: 36,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .calibratedRGB, bytesPerRow: 0, bitsPerPixel: 0
        )!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        previewIcon.draw(in: NSRect(x: 0, y: 0, width: 36, height: 36))
        NSGraphicsContext.restoreGraphicsState()
        var amberPixels = 0
        for y in 0 ..< 36 {
            for x in 0 ..< 36 {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                if c.alphaComponent > 0.5 && c.redComponent > 0.7 && c.greenComponent > 0.3 && c.blueComponent < 0.25 {
                    amberPixels += 1
                }
            }
        }
        assert(amberPixels > 40, "preview menu bar icon must render visible amber tint/badge: \(amberPixels) pixels")
    }
}

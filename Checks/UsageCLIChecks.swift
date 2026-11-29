// Run from the project: swiftc Sources/PulseCore/*.swift Checks/UsageCLIChecks.swift -o /tmp/pulse-usage-cli-check && /tmp/pulse-usage-cli-check -AppleLocale en_US
import Foundation
import Darwin

@main
enum UsageCLIChecks {
    static let base = Date(timeIntervalSinceReferenceDate: 816_000_000)   // deterministic UTC anchor
    static func at(_ seconds: TimeInterval) -> Date { base.addingTimeInterval(seconds) }

    static func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory.appending(path: "pulse-usage-cli-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static func writeSnapshots(_ snapshots: [AccountID: AccountSnapshot], to dir: URL) throws {
        let data = try JSONEncoder().encode(snapshots)
        try data.write(to: dir.appending(path: "snapshots.json"), options: .atomic)
    }

    static func writeState(_ object: [String: Any], to dir: URL) throws {
        let data = try JSONSerialization.data(withJSONObject: object)
        try data.write(to: dir.appending(path: "state.json"), options: .atomic)
    }

    static func liveFixtureChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(10 * 3600)
        let fetched = now.addingTimeInterval(-90)   // 1.5 min ago (rounded to 90s -> "1 min ago")
        let sessionReset = now.addingTimeInterval(3 * 3600 + 20 * 60)
        let weekReset = now.addingTimeInterval(5 * 86400)

        // Build Claude with real keepingHistory so forecast matches Pulse's own calculation.
        let claudeEarlier = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: nil, resetsAt: nil),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 20, resetsAt: weekReset),
                UsageWindow(id: "weekly_model_seven_day_opus", label: "Opus", percentUsed: 15, resetsAt: weekReset),
            ],
            fetchedAt: fetched.addingTimeInterval(-10 * 3600), source: .officialProtocol
        ).keepingHistory(of: nil)

        let claude = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: nil, resetsAt: nil),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 30, resetsAt: weekReset),
                UsageWindow(id: "weekly_model_seven_day_opus", label: "Opus", percentUsed: 15, resetsAt: weekReset),
            ],
            fetchedAt: fetched, source: .officialProtocol
        ).keepingHistory(of: claudeEarlier)
        assert(claude.windows[1].forecast != nil, "fixture must produce a real forecast")

        // Codex with near-limit session window (>= 98%).
        let codex = AccountSnapshot(
            id: .codex, displayName: "Codex", planLabel: "ChatGPT Pro", health: .ok,
            windows: [
                UsageWindow(id: "session_5h", label: "5-hour window", percentUsed: 98.4, resetsAt: sessionReset),
                UsageWindow(id: "weekly_all", label: "Weekly", percentUsed: 42, resetsAt: weekReset),
            ],
            fetchedAt: fetched, source: .officialProtocol
        )

        // Grok with credits total + unordered product shares (must sort descending in report).
        let grok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 39, resetsAt: weekReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokChat", label: "Grok Chat", percentUsed: 9, resetsAt: weekReset),
                UsageWindow(id: "period_GrokBuild", label: "Grok Build", percentUsed: 30, resetsAt: weekReset),
            ],
            fetchedAt: fetched, source: .officialProtocol
        )

        // Antigravity with two pools + a per-model cap in the first pool.
        let agy = AccountSnapshot(
            id: .antigravity, displayName: "Antigravity", planLabel: "Google", health: .ok,
            windows: [
                UsageWindow(id: "gemini-5h", label: "Gemini · 5-hour", percentUsed: 0, resetsAt: sessionReset, pool: "Gemini"),
                UsageWindow(id: "gemini-weekly", label: "Gemini · weekly", percentUsed: 25, resetsAt: weekReset, pool: "Gemini"),
                UsageWindow(id: "weekly_model_gemini-argon", label: "Gemini 4 Argon · weekly", percentUsed: 50, resetsAt: weekReset, pool: "Gemini"),
                UsageWindow(id: "3p-5h", label: "Claude and GPT · 5-hour", percentUsed: 12, resetsAt: sessionReset, pool: "Claude and GPT"),
                UsageWindow(id: "3p-weekly", label: "Claude and GPT · weekly", percentUsed: 40, resetsAt: weekReset, pool: "Claude and GPT"),
            ],
            fetchedAt: fetched, source: .cliStatus
        )

        let snapshots: [AccountID: AccountSnapshot] = [.claude: claude, .codex: codex, .grok: grok, .antigravity: agy]
        try writeSnapshots(snapshots, to: dir)

        // Verify snapshots.json uses Pulse's alternating array format and decodes cleanly through UsageCommand.
        let rawSnapJSON = try JSONSerialization.jsonObject(with: Data(contentsOf: dir.appending(path: "snapshots.json")))
        assert(rawSnapJSON is [Any], "Pulse writes [AccountID: AccountSnapshot] as an alternating JSON array")

        let jsonOut = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(jsonOut.exitCode == 0 && jsonOut.stderr.isEmpty, "unexpected failure: \(jsonOut)")

        // Strict JSON shape check via raw dictionary + Codable round-trip.
        let raw = try JSONSerialization.jsonObject(with: Data(jsonOut.stdout.utf8)) as! [String: Any]
        assert(raw["version"] as? Int == 1)
        assert(raw["pulse_running"] as? Bool == true)
        assert(raw["stale"] as? Bool == false)
        assert((raw["generated_at"] as? String)?.hasSuffix("Z") == true)
        assert(raw["notice"] == nil)

        let rawProviders = raw["providers"] as! [[String: Any]]
        assert(rawProviders.map { $0["id"] as! String } == ["claude", "codex", "grok", "antigravity"])
        let rawClaudeWindows = rawProviders[0]["windows"] as! [[String: Any]]
        // percent_used is always present as NSNull when nil.
        assert(rawClaudeWindows[0].keys.contains("percent_used") && rawClaudeWindows[0]["percent_used"] is NSNull,
               "blank percent_used must serialize as explicit null")

        let report = try JSONDecoder().decode(UsageReport.self, from: Data(jsonOut.stdout.utf8))
        assert(report.providers.count == 4)

        // Check Claude matches app's shownWindows, forecastLabel, resetLabel and healthMessage.
        let c = report.providers[0]
        let cShown = claude.shownWindows(now: now)
        assert(c.health == .ok && !c.stale && c.healthMessage == claude.healthMessage(at: now))
        assert(c.plan == "Ultra" && c.ageSeconds == 90 && c.ageLabel == "1 min ago")
        assert(c.windows.count == 3)
        assert(c.windows[0].percentUsed == nil && c.windows[0].kind == .limit)
        assert(c.windows[1].percentUsed == cShown[1].percentUsed)
        assert(c.windows[1].forecastAt == UsageReport.iso8601(cShown[1].forecast!))
        let expectedForecast = UsageReport.plainSpaces(forecastLabel(cShown[1].forecast, now: now)!)
        assert(c.windows[1].forecastLabel == expectedForecast, "forecast mismatch: \(c.windows[1].forecastLabel ?? "nil") vs \(expectedForecast)")
        let expectedReset = UsageReport.plainSpaces(resetLabel(cShown[1].resetsAt, now: now))
        assert(c.windows[1].resetLabel == expectedReset)
        assert(c.windows[2].kind == .cap && c.windows[2].label == "Opus" && c.windows[2].percentUsed == 15)

        // Check Codex near_limit matches UsageWindow.isNearLimit.
        let x = report.providers[1]
        assert(x.windows[0].nearLimit == true && x.windows[1].nearLimit == false)
        assert(x.windows[0].percentUsed == 98.4)

        // Check Grok shares sorted descending and share math matches Models.swift.
        let g = report.providers[2]
        assert(g.windows.map(\.id) == ["period_all", "period_GrokBuild", "period_GrokChat"], "shares sorted descending: \(g.windows.map(\.id))")
        assert(g.windows[0].kind == .limit && g.windows[1].kind == .share && g.windows[2].kind == .share)
        let buildShare = grok.windows[2].shareOfUsage(total: 39)!
        assert(g.windows[1].shareLabel == "\(buildShare.label) \(grok.windows[0].productShareLabel)",
               "got \(g.windows[1].shareLabel ?? "nil")")
        assert(g.windows[1].sharePercent == 76.9)
        assert(g.windows[1].nearLimit == false)

        // Check Antigravity pools and cap preserved in order.
        let a = report.providers[3]
        assert(a.windows.map(\.pool) == ["Gemini", "Gemini", "Gemini", "Claude and GPT", "Claude and GPT"])
        assert(a.windows[2].kind == .cap && a.windows[2].label == "Gemini 4 Argon · weekly")

        // Check human-readable text output.
        let textOut = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(textOut.exitCode == 0 && textOut.stderr.isEmpty)
        let text = textOut.stdout
        assert(text.contains("Claude (Ultra) · ok · 1 min ago"), text)
        assert(text.contains("Current session: —"), text)
        assert(text.contains("All models: 30% used"), text)
        assert(text.contains("    \(expectedForecast)"), "forecast should be indented under its window:\n\(text)")
        assert(text.contains("Opus [cap]: 15% used"), text)
        assert(text.contains("5-hour window: 98% used [near limit]"), text)
        assert(text.contains("Usage by product: Grok Build 77%, Grok Chat 23%"), text)
        assert(text.contains("  Gemini:\n    5-hour: 0% used"), "pool header strips redundant 'Gemini · ' prefix:\n\(text)")
        assert(text.contains("    Gemini 4 Argon · weekly [cap]: 50% used"), text)
        assert(text.contains("  Claude and GPT:\n    5-hour: 12% used"), text)
        print("Usage CLI live fixture & JSON shape checks passed")
    }

    static func healthAndStaleChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(20 * 3600)
        let pastReset = now.addingTimeInterval(-300)    // reset 5 min ago
        let futureReset = now.addingTimeInterval(3 * 86400)

        // 1. Explicit stale snapshot (staleKeeping): keeps future window, blanks past-reset window, drops forecast.
        let goodBefore = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 80, resetsAt: pastReset),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 50, resetsAt: futureReset),
            ],
            fetchedAt: now.addingTimeInterval(-12 * 3600), source: .officialProtocol
        ).keepingHistory(of: nil)
        let goodLive = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 95, resetsAt: pastReset),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 65, resetsAt: futureReset),
            ],
            fetchedAt: now.addingTimeInterval(-600), source: .officialProtocol
        ).keepingHistory(of: goodBefore)
        assert(goodLive.windows[1].forecast != nil)

        let claudeStale = AccountSnapshot.noAnswer(.claude).staleKeeping(goodLive)
        let codexNeedsAuth = AccountSnapshot(
            id: .codex, displayName: "Codex", planLabel: "OpenAI", health: .needsAuth,
            windows: [], fetchedAt: now.addingTimeInterval(-60), source: .officialProtocol
        )
        let grokMissing = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "", health: .missingClient,
            windows: [], fetchedAt: now.addingTimeInterval(-60), source: .cliStatus
        )
        let agyError = AccountSnapshot(
            id: .antigravity, displayName: "Antigravity", planLabel: "Google", health: .providerError,
            windows: [], fetchedAt: now.addingTimeInterval(-60), source: .cliStatus,
            detail: "Antigravity didn't answer (network)"
        )

        try writeSnapshots([.claude: claudeStale, .codex: codexNeedsAuth, .grok: grokMissing, .antigravity: agyError], to: dir)
        let out = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(out.exitCode == 0)
        let report = try JSONDecoder().decode(UsageReport.self, from: Data(out.stdout.utf8))
        assert(report.pulseRunning && report.stale)

        let c = report.providers[0]
        assert(c.health == .stale && c.stale)
        assert(c.healthMessage == UsageReport.plainSpaces(claudeStale.healthMessage(at: now)!), "stale message mismatch: \(c.healthMessage ?? "nil")")
        assert(c.windows[0].percentUsed == nil && c.windows[0].resetLabel == "Reset since the last update")
        assert(c.windows[1].percentUsed == 65 && c.windows[1].forecastAt == nil && c.windows[1].forecastLabel == nil)

        assert(report.providers[1].health == .needsAuth && !report.providers[1].stale
               && report.providers[1].healthMessage == codexNeedsAuth.healthMessage(at: now))
        assert(report.providers[2].health == .missingClient && !report.providers[2].stale
               && report.providers[2].healthMessage == grokMissing.healthMessage(at: now))
        assert(report.providers[3].health == .providerError && !report.providers[3].stale
               && report.providers[3].healthMessage == agyError.healthMessage(at: now))

        // 2. Age boundary on a live .ok snapshot: 600s is still fresh, 601s becomes stale.
        try writeState(["enabled": ["claude"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)
        try writeSnapshots([.claude: goodLive], to: dir)

        let atBoundary = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir,
                                          pulseRunning: { true }, now: goodLive.fetchedAt.addingTimeInterval(600))
        let freshReport = try JSONDecoder().decode(UsageReport.self, from: Data(atBoundary.stdout.utf8))
        assert(!freshReport.stale && freshReport.providers[0].health == .ok && !freshReport.providers[0].stale)
        assert(freshReport.providers[0].windows[1].forecastLabel != nil, "600s is still fresh")

        let pastBoundary = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir,
                                            pulseRunning: { true }, now: goodLive.fetchedAt.addingTimeInterval(601))
        let agedReport = try JSONDecoder().decode(UsageReport.self, from: Data(pastBoundary.stdout.utf8))
        assert(agedReport.stale && agedReport.providers[0].health == .stale && agedReport.providers[0].stale)
        assert(agedReport.providers[0].healthMessage?.hasPrefix("Stale — last updated ") == true)
        assert(agedReport.providers[0].windows[0].percentUsed == nil && agedReport.providers[0].windows[0].resetLabel == "Reset since the last update")
        assert(agedReport.providers[0].windows[1].percentUsed == 65 && agedReport.providers[0].windows[1].forecastAt == nil && agedReport.providers[0].windows[1].forecastLabel == nil)

        // 3. Past forecast (forecast <= now) emits neither forecast_at nor forecast_label.
        var pastForecastSnap = goodLive
        pastForecastSnap.windows[1].forecast = goodLive.fetchedAt.addingTimeInterval(-10)
        try writeSnapshots([.claude: pastForecastSnap], to: dir)
        let pfOut = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir,
                                     pulseRunning: { true }, now: goodLive.fetchedAt.addingTimeInterval(30))
        let pfReport = try JSONDecoder().decode(UsageReport.self, from: Data(pfOut.stdout.utf8))
        assert(pfReport.providers[0].windows[1].forecastAt == nil && pfReport.providers[0].windows[1].forecastLabel == nil)
        print("Usage CLI health and staleness checks passed")
    }

    static func pulseNotRunningChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(30 * 3600)

        // 1. Pulse not running and no snapshots.json -> exit 1, plain notice in text and JSON.
        let missingText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { false }, now: now)
        assert(missingText.exitCode == 1 && missingText.stdout.contains("Pulse is not running"))
        let missingJSON = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { false }, now: now)
        assert(missingJSON.exitCode == 1)
        let missingReport = try JSONDecoder().decode(UsageReport.self, from: Data(missingJSON.stdout.utf8))
        assert(!missingReport.pulseRunning && missingReport.stale && missingReport.providers.isEmpty
               && missingReport.notice?.contains("Pulse is not running") == true)

        // 2. Pulse running but no snapshots.json yet -> exit 1, plain notice.
        let startingJSON = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(startingJSON.exitCode == 1)
        let startingReport = try JSONDecoder().decode(UsageReport.self, from: Data(startingJSON.stdout.utf8))
        assert(startingReport.pulseRunning && startingReport.stale && startingReport.providers.isEmpty
               && startingReport.notice?.contains("Pulse is running") == true)

        // 3. Pulse not running with recent saved snapshots -> exit 0, pulse_running false, .ok downgraded to .stale, .needsAuth preserved.
        let pastReset = now.addingTimeInterval(-60)
        let futureReset = now.addingTimeInterval(4 * 86400)
        let claude = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 90, resetsAt: pastReset),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 40, resetsAt: futureReset,
                            forecast: now.addingTimeInterval(3600)),
            ],
            fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        let codex = AccountSnapshot(
            id: .codex, displayName: "Codex", planLabel: "OpenAI", health: .needsAuth,
            windows: [], fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        try writeState(["enabled": ["claude", "codex"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)
        try writeSnapshots([.claude: claude, .codex: codex], to: dir)

        let stoppedJSON = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { false }, now: now)
        assert(stoppedJSON.exitCode == 0)
        let stoppedReport = try JSONDecoder().decode(UsageReport.self, from: Data(stoppedJSON.stdout.utf8))
        assert(!stoppedReport.pulseRunning && stoppedReport.stale)
        assert(stoppedReport.notice?.contains("Pulse is not running") == true)
        assert(stoppedReport.providers[0].health == .stale && stoppedReport.providers[0].stale)
        assert(stoppedReport.providers[0].windows[0].percentUsed == nil && stoppedReport.providers[0].windows[0].resetLabel == "Reset since the last update")
        assert(stoppedReport.providers[0].windows[1].percentUsed == 40 && stoppedReport.providers[0].windows[1].forecastAt == nil)
        assert(stoppedReport.providers[1].health == .needsAuth && stoppedReport.providers[1].stale)

        let stoppedText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { false }, now: now)
        assert(stoppedText.exitCode == 0 && stoppedText.stdout.hasPrefix("Pulse is not running"))

        // 4. Corrupt snapshots.json -> exit 1, clean error.
        try Data("{not valid json".utf8).write(to: dir.appending(path: "snapshots.json"))
        let badText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(badText.exitCode == 1 && badText.stderr.contains("snapshots.json"))
        let badJSON = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(badJSON.exitCode == 1)
        let badReport = try JSONDecoder().decode(UsageReport.self, from: Data(badJSON.stdout.utf8))
        assert(badReport.notice?.contains("snapshots.json") == true)
        print("Usage CLI not-running and corrupt-file checks passed")
    }

    static func filterAndPrefsChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(40 * 3600)
        let snap = { (id: AccountID) in
            AccountSnapshot(id: id, displayName: id.displayName, planLabel: "", health: .ok,
                            windows: [UsageWindow(id: "weekly_all", label: "Weekly", percentUsed: 10, resetsAt: now.addingTimeInterval(86400))],
                            fetchedAt: now.addingTimeInterval(-10), source: .mock)
        }
        try writeSnapshots([.claude: snap(.claude), .codex: snap(.codex), .grok: snap(.grok)], to: dir)
        try writeState(["enabled": ["codex", "antigravity"], "order": ["codex", "claude", "grok", "antigravity"]], to: dir)

        // Default shows enabled accounts in state.json order; antigravity has no snapshot -> no_data.
        let def = try JSONDecoder().decode(UsageReport.self, from: Data(
            UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now).stdout.utf8))
        assert(def.providers.map(\.id) == ["codex", "antigravity"])
        assert(def.providers[0].health == .ok && def.providers[1].health == .noData && def.providers[1].stale)

        // --all includes disabled accounts too.
        let all = try JSONDecoder().decode(UsageReport.self, from: Data(
            UsageCommand.run(arguments: ["usage", "--all", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now).stdout.utf8))
        assert(all.providers.map(\.id) == ["codex", "claude", "grok", "antigravity"])
        assert(all.providers[1].enabled == false && all.providers[2].enabled == false)
        let allText = UsageCommand.run(arguments: ["usage", "--all"], dataDirectory: dir, pulseRunning: { true }, now: now).stdout
        assert(allText.contains("Claude [disabled]"))

        // Explicit provider filter includes disabled providers and deduplicates case-insensitively.
        let filtered = try JSONDecoder().decode(UsageReport.self, from: Data(
            UsageCommand.run(arguments: ["usage", "Grok", "grok", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now).stdout.utf8))
        assert(filtered.providers.map(\.id) == ["grok"] && filtered.providers[0].enabled == false)

        // Legacy state.json missing a newer account appends and enables it (matches AppState.init()).
        try writeState(["enabled": ["claude"], "order": ["claude", "codex", "grok"]], to: dir)
        let legacy = UsageReport.AccountPrefs.load(from: dir.appending(path: "state.json"))
        assert(legacy.order == [.claude, .codex, .grok, .antigravity] && legacy.enabled == [.claude, .antigravity])
        print("Usage CLI filter and account-prefs checks passed")
    }

    static func argumentChecks() {
        let dir = FileManager.default.temporaryDirectory
        let noArgs = UsageCommand.run(arguments: [], dataDirectory: dir, pulseRunning: { false })
        assert(noArgs.exitCode == 2 && noArgs.stderr.contains("Usage: pulse"))

        for args in [["--help"], ["-h"], ["help"], ["help", "usage"], ["usage", "--help"]] {
            let out = UsageCommand.run(arguments: args, dataDirectory: dir, pulseRunning: { false })
            assert(out.exitCode == 0 && out.stdout.contains("Usage: pulse"), "\(args)")
        }

        let ver = UsageCommand.run(arguments: ["--version"], dataDirectory: dir, pulseRunning: { false }, version: "pulse 0.5.0 (14)")
        assert(ver.exitCode == 0 && ver.stdout == "pulse 0.5.0 (14)\n")

        for bad in [["bogus"], ["help", "bogus"], ["usage", "--bogus"], ["usage", "unknown-provider"]] {
            let out = UsageCommand.run(arguments: bad, dataDirectory: dir, pulseRunning: { false })
            assert(out.exitCode == 2 && !out.stderr.isEmpty, "expected exit 2 for \(bad), got \(out)")
        }
        print("Usage CLI argument checks passed")
    }

    static func installChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let fm = FileManager.default
        let appHelper = dir.appending(path: "Apps/Pulse.app/Contents/Helpers/pulse")
        let binDir = dir.appending(path: "home/.local/bin")
        let linkURL = binDir.appending(path: "pulse")
        let installer = PulseCLIInstall(bundledURL: appHelper, installURL: linkURL)

        // 1. Bundled binary missing.
        assert(installer.status() == .bundledMissing)
        do { try installer.install(); assertionFailure("expected bundledMissing") } catch PulseCLIInstall.InstallError.bundledMissing {}

        // Create executable bundled binary.
        try fm.createDirectory(at: appHelper.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/sh\necho ok\n".utf8).write(to: appHelper)
        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: appHelper.path)

        // 2. Fresh install creates missing parent dir and symlink, idempotent, then remove cleans up.
        assert(installer.status() == .notInstalled)
        try installer.install()
        assert(installer.status() == .installed)
        try installer.install()   // idempotent
        assert(installer.status() == .installed)
        try installer.remove()
        assert(installer.status() == .notInstalled)
        try installer.remove()    // idempotent

        // 3. Symlink to another Pulse.app (working, then dangling) can be updated or removed.
        let otherHelper = dir.appending(path: "Old/Pulse.app/Contents/Helpers/pulse")
        try fm.createDirectory(at: otherHelper.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/sh\necho old\n".utf8).write(to: otherHelper)
        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: otherHelper.path)
        assert(symlink(otherHelper.path, linkURL.path) == 0)
        assert(installer.status() == .linkedToOtherPulse(target: otherHelper.path, broken: false))

        // Dangling symlink after old Pulse.app moves/deletes.
        try fm.removeItem(at: otherHelper)
        assert(installer.status() == .linkedToOtherPulse(target: otherHelper.path, broken: true))
        try installer.install()
        assert(installer.status() == .installed)

        // Removing a linkedToOtherPulse symlink works too.
        try installer.remove()
        assert(symlink(otherHelper.path, linkURL.path) == 0)
        try installer.remove()
        assert(installer.status() == .notInstalled)

        // 4. Conflict with regular file: never overwritten or deleted.
        try Data("someone else's tool".utf8).write(to: linkURL)
        if case .conflict = installer.status() {} else { assertionFailure("expected conflict for regular file") }
        do { try installer.install(); assertionFailure("must not overwrite regular file") } catch PulseCLIInstall.InstallError.conflict {}
        do { try installer.remove(); assertionFailure("must not remove regular file") } catch PulseCLIInstall.InstallError.conflict {}
        let untouchedFile = try String(contentsOf: linkURL, encoding: .utf8)
        assert(untouchedFile == "someone else's tool")
        try fm.removeItem(at: linkURL)

        // 5. Conflict with unrelated symlink: never overwritten or deleted.
        assert(symlink("/usr/bin/true", linkURL.path) == 0)
        if case .conflict = installer.status() {} else { assertionFailure("expected conflict for unrelated symlink") }
        do { try installer.install(); assertionFailure("must not overwrite unrelated symlink") } catch PulseCLIInstall.InstallError.conflict {}
        do { try installer.remove(); assertionFailure("must not remove unrelated symlink") } catch PulseCLIInstall.InstallError.conflict {}
        let untouchedLink = try fm.destinationOfSymbolicLink(atPath: linkURL.path)
        assert(untouchedLink == "/usr/bin/true")
        try fm.removeItem(at: linkURL)

        // 6. Parent path is a regular file: fails cleanly without clobbering it.
        let blockedParent = dir.appending(path: "not-a-dir")
        try Data("keep".utf8).write(to: blockedParent)
        let blockedInstaller = PulseCLIInstall(bundledURL: appHelper, installURL: blockedParent.appending(path: "pulse"))
        if case .conflict = blockedInstaller.status() {} else { assertionFailure("expected conflict when parent is file") }
        do { try blockedInstaller.install(); assertionFailure("expected parentNotDirectory") } catch PulseCLIInstall.InstallError.parentNotDirectory {}
        let untouchedParent = try String(contentsOf: blockedParent, encoding: .utf8)
        assert(untouchedParent == "keep")
        print("Usage CLI installer checks passed")
    }

    static func exampleChecks() throws {
        let example = UsageReport.exampleReport()
        let text = example.formattedText()
        let json = try example.formattedJSON()
        assert(example.pulseRunning && !example.stale)
        assert(text.contains("Claude (Ultra)") && text.contains("At this rate you hit the limit") && text.contains("Antigravity"))
        assert(text.contains("Gemini:") && text.contains("Claude and GPT:"))
        let decoded = try JSONDecoder().decode(UsageReport.self, from: Data(json.utf8))
        assert(decoded == example)
        print("Usage CLI example report checks passed")
    }

    static func main() throws {
        try liveFixtureChecks()
        try healthAndStaleChecks()
        try pulseNotRunningChecks()
        try filterAndPrefsChecks()
        argumentChecks()
        try installChecks()
        try exampleChecks()
        print("usage CLI checks passed (\(Locale.current.identifier), \(TimeZone.current.identifier))")
    }
}

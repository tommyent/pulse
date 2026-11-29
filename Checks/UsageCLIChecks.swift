// Run from the project: swiftc Sources/PulseCore/*.swift Checks/UsageCLIChecks.swift -o /tmp/pulse-usage-cli-check && /tmp/pulse-usage-cli-check -AppleLocale en_US
import Foundation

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

        // Grok with credits total + unordered product shares, including a 0% product.
        let grok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 39, resetsAt: weekReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokImagine", label: "Grok Imagine", percentUsed: 0, resetsAt: weekReset),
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
        assert(rawClaudeWindows[0].keys.contains("percent_used") && rawClaudeWindows[0]["percent_used"] is NSNull,
               "blank percent_used must serialize as explicit null")

        let report = try JSONDecoder().decode(UsageReport.self, from: Data(jsonOut.stdout.utf8))
        assert(report.providers.count == 4)

        // Check Claude matches app's displaySnapshot, shownWindows, forecastLabel, resetLabel and healthMessage.
        let c = report.providers[0]
        let cCard = claude.displaySnapshot(now: now)
        let cShown = claude.shownWindows(now: now)
        assert(c.health == UsageReport.ProviderHealth(cCard.health) && !c.stale && c.healthMessage == cCard.healthMessage(at: now))
        assert(c.plan == "Ultra" && c.ageSeconds == 90 && c.ageLabel == "1 min ago")
        assert(c.windows.count == 3)
        assert(c.windows[0].percentUsed == nil && c.windows[0].kind == .limit)
        assert(c.windows[1].percentUsed == cShown[1].percentUsed)
        assert(c.windows[1].forecastAt == UsageReport.iso8601(cShown[1].forecast!))
        let expectedForecast = UsageReport.plainSpaces(forecastLabel(cShown[1].forecast, now: now)!)
        assert(c.windows[1].forecastLabel == expectedForecast)
        let expectedReset = UsageReport.plainSpaces(resetLabel(cShown[1].resetsAt, now: now))
        assert(c.windows[1].resetLabel == expectedReset)
        assert(c.windows[2].kind == .cap && c.windows[2].label == "Opus" && c.windows[2].percentUsed == 15)

        // Check Codex near_limit matches UsageWindow.isNearLimit.
        let x = report.providers[1]
        assert(x.windows[0].nearLimit == true && x.windows[1].nearLimit == false)
        assert(x.windows[0].percentUsed == 98.4)

        // Check Grok shares sorted descending (including 0% product) and share math matches Models.swift.
        let g = report.providers[2]
        assert(g.windows.map(\.id) == ["period_all", "period_GrokBuild", "period_GrokChat", "period_GrokImagine"],
               "shares sorted descending: \(g.windows.map(\.id))")
        assert(g.windows[0].kind == .limit && g.windows[1].kind == .share && g.windows[3].kind == .share)
        let buildShare = grok.windows[3].shareOfUsage(total: 39)!
        assert(g.windows[1].shareLabel == "\(buildShare.label) \(grok.windows[0].productShareLabel)")
        assert(g.windows[1].sharePercent == 76.9)
        assert(g.windows[3].percentUsed == 0 && g.windows[3].sharePercent == 0 && g.windows[3].shareLabel == "0% \(grok.windows[0].productShareLabel)")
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
        assert(text.contains("Usage by product: Grok Build 77%, Grok Chat 23%, Grok Imagine 0%"),
               "Grok text must include 0% products:\n\(text)")
        assert(text.contains("  Gemini:\n    5-hour: 0% used"), text)
        assert(text.contains("    Gemini 4 Argon · weekly [cap]: 50% used"), text)
        assert(text.contains("  Claude and GPT:\n    5-hour: 12% used"), text)
        print("Usage CLI live fixture & JSON shape checks passed")
    }

    /// Card model (`displaySnapshot` + `shownWindows`) and `pulse usage` must agree for every freshness,
    /// elapsed-reset, relaunch, and Antigravity elapsed-pool case.
    static func cardParityChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(20 * 3600)
        let pastReset = now.addingTimeInterval(-30)     // elapsed 30s ago
        let futureReset = now.addingTimeInterval(3 * 86400)

        func makeClaude(fetchedAt: Date) -> AccountSnapshot {
            let earlier = AccountSnapshot(
                id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
                windows: [
                    UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 80, resetsAt: pastReset),
                    UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 50, resetsAt: futureReset),
                ],
                fetchedAt: fetchedAt.addingTimeInterval(-12 * 3600), source: .officialProtocol
            ).keepingHistory(of: nil)
            return AccountSnapshot(
                id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
                windows: [
                    UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 99, resetsAt: pastReset),
                    UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 65, resetsAt: futureReset),
                ],
                fetchedAt: fetchedAt, source: .officialProtocol
            ).keepingHistory(of: earlier)
        }

        // 1. 120 s old .ok reading with an elapsed 99% window: card and CLI agree (ok, elapsed window cleared, weekly keeps forecast).
        let snap120 = makeClaude(fetchedAt: now.addingTimeInterval(-120))
        assert(snap120.windows[1].forecast != nil)
        try writeState(["enabled": ["claude"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)
        try writeSnapshots([.claude: snap120], to: dir)

        let card120 = snap120.displaySnapshot(now: now)
        let cardWin120 = snap120.shownWindows(now: now)
        let cli120Out = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(cli120Out.exitCode == 0)
        let cli120 = try JSONDecoder().decode(UsageReport.self, from: Data(cli120Out.stdout.utf8))
        let p120 = cli120.providers[0]
        assert(card120.health == .ok && p120.health == .ok && !p120.stale && card120.healthMessage(at: now) == nil && p120.healthMessage == nil)
        assert(cardWin120[0].percentUsed == nil && !cardWin120[0].isNearLimit && cardWin120[0].forecast == nil)
        assert(p120.windows[0].percentUsed == nil && !p120.windows[0].nearLimit && p120.windows[0].resetLabel == "Reset since the last update")
        assert(cardWin120[1].percentUsed == 65 && cardWin120[1].forecast != nil)
        assert(p120.windows[1].percentUsed == 65 && p120.windows[1].forecastLabel == UsageReport.plainSpaces(forecastLabel(cardWin120[1].forecast, now: now)!))

        // 2. 601 s old .ok reading with an elapsed 99% window: card and CLI agree (stale, healthMessage, elapsed cleared, forecast dropped).
        let snap601 = makeClaude(fetchedAt: now.addingTimeInterval(-601))
        try writeSnapshots([.claude: snap601], to: dir)

        let card601 = snap601.displaySnapshot(now: now)
        let cardWin601 = snap601.shownWindows(now: now)
        let cli601Out = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(cli601Out.exitCode == 0)
        let cli601 = try JSONDecoder().decode(UsageReport.self, from: Data(cli601Out.stdout.utf8))
        let p601 = cli601.providers[0]
        assert(card601.health == .stale && p601.health == .stale && p601.stale)
        assert(p601.healthMessage == UsageReport.plainSpaces(card601.healthMessage(at: now)!),
               "card and CLI stale message must agree: \(p601.healthMessage ?? "nil") vs \(card601.healthMessage(at: now) ?? "nil")")
        assert(cardWin601[0].percentUsed == nil && !cardWin601[0].isNearLimit && p601.windows[0].percentUsed == nil && !p601.windows[0].nearLimit)
        assert(cardWin601[1].percentUsed == 65 && cardWin601[1].forecast == nil && p601.windows[1].percentUsed == 65 && p601.windows[1].forecastAt == nil)

        // 3. Relaunch with a pre-launch reading: Pulse launched 30s ago; Claude was fetched 120s ago (pre-launch -> stale),
        //    Codex was fetched 10s ago (post-launch -> fresh), Grok needsAuth was fetched 120s ago (keeps needsAuth, stale).
        let launchedAt = now.addingTimeInterval(-30)
        let claudePre = makeClaude(fetchedAt: now.addingTimeInterval(-120))
        let codexBefore = AccountSnapshot(
            id: .codex, displayName: "Codex", planLabel: "ChatGPT Pro", health: .ok,
            windows: [UsageWindow(id: "weekly_all", label: "Weekly", percentUsed: 40, resetsAt: futureReset)],
            fetchedAt: now.addingTimeInterval(-10 * 3600), source: .officialProtocol
        ).keepingHistory(of: nil)
        let codexPost = AccountSnapshot(
            id: .codex, displayName: "Codex", planLabel: "ChatGPT Pro", health: .ok,
            windows: [UsageWindow(id: "weekly_all", label: "Weekly", percentUsed: 55, resetsAt: futureReset)],
            fetchedAt: now.addingTimeInterval(-10), source: .officialProtocol
        ).keepingHistory(of: codexBefore)
        let grokPreAuth = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "xAI", health: .needsAuth,
            windows: [], fetchedAt: now.addingTimeInterval(-120), source: .cliStatus
        )
        try writeState(["enabled": ["claude", "codex", "grok"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)
        try writeSnapshots([.claude: claudePre, .codex: codexPost, .grok: grokPreAuth], to: dir)

        let relaunchOut = UsageCommand.run(
            arguments: ["usage", "--json"],
            dataDirectory: dir,
            pulseRunning: { true },
            pulseLaunchedAt: { launchedAt },
            now: now
        )
        assert(relaunchOut.exitCode == 0)
        let relaunch = try JSONDecoder().decode(UsageReport.self, from: Data(relaunchOut.stdout.utf8))
        assert(relaunch.pulseRunning && relaunch.stale)
        // AppState.init marks cached pre-launch .ok snapshots stale; CLI matches via launchedAt.
        let cardClaudeRelaunch = claudePre.displaySnapshot(now: now, pulseRunning: true, launchedAt: launchedAt)
        assert(cardClaudeRelaunch.health == .stale && relaunch.providers[0].health == .stale && relaunch.providers[0].stale)
        assert(relaunch.providers[0].windows[1].forecastAt == nil && relaunch.providers[0].healthMessage == UsageReport.plainSpaces(cardClaudeRelaunch.healthMessage(at: now)!))
        let cardCodexPost = codexPost.displaySnapshot(now: now, pulseRunning: true, launchedAt: launchedAt)
        assert(cardCodexPost.health == .ok && relaunch.providers[1].health == .ok && !relaunch.providers[1].stale)
        assert(relaunch.providers[1].windows[0].forecastAt != nil)
        assert(relaunch.providers[2].health == .needsAuth && relaunch.providers[2].stale)

        // 4. Antigravity's elapsed pools: both 5h windows elapsed while both weekly windows remain active.
        let agyElapsed = AccountSnapshot(
            id: .antigravity, displayName: "Antigravity", planLabel: "Google", health: .ok,
            windows: [
                UsageWindow(id: "gemini-5h", label: "Gemini · 5-hour", percentUsed: 0, resetsAt: pastReset, pool: "Gemini"),
                UsageWindow(id: "gemini-weekly", label: "Gemini · weekly", percentUsed: 25, resetsAt: futureReset, pool: "Gemini"),
                UsageWindow(id: "3p-5h", label: "Claude and GPT · 5-hour", percentUsed: 99, resetsAt: pastReset, pool: "Claude and GPT"),
                UsageWindow(id: "3p-weekly", label: "Claude and GPT · weekly", percentUsed: 40, resetsAt: futureReset, pool: "Claude and GPT"),
            ],
            fetchedAt: now.addingTimeInterval(-120), source: .cliStatus
        )
        try writeState(["enabled": ["antigravity"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)
        try writeSnapshots([.antigravity: agyElapsed], to: dir)

        let cardAgy = agyElapsed.shownWindows(now: now)
        let agyJSON = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        let agyText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(agyJSON.exitCode == 0 && agyText.exitCode == 0)
        let agyReport = try JSONDecoder().decode(UsageReport.self, from: Data(agyJSON.stdout.utf8))
        let aw = agyReport.providers[0].windows
        assert(cardAgy.map(\.percentUsed) == [nil, 25, nil, 40])
        assert(aw.map(\.percentUsed) == cardAgy.map(\.percentUsed))
        assert(aw[0].resetLabel == "Reset since the last update" && !aw[0].nearLimit)
        assert(aw[2].resetLabel == "Reset since the last update" && !aw[2].nearLimit)
        assert(aw[1].percentUsed == 25 && aw[3].percentUsed == 40)
        assert(agyText.stdout.contains("5-hour: — (Reset since the last update)"), agyText.stdout)
        assert(!agyText.stdout.contains("Resetting…"), "elapsed pools must not show Resetting…:\n\(agyText.stdout)")
        print("Usage CLI card parity checks passed (120s, 601s, relaunch, Antigravity elapsed pools)")
    }

    static func healthAndStaleChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(20 * 3600)
        let pastReset = now.addingTimeInterval(-300)
        let futureReset = now.addingTimeInterval(3 * 86400)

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
        assert(c.healthMessage == UsageReport.plainSpaces(claudeStale.healthMessage(at: now)!))
        assert(c.windows[0].percentUsed == nil && c.windows[0].resetLabel == "Reset since the last update")
        assert(c.windows[1].percentUsed == 65 && c.windows[1].forecastAt == nil && c.windows[1].forecastLabel == nil)

        assert(report.providers[1].health == .needsAuth && !report.providers[1].stale
               && report.providers[1].healthMessage == codexNeedsAuth.healthMessage(at: now))
        assert(report.providers[2].health == .missingClient && !report.providers[2].stale
               && report.providers[2].healthMessage == grokMissing.healthMessage(at: now))
        assert(report.providers[3].health == .providerError && !report.providers[3].stale
               && report.providers[3].healthMessage == agyError.healthMessage(at: now))

        // Age boundary: 600s is still fresh, 601s becomes stale.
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
        assert(agedReport.providers[0].windows[1].forecastAt == nil)

        // Past forecast (forecast <= now) emits neither forecast_at nor forecast_label.
        var pastForecastSnap = goodLive
        pastForecastSnap.windows[1].forecast = goodLive.fetchedAt.addingTimeInterval(-10)
        try writeSnapshots([.claude: pastForecastSnap], to: dir)
        let pfOut = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir,
                                     pulseRunning: { true }, now: goodLive.fetchedAt.addingTimeInterval(30))
        let pfReport = try JSONDecoder().decode(UsageReport.self, from: Data(pfOut.stdout.utf8))
        assert(pfReport.providers[0].windows[1].forecastAt == nil && pfReport.providers[0].windows[1].forecastLabel == nil)
        print("Usage CLI health and staleness checks passed")
    }

    static func grokTextChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let now = at(25 * 3600)
        let futureReset = now.addingTimeInterval(3 * 86400)
        let pastReset = now.addingTimeInterval(-60)
        try writeState(["enabled": ["grok"], "order": ["claude", "codex", "grok", "antigravity"]], to: dir)

        // 1. Zero total + all products 0% -> "No usage this period".
        let zeroGrok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 0, resetsAt: futureReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokBuild", label: "Grok Build", percentUsed: 0, resetsAt: futureReset),
                UsageWindow(id: "period_GrokImagine", label: "Grok Imagine", percentUsed: 0, resetsAt: futureReset),
            ],
            fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        try writeSnapshots([.grok: zeroGrok], to: dir)
        let zeroText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(zeroText.exitCode == 0 && zeroText.stdout.contains("Usage by product: No usage this period"), zeroText.stdout)

        // 2. Non-zero total with one 100% product and one 0% product -> both shown.
        let mixedGrok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 25, resetsAt: futureReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokBuild", label: "Grok Build", percentUsed: 25, resetsAt: futureReset),
                UsageWindow(id: "period_GrokImagine", label: "Grok Imagine", percentUsed: 0, resetsAt: futureReset),
            ],
            fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        try writeSnapshots([.grok: mixedGrok], to: dir)
        let mixedText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(mixedText.stdout.contains("Usage by product: Grok Build 100%, Grok Imagine 0% (of this week’s usage)"), mixedText.stdout)

        // 3. Undefined product share (e.g. elapsed period or share exceeding total) -> "Unavailable".
        let unavailableGrok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 20, resetsAt: futureReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokBuild", label: "Grok Build", percentUsed: 20, resetsAt: futureReset),
                UsageWindow(id: "period_GrokChat", label: "Grok Chat", percentUsed: 35, resetsAt: futureReset),
            ],
            fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        try writeSnapshots([.grok: unavailableGrok], to: dir)
        let unavailText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(unavailText.stdout.contains("Grok Chat Unavailable") && unavailText.stdout.contains("Grok Build 100%"), unavailText.stdout)

        // Elapsed Grok period -> credits reset, product shares unavailable.
        let elapsedGrok = AccountSnapshot(
            id: .grok, displayName: "Grok", planLabel: "SuperGrok", health: .ok,
            windows: [
                UsageWindow(id: "period_all", label: "Credits (weekly)", percentUsed: 25, resetsAt: pastReset, creditPeriod: .weekly),
                UsageWindow(id: "period_GrokBuild", label: "Grok Build", percentUsed: 25, resetsAt: pastReset),
            ],
            fetchedAt: now.addingTimeInterval(-30), source: .officialProtocol
        )
        try writeSnapshots([.grok: elapsedGrok], to: dir)
        let elapsedText = UsageCommand.run(arguments: ["usage"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(elapsedText.stdout.contains("Credits (weekly): — (Reset since the last update)")
               && elapsedText.stdout.contains("Usage by product: Grok Build Unavailable"), elapsedText.stdout)
        print("Usage CLI Grok text output checks passed")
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

        // 3. Pulse not running with saved snapshots -> exit 0, pulse_running false, .ok downgraded to .stale, .needsAuth preserved.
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

    static func filterAndExitCodeChecks() throws {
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

        // Default shows enabled accounts in state.json order; codex has data so exit 0, antigravity -> no_data.
        let defOut = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(defOut.exitCode == 0)
        let def = try JSONDecoder().decode(UsageReport.self, from: Data(defOut.stdout.utf8))
        assert(def.providers.map(\.id) == ["codex", "antigravity"])
        assert(def.providers[0].health == .ok && def.providers[1].health == .noData && def.providers[1].stale)

        // Filtering to a provider with no saved reading -> exit 1 (still valid JSON).
        let noCodexStore = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: noCodexStore) }
        try writeSnapshots([.claude: snap(.claude)], to: noCodexStore)
        let missingCodexJSON = UsageCommand.run(arguments: ["usage", "codex", "--json"], dataDirectory: noCodexStore, pulseRunning: { true }, now: now)
        assert(missingCodexJSON.exitCode == 1, "requested provider with no reading must exit 1")
        let missingCodexReport = try JSONDecoder().decode(UsageReport.self, from: Data(missingCodexJSON.stdout.utf8))
        assert(missingCodexReport.providers.count == 1 && missingCodexReport.providers[0].id == "codex" && missingCodexReport.providers[0].health == .noData)
        let missingCodexText = UsageCommand.run(arguments: ["usage", "codex"], dataDirectory: noCodexStore, pulseRunning: { true }, now: now)
        assert(missingCodexText.exitCode == 1 && missingCodexText.stdout.contains("Codex · no data"))

        // All providers disabled -> no selected provider has a reading -> exit 1.
        try writeState(["enabled": [], "order": ["claude", "codex", "grok", "antigravity"]], to: noCodexStore)
        let noneEnabled = UsageCommand.run(arguments: ["usage", "--json"], dataDirectory: noCodexStore, pulseRunning: { true }, now: now)
        assert(noneEnabled.exitCode == 1)

        // --all includes disabled accounts too.
        let allOut = UsageCommand.run(arguments: ["usage", "--all", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(allOut.exitCode == 0)
        let all = try JSONDecoder().decode(UsageReport.self, from: Data(allOut.stdout.utf8))
        assert(all.providers.map(\.id) == ["codex", "claude", "grok", "antigravity"])
        assert(all.providers[1].enabled == false && all.providers[2].enabled == false)
        let allText = UsageCommand.run(arguments: ["usage", "--all"], dataDirectory: dir, pulseRunning: { true }, now: now).stdout
        assert(allText.contains("Claude [disabled]"))

        // Explicit provider filter includes disabled providers and deduplicates case-insensitively.
        let filteredOut = UsageCommand.run(arguments: ["usage", "Grok", "grok", "--json"], dataDirectory: dir, pulseRunning: { true }, now: now)
        assert(filteredOut.exitCode == 0)
        let filtered = try JSONDecoder().decode(UsageReport.self, from: Data(filteredOut.stdout.utf8))
        assert(filtered.providers.map(\.id) == ["grok"] && filtered.providers[0].enabled == false)

        // Legacy state.json missing a newer account appends and enables it (matches AppState.init()).
        try writeState(["enabled": ["claude"], "order": ["claude", "codex", "grok"]], to: dir)
        let legacy = UsageReport.AccountPrefs.load(from: dir.appending(path: "state.json"))
        assert(legacy.order == [.claude, .codex, .grok, .antigravity] && legacy.enabled == [.claude, .antigravity])
        print("Usage CLI filter, exit-code and account-prefs checks passed")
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

    static func runInInteractiveZsh(_ commandLine: String) throws -> (status: Int32, stdout: String, stderr: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-f", "-i", "+Z", "-o", "NO_MONITOR", "-o", "NO_PROMPT_SP"]
        process.environment = [
            "PATH": "/usr/bin:/bin",
            "TERM": "dumb",
            "PROMPT": "",
            "RPROMPT": "",
            "HISTFILE": "/dev/null",
        ]
        let stdinPipe = Pipe(), stdoutPipe = Pipe(), stderrPipe = Pipe()
        process.standardInput = stdinPipe
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe
        try process.run()
        stdinPipe.fileHandleForWriting.write(Data((commandLine + "\nexit $?\n").utf8))
        try stdinPipe.fileHandleForWriting.close()
        let outData = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
        let errData = stderrPipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return (
            process.terminationStatus,
            String(decoding: outData, as: UTF8.self),
            String(decoding: errData, as: UTF8.self)
        )
    }

    static func commandPathChecks() throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let standardApp = URL(fileURLWithPath: "/Applications/Pulse.app")
        let standardPath = UsageCommand.bundledPath(bundleURL: standardApp, executableURL: nil)
        assert(standardPath == "/Applications/Pulse.app/Contents/Helpers/pulse", standardPath)
        assert(UsageCommand.quotedCommand(path: standardPath) == "'/Applications/Pulse.app/Contents/Helpers/pulse' usage")
        assert(UsageCommand.quotedCommand(path: standardPath, json: true) == "'/Applications/Pulse.app/Contents/Helpers/pulse' usage --json")

        let spacedApp = URL(fileURLWithPath: "/Applications/My Apps/Pulse Beta.app")
        let spacedPath = UsageCommand.bundledPath(bundleURL: spacedApp, executableURL: nil)
        assert(spacedPath == "/Applications/My Apps/Pulse Beta.app/Contents/Helpers/pulse", spacedPath)
        assert(UsageCommand.quotedCommand(path: spacedPath) == "'/Applications/My Apps/Pulse Beta.app/Contents/Helpers/pulse' usage")

        // Bare SwiftPM dev build falls back to sibling PulseCLI when executable.
        let devDir = dir.appending(path: "debug")
        try FileManager.default.createDirectory(at: devDir, withIntermediateDirectories: true)
        let devExe = devDir.appending(path: "Pulse")
        let devCLI = devDir.appending(path: "PulseCLI")
        try Data("#!/bin/sh\n".utf8).write(to: devCLI)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: devCLI.path)
        assert(UsageCommand.bundledPath(bundleURL: devDir, executableURL: devExe) == devCLI.path)

        // Single-quoting preserves !, $, backticks, double quotes, backslashes and escapes apostrophes as '\''.
        let tricky = "/tmp/Pulse Review!build/it's $HOME `id` \"q\"\\x/Pulse.app/Contents/Helpers/pulse"
        assert(UsageCommand.quotedCommand(path: tricky)
               == "'/tmp/Pulse Review!build/it'\\''s $HOME `id` \"q\"\\x/Pulse.app/Contents/Helpers/pulse' usage")

        // Agent instruction snippet embeds the single-quoted command verbatim.
        let standardBlock = UsageCommand.agentInstruction(path: standardPath)
        assert(standardBlock == """
        - Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.
          Run '/Applications/Pulse.app/Contents/Helpers/pulse' usage (add --json for data).
          Ask the user how they want it used before acting on what it reports.
        """, standardBlock)
        let spacedBlock = UsageCommand.agentInstruction(path: spacedPath)
        assert(spacedBlock.contains("Run '/Applications/My Apps/Pulse Beta.app/Contents/Helpers/pulse' usage (add --json for data)."), spacedBlock)

        // Prove interactive zsh executes the generated command literally for a path with !, ', spaces, $, backticks and ".
        let trickyApp = dir.appending(path: "Pulse Review!build/it's $HOME `uname` \"q\"/Pulse.app")
        let trickyHelper = trickyApp.appending(path: "Contents/Helpers/pulse")
        try FileManager.default.createDirectory(at: trickyHelper.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/sh\nprintf 'PATH:%s|ARGS:%s\\n' \"$0\" \"$*\"\n".utf8).write(to: trickyHelper)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: trickyHelper.path)

        // Negative control: double-quoting a '!' path fails in interactive zsh with history expansion.
        let doubleQuotedBad = try runInInteractiveZsh("\"\(trickyHelper.path.replacingOccurrences(of: "\"", with: "\\\"").replacingOccurrences(of: "$", with: "\\$").replacingOccurrences(of: "`", with: "\\`"))\" usage")
        assert(doubleQuotedBad.stderr.contains("event not found") && !doubleQuotedBad.stdout.contains("ARGS:usage"),
               "interactive zsh harness must exercise ! history expansion: \(doubleQuotedBad)")

        // Positive check: the exact command from UsageCommand.agentInstruction runs cleanly in interactive zsh (plain and --json).
        let resolvedPath = UsageCommand.bundledPath(bundleURL: trickyApp, executableURL: nil)
        let blockLines = UsageCommand.agentInstruction(path: resolvedPath).split(separator: "\n").map(String.init)
        assert(blockLines.count == 3)
        let runLine = blockLines[1].trimmingCharacters(in: .whitespaces)
        assert(runLine.hasPrefix("Run ") && runLine.hasSuffix(" (add --json for data)."), runLine)
        let commandLine = String(runLine.dropFirst("Run ".count).dropLast(" (add --json for data).".count))
        assert(commandLine == UsageCommand.quotedCommand(path: resolvedPath))
        let interactive = try runInInteractiveZsh(commandLine)
        assert(interactive.status == 0
               && interactive.stdout.contains("PATH:\(resolvedPath)|ARGS:usage")
               && !interactive.stderr.contains("event not found"),
               "single-quoted command must run cleanly in interactive zsh: \(interactive)")
        let interactiveJSON = try runInInteractiveZsh(commandLine + " --json")
        assert(interactiveJSON.status == 0
               && interactiveJSON.stdout.contains("PATH:\(resolvedPath)|ARGS:usage --json")
               && !interactiveJSON.stderr.contains("event not found"),
               "single-quoted --json command must run cleanly in interactive zsh: \(interactiveJSON)")
        print("Usage CLI command path & quoting checks passed")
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
        try cardParityChecks()
        try healthAndStaleChecks()
        try grokTextChecks()
        try pulseNotRunningChecks()
        try filterAndExitCodeChecks()
        argumentChecks()
        try commandPathChecks()
        try exampleChecks()
        print("usage CLI checks passed (\(Locale.current.identifier), \(TimeZone.current.identifier))")
    }
}

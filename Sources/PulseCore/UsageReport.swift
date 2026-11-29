import Foundation

/// Usage report produced from Pulse's saved snapshots (`snapshots.json` and `state.json`),
/// using Pulse's own `AccountSnapshot`, `UsageWindow`, `shownWindows`, `forecastLabel`, `resetLabel`
/// and `healthMessage` logic so CLI output matches the app's cards.
public struct UsageReport: Codable, Equatable, Sendable {
    public static let currentVersion = 1

    public var version: Int = UsageReport.currentVersion
    public var pulseRunning: Bool
    public var stale: Bool
    public var generatedAt: String
    public var notice: String?
    public var providers: [Provider]

    public enum CodingKeys: String, CodingKey {
        case version
        case pulseRunning = "pulse_running"
        case stale
        case generatedAt = "generated_at"
        case notice
        case providers
    }

    public init(version: Int = UsageReport.currentVersion, pulseRunning: Bool, stale: Bool,
                generatedAt: String, notice: String? = nil, providers: [Provider]) {
        self.version = version
        self.pulseRunning = pulseRunning
        self.stale = stale
        self.generatedAt = generatedAt
        self.notice = notice
        self.providers = providers
    }

    public enum ProviderHealth: String, Codable, Equatable, Sendable {
        case ok = "ok"
        case stale = "stale"
        case needsAuth = "needs_auth"
        case missingClient = "missing_client"
        case providerError = "provider_error"
        case noData = "no_data"

        public init(_ health: Health) {
            switch health {
            case .ok: self = .ok
            case .needsAuth: self = .needsAuth
            case .missingClient: self = .missingClient
            case .stale: self = .stale
            case .providerError: self = .providerError
            }
        }

        public var textLabel: String {
            switch self {
            case .ok: "ok"
            case .stale: "stale"
            case .needsAuth: "needs sign-in"
            case .missingClient: "client missing"
            case .providerError: "error"
            case .noData: "no data"
            }
        }
    }

    public enum WindowKind: String, Codable, Equatable, Sendable {
        case limit
        case cap
        case share
    }

    public struct Window: Codable, Equatable, Sendable {
        public var id: String
        public var label: String
        public var kind: WindowKind
        public var pool: String?
        public var percentUsed: Double?
        public var resetsAt: String?
        public var resetLabel: String?
        public var forecastAt: String?
        public var forecastLabel: String?
        public var nearLimit: Bool
        public var sharePercent: Double?
        public var shareLabel: String?

        public enum CodingKeys: String, CodingKey {
            case id
            case label
            case kind
            case pool
            case percentUsed = "percent_used"
            case resetsAt = "resets_at"
            case resetLabel = "reset_label"
            case forecastAt = "forecast_at"
            case forecastLabel = "forecast_label"
            case nearLimit = "near_limit"
            case sharePercent = "share_percent"
            case shareLabel = "share_label"
        }

        public init(id: String, label: String, kind: WindowKind, pool: String? = nil,
                    percentUsed: Double?, resetsAt: String? = nil, resetLabel: String? = nil,
                    forecastAt: String? = nil, forecastLabel: String? = nil, nearLimit: Bool,
                    sharePercent: Double? = nil, shareLabel: String? = nil) {
            self.id = id
            self.label = label
            self.kind = kind
            self.pool = pool
            self.percentUsed = percentUsed
            self.resetsAt = resetsAt
            self.resetLabel = resetLabel
            self.forecastAt = forecastAt
            self.forecastLabel = forecastLabel
            self.nearLimit = nearLimit
            self.sharePercent = sharePercent
            self.shareLabel = shareLabel
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(id, forKey: .id)
            try c.encode(label, forKey: .label)
            try c.encode(kind, forKey: .kind)
            try c.encodeIfPresent(pool, forKey: .pool)
            // Always emit percent_used (number or null) so consumers never need a missing-key branch.
            if let percentUsed {
                try c.encode(percentUsed, forKey: .percentUsed)
            } else {
                try c.encodeNil(forKey: .percentUsed)
            }
            try c.encodeIfPresent(resetsAt, forKey: .resetsAt)
            try c.encodeIfPresent(resetLabel, forKey: .resetLabel)
            try c.encodeIfPresent(forecastAt, forKey: .forecastAt)
            try c.encodeIfPresent(forecastLabel, forKey: .forecastLabel)
            try c.encode(nearLimit, forKey: .nearLimit)
            try c.encodeIfPresent(sharePercent, forKey: .sharePercent)
            try c.encodeIfPresent(shareLabel, forKey: .shareLabel)
        }
    }

    public struct Provider: Codable, Equatable, Sendable {
        public var id: String
        public var name: String
        public var plan: String?
        public var enabled: Bool
        public var health: ProviderHealth
        public var stale: Bool
        public var healthMessage: String?
        public var fetchedAt: String?
        public var ageSeconds: Int?
        public var ageLabel: String?
        public var windows: [Window]

        public enum CodingKeys: String, CodingKey {
            case id
            case name
            case plan
            case enabled
            case health
            case stale
            case healthMessage = "health_message"
            case fetchedAt = "fetched_at"
            case ageSeconds = "age_seconds"
            case ageLabel = "age_label"
            case windows
        }

        public init(id: String, name: String, plan: String? = nil, enabled: Bool,
                    health: ProviderHealth, stale: Bool, healthMessage: String? = nil,
                    fetchedAt: String? = nil, ageSeconds: Int? = nil, ageLabel: String? = nil,
                    windows: [Window]) {
            self.id = id
            self.name = name
            self.plan = plan
            self.enabled = enabled
            self.health = health
            self.stale = stale
            self.healthMessage = healthMessage
            self.fetchedAt = fetchedAt
            self.ageSeconds = ageSeconds
            self.ageLabel = ageLabel
            self.windows = windows
        }
    }

    /// Account order and enabled flags read leniently from `state.json`, matching `AppState.init()`.
    public struct AccountPrefs: Equatable, Sendable {
        public var enabled: Set<AccountID>
        public var order: [AccountID]

        public static let defaults = AccountPrefs(enabled: Set(AccountID.allCases), order: AccountID.allCases)

        public init(enabled: Set<AccountID>, order: [AccountID]) {
            self.enabled = enabled
            self.order = order
        }

        public var enabledAccounts: [AccountID] {
            order.filter { enabled.contains($0) }
        }

        public static func load(from url: URL) -> AccountPrefs {
            guard let data = try? Data(contentsOf: url),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                return defaults
            }
            var order: [AccountID]
            if let names = obj["order"] as? [String] {
                var seen: Set<AccountID> = []
                order = names.compactMap { AccountID(rawValue: $0) }.filter { seen.insert($0).inserted }
            } else {
                order = AccountID.allCases
            }
            var enabled: Set<AccountID>
            if let names = obj["enabled"] as? [String] {
                enabled = Set(names.compactMap { AccountID(rawValue: $0) })
            } else {
                enabled = Set(AccountID.allCases)
            }
            for id in AccountID.allCases where !order.contains(id) {
                order.append(id)
                enabled.insert(id)
            }
            return AccountPrefs(enabled: enabled, order: order)
        }
    }

    public enum SnapshotLoadResult {
        case loaded([AccountID: AccountSnapshot])
        case missing
        case unreadable(String)
    }

    public static func loadSnapshots(from url: URL) -> SnapshotLoadResult {
        let fm = FileManager.default
        guard fm.fileExists(atPath: url.path) else { return .missing }
        do {
            let data = try Data(contentsOf: url)
            let decoded = try JSONDecoder().decode([AccountID: AccountSnapshot].self, from: data)
            return .loaded(decoded)
        } catch {
            return .unreadable("Couldn't read \(url.lastPathComponent): \(error.localizedDescription)")
        }
    }

    /// Build a report directly from decoded `AccountSnapshot` values.
    public static func build(
        snapshots: [AccountID: AccountSnapshot]?,
        prefs: AccountPrefs = .defaults,
        pulseRunning: Bool,
        launchedAt: Date? = nil,
        now: Date = .now,
        includeDisabled: Bool = false,
        filter: [AccountID]? = nil
    ) -> UsageReport {
        let generated = iso8601(now)
        guard let snapshots, !snapshots.isEmpty else {
            let notice = pulseRunning
                ? "Pulse is running, but hasn't saved a usage reading yet. Try again in a moment."
                : "Pulse is not running and has no saved usage data. Open Pulse to start tracking usage."
            return UsageReport(pulseRunning: pulseRunning, stale: true, generatedAt: generated,
                               notice: notice, providers: [])
        }

        let targetIDs: [AccountID]
        if let filter {
            targetIDs = filter
        } else if includeDisabled {
            targetIDs = prefs.order
        } else {
            targetIDs = prefs.enabledAccounts
        }

        let providers = targetIDs.map { id -> Provider in
            let isEnabled = prefs.enabled.contains(id)
            guard let snap = snapshots[id] else {
                return Provider(
                    id: id.rawValue,
                    name: id.displayName,
                    plan: nil,
                    enabled: isEnabled,
                    health: .noData,
                    stale: true,
                    healthMessage: "No reading saved yet",
                    fetchedAt: nil,
                    ageSeconds: nil,
                    ageLabel: nil,
                    windows: []
                )
            }
            return buildProvider(snap, enabled: isEnabled, pulseRunning: pulseRunning, launchedAt: launchedAt, now: now)
        }

        let notice: String? = pulseRunning ? nil : "Pulse is not running; showing last saved readings."
        let anyStale = !pulseRunning || providers.isEmpty || providers.contains { $0.stale }
        return UsageReport(pulseRunning: pulseRunning, stale: anyStale, generatedAt: generated,
                           notice: notice, providers: providers)
    }

    private static func buildProvider(_ snap: AccountSnapshot, enabled: Bool,
                                      pulseRunning: Bool, launchedAt: Date?, now: Date) -> Provider {
        let elapsed = now.timeIntervalSince(snap.fetchedAt)
        let ageSeconds = max(0, Int(elapsed.rounded()))

        // Share the exact freshness, relaunch and elapsed-reset rules with Pulse's cards and rings.
        let effective = snap.displaySnapshot(now: now, pulseRunning: pulseRunning, launchedAt: launchedAt)
        let shown = snap.shownWindows(now: now, pulseRunning: pulseRunning, launchedAt: launchedAt)
        let isStale = snap.isStale(now: now, pulseRunning: pulseRunning, launchedAt: launchedAt)

        let creditTotal = shown.first { $0.id == "period_all" }
        var outWindows: [Window] = []
        for poolWindows in shown.pools {
            let limits = poolWindows.filter { !$0.isShare }
            let shares = poolWindows.filter(\.isShare).sorted { lhs, rhs in
                let a = lhs.percentUsed ?? -1, b = rhs.percentUsed ?? -1
                return a != b ? a > b : lhs.id < rhs.id
            }
            for w in limits {
                outWindows.append(buildWindow(w, creditTotal: creditTotal, now: now))
            }
            for w in shares {
                outWindows.append(buildWindow(w, creditTotal: creditTotal, now: now))
            }
        }

        let plan = snap.planLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        let health = ProviderHealth(effective.health)
        let message = effective.healthMessage(at: now).map(plainSpaces)

        return Provider(
            id: snap.id.rawValue,
            name: snap.displayName,
            plan: plan.isEmpty ? nil : plan,
            enabled: enabled,
            health: health,
            stale: isStale,
            healthMessage: message,
            fetchedAt: iso8601(snap.fetchedAt),
            ageSeconds: ageSeconds,
            ageLabel: ageLabel(seconds: ageSeconds),
            windows: outWindows
        )
    }

    private static func buildWindow(_ w: UsageWindow, creditTotal: UsageWindow?, now: Date) -> Window {
        let kind: WindowKind = w.isShare ? .share : w.isCap ? .cap : .limit
        let resetsAt = w.resetsAt.map(iso8601)
        let resetText: String?
        if w.isShare {
            resetText = nil
        } else if w.percentUsed == nil, let reset = w.resetsAt, reset <= now {
            resetText = "Reset since the last update"
        } else if w.resetsAt != nil {
            let raw = resetLabel(w.resetsAt, now: now)
            resetText = raw.isEmpty ? nil : plainSpaces(raw)
        } else {
            resetText = nil
        }

        let rawForecast = forecastLabel(w.forecast, now: now)
        let forecastText = rawForecast.map(plainSpaces)
        let forecastAt = forecastText != nil ? w.forecast.map(iso8601) : nil

        var sharePercent: Double? = nil
        var shareLabel: String? = nil
        if w.isShare, let creditTotal, let share = w.shareOfUsage(total: creditTotal.percentUsed) {
            sharePercent = (share.percent * 10).rounded() / 10
            shareLabel = "\(share.label) \(creditTotal.productShareLabel)"
        }

        return Window(
            id: w.id,
            label: w.label,
            kind: kind,
            pool: w.pool,
            percentUsed: w.percentUsed,
            resetsAt: resetsAt,
            resetLabel: resetText,
            forecastAt: forecastAt,
            forecastLabel: forecastText,
            nearLimit: w.isNearLimit,
            sharePercent: sharePercent,
            shareLabel: shareLabel
        )
    }

    /// Human-readable default output for terminals and agents.
    public func formattedText() -> String {
        var lines: [String] = []
        if let notice {
            lines.append(notice)
        }
        if providers.isEmpty {
            if lines.isEmpty {
                lines.append("No enabled providers.")
            }
            return lines.joined(separator: "\n")
        }
        if !lines.isEmpty { lines.append("") }

        for (index, provider) in providers.enumerated() {
            if index > 0 { lines.append("") }
            var header = provider.name
            if let plan = provider.plan { header += " (\(plan))" }
            if !provider.enabled { header += " [disabled]" }
            header += " · \(provider.health.textLabel)"
            if let age = provider.ageLabel { header += " · \(age)" }
            lines.append(header)

            if let msg = provider.healthMessage {
                lines.append("  \(msg)")
            }

            // Group windows by pool while preserving order.
            var poolOrder: [String?] = []
            for w in provider.windows where !poolOrder.contains(w.pool) { poolOrder.append(w.pool) }
            let hasNamedPools = poolOrder.contains { $0 != nil }

            for poolName in poolOrder {
                let group = provider.windows.filter { $0.pool == poolName }
                let indent: String
                if hasNamedPools, let poolName {
                    lines.append("  \(poolName):")
                    indent = "    "
                } else {
                    indent = "  "
                }

                let nonShares = group.filter { $0.kind != .share }
                let shares = group.filter { $0.kind == .share }

                for w in nonShares {
                    lines.append(contentsOf: formatWindowLines(w, poolName: hasNamedPools ? poolName : nil, indent: indent))
                }

                if !shares.isEmpty {
                    let total = nonShares.first { $0.id == "period_all" }
                    if total?.percentUsed == 0, shares.allSatisfy({ $0.percentUsed == 0 }) {
                        lines.append("\(indent)Usage by product: No usage this period")
                    } else {
                        let suffix = shares.compactMap(\.shareLabel).first.flatMap { label -> String? in
                            guard let space = label.firstIndex(of: " ") else { return nil }
                            return String(label[label.index(after: space)...])
                        }
                        let parts = shares.map { share -> String in
                            if let label = share.shareLabel {
                                let pct = label.split(separator: " ", maxSplits: 1).first.map(String.init) ?? label
                                return "\(share.label) \(pct)"
                            }
                            return "\(share.label) Unavailable"
                        }
                        let tail = suffix.map { " (\($0))" } ?? ""
                        lines.append("\(indent)Usage by product: \(parts.joined(separator: ", "))\(tail)")
                    }
                }
            }
        }
        return lines.joined(separator: "\n")
    }

    private func formatWindowLines(_ w: Window, poolName: String?, indent: String) -> [String] {
        var displayLabel = w.label
        if let poolName, displayLabel.hasPrefix("\(poolName) · ") {
            displayLabel = String(displayLabel.dropFirst(poolName.count + 3))
        }
        if w.kind == .cap { displayLabel += " [cap]" }

        var parts: [String] = []
        if let used = w.percentUsed {
            parts.append("\(Int(used))% used")
        } else {
            parts.append("—")
        }
        if w.nearLimit {
            parts.append("[near limit]")
        }
        if let reset = w.resetLabel, !reset.isEmpty {
            parts.append("(\(reset))")
        }
        var out = ["\(indent)\(displayLabel): \(parts.joined(separator: " "))"]
        if let forecast = w.forecastLabel {
            out.append("\(indent)  \(forecast)")
        }
        return out
    }

    /// Stable, sorted-key pretty JSON matching the documented schema.
    public func formattedJSON() throws -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        let data = try encoder.encode(self)
        return String(decoding: data, as: UTF8.self)
    }

    /// "just now", "2 min ago", "1 hr 15 min ago", "2 days 3 hr ago" — matches Pulse's own age wording.
    public static func ageLabel(seconds: Int) -> String {
        let minutes = max(0, seconds) / 60
        if minutes < 1 { return "just now" }
        let hours = minutes / 60, days = hours / 24
        let span = minutes < 60 ? "\(minutes) min"
            : days < 1 ? (minutes % 60 == 0 ? "\(hours) hr" : "\(hours) hr \(minutes % 60) min")
            : "\(days) day\(days == 1 ? "" : "s")" + (hours % 24 == 0 ? "" : " \(hours % 24) hr")
        return "\(span) ago"
    }

    public static func iso8601(_ date: Date) -> String {
        date.formatted(Date.ISO8601FormatStyle(timeZone: .gmt))
    }

    /// Replaces narrow/non-breaking spaces inserted by Apple's `Date.formatted` before AM/PM so CLI and JSON text is plain.
    public static func plainSpaces(_ text: String) -> String {
        text.replacingOccurrences(of: "\u{202F}", with: " ")
            .replacingOccurrences(of: "\u{00A0}", with: " ")
    }

    /// Deterministic sample report generated through Pulse's own model and forecast code for Settings → Agents.
    public static func exampleReport(calendar: Calendar = .current) -> UsageReport {
        let now = calendar.date(from: DateComponents(year: 2026, month: 11, day: 9, hour: 10, minute: 0)) ?? Date(timeIntervalSinceReferenceDate: 815_900_000)
        let fetched = now.addingTimeInterval(-60)
        let sessionReset = now.addingTimeInterval(3 * 3600 + 42 * 60)
        let weekReset = now.addingTimeInterval(5 * 86400 - 4 * 3600)

        let claudeEarlier = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 10, resetsAt: sessionReset),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 46, resetsAt: weekReset),
                UsageWindow(id: "weekly_model_seven_day_opus", label: "Opus", percentUsed: 11, resetsAt: weekReset),
            ],
            fetchedAt: fetched.addingTimeInterval(-24 * 3600), source: .officialProtocol
        ).keepingHistory(of: nil)

        let claudeNow = AccountSnapshot(
            id: .claude, displayName: "Claude", planLabel: "Ultra", health: .ok,
            windows: [
                UsageWindow(id: "session_5h_five_hour", label: "Current session", percentUsed: 14, resetsAt: sessionReset),
                UsageWindow(id: "weekly_all_seven_day", label: "All models", percentUsed: 57, resetsAt: weekReset),
                UsageWindow(id: "weekly_model_seven_day_opus", label: "Opus", percentUsed: 11, resetsAt: weekReset),
            ],
            fetchedAt: fetched, source: .officialProtocol
        ).keepingHistory(of: claudeEarlier)

        let agyReset = now.addingTimeInterval(4 * 86400 - 4 * 3600)
        let agyNow = AccountSnapshot(
            id: .antigravity, displayName: "Antigravity", planLabel: "Google", health: .ok,
            windows: [
                UsageWindow(id: "gemini-5h", label: "Gemini · 5-hour", percentUsed: 0, resetsAt: now.addingTimeInterval(4 * 3600 + 58 * 60), pool: "Gemini"),
                UsageWindow(id: "gemini-weekly", label: "Gemini · weekly", percentUsed: 25, resetsAt: agyReset, pool: "Gemini"),
                UsageWindow(id: "3p-5h", label: "Claude and GPT · 5-hour", percentUsed: 12, resetsAt: now.addingTimeInterval(4 * 3600 + 58 * 60), pool: "Claude and GPT"),
                UsageWindow(id: "3p-weekly", label: "Claude and GPT · weekly", percentUsed: 40, resetsAt: agyReset, pool: "Claude and GPT"),
            ],
            fetchedAt: now.addingTimeInterval(-120), source: .cliStatus
        )

        let prefs = AccountPrefs(enabled: [.claude, .antigravity], order: [.claude, .antigravity])
        return UsageReport.build(
            snapshots: [.claude: claudeNow, .antigravity: agyNow],
            prefs: prefs,
            pulseRunning: true,
            now: now
        )
    }
}

/// Argument parsing and command execution for the bundled `pulse` CLI.
public enum UsageCommand {
    public struct Output: Equatable, Sendable {
        public var exitCode: Int32
        public var stdout: String
        public var stderr: String

        public init(exitCode: Int32, stdout: String = "", stderr: String = "") {
            self.exitCode = exitCode
            self.stdout = stdout
            self.stderr = stderr
        }
    }

    /// Full path to the bundled `pulse` executable inside this app bundle
    /// (`Contents/Helpers/pulse`, or sibling `PulseCLI` for bare SwiftPM builds).
    public static func bundledPath(
        bundleURL: URL = Bundle.main.bundleURL,
        executableURL: URL? = Bundle.main.executableURL
    ) -> String {
        let appHelper = bundleURL.appending(path: "Contents/Helpers/pulse")
        if bundleURL.pathExtension == "app" || FileManager.default.isExecutableFile(atPath: appHelper.path) {
            return appHelper.path
        }
        if let sibling = executableURL?.deletingLastPathComponent().appending(path: "PulseCLI"),
           FileManager.default.isExecutableFile(atPath: sibling.path) {
            return sibling.path
        }
        return appHelper.path
    }

    /// Single-quoted path safe in POSIX sh and interactive zsh (`!`, `$`, backticks,
    /// spaces and quotes stay literal; embedded apostrophes are escaped as `'\''`).
    public static func quotedPath(_ path: String) -> String {
        "'\(path.replacingOccurrences(of: "'", with: "'\\''"))'"
    }

    /// Shell-quoted command for the bundled CLI: `'<path>' usage` (or with `--json`).
    public static func quotedCommand(path: String, json: Bool = false) -> String {
        json ? "\(quotedPath(path)) usage --json" : "\(quotedPath(path)) usage"
    }

    /// Short instruction block copied by Settings → Agents for a coding agent's instructions file (CLAUDE.md, AGENTS.md).
    public static func agentInstruction(path: String) -> String {
        """
        - Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.
          Run \(quotedCommand(path: path)) (add --json for data).
          Ask the user how they want it used before acting on what it reports.
        """
    }

    public static let topHelp = """
    Usage: pulse <command> [options]

    Commands:
      usage [--json] [--all] [provider ...]   Show plan usage, forecasts and sign-in health

    Options:
      -h, --help       Show this help
      -V, --version    Show Pulse's version
    """

    public static let usageHelp = """
    Usage: pulse usage [--json] [--all] [provider ...]

    Prints each provider's usage windows, per-model caps, Antigravity pools,
    Pulse's forecast line, sign-in health and reading age from Pulse's saved
    data. Makes no network calls.

    Options:
      --json           Print JSON
      --all            Include providers disabled in Settings → Accounts
      -h, --help       Show this help

    Providers: claude, codex, grok, antigravity
    """

    public static func run(
        arguments: [String],
        dataDirectory: URL = PulseStorage.directory,
        pulseRunning: () -> Bool,
        pulseLaunchedAt: () -> Date? = { nil },
        now: Date = .now,
        version: String = "pulse"
    ) -> Output {
        guard let first = arguments.first else {
            return Output(exitCode: 2, stderr: topHelp + "\n")
        }
        switch first {
        case "-h", "--help":
            return Output(exitCode: 0, stdout: topHelp + "\n")
        case "-V", "--version":
            return Output(exitCode: 0, stdout: version + "\n")
        case "help":
            if arguments.count == 1 {
                return Output(exitCode: 0, stdout: topHelp + "\n")
            }
            if arguments.count == 2, arguments[1] == "usage" {
                return Output(exitCode: 0, stdout: usageHelp + "\n")
            }
            return Output(exitCode: 2, stderr: "Unknown command: \(arguments.dropFirst().joined(separator: " "))\n\n\(topHelp)\n")
        case "usage":
            return runUsage(
                arguments: Array(arguments.dropFirst()),
                dataDirectory: dataDirectory,
                pulseRunning: pulseRunning,
                pulseLaunchedAt: pulseLaunchedAt,
                now: now
            )
        default:
            return Output(exitCode: 2, stderr: "Unknown command: \(first)\n\n\(topHelp)\n")
        }
    }

    private static func runUsage(
        arguments: [String],
        dataDirectory: URL,
        pulseRunning: () -> Bool,
        pulseLaunchedAt: () -> Date?,
        now: Date
    ) -> Output {
        var json = false
        var includeDisabled = false
        var filter: [AccountID] = []

        for arg in arguments {
            switch arg {
            case "-h", "--help":
                return Output(exitCode: 0, stdout: usageHelp + "\n")
            case "--json":
                json = true
            case "--all":
                includeDisabled = true
            default:
                if arg.hasPrefix("-") {
                    return Output(exitCode: 2, stderr: "Unknown option: \(arg)\n\n\(usageHelp)\n")
                }
                guard let id = AccountID(rawValue: arg.lowercased()) else {
                    let known = AccountID.allCases.map(\.rawValue).joined(separator: ", ")
                    return Output(exitCode: 2, stderr: "Unknown provider: \(arg) (expected one of: \(known))\n")
                }
                if !filter.contains(id) { filter.append(id) }
            }
        }

        let running = pulseRunning()
        let launchedAt = running ? pulseLaunchedAt() : nil
        let snapshotsURL = dataDirectory.appending(path: "snapshots.json")
        let stateURL = dataDirectory.appending(path: "state.json")
        let prefs = UsageReport.AccountPrefs.load(from: stateURL)

        switch UsageReport.loadSnapshots(from: snapshotsURL) {
        case .loaded(let snapshots):
            let report = UsageReport.build(
                snapshots: snapshots,
                prefs: prefs,
                pulseRunning: running,
                launchedAt: launchedAt,
                now: now,
                includeDisabled: includeDisabled,
                filter: filter.isEmpty ? nil : filter
            )
            let hasReading = report.providers.contains { $0.health != .noData }
            return format(report, json: json, exitCode: hasReading ? 0 : 1)

        case .missing:
            let report = UsageReport.build(
                snapshots: nil,
                prefs: prefs,
                pulseRunning: running,
                launchedAt: launchedAt,
                now: now,
                includeDisabled: includeDisabled,
                filter: filter.isEmpty ? nil : filter
            )
            return format(report, json: json, exitCode: 1)

        case .unreadable(let reason):
            if json {
                let report = UsageReport(
                    pulseRunning: running,
                    stale: true,
                    generatedAt: UsageReport.iso8601(now),
                    notice: reason,
                    providers: []
                )
                return format(report, json: true, exitCode: 1)
            }
            return Output(exitCode: 1, stderr: reason + "\n")
        }
    }

    private static func format(_ report: UsageReport, json: Bool, exitCode: Int32) -> Output {
        if json {
            do {
                return Output(exitCode: exitCode, stdout: try report.formattedJSON() + "\n")
            } catch {
                return Output(exitCode: 1, stderr: "Failed to encode JSON: \(error.localizedDescription)\n")
            }
        }
        return Output(exitCode: exitCode, stdout: report.formattedText() + "\n")
    }
}

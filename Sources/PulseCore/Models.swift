import Foundation

/// Runtime flavor of Pulse app code, decided once from `Bundle.main.bundleIdentifier`.
/// Only `.real` (`io.github.tommyent.pulse`) reads/writes the user's real folder, uses real sign-ins,
/// or registers system hooks. Outside both app bundles (`.inert`: checks, tools, bare executables), app code is inert.
public enum PulseFlavor: Equatable, Sendable {
    case real
    case preview
    case inert

    public static let current: PulseFlavor = resolve(bundleIdentifier: Bundle.main.bundleIdentifier)

    public static func resolve(bundleIdentifier: String?) -> PulseFlavor {
        switch bundleIdentifier {
        case PulseStorage.realBundleIdentifier: .real
        case PulseStorage.previewBundleIdentifier: .preview
        default: .inert
        }
    }

    public var isRealApp: Bool { self == .real }
    public var isPreview: Bool { self == .preview }
    public var isInert: Bool { self == .inert }
}

/// Launch decision for `PulseApp.init`: replace only the exact matching bundle ID, or exit before app setup if inert.
public enum PulseLaunchPolicy: Equatable, Sendable {
    case run(replaceBundleIdentifier: String)
    case refuseInert(message: String)

    public static let inertMessage = "Pulse must be launched from an app bundle (use ./package.sh or ./scripts/preview.sh)."

    public static func evaluate(bundleIdentifier: String?) -> PulseLaunchPolicy {
        switch PulseFlavor.resolve(bundleIdentifier: bundleIdentifier) {
        case .real: .run(replaceBundleIdentifier: PulseStorage.realBundleIdentifier)
        case .preview: .run(replaceBundleIdentifier: PulseStorage.previewBundleIdentifier)
        case .inert: .refuseInert(message: inertMessage)
        }
    }
}

public enum PulseStorage {
    public static let realBundleIdentifier = "io.github.tommyent.pulse"
    public static let previewBundleIdentifier = "io.github.tommyent.pulse.preview"
    public static let bundleIdentifier = realBundleIdentifier

    /// Convenience forwarding to the single `PulseFlavor.current` check.
    public static let isPreview: Bool = PulseFlavor.current.isPreview

    public static func isPreview(bundleIdentifier: String?) -> Bool {
        PulseFlavor.resolve(bundleIdentifier: bundleIdentifier).isPreview
    }

    public static let appName: String = isPreview ? "Pulse Preview" : "Pulse"

    public static func folderName(preview: Bool = isPreview) -> String {
        preview ? "Pulse Preview" : "Pulse"
    }

    /// Application Support directory for the Pulse app itself:
    /// - `.real`:    `<appSupport>/Pulse`
    /// - `.preview`: `<appSupport>/Pulse Preview`
    /// - `.inert`:   `nil` (unbundled binaries never resolve a path under the user's real Pulse folder)
    public static func appDirectory(flavor: PulseFlavor = .current,
                                    appSupport: URL = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]) -> URL? {
        switch flavor {
        case .real: appSupport.appending(path: "Pulse")
        case .preview: appSupport.appending(path: "Pulse Preview")
        case .inert: nil
        }
    }

    /// Whether `url` resolves (after following symlinks, including across non-existent trailing path components)
    /// to the user's true real Pulse folder (`~/Library/Application Support/Pulse`) or anything inside it,
    /// or to `<appSupport>/Pulse` when a caller supplies an additional base.
    /// Supplying a custom `appSupport` base only adds to what is protected and never replaces or exempts the true real folder.
    public static func isInRealFolder(
        _ url: URL,
        appSupport: URL? = nil
    ) -> Bool {
        let target = canonicalPath(url)
        let trueBase = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        if isUnderRoot(target, root: canonicalPath(trueBase.appending(path: "Pulse"))) {
            return true
        }
        if let appSupport {
            return isUnderRoot(target, root: canonicalPath(appSupport.appending(path: "Pulse")))
        }
        return false
    }

    /// Whether `url` resolves (after following symlinks, including across non-existent trailing path components)
    /// to `root` or anything inside it.
    public static func isPath(_ url: URL, inside root: URL) -> Bool {
        isUnderRoot(canonicalPath(url), root: canonicalPath(root))
    }

    private static func isUnderRoot(_ target: String, root: String) -> Bool {
        target == root || target.hasPrefix(root + "/")
    }
    private static func canonicalPath(_ url: URL) -> String {
        var tail: [String] = []
        var cur = url.standardizedFileURL
        let fm = FileManager.default
        while !fm.fileExists(atPath: cur.path), cur.path != "/" {
            tail.append(cur.lastPathComponent)
            cur = cur.deletingLastPathComponent()
        }
        var resolved = cur.resolvingSymlinksInPath().standardizedFileURL
        for part in tail.reversed() {
            resolved = resolved.appendingPathComponent(part)
        }
        return resolved.standardizedFileURL.path
    }

    /// Real Pulse data directory used by the bundled `pulse` CLI helper (which runs without a bundle ID of its own).
    public static func directory(preview: Bool = isPreview,
                                 appSupport: URL = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]) -> URL {
        appSupport.appending(path: folderName(preview: preview))
    }

    public static let directory: URL = directory(preview: isPreview)
    public static let stateURL: URL = directory.appending(path: "state.json")
    public static let snapshotsURL: URL = directory.appending(path: "snapshots.json")
}

public enum AccountID: String, Codable, CaseIterable, Identifiable, Sendable {
    case claude, codex, grok, antigravity
    public var id: String { rawValue }
    public var displayName: String {
        switch self {
        case .claude: "Claude"
        case .codex: "Codex"
        case .grok: "Grok"
        case .antigravity: "Antigravity"
        }
    }
    public var glyph: String {
        switch self {
        case .claude: "asterisk"
        case .codex: "circle.hexagongrid"
        case .grok: "line.diagonal"
        case .antigravity: "sparkle"
        }
    }
}

public enum Health: String, Codable, Sendable { case ok, needsAuth, missingClient, stale, providerError }
public enum Source: String, Codable, Sendable { case officialProtocol, officialUsagePage, cliStatus, mock }

/// When a limit's used percent rose. A flat stretch adds nothing, so a day's history is at most one of these per poll, about 720.
public struct UsageSample: Codable, Equatable, Sendable {
    public var at: Date
    public var used: Double

    public init(at: Date, used: Double) {
        self.at = at
        self.used = used
    }
}

public struct UsageWindow: Codable, Identifiable, Sendable {
    public var id: String        // session_5h, weekly_all, weekly_model_<model>, period_<product>, or a provider's own
    public var label: String
    public var percentUsed: Double?   // 0–100
    public var resetsAt: Date?
    public var pool: String? = nil   // the group of models sharing this limit, where an account has several
    public var samples: [UsageSample]? = nil   // the history behind `forecast`, from `AccountSnapshot.keepingHistory`
    public var forecast: Date? = nil   // when this pace reaches the limit, set only if that's before the reset

    public enum CreditPeriod: String, Codable, Sendable {
        case weekly, monthly

        public var shareLabel: String { self == .weekly ? "of this week’s usage" : "of this month’s usage" }
    }
    public var creditPeriod: CreditPeriod?

    public init(id: String, label: String, percentUsed: Double?, resetsAt: Date?, pool: String? = nil,
                samples: [UsageSample]? = nil, forecast: Date? = nil, creditPeriod: CreditPeriod? = nil) {
        self.id = id
        self.label = label
        self.percentUsed = percentUsed
        self.resetsAt = resetsAt
        self.pool = pool
        self.samples = samples
        self.forecast = forecast
        self.creditPeriod = creditPeriod
    }

    public var productShareLabel: String {
        if let creditPeriod { return creditPeriod.shareLabel }
        // Earlier snapshots stored the billing period only in the total's label.
        switch label {
        case "Credits (weekly)": return CreditPeriod.weekly.shareLabel
        case "Credits (monthly)": return CreditPeriod.monthly.shareLabel
        default: return "of this period’s usage"
        }
    }

    /// Product percentages and the period total are both fractions of the allowance.
    public func shareOfUsage(total: Double?) -> (percent: Double, label: String)? {
        guard isShare, let total, total.isFinite, total > 0,
              let used = percentUsed, used.isFinite, used >= 0, used <= total else { return nil }
        let percent = used / total * 100
        return (percent, percent > 0 && percent < 0.5 ? "<1%" : "\(Int(percent.rounded()))%")
    }

    public static let nearLimitPercent: Double = 98
    public var isNearLimit: Bool { !isShare && (percentUsed ?? 0) >= Self.nearLimitPercent }

    /// A product's share of Grok's credits, not a limit of its own: "66% left" of Grok Build would be wrong with 44% of the credits left.
    public var isShare: Bool { id.hasPrefix("period_") && id != "period_all" }
    /// Whether "Show what's left" turns this window around. A share always reads as what was used.
    public func showsLeft(_ remaining: Bool) -> Bool { remaining && !isShare }
    /// A limit on one model beside the account's general limits: Claude's per-model weeks, an Antigravity model's own limit.
    public var isCap: Bool { id.hasPrefix("weekly_model") }
}

// A ring's parts go by what each window is, never by provider or model name.
public extension [UsageWindow] {
    /// General limits, shortest first as the adapters list them, then caps, fullest first. A share of a limit gets no slot.
    /// A cap with no number waits behind the known ones, so it can't hide one that's nearly full, and holds its slot when there's no other.
    private var ranked: [UsageWindow] {
        filter { !$0.isCap && !$0.isShare } + filter(\.isCap).sorted { ($0.percentUsed ?? -1) > ($1.percentUsed ?? -1) }
    }
    var outerArc: UsageWindow? { ranked.first }
    var innerArc: UsageWindow? { ranked.dropFirst().first }
    /// The disc behind the logo.
    var disc: UsageWindow? { ranked.dropFirst(2).first }
    /// The account's longest general limit, usually its week, is nearly spent. A session or one model's cap near its limit isn't this.
    var longestLimitSpent: Bool { last { !$0.isCap && !$0.isShare }?.isNearLimit == true }

    /// One list per pool of models sharing limits, in the provider's order. Never empty: an account with no numbers still has its ring.
    var pools: [[UsageWindow]] {
        var names: [String?] = []
        for window in self where !names.contains(window.pool) { names.append(window.pool) }
        return names.isEmpty ? [[]] : names.map { name in filter { $0.pool == name } }
    }

    /// The pools that get a ring, with their place in `pools`, which sets the colour. A later pool can be switched off by name
    /// in Settings; the first goes with its account's own switch.
    func ringPools(hiding hidden: (String) -> Bool = { _ in false }) -> [(index: Int, windows: [UsageWindow])] {
        pools.enumerated()
            .filter { $0.offset == 0 || $0.element.first?.pool.map(hidden) != true }
            .map { (index: $0.offset, windows: $0.element) }
    }

    /// What VoiceOver reads for a ring: what it draws, then any other window its badge stands for.
    func spokenValue(remaining: Bool, now: Date = .now) -> String {
        let drawn = [outerArc, innerArc, disc].compactMap { $0 }
        let others = filter { window in window.isNearLimit && !drawn.contains { $0.id == window.id } }
        return (drawn + others).enumerated().compactMap { index, window -> String? in
            guard let p = window.percentUsed else {
                return window.resetsAt.map { $0 <= now } == true ? "\(window.label) reset since the last update" : nil
            }
            var text = window.showsLeft(remaining) ? "\(window.label) has \(100 - Int(p))% left" : "\(window.label) \(Int(p))% used"
            if window.isNearLimit { text += ", near its limit" }
            if index == 0, window.resetsAt != nil {
                let reset = resetLabel(window.resetsAt, now: now)
                text += ", " + reset.prefix(1).lowercased() + reset.dropFirst()
            }
            if let forecast = forecastLabel(window.forecast, now: now) {
                text += ", " + forecast.prefix(1).lowercased() + forecast.dropFirst()
            }
            return text
        }.joined(separator: "; ")
    }
}

public struct AccountSnapshot: Codable, Identifiable, Sendable {
    public var id: AccountID
    public var displayName: String
    public var planLabel: String
    public var health: Health
    public var windows: [UsageWindow]
    public var fetchedAt: Date
    public var source: Source
    public var detail: String? = nil   // provider-specific reason behind needsAuth / providerError

    public init(id: AccountID, displayName: String, planLabel: String, health: Health,
                windows: [UsageWindow], fetchedAt: Date, source: Source, detail: String? = nil) {
        self.id = id
        self.displayName = displayName
        self.planLabel = planLabel
        self.health = health
        self.windows = windows
        self.fetchedAt = fetchedAt
        self.source = source
        self.detail = detail
    }

    /// How old a live reading can be before forecasts stop showing and the CLI treats it as stale.
    public static let freshInterval: TimeInterval = 10 * 60

    /// A failed fetch keeps the last good windows on screen, marked stale, with this failure's reason.
    public func staleKeeping(_ old: AccountSnapshot) -> AccountSnapshot {
        var stale = old
        stale.health = .stale
        stale.detail = detail
        return stale
    }

    /// A card opened before the first fetch lands: nothing is known yet, so it mustn't ask for a sign-in.
    public static func checking(_ id: AccountID) -> AccountSnapshot {
        AccountSnapshot(id: id, displayName: id.displayName, planLabel: "", health: .providerError, windows: [],
                        fetchedAt: .now, source: .cliStatus, detail: "Checking \(id.displayName)…")
    }

    /// A fetch that ran out of time, for AppState to handle like any other failed fetch.
    public static func noAnswer(_ id: AccountID) -> AccountSnapshot {
        AccountSnapshot(id: id, displayName: id.displayName, planLabel: "", health: .providerError, windows: [],
                        fetchedAt: .now, source: .cliStatus, detail: "\(id.displayName) didn't answer")
    }

    /// True when this reading is stale: Pulse isn't running, the snapshot itself is `.stale`,
    /// the reading is older than `freshInterval` (10 min), or it was fetched before the running Pulse launched.
    public func isStale(now: Date = .now, pulseRunning: Bool = true, launchedAt: Date? = nil) -> Bool {
        if !pulseRunning || health == .stale { return true }
        if now.timeIntervalSince(fetchedAt) > Self.freshInterval { return true }
        if let launchedAt, fetchedAt < launchedAt { return true }
        return false
    }

    /// The snapshot as presented at `now` by both Pulse's cards and `pulse usage`: an `.ok` reading that is
    /// stale (past `freshInterval`, predates the running Pulse's launch, or read while Pulse is stopped)
    /// becomes `.stale`. Non-`.ok` errors such as `.needsAuth` stay as they are.
    public func displaySnapshot(now: Date = .now, pulseRunning: Bool = true, launchedAt: Date? = nil) -> AccountSnapshot {
        var shown = self
        if shown.health == .ok, isStale(now: now, pulseRunning: pulseRunning, launchedAt: launchedAt) {
            shown.health = .stale
        }
        return shown
    }

    /// The windows to draw and report at `now`. One rule shared by the app's rings/cards and `pulse usage`:
    /// - A forecast shows only from a fresh `.ok` reading (not stale, <= 10 min old, and from the current run).
    /// - Any window whose reset time has passed (`resetsAt <= now`) clears `percentUsed` and `forecast`,
    ///   so an elapsed limit never reads as current or near its limit.
    /// Until its reset, a stale number can only have grown, so it stays (dimmed by the views), near-limit badge included.
    public func shownWindows(now: Date = .now, pulseRunning: Bool = true, launchedAt: Date? = nil) -> [UsageWindow] {
        let fresh = !isStale(now: now, pulseRunning: pulseRunning, launchedAt: launchedAt) && health == .ok
        return windows.map { w in
            var shown = w
            if !fresh { shown.forecast = nil }
            if let reset = w.resetsAt, reset <= now {
                shown.percentUsed = nil
                shown.forecast = nil
            }
            return shown
        }
    }

    private static let paceHorizon: TimeInterval = 24 * 3600

    /// A live fetch's windows, with the history each continues and, where the pace over the last day reaches the limit before
    /// the reset, a forecast. A share, or a window with no reset or no percent, gets neither. `percentUsed` stays the provider's.
    public func keepingHistory(of old: AccountSnapshot?) -> AccountSnapshot {
        guard health == .ok else { return self }
        var kept = self
        for (i, window) in windows.enumerated() {
            guard !window.isShare, let used = window.percentUsed, let reset = window.resetsAt else { continue }
            var samples = continuedSamples(of: window, used: used, reset: reset, from: old)
            if samples.last.map({ used > $0.used }) ?? true {
                samples.append(UsageSample(at: fetchedAt, used: used))
            }
            // Nothing rose after the newest sample past the horizon, so it says where use stood a day ago, however old it is.
            if let baseline = samples.lastIndex(where: { fetchedAt.timeIntervalSince($0.at) >= Self.paceHorizon }) {
                samples.removeFirst(baseline)
            }
            kept.windows[i].samples = samples
            let span = min(Self.paceHorizon, fetchedAt.timeIntervalSince(samples[0].at))
            let rise = used - samples[0].used
            guard used >= 10, used < 100, span >= 20 * 60, rise > 0 else { continue }
            let hit = fetchedAt.addingTimeInterval((100 - used) * span / rise)
            if hit < reset { kept.windows[i].forecast = hit }
        }
        return kept
    }

    /// The history this reading goes on from: none when it can't be the same stretch of use.
    private func continuedSamples(of window: UsageWindow, used: Double, reset: Date, from old: AccountSnapshot?) -> [UsageSample] {
        guard let old, let before = old.windows.first(where: { $0.id == window.id }),
              let oldReset = before.resetsAt, abs(oldReset.timeIntervalSince(reset)) < 15 * 60,   // a new limit period; Grok's moving deadlines land here too
              fetchedAt.timeIntervalSince(old.fetchedAt) <= Self.paceHorizon,   // a rise across days away can't be taken for one day's use
              let samples = before.samples, let last = samples.last,
              last.at <= fetchedAt,   // the clock went backward
              last.used - used <= 5   // a provider can cut its number with the same reset, as Codex has; smaller dips are noise
        else { return [] }
        return samples
    }

    /// Windows that just reached 98, 99 or 100%, each step announced once per reset period. `alerted` maps
    /// "account.window" (98, as before there were steps) and "account.window@99" / "@100" to the reset already
    /// announced; dropping under 95% rearms them except for Grok, whose dips do not prove a reset.
    /// A jump past several steps is one announcement.
    public func newlyNearLimit(alerted: inout [String: Date], now: Date = .now) -> [UsageWindow] {
        guard health == .ok else { return [] }   // cached and stale numbers never alert
        var crossed: [UsageWindow] = []
        for w in windows where !w.isShare {
            guard let p = w.percentUsed else { continue }
            let keys = [98: alertKey(w), 99: alertKey(w) + "@99", 100: alertKey(w) + "@100"]
            if p < 95, id != .grok { for k in keys.values { alerted[k] = nil }; continue }
            let reset = w.resetsAt ?? .distantPast
            // within 15 min is the same period: Claude's resets carry sub-second noise, Codex may rebuild it from seconds left
            let due = [98, 99, 100].compactMap { step -> String? in
                guard p >= Double(step), let key = keys[step] else { return nil }   // whole percents: 98.9 is still 98
                if id == .grok, let previous = alerted[key] {
                    // A changed future deadline or a missing deadline is not evidence of a reset.
                    if previous == .distantPast {
                        if reset > now { alerted[key] = reset }
                        return nil
                    }
                    guard previous <= now, reset > now,
                          reset.timeIntervalSince(previous) >= 15 * 60 else { return nil }
                    return key
                }
                return alerted[key].map({ abs($0.timeIntervalSince(reset)) < 15 * 60 }) == true ? nil : key
            }
            guard !due.isEmpty else { continue }
            for key in due { alerted[key] = reset }
            crossed.append(w)
        }
        return crossed
    }

    public func alertKey(_ w: UsageWindow) -> String { "\(id.rawValue).\(w.id)" }

    /// The time alone today; from any other day the date too, so a days-old reading can't pass for this morning's.
    public func lastUpdated(now: Date = .now) -> String {
        Calendar.current.isDate(fetchedAt, inSameDayAs: now) ? fetchedAt.formatted(date: .omitted, time: .shortened)
            : fetchedAt.formatted(date: .abbreviated, time: .shortened)
    }

    public static let antigravitySignIn = "Antigravity looks signed out. Run agy to sign in, then check again"

    public func healthMessage(at now: Date) -> String? {
        // A pause can keep an older build's instructions on screen indefinitely.
        var detail = self.detail
        if id == .antigravity {
            if detail == "Run agy once to sign in to Antigravity, then click Refresh" { detail = Self.antigravitySignIn }
            if detail?.hasSuffix(", or click Refresh") == true { detail?.removeLast(", or click Refresh".count) }
        }
        return switch health {
        case .ok: nil
        case .needsAuth: detail ?? signInMessage
        case .missingClient: "Install \(displayName) CLI"
        case .stale: "Stale — last updated \(lastUpdated(now: now))" + (detail.map { ". \($0)" } ?? "")
        case .providerError: detail ?? "\(displayName) usage unavailable"
        }
    }

    public var healthMessage: String? { healthMessage(at: .now) }

    /// Here rather than in the adapters, so a needsAuth snapshot saved by an older build also says what to do.
    private var signInMessage: String {
        switch id {
        case .claude: "Sign in to Claude Code, or use Connect"
        case .codex: "Run `codex login` in Terminal"
        case .grok, .antigravity: "Sign in to \(displayName)"   // their adapters always give their own reason
        }
    }

    /// The sign-in Pulse can open itself. Codex and Antigravity sign in only through their own CLIs.
    public var connectTitle: String? {
        health == .needsAuth && (id == .claude || id == .grok) ? "Connect \(displayName)…" : nil
    }

    /// Antigravity's failures hold its polling back (`AgyPause`), so their message gets a button that checks at once.
    public var canCheckAgain: Bool { id == .antigravity && health != .ok && health != .missingClient }
}


/// Keeps one stuck provider from stopping the rest. A task group waits for every child, and a fetch blocked on a `security`
/// prompt or a WebKit call ignores cancellation, so `answer` waits on a stream instead: past `limit` the fetch counts as
/// failed and is cancelled. If it still doesn't end it isn't started again until it does, since each new one would only
/// queue behind the same prompt or lock and hold another thread. The default limit leaves room for the slowest honest
/// failure: Grok's CLI path timing out at every step before its web fallback, about 109 s.
@MainActor
public final class ProviderFetches {
    private let limit: Duration
    private let fetch: @Sendable (AccountID) async -> AccountSnapshot
    private var running: Set<AccountID> = []

    public init(limit: Duration = .seconds(120), fetch: @escaping @Sendable (AccountID) async -> AccountSnapshot) {
        self.limit = limit
        self.fetch = fetch
    }

    /// nil: the provider's last fetch still hasn't ended, so there's nothing new; its snapshot already says it didn't answer.
    public func answer(_ id: AccountID) async -> AccountSnapshot? {
        guard running.insert(id).inserted else { return nil }
        let (answers, sink) = AsyncStream.makeStream(of: AccountSnapshot.self)
        let work = Task {
            let snap = await fetch(id)
            running.remove(id)   // before the answer, so a pass straight after this one can fetch again
            sink.yield(snap)
        }
        let timer = Task {
            try? await Task.sleep(for: limit)
            if !Task.isCancelled { sink.yield(.noAnswer(id)) }
        }
        let first = await answers.first { _ in true }
        timer.cancel()
        work.cancel()
        sink.finish()   // a late answer goes nowhere
        return first
    }
}

/// Everyone asking for one slow thing waits on a single attempt, until `finish` or `limit`. An earlier attempt's limit never
/// wakes a later attempt's waiters.
@MainActor
public final class SharedWait {
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var attempt = 0

    public init() {}

    /// Joins the attempt in flight, or calls `start` to begin one.
    public func join(limit: Duration, start: () -> Void) async {
        await withCheckedContinuation { cont in
            waiting.append(cont)
            guard waiting.count == 1 else { return }
            attempt += 1
            let mine = attempt
            start()
            Task {
                try? await Task.sleep(for: limit)
                if attempt == mine { finish() }
            }
        }
    }

    public func finish() {
        let done = waiting
        waiting = []
        attempt += 1
        done.forEach { $0.resume() }
    }
}

/// "Resets in 51 min" / "Resets in 4h 12m" / "Resets Mon 3:00 AM" / "Resets Fri, Sep 25 at 12:21 PM" (en_US).
/// Time follows the user's locale and 12/24-hour setting. From six days out a weekday alone is
/// ambiguous ("Fri" seen on a Friday means next week), so the date is added.
public func resetLabel(_ date: Date?, now: Date = .now) -> String {
    guard let date else { return "" }
    let s = date.timeIntervalSince(now)
    if s <= 0 { return "Resetting…" }
    // Rounded: a provider's reset wobbles by under a second, and one reset must not read as both 5:59 and 6:00.
    let minutes = max(1, Int((s / 60).rounded()))
    if minutes < 60 { return "Resets in \(minutes) min" }
    if minutes < 24 * 60 { return "Resets in \(minutes / 60)h \(minutes % 60)m" }
    let rounded = Date(timeIntervalSinceReferenceDate: (date.timeIntervalSinceReferenceDate / 60).rounded() * 60)
    return "Resets " + rounded.formatted(dayStyle(secondsAway: s).hour().minute())
}

private func dayStyle(secondsAway s: TimeInterval) -> Date.FormatStyle {
    s < 6 * 86400 ? .dateTime.weekday() : .dateTime.weekday().month().day()
}

/// "At this rate you hit the limit" and "in under 5 min" / "in about 40 min" / "in about 4 hours" / "Sat 3 PM" / "Sat, Nov 14 at 3 PM".
/// nil when there's none or it has passed. Rounded down, so it errs early and can't read later than the reset beside it.
public func forecastLabel(_ date: Date?, now: Date = .now) -> String? {
    guard let date, date > now else { return nil }
    let s = date.timeIntervalSince(now), minutes = Int(s / 60)
    let when: String
    if minutes < 5 {
        when = "in under 5 min"
    } else if minutes < 60 {
        when = "in about \(minutes / 5 * 5) min"
    } else if minutes < 24 * 60 {
        when = "in about \(minutes / 60) hour\(minutes < 120 ? "" : "s")"
    } else {
        let day = dayStyle(secondsAway: s), clock = Locale.current.hourCycle
        let hour = Calendar.current.dateInterval(of: .hour, for: date)?.start ?? date   // the local hour: some zones are off UTC's by 30 min
        // The hour alone on a 24-hour clock prints "Sat, 15", which reads like a date.
        when = hour.formatted(clock == .zeroToTwentyThree || clock == .oneToTwentyFour ? day.hour().minute() : day.hour())
    }
    return "At this rate you hit the limit " + when
}

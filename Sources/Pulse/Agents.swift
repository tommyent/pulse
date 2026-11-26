import Foundation

/// The agents ring on the rail without any UI or system calls: its settings, what the ring and its card show, and when
/// Pulse's own sound and alert fire. The checks compile this file with Breaks.swift and RexAgents.swift.

struct AgentSettings: Codable, Equatable {
    var showOnRail = false   // opt-in: while it's on, Pulse reads Rex all day
    var sound = ""           // a sound's name, as Battery's pickers list them; "" is None, because Rex has sounds of its own
    var waitAlert = true     // the centre-screen alert once an agent has waited `waitMinutes`
    var waitMinutes = 5
    // the quiet rules: the sound and the alert wait
    var holdWhilePaused = true   // while breaks are paused from the cup,
    var holdDuringCalls = true   // while an app uses the microphone or a Pulse voice call runs,
    var holdWhileLocked = true   // and while the screen is locked or the Mac asleep

    static let waitChoices = [1, 2, 5, 10, 15, 30]

    /// The ring is on the rail only with the switch on and Rex found on this Mac: without Rex there's nothing to read.
    func onRail(rexFound: Bool) -> Bool { showOnRail && rexFound }

    init() {}

    // Every field may be missing or unreadable, as in BreakSettings.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = AgentSettings()
        showOnRail = c.lenient(Bool.self, forKey: .showOnRail, in: decoder) ?? d.showOnRail
        sound = c.lenient(String.self, forKey: .sound, in: decoder) ?? d.sound
        waitAlert = c.lenient(Bool.self, forKey: .waitAlert, in: decoder) ?? d.waitAlert
        waitMinutes = max(1, c.lenient(Int.self, forKey: .waitMinutes, in: decoder) ?? d.waitMinutes)
        holdWhilePaused = c.lenient(Bool.self, forKey: .holdWhilePaused, in: decoder) ?? d.holdWhilePaused
        holdDuringCalls = c.lenient(Bool.self, forKey: .holdDuringCalls, in: decoder) ?? d.holdDuringCalls
        holdWhileLocked = c.lenient(Bool.self, forKey: .holdWhileLocked, in: decoder) ?? d.holdWhileLocked
    }
}

/// What the agents ring and its card show at a moment: the agents in the card's order. The active ones (waiting,
/// failed, just finished, working) set the ring's colour, number and tick; idle ones, and finished ones past their
/// 15 minutes, are in the ring only as grey bubbles behind them. Failed ones whose mark was cleared are left out.
struct AgentBoard: Equatable {
    /// In the card's order: waiting for you, failed, just finished, working, idle.
    enum State: Int { case waiting, failed, finished, working, idle }
    enum Tone { case quiet, waiting, failed }

    struct Row: Equatable, Identifiable {
        let agent: BreakAgent
        let state: State
        var id: String { agent.id }

        /// "Asks permission · 12 min", "Failed · 9 min ago", "Finished · just now", "Working", "Idle · 2 days 3 hr".
        func stateText(_ now: Date) -> String {
            let minutes = max(0, Int(now.timeIntervalSince(agent.since ?? now) / 60))
            let hours = minutes / 60, days = hours / 24
            // past a day the minutes go: "1 day 4 hr" is the point for an agent that has sat that long
            let time = minutes < 60 ? "\(minutes) min"
                : days < 1 ? (minutes % 60 == 0 ? "\(hours) hr" : "\(hours) hr \(minutes % 60) min")
                : "\(days) day\(days == 1 ? "" : "s")" + (hours % 24 == 0 ? "" : " \(hours % 24) hr")
            switch state {
            case .idle: return agent.since == nil || minutes < 1 ? "Idle" : "Idle · \(time)"
            case .waiting:
                let asks = switch agent.kind {
                case .permission: "Asks permission"
                case .question: "Asks a question"
                case .auth: "Asks you to sign in"
                case nil: "Waiting for you"
                }
                return minutes < 1 ? asks : "\(asks) · \(time)"
            case .failed: return minutes < 1 ? "Failed · just now" : "Failed · \(time) ago"
            case .finished: return minutes < 1 ? "Finished · just now" : "Finished · \(time) ago"
            case .working: return "Working"
            }
        }
    }

    var rows: [Row] = []

    init() {}

    /// `dismissed`: the failures whose × was clicked, by block, each with the time that failure began. One that fails
    /// again has a new time and shows again.
    init(_ agents: [BreakAgent], dismissed: [String: Date] = [:], now: Date) {
        let listed: [Row] = agents.compactMap { a in
            if a.blocked { return Row(agent: a, state: .waiting) }
            if a.failed { return a.since != nil && dismissed[a.id] == a.since ? nil : Row(agent: a, state: .failed) }
            if a.done, now.timeIntervalSince(a.since ?? now) < BreakAgent.celebration { return Row(agent: a, state: .finished) }
            return Row(agent: a, state: a.idle ? .idle : .working)   // a finish nobody looked at for 15 minutes is idle
        }
        // the longest wait on top; the latest failure and the latest finish first; working ones in a steady order; the
        // longest idle first, one whose time isn't known last
        rows = listed.sorted { a, b in
            if a.state != b.state { return a.state.rawValue < b.state.rawValue }
            switch a.state {
            case .waiting, .idle:
                let (x, y) = (a.agent.since ?? .distantFuture, b.agent.since ?? .distantFuture)
                if x != y { return x < y }
            case .failed, .finished:
                let (x, y) = (a.agent.since ?? .distantPast, b.agent.since ?? .distantPast)
                if x != y { return x > y }
            case .working: break
            }
            return a.id < b.id
        }
    }

    func count(_ state: State) -> Int { rows.filter { $0.state == state }.count }
    /// The rows without the idle ones: whose bubbles are in colour.
    var active: [Row] { rows.filter { $0.state != .idle } }
    /// Waiting or failed.
    var needsYou: Int { count(.waiting) + count(.failed) }
    /// The number under the ring: how many are working, until one needs you; then how many need you, which the
    /// ring's orange or red says. 0 with nobody working or waiting, as the other rings always carry a number.
    var number: Int { needsYou > 0 ? needsYou : count(.working) }
    var needing: [BreakAgent] { rows.filter { $0.state == .waiting || $0.state == .failed }.map(\.agent) }
    /// The ring's colour: red when any agent has failed, orange when one waits.
    var tone: Tone { count(.failed) > 0 ? .failed : count(.waiting) > 0 ? .waiting : .quiet }
    var justFinished: Bool { count(.finished) > 0 }

    /// The ring's bubbles: up to four agents' apps in the card's order, so the active ones come first, those who need
    /// you in front, and the idle ones last. The first `colour` are active and drawn in colour; the rest are idle
    /// and drawn grey. With more than four agents, three and how many more: the idle ones, unless over three are active.
    var bubbles: (apps: [BreakAgent.App], colour: Int, more: Int) {
        let apps = rows.map(\.agent.app), shown = apps.count > 4 ? 3 : apps.count
        return (Array(apps.prefix(shown)), min(shown, active.count), apps.count - shown)
    }

    /// The card's header: "3 need you · 2 working"; only finished agents, "2 finished"; only idle ones, "4 idle".
    var summary: String {
        let need = needsYou, working = count(.working), finished = count(.finished), idle = count(.idle)
        var parts = [need == 1 ? "1 needs you" : need > 1 ? "\(need) need you" : "", working > 0 ? "\(working) working" : ""].filter { !$0.isEmpty }
        if parts.isEmpty, finished > 0 { parts = ["\(finished) finished"] }
        if parts.isEmpty, idle > 0 { parts = ["\(idle) idle"] }
        return parts.joined(separator: " · ")
    }

    /// The card's sections when agents are on more than one Mac: this Mac's first, then each host's by its Rex label,
    /// each with its own rows in the card's order and its own counts. Empty with one Mac, whose card has no headers.
    var macs: [(host: String, board: AgentBoard)] {
        let hosts = Set(rows.map(\.agent.host)).sorted()   // "" is this Mac, and sorts first
        guard hosts.count > 1 else { return [] }
        return hosts.map { host in
            var board = AgentBoard()
            board.rows = rows.filter { $0.agent.host == host }
            return (host, board)
        }
    }

    /// The card's sections and its rows as it lists them, by Mac when it has sections, worked out once. The keyboard
    /// goes through the rows in this order.
    var card: (macs: [(host: String, board: AgentBoard)], rows: [Row]) {
        let macs = macs
        return (macs, macs.isEmpty ? rows : macs.flatMap(\.board.rows))
    }

    /// What VoiceOver reads for the ring.
    var spoken: String {
        let waiting = count(.waiting), failed = count(.failed), finished = count(.finished), working = count(.working), idle = count(.idle)
        let parts = [waiting > 0 ? "\(waiting) waiting for you" : "", failed > 0 ? "\(failed) failed" : "",
                     finished > 0 ? "\(finished) just finished" : "", working > 0 ? "\(working) working" : ""].filter { !$0.isEmpty }
        return (parts.isEmpty ? ["No active agents"] : parts).joined(separator: ", ") + (idle > 0 ? ", \(idle) idle" : "")
    }

    /// The tick on the minimized rail: 4 pt for each agent that needs you, up to the rings' longest tick; none at 0.
    var tick: Double { needsYou == 0 ? 0 : min(20, 4 + 4 * Double(needsYou)) }

    /// Where `count` bubbles sit in the ring: each one's diameter, and their centres from the ring's centre, as
    /// shares of the ring's size. One is a disc in the middle, so a lone agent doesn't pass for its app's usage ring;
    /// from two, discs that overlap and fill the ring: side by side on a slant, a triangle, a tilted square. All stay
    /// inside the ring's inner edge, 0.44 from the centre.
    static func bubblePlaces(_ count: Int) -> (diameter: Double, centres: [(x: Double, y: Double)]) {
        switch count {
        case ...1: (0.56, [(0, 0)])
        case 2: (0.46, [(-0.17, -0.05), (0.17, 0.05)])
        case 3: (0.42, [(-0.17, -0.11), (0.17, -0.09), (0, 0.19)])
        default: (0.37, [(-0.18, -0.151), (0.151, -0.18), (-0.151, 0.18), (0.18, 0.151)])
        }
    }
}

extension AgentBoard.Row {
    /// The pop-up's state, in short words so a pane on another Mac keeps its name: "Approval · 3 min", "Question",
    /// "Sign-in · 6 min"; a failure as the card says it, "Failed · 9 min ago".
    func shortState(_ now: Date) -> String {
        let full = stateText(now)
        guard state == .waiting else { return full }
        let what = switch agent.kind { case .permission: "Approval"; case .question: "Question"; case .auth: "Sign-in"; case nil: "Waiting" }
        return full.range(of: " · ").map { "\(what) · \(full[$0.upperBound...])" } ?? what
    }
}

/// The pop-up beside the agents ring: whoever needs you (waiting or failed), from the moment they do until they no
/// longer do or the pop-up is closed for them. A wait or failure closed with the × or a click on its row stays closed;
/// a new one opens it again. While a quiet rule holds it lists nobody, as the sound and the alert wait; the overlay
/// also hides it while a card is open, which lists the same agents.
struct AgentPopup: Equatable {
    static let most = 3          // rows; past them, "N more need you"

    /// The line for those past the rows shown: "1 more needs you", "2 more need you". The centre alert's too.
    static func more(_ count: Int) -> String { count == 1 ? "1 more needs you" : "\(count) more need you" }
    static let longest = 200     // characters in a row's second line

    private var closed: [String: Date] = [:]      // block → when the wait or failure it was closed for began
    private var announced: [String: Date] = [:]   // the same, for the ones VoiceOver has read out

    /// The rows to list, in the card's order: the longest wait first. Closed waits that have ended are forgotten.
    mutating func rows(_ board: AgentBoard, held: Bool) -> [AgentBoard.Row] {
        let needing = board.rows.filter { $0.state == .waiting || $0.state == .failed }
        let began = Dictionary(needing.map { ($0.id, Self.began($0.agent)) }) { first, _ in first }
        closed = closed.filter { began[$0.key] == $0.value }
        announced = announced.filter { began[$0.key] == $0.value }
        return held ? [] : needing.filter { closed[$0.id] != began[$0.id] }
    }

    /// The × closes it for everyone it lists; a click on a row, for that agent's wait.
    mutating func close(_ agents: [BreakAgent]) {
        for agent in agents { closed[agent.id] = Self.began(agent) }
    }

    /// The rows VoiceOver hasn't read out for this wait yet; from now they count as read.
    mutating func unannounced(_ rows: [AgentBoard.Row]) -> [AgentBoard.Row] {
        let new = rows.filter { announced[$0.id] != Self.began($0.agent) }
        for row in new { announced[row.id] = Self.began(row.agent) }
        return new
    }

    private static func began(_ agent: BreakAgent) -> Date { agent.since ?? .distantPast }

    /// What an agent waits on, as one line of untrusted text: its first line, without invisible formatting, runs of
    /// space, Claude Code's lead-in ("approve ", "answer: ") that the state already says, or anything shaped like a
    /// secret; at most `longest` characters. The pop-up shows it unasked, during a screen share too.
    static func line(_ text: String) -> String {
        let first = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        var line = RexAgents.plain(first).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        for lead in ["approve ", "answer: "] where line.hasPrefix(lead) { line.removeFirst(lead.count) }
        line = redacted(line)
        return line.count > longest ? String(line.prefix(longest - 1)) + "…" : line
    }

    /// Hides values that look like secrets: a bearer token, a key-like name's value (`API_TOKEN=…`, `password: …`,
    /// `?token=…`), a password in a URL, and tokens by their well-known prefixes. Claude Code redacts its own lines
    /// already; this is for every other app's, and for what Pulse reads from Codex's session file.
    static func redacted(_ text: String) -> String {
        var out = text
        for (pattern, template) in secretShapes {
            out = pattern.stringByReplacingMatches(in: out, range: NSRange(out.startIndex..., in: out), withTemplate: template)
        }
        return out
    }

    private static let secretShapes: [(NSRegularExpression, String)] = [
        (#"(?i)\b(bearer|basic)\s+(?!\[REDACTED\])[A-Za-z0-9._~+/=-]{8,}"#, "$1 [REDACTED]"),
        (#"(?i)\b([A-Za-z0-9_-]*(?:api[_-]?key|access[_-]?key|secret|token|passw(?:or)?d|pwd|auth|credentials?)[A-Za-z0-9_-]*['"]?\s*[:=]\s*)(['"]?)(?!\[REDACTED\]|bearer\b|basic\b)[^\s'"&,;]+"#, "$1$2[REDACTED]"),
        (#"://[^/\s:@]+:[^/\s@]+@"#, "://[REDACTED]@"),
        (#"\b(?:sk-[A-Za-z0-9_-]{8,}|sk_(?:live|test)_[A-Za-z0-9]{8,}|gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|xox[abposr]-[A-Za-z0-9-]{8,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,}|glpat-[A-Za-z0-9_-]{16,}|xai-[A-Za-z0-9]{16,})"#, "[REDACTED]"),
    ].map { (try! NSRegularExpression(pattern: $0.0), $0.1) }
}

/// The agents card under the keyboard, once its shortcut has opened it: which row is selected and what a key does.
/// The selection is an agent, not a place in the list, because the rows move as the agents' states change.
struct AgentCardSelection: Equatable {
    enum Key { case up, down, enter, escape }
    enum Outcome: Equatable { case select, show(BreakAgent), close }

    private(set) var id: String?   // nil, or an agent that has left the card: the board's first

    /// The selected row: the one a key chose, while it's in the card; else the board's first, who needs you most (the
    /// longest wait), whichever Mac it's on. Grouped by Mac, that can sit below other Macs' rows.
    func row(in board: AgentBoard) -> AgentBoard.Row? { board.rows.first { $0.id == id } ?? board.rows.first }

    /// ↑ and ↓ move through the rows in the card's order and stop at its ends: holding ↑ always lands on its first row.
    /// Return shows the selected agent's pane, as a click on its row does. Escape closes the card. nil: nothing to do.
    mutating func press(_ key: Key, in board: AgentBoard) -> Outcome? {
        switch key {
        case .escape: return .close
        case .enter: return row(in: board).map { .show($0.agent) }
        case .up, .down:
            let rows = board.card.rows
            guard let current = row(in: board)?.id, let at = rows.firstIndex(where: { $0.id == current }) else { return nil }
            id = rows[min(max(at + (key == .down ? 1 : -1), 0), rows.count - 1)].id
            return .select
        }
    }

    /// What the shortcut does: it opens the agents card, and closes it only when that card is the one open.
    static func shortcutOpens(cardVisible: Bool, sideCard: String?) -> Bool { !(cardVisible && sideCard == "agents") }
}

/// A quiet rule that is holding Pulse's own sound and alert for agents right now.
enum AgentHold: Equatable {
    case locked, onBreak, voiceCall, paused(until: Date), call, rexInFront

    /// The rule in force. Two hold always, with no switch: a break on screen, which covers the alert and makes Pulse
    /// the app in front, and Rex in front, where you're already there and Rex shows its own marks. `microphone` is
    /// read only when no rule before it holds: reading it costs a couple of milliseconds.
    static func current(_ s: AgentSettings, now: Date, locked: Bool, onBreak: Bool, voiceCall: Bool, pausedUntil: Date?,
                        rexInFront: Bool, microphone: () -> Bool) -> AgentHold? {
        if s.holdWhileLocked, locked { return .locked }
        if onBreak { return .onBreak }
        if s.holdDuringCalls, voiceCall { return .voiceCall }
        if s.holdWhilePaused, let until = pausedUntil, until > now { return .paused(until: until) }
        if s.holdDuringCalls, microphone() { return .call }
        return rexInFront ? .rexInFront : nil
    }

    /// A break holds while it's on screen and for 3 s after it: Pulse was the app in front for it, and what was in
    /// front before (Rex, perhaps) needs a moment to come back.
    static func breakHolds(onScreen: Bool, ended: Date, now: Date) -> Bool {
        onScreen || now.timeIntervalSince(ended) < 3
    }

    /// Whether the ring carries the bell with a stroke and the card says why: not for Rex in front, which is most of
    /// the day, and not for a lock or a break, when the rail can't be seen.
    var shown: Bool { self != .rexInFront && self != .locked && self != .onBreak }

    /// The card's last line while the rule holds. `time` writes the pause's end as a time of day.
    func line(_ time: (Date) -> String) -> String? {
        switch self {
        case let .paused(until): "Sounds and alerts wait until breaks resume at \(time(until))"
        case .call: "Sounds and alerts wait for your call to end"
        case .voiceCall: "Sounds and alerts wait for your voice call to end"
        case .locked, .onBreak, .rexInFront: nil
        }
    }

    /// The alert's second line once the rule is over.
    var after: String? {
        switch self {
        case .paused: "While breaks were paused"
        case .call: "During your call"
        case .voiceCall: "During your voice call"
        case .locked: "While the screen was locked"
        case .onBreak: "During your break"
        case .rexInFront: nil
        }
    }
}

/// Decides when Pulse's own sound and centre-screen alert fire for agents that need you. The sound comes once as a
/// wait begins. The alert comes once a wait it hasn't announced passes the chosen minutes, and then covers everyone
/// who needs you, so each wait is announced once. While a quiet rule holds, neither fires; afterwards one alert (or,
/// with the alert off, one sound) covers whoever still needs you.
struct AgentNotifier {
    struct Result: Equatable {
        var sound = false   // play the chosen sound
        var alert = false   // show the alert, or leave the open one up
        var after: AgentHold?   // the rule that held this alert back
    }

    private var sounded: [String: Date] = [:]   // block → the wait (when it began) whose sound has played or was held
    private var alerted: [String: Date] = [:]   // block → the wait an alert has covered
    private var heldBack: AgentHold?            // the rule that last held a sound or an alert
    private var owesSound = false

    /// `needing`: the agents that need you now (`AgentBoard.needing`). Call it when they change and every few seconds
    /// while there are any.
    mutating func step(_ needing: [BreakAgent], now: Date, settings: AgentSettings, hold: AgentHold?) -> Result {
        let waits = Dictionary(needing.map { ($0.id, $0.since ?? now) }) { first, _ in first }
        // an agent that was answered, or ran and waits again, starts over
        sounded = sounded.filter { waits[$0.key] == $0.value }
        alerted = alerted.filter { waits[$0.key] == $0.value }
        if needing.isEmpty { heldBack = nil; owesSound = false; return Result() }

        let fresh = needing.filter { sounded[$0.id] == nil }
        let due = settings.waitAlert && needing.contains {
            alerted[$0.id] == nil && now.timeIntervalSince(waits[$0.id] ?? now) >= Double(settings.waitMinutes) * 60
        }
        let wantsSound = !settings.sound.isEmpty && !fresh.isEmpty
        for agent in fresh { sounded[agent.id] = waits[agent.id] }
        if let hold {
            if wantsSound || due { heldBack = hold }
            if wantsSound { owesSound = true }
            return Result()
        }
        var result = Result()
        if due {
            for agent in needing { alerted[agent.id] = waits[agent.id] }
            result = Result(alert: true, after: heldBack)   // the alert has the system sound: no second one
        } else if wantsSound || (owesSound && !settings.sound.isEmpty) {
            result.sound = true
        }
        heldBack = nil
        owesSound = false
        return result
    }
}

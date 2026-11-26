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

extension BreakAgent {
    /// One wait or failure: when it began, the process that reported it, its app and what it waits for. Another
    /// process in the same pane waiting for the same thing is another wait.
    struct Wait: Equatable {
        let since: Date?, pid: Int32?, app: App, kind: Kind?, failed: Bool
    }
    var wait: Wait { Wait(since: since, pid: pid, app: app, kind: kind, failed: failed) }
}

/// The pop-up beside the agents ring: whoever needs you (waiting or failed), from the moment they do until they no
/// longer do or the pop-up is closed for them. A wait or failure closed with the × or a click on its row stays closed;
/// a new one opens it again. While a quiet rule holds it lists nobody, as the sound and the alert wait; the overlay
/// also hides it while a card is open, which lists the same agents. Everything it keeps for a wait (closed, read out,
/// what a Codex agent asks, a line already worked out) is for that exact wait (`BreakAgent.Wait`), and goes with it.
struct AgentPopup {
    static let most = 3          // rows; past them, "N more need you"

    /// The line for those past the rows shown: "1 more needs you", "2 more need you". The centre alert's too.
    static func more(_ count: Int) -> String { count == 1 ? "1 more needs you" : "\(count) more need you" }
    static let longest = 200     // characters in a row's second line
    static let readable = 2000   // characters in a first line worth looking at; a longer one gets no line

    private struct Ask { let wait: BreakAgent.Wait; let line: String }
    private struct Tries { let wait: BreakAgent.Wait; let count: Int; let last: Date }
    private struct Worked { let msg: String; let line: String }

    private var closed: [String: BreakAgent.Wait] = [:]      // block → the wait or failure it was closed for
    private var announced: [String: BreakAgent.Wait] = [:]   // the same, for the ones VoiceOver has read out
    private var asks: [String: Ask] = [:]                    // what a waiting Codex agent asks, as its line
    private var tries: [String: Tries] = [:]                 // its session file read for this wait
    private var worked: [String: Worked] = [:]               // a Rex line already made into the row's line

    /// The rows to list, in the card's order: the longest wait first. What was kept for waits that have ended goes.
    mutating func rows(_ board: AgentBoard, held: Bool) -> [AgentBoard.Row] {
        let needing = board.rows.filter { $0.state == .waiting || $0.state == .failed }
        var current: [String: BreakAgent.Wait] = [:]
        for row in needing where current[row.id] == nil { current[row.id] = row.agent.wait }
        closed = closed.filter { current[$0.key] == $0.value }
        announced = announced.filter { current[$0.key] == $0.value }
        asks = asks.filter { current[$0.key] == $0.value.wait }
        tries = tries.filter { current[$0.key] == $0.value.wait }
        worked = worked.filter { current[$0.key] != nil }
        return held ? [] : needing.filter { closed[$0.id] != $0.agent.wait }
    }

    /// The × closes it for everyone it lists; a click on a row, for that agent's wait.
    mutating func close(_ agents: [BreakAgent]) {
        for agent in agents { closed[agent.id] = agent.wait }
    }

    /// The rows VoiceOver hasn't read out for this wait yet; from now they count as read.
    mutating func unannounced(_ rows: [AgentBoard.Row]) -> [AgentBoard.Row] {
        let new = rows.filter { announced[$0.id] != $0.agent.wait }
        for row in new { announced[row.id] = row.agent.wait }
        return new
    }

    /// The Codex agents whose session file to read now for their question (`AgentContext.codexAsks`): in the rows the
    /// pop-up shows, on this Mac, waiting on a question, with nothing found yet for this wait. An approval is never
    /// read. Codex may write the question a moment after Rex hears of the wait, so a wait gets three reads, 2 s apart
    /// at least. None while the pop-up isn't `visible` (a card hides it): those reads wait, uncounted, until it shows.
    mutating func codexReads(_ shown: [AgentBoard.Row], visible: Bool, now: Date) -> [BreakAgent] {
        guard visible else { return [] }
        let wanted = shown.prefix(Self.most).map(\.agent).filter { agent in
            guard agent.app == .codex, agent.blocked, agent.kind == .question,
                  agent.host.isEmpty, agent.pid != nil, agent.since != nil, asks[agent.id] == nil else { return false }
            guard let tried = tries[agent.id], tried.wait == agent.wait else { return true }
            return tried.count < 3 && now.timeIntervalSince(tried.last) >= 2
        }
        for agent in wanted {
            let before = tries[agent.id].flatMap { $0.wait == agent.wait ? $0.count : nil } ?? 0
            tries[agent.id] = Tries(wait: agent.wait, count: before + 1, last: now)
        }
        return wanted
    }

    /// A read's result, kept as its row's line only, and only while the agent is still in that very wait: a read that
    /// finishes after the agent moved on, another process took the pane, or the reading stopped is dropped.
    mutating func found(_ text: String?, for agent: BreakAgent, in board: AgentBoard) {
        guard let text, board.rows.contains(where: { $0.id == agent.id && $0.state == .waiting && $0.agent.wait == agent.wait }) else { return }
        let line = Self.line(text)
        if !line.isEmpty { asks[agent.id] = Ask(wait: agent.wait, line: line) }
    }

    /// The second line of each row shown, by block: Claude Code's and Grok's own line through Rex, and for a Codex agent
    /// only the question its session file on this Mac holds, whatever Rex carries; none for a Codex approval, a Codex
    /// agent on another Mac, or Antigravity, whose lines haven't been looked at. A line is worked out once for each
    /// Rex line.
    mutating func lines(_ rows: [AgentBoard.Row]) -> [String: String] {
        var out: [String: String] = [:]
        for row in rows.prefix(Self.most) where out[row.id] == nil {
            let agent = row.agent
            var line = ""
            switch agent.app {
            case .claude, .grok:
                if let done = worked[agent.id], done.msg == agent.msg { line = done.line } else {
                    line = Self.line(agent.msg)
                    worked[agent.id] = Worked(msg: agent.msg, line: line)
                }
            case .codex:
                if agent.host.isEmpty, agent.kind == .question, let ask = asks[agent.id], ask.wait == agent.wait { line = ask.line }
            case .antigravity: break
            }
            if !line.isEmpty { out[agent.id] = line }
        }
        return out
    }

    /// What an agent waits on, as one line of untrusted text: its first line (empty when the text starts with a line
    /// break: the rest is notes), without invisible formatting, runs of space, Claude Code's lead-in ("approve ",
    /// "answer: ") that the state already says, or what looks like a secret (`redacted`); at most `longest` characters.
    /// Nothing for a first line past `readable`, or one whose secret can't be told where it ends. Only the first line
    /// is read. The pop-up shows it unasked, during a screen share too.
    static func line(_ text: String) -> String {
        let first = text.prefix(readable + 1).prefix { !$0.isNewline }   // "\r\n" is one Character
        guard first.count <= readable else { return "" }
        var line = RexAgents.plain(String(first)).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        for lead in ["approve ", "answer: "] where line.hasPrefix(lead) { line.removeFirst(lead.count) }
        guard let clean = redacted(line) else { return "" }
        return clean.count > longest ? String(clean.prefix(longest - 1)) + "…" : clean
    }

    /// Hides, as far as it can tell them, values that look like secrets: a bearer token, a key-like name's value
    /// (`API_TOKEN=…`, `password: "…"`, `--token …`, `?token=…`), a password in a URL, and tokens by their well-known
    /// prefixes. A key-like name's value is read as the shell reads one word (`valueEnd`): quoted pieces side by side
    /// (`'it'"'"'s'`), escapes and all. nil when where such a value ends can't be told (a quote never closes): then
    /// the line is left out. Claude Code redacts its own lines already; this is for every other app's, and for what
    /// Pulse reads from Codex's session file. Best effort: a secret in no shape it knows stays as it is.
    static func redacted(_ text: String) -> String? {
        var out = replaced(text, bearer) { $0(1) + " [REDACTED]" }
        for name in [named, option] {
            guard let hidden = hidingValues(out, after: name) else { return nil }
            out = hidden
        }
        out = replaced(out, inURL) { _ in "://[REDACTED]@" }
        return replaced(out, prefixed) { _ in "[REDACTED]" }
    }

    /// `text` with each match of `pattern` replaced by what `hide` makes of its capture groups.
    private static func replaced(_ text: String, _ pattern: NSRegularExpression, _ hide: (_ group: (Int) -> String) -> String) -> String {
        let source = text as NSString
        var kept = "", from = 0
        for match in pattern.matches(in: text, range: NSRange(location: 0, length: source.length)) {
            kept += source.substring(with: NSRange(location: from, length: match.range.location - from))
            kept += hide { source.substring(with: match.range(at: $0)) }
            from = NSMaxRange(match.range)
        }
        return kept + source.substring(from: from)
    }

    /// `text` with the value after each key-like name `name` matches hidden; nil when one's end can't be told.
    private static func hidingValues(_ text: String, after name: NSRegularExpression) -> String? {
        let units = Array(text.utf16), source = text as NSString
        var kept = "", from = 0
        for match in name.matches(in: text, range: NSRange(location: 0, length: units.count)) where match.range.location >= from {
            let start = NSMaxRange(match.range)
            guard let end = valueEnd(units, from: start) else { return nil }
            guard end > start else { continue }
            kept += source.substring(with: NSRange(location: from, length: start - from))
            kept += masked(source.substring(with: NSRange(location: start, length: end - start)))
            from = end
        }
        return kept + source.substring(from: from)
    }

    /// Where a key-like name's value that starts at `start` ends (UTF-16 offsets): one shell word. Quoted pieces side
    /// by side belong to it, and a quote the name sits in (read from the line's start; a ' between letters is an
    /// apostrophe) closes inside it. Outside quotes a space or a separator (`&,;` and closing brackets, for JSON and
    /// query strings) ends it, and inside the quote the name sits in, `&` does (a query string in a quoted URL). JSON's
    /// own `\"…\"` inside a shell string ends at its own close. nil when a quote never closes: the end can't be told.
    static func valueEnd(_ u: [UInt16], from start: Int) -> Int? {
        let backslash: UInt16 = 0x5C, double: UInt16 = 0x22, single: UInt16 = 0x27, dollar: UInt16 = 0x24, amp: UInt16 = 0x26
        let ends: Set<UInt16> = [0x20, amp, 0x2C, 0x3B, 0x7D, 0x5D, 0x29]   // space & , ; } ] )
        func letter(_ k: Int) -> Bool {
            k >= 0 && k < u.count && (u[k] >= 0x80 || (u[k] | 0x20) >= 0x61 && (u[k] | 0x20) <= 0x7A)
        }
        var outer: UInt16?, i = 0
        while i < start {
            let c = u[i]
            if c == backslash { i += 2; continue }
            if let q = outer { if c == q { outer = nil } }
            else if c == double || c == single && !(letter(i - 1) && letter(i + 1)) { outer = c }
            i += 1
        }
        if start + 1 < u.count, u[start] == backslash, u[start + 1] == double {
            var j = start + 2
            while j + 1 < u.count {
                if u[j] == backslash { if u[j + 1] == double { return j + 2 }; j += 2 } else { j += 1 }
            }
            return nil
        }
        var open = outer, inOuter = outer != nil
        i = start
        while i < u.count {
            let c = u[i]
            if c == backslash { i += 2; continue }
            if let q = open {
                if c == q { open = nil; inOuter = false } else if inOuter, c == amp { return i }
            } else if ends.contains(c) {
                return i
            } else if c == double || c == single {
                open = c
            } else if c == dollar, i + 1 < u.count, u[i + 1] == single {
                open = single
                i += 1
            }
            i += 1
        }
        return open == nil ? u.count : nil
    }

    /// A value hidden, with the quotes it opened and closed with: `"[REDACTED]"`, `\"[REDACTED]\"`, `[REDACTED]'`.
    private static func masked(_ value: String) -> String {
        let quotes = [#"\""#, "\"", "'"]
        let opening = quotes.first { value.hasPrefix($0) } ?? ""
        let closing = value.count > opening.count ? quotes.first { value.hasSuffix($0) } ?? "" : ""
        return opening + "[REDACTED]" + closing
    }

    private static let secretName = #"[A-Za-z0-9_-]*(?:api[_-]?key|access[_-]?key|secret|token|passw(?:or)?d|pwd|auth|credentials?)[A-Za-z0-9_-]*"#
    private static func pattern(_ text: String) -> NSRegularExpression { try! NSRegularExpression(pattern: text) }
    private static let bearer = pattern(#"(?i)\b(bearer|basic)\s+(?!\[REDACTED\])[A-Za-z0-9._~+/=-]{8,}"#)
    /// `name=value`, `"name": "value"`, `\"name\":\"value\"`: up to where the value starts
    private static let named = pattern(#"(?i)\b"# + secretName + #"(?:\\?['"])?\s*[:=]\s*+(?!\[REDACTED\]|bearer\b|basic\b)"#)
    /// `--password value`, `--api-key "two words"`: up to where the value starts
    private static let option = pattern(#"(?i)(?:^|\s)--?"# + secretName + #"\s++(?!-|\[REDACTED\]|bearer\b|basic\b)"#)
    private static let inURL = pattern(#"://[^/\s:@]+:[^/\s@]+@"#)
    private static let prefixed = pattern(#"\b(?:sk-[A-Za-z0-9_-]{8,}|sk_(?:live|test)_[A-Za-z0-9]{8,}|gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|xox[abposr]-[A-Za-z0-9-]{8,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,}|glpat-[A-Za-z0-9_-]{16,}|xai-[A-Za-z0-9]{16,})"#)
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

/// A quiet rule that is holding the agents pop-up, Pulse's own sound and its alert right now.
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

    /// The rule the ring and the card explain: one that is `shown`, whatever the sound and alert settings, since every
    /// rule holds the pop-up.
    static func explained(_ rule: AgentHold?) -> AgentHold? { rule?.shown == true ? rule : nil }

    /// The card's last line while the rule holds. `time` writes the pause's end as a time of day.
    func line(_ time: (Date) -> String) -> String? {
        switch self {
        case let .paused(until): "The pop-up, sounds and alerts wait until breaks resume at \(time(until))"
        case .call: "The pop-up, sounds and alerts wait for your call to end"
        case .voiceCall: "The pop-up, sounds and alerts wait for your voice call to end"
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

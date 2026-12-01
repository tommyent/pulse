import Foundation

/// The agents ring on the rail without any UI or system calls: its settings, what the ring and its card show, and when
/// Pulse's own sound and alert fire. The checks compile this file with Breaks.swift and RexAgents.swift.

struct AgentSettings: Codable, Equatable {
    var showOnRail = false   // opt-in: while it's on, Pulse reads Rex all day
    var sound = ""           // a sound's name, as Battery's pickers list them; "" is None, because Rex has sounds of its own
    var waitAlert = true     // the centre-screen alert once an agent has waited `waitMinutes`
    var waitMinutes = 5
    // the quiet rules: the pop-up, the sound and the alert wait
    var holdWhilePaused = true   // while breaks are paused from the cup,
    var holdDuringCalls = true   // (only the sound) while an app uses the microphone or a Pulse voice call runs,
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
            // no age when the state's start isn't known: none given, or a snapshot without Rex's time
            let known = agent.since != nil && agent.sinceKnown
            switch state {
            case .idle: return !known || minutes < 1 ? "Idle" : "Idle · \(time)"
            case .waiting:
                let asks = switch agent.kind {
                case .permission: "Asks permission"
                case .question: "Asks a question"
                case .auth: "Asks you to sign in"
                case nil: "Waiting for you"
                }
                return !known ? asks : minutes < 1 ? "\(asks) · just now" : "\(asks) · \(time)"
            case .failed: return !known ? "Failed" : minutes < 1 ? "Failed · just now" : "Failed · \(time) ago"
            case .finished: return !known ? "Finished" : minutes < 1 ? "Finished · just now" : "Finished · \(time) ago"
            case .working: return "Working"
            }
        }
    }

    var rows: [Row] = []

    init() {}

    /// `dismissed`: the failures whose × was clicked, by block, each as that failure (`BreakAgent.Wait`). One that fails
    /// again is another failure and shows again.
    init(_ agents: [BreakAgent], dismissed: [String: BreakAgent.Wait] = [:], now: Date) {
        let listed: [Row] = agents.compactMap { a in
            if a.blocked { return Row(agent: a, state: .waiting) }
            if a.failed { return dismissed[a.id] == a.wait ? nil : Row(agent: a, state: .failed) }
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
    /// The pop-up's state, in short words so a pane on another Mac keeps its name: "Approval · 3 min", "Question · just
    /// now", "Sign-in · 6 min"; a failure as the card says it, "Failed · 9 min ago".
    func shortState(_ now: Date) -> String {
        let full = stateText(now)
        guard state == .waiting else { return full }
        let what = switch agent.kind { case .permission: "Approval"; case .question: "Question"; case .auth: "Sign-in"; case nil: "Waiting" }
        return full.range(of: " · ").map { "\(what) · \(full[$0.upperBound...])" } ?? what
    }
}

extension BreakAgent {
    /// One wait or failure: the process that reported it, its app, what it waits for, and when it was first reported
    /// (`opened`, not its start, which a later report can correct). Another process in the same pane waiting for the
    /// same thing is another wait; the same one whose start becomes known is still the same wait. What is done for a
    /// wait (its sound, its alert, its pop-up closed or read out, its failure cleared) is done for it by this.
    struct Wait: Equatable {
        let opened: Date?, pid: Int32?, app: App, kind: Kind?, failed: Bool
    }
    var wait: Wait { Wait(opened: opened ?? since, pid: pid, app: app, kind: kind, failed: failed) }
}

/// The pop-up beside the agents ring: whoever needs you (waiting or failed), from the moment they do until they no
/// longer do or the pop-up is closed for them. A wait or failure closed with the × or a click on its row stays closed;
/// a new one opens it again. While a quiet rule other than a call holds (`AgentHold.holdsAll`) it lists nobody; the overlay
/// also hides it while a card is open, which lists the same agents. Everything it keeps for a wait (closed, read out,
/// what a Codex agent asks, a line already worked out) is for that exact wait (`BreakAgent.Wait`), and goes with it.
struct AgentPopup {
    static let most = 3          // rows; past them, "N more need you"

    /// The line for those past the rows shown: "1 more needs you", "2 more need you". The centre alert's too.
    static func more(_ count: Int) -> String { count == 1 ? "1 more needs you" : "\(count) more need you" }
    static let longest = 200     // characters in a row's second line
    static let readable = 2000   // characters of a first line looked at; a longer one is cut there, then shortened

    /// What a Codex read is for: the wait, and the start it was read against, which is what vouched for the process.
    /// A read for another start (one learnt or corrected since) answers nothing about this one, as a cached line or a
    /// read still under way: it's dropped, and the wait is read again.
    private struct ReadFor: Equatable { let wait: BreakAgent.Wait; let since: Date?; let known: Bool }
    private static func readFor(_ agent: BreakAgent) -> ReadFor { ReadFor(wait: agent.wait, since: agent.since, known: agent.sinceKnown) }
    private struct Ask { let read: ReadFor; let line: String }
    private struct Tries { let read: ReadFor; let count: Int; let last: Date }
    private struct Worked { let msg: String; let line: String }

    private var closed: [String: BreakAgent.Wait] = [:]      // block → the wait or failure it was closed for
    private var announced: [String: BreakAgent.Wait] = [:]   // the same, for the ones VoiceOver has read out
    private var asks: [String: Ask] = [:]                    // what a waiting Codex agent asks, as its line
    private var tries: [String: Tries] = [:]                 // its session file read for this wait
    private var worked: [String: Worked] = [:]               // a Rex line already made into the row's line

    /// The rows to list, in the card's order: the longest wait first. What was kept for waits that have ended goes.
    mutating func rows(_ board: AgentBoard, held: Bool) -> [AgentBoard.Row] {
        let needing = board.rows.filter { $0.state == .waiting || $0.state == .failed }
        var current: [String: BreakAgent.Wait] = [:], reads: [String: ReadFor] = [:]
        for row in needing where current[row.id] == nil {
            current[row.id] = row.agent.wait
            reads[row.id] = Self.readFor(row.agent)
        }
        closed = closed.filter { current[$0.key] == $0.value }
        announced = announced.filter { current[$0.key] == $0.value }
        asks = asks.filter { reads[$0.key] == $0.value.read }
        tries = tries.filter { reads[$0.key] == $0.value.read }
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
            // only with a start that can vouch for the process (`AgentContext.process(of:)`): none is spent before
            guard agent.app == .codex, agent.blocked, agent.kind == .question, agent.sinceKnown,
                  agent.host.isEmpty, agent.pid != nil, agent.since != nil, asks[agent.id] == nil else { return false }
            guard let tried = tries[agent.id], tried.read == Self.readFor(agent) else { return true }
            return tried.count < 3 && now.timeIntervalSince(tried.last) >= 2
        }
        for agent in wanted {
            let before = tries[agent.id].flatMap { $0.read == Self.readFor(agent) ? $0.count : nil } ?? 0
            tries[agent.id] = Tries(read: Self.readFor(agent), count: before + 1, last: now)
        }
        return wanted
    }

    /// A read's result, kept as its row's line only, and only while the agent is still in that very wait with the
    /// start it was read against: a read that finishes after the agent moved on, another process took the pane, the
    /// start was learnt or corrected, or the reading stopped is dropped.
    mutating func found(_ text: String?, for agent: BreakAgent, in board: AgentBoard) {
        let read = Self.readFor(agent)
        guard let text, board.rows.contains(where: { $0.id == agent.id && $0.state == .waiting && Self.readFor($0.agent) == read }) else { return }
        let line = Self.line(text)
        if !line.isEmpty { asks[agent.id] = Ask(read: read, line: line) }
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
                if agent.host.isEmpty, agent.kind == .question, let ask = asks[agent.id], ask.read == Self.readFor(agent) { line = ask.line }
            case .antigravity: break
            }
            if !line.isEmpty { out[agent.id] = line }
        }
        return out
    }

    /// What an agent waits on, as one line: what it sent Rex (or, for a Codex question, what its session file holds),
    /// as it is, only formatted: its first line (empty when the text starts with a line break: the rest is notes),
    /// without invisible formatting (`RexAgents.plain`) or runs of space, without Claude Code's lead-in ("approve ",
    /// "answer: ") that the state already says, and at most `longest` characters, a longer one ending in "…". Pulse
    /// hides nothing in it: a value Claude Code redacted shows as Claude wrote it, and anything an agent sends shows as
    /// sent. Only the first `readable` characters of the first line are read; past them it's shortened as any long line.
    static func line(_ text: String) -> String {
        let first = text.prefix(readable + 1).prefix { !$0.isNewline }   // "\r\n" is one Character
        let cut = first.count > readable
        var line = RexAgents.plain(String(first.prefix(readable))).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        for lead in ["approve ", "answer: "] where line.hasPrefix(lead) { line.removeFirst(lead.count) }
        guard !line.isEmpty, cut || line.count > longest else { return line }
        return String(line.prefix(longest - 1)) + "…"
    }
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

/// A quiet rule that is holding the agents pop-up, Pulse's own sound and its alert right now; a call, only the sound.
enum AgentHold: Equatable {
    case locked, onBreak, voiceCall, paused(until: Date), call

    /// The rule in force. A break on screen, which covers the alert and makes Pulse the app in front, holds always,
    /// with no switch. The rules that hold everything go before a call, which holds only the sound. `microphone` is
    /// read only when no rule before it holds: reading it costs a couple of milliseconds.
    static func current(_ s: AgentSettings, now: Date, locked: Bool, onBreak: Bool, voiceCall: Bool, pausedUntil: Date?,
                        microphone: () -> Bool) -> AgentHold? {
        if s.holdWhileLocked, locked { return .locked }
        if onBreak { return .onBreak }
        if s.holdWhilePaused, let until = pausedUntil, until > now { return .paused(until: until) }
        if s.holdDuringCalls, voiceCall { return .voiceCall }
        if s.holdDuringCalls, microphone() { return .call }
        return nil
    }

    /// Whether the rule holds the pop-up and the alert as well as the sound. A call holds only the sound, until it's
    /// over: the pop-up lists who needs you and the alert comes on time, without its system sound.
    var holdsAll: Bool { self != .call && self != .voiceCall }

    /// A break holds while it's on screen and for 3 s after it: Pulse was the app in front for it, and what was in
    /// front before (Rex, perhaps) needs a moment to come back.
    static func breakHolds(onScreen: Bool, ended: Date, now: Date) -> Bool {
        onScreen || now.timeIntervalSince(ended) < 3
    }

    /// Whether the ring carries the bell with a stroke and the card says why: not for a lock or a break, when the rail
    /// can't be seen.
    var shown: Bool { self != .locked && self != .onBreak }

    /// The rule the ring and the card explain: one that is `shown`. A pause, whatever the sound and alert settings,
    /// since it holds the pop-up; a call only while a sound is chosen (`sound`), the one thing it holds.
    static func explained(_ rule: AgentHold?, sound: Bool) -> AgentHold? {
        guard let rule, rule.shown, rule.holdsAll || sound else { return nil }
        return rule
    }

    /// The card's last line while the rule holds. `time` writes the pause's end as a time of day.
    func line(_ time: (Date) -> String) -> String? {
        switch self {
        case let .paused(until): "The pop-up, sounds and alerts wait until breaks resume at \(time(until))"
        case .call: "The sound waits for your call to end"
        case .voiceCall: "The sound waits for your voice call to end"
        case .locked, .onBreak: nil
        }
    }

    /// The alert's second line once the rule that held it is over. A call holds no alert.
    var after: String? {
        switch self {
        case .paused: "While breaks were paused"
        case .locked: "While the screen was locked"
        case .onBreak: "During your break"
        case .call, .voiceCall: nil
        }
    }
}

/// Decides when Pulse's own sound and centre-screen alert fire for agents that need you. The sound comes once as a
/// wait begins. The alert comes once a wait it hasn't announced passes the chosen minutes, and then covers everyone
/// who needs you, so each wait is announced once. While a quiet rule holds, neither fires; afterwards one alert (or,
/// with the alert off, one sound) covers whoever still needs you. A call holds only the sound: the alert comes on
/// time without its system sound, and the sound plays once the call is over.
struct AgentNotifier {
    struct Result: Equatable {
        var sound = false   // play the chosen sound
        var alert = false   // show the alert, or leave the open one up
        var after: AgentHold?   // the rule that held this alert back
        var quiet = false   // the alert without its system sound: a call is on
    }

    private var sounded: [String: BreakAgent.Wait] = [:]   // block → the wait whose sound has played or was held
    private var alerted: [String: BreakAgent.Wait] = [:]   // block → the wait an alert has covered
    private var heldBack: AgentHold?                       // the rule that last held a sound or an alert
    private var owedSound: [String: BreakAgent.Wait] = [:] // block → the wait whose sound a hold kept back

    /// `needing`: the agents that need you now (`AgentBoard.needing`). Call it when they change and every few seconds
    /// while there are any. A wait's minutes count from the best start known for it, so one whose start becomes known
    /// may fall due sooner; one already alerted stays alerted.
    mutating func step(_ needing: [BreakAgent], now: Date, settings: AgentSettings, hold: AgentHold?) -> Result {
        let waits = Dictionary(needing.map { ($0.id, $0.wait) }) { first, _ in first }
        // an agent that was answered, or ran and waits again, starts over
        sounded = sounded.filter { waits[$0.key] == $0.value }
        alerted = alerted.filter { waits[$0.key] == $0.value }
        owedSound = owedSound.filter { waits[$0.key] == $0.value }
        if needing.isEmpty { heldBack = nil; return Result() }

        let fresh = needing.filter { sounded[$0.id] == nil }
        let due = settings.waitAlert && needing.contains {
            alerted[$0.id] == nil && now.timeIntervalSince($0.since ?? now) >= Double(settings.waitMinutes) * 60
        }
        let wantsSound = !settings.sound.isEmpty && !fresh.isEmpty
        for agent in fresh { sounded[agent.id] = waits[agent.id] }
        if wantsSound, hold != nil { for agent in fresh { owedSound[agent.id] = waits[agent.id] } }
        if let hold, hold.holdsAll {
            if wantsSound || due { heldBack = hold }
            return Result()
        }
        let call = hold != nil
        var result = Result()
        if due {
            for agent in needing { alerted[agent.id] = waits[agent.id] }
            // the alert has the system sound, so no second one; during a call, neither
            result = Result(alert: true, after: heldBack, quiet: call)
        } else if !call, wantsSound || (!owedSound.isEmpty && !settings.sound.isEmpty) {
            result.sound = true
        }
        heldBack = nil
        if !call { owedSound = [:] }   // a call keeps the sound owed until it's over
        return result
    }
}

/// What the open agents alert does when the rows it shows change: nothing; redraw in place when the same agents show
/// something new or in another order (an age that became known, a new line), with no sound, no new announcement and
/// the same Dismiss; or list anew when who is in it changes (still no sound while it's open).
enum AlertRefresh: Equatable {
    case none, redraw, relist

    static func from(_ shown: [AgentBoard.Row], to rows: [AgentBoard.Row]) -> AlertRefresh {
        if rows == shown { return .none }
        return Set(rows.map(\.id)) == Set(shown.map(\.id)) ? .redraw : .relist
    }
}

/// The centre-screen agents alert: who it lists while open, which waits have been clicked away (`BreakAgent.Wait`,
/// as in `AgentPopup`), and what each board update should do (`AlertRefresh`, or closing once nobody's left).
struct AgentAlert {
    enum Action: Equatable {
        case none
        case show(rows: [AgentBoard.Row], finished: [AgentBoard.Row], after: AgentHold?, relist: Bool, sound: Bool)
        case close
    }

    private(set) var isOpen = false
    private var rows: [AgentBoard.Row] = []          // needing + finished last shown in the open alert
    private var after: AgentHold?
    private var clicked: [String: BreakAgent.Wait] = [:]   // block → wait clicked away while this alert is open

    /// Advances the alert for `board`. Opens when `fire` is true; while open, drops clicked waits, shows new waits,
    /// redraws in place when the same agents change, and closes once nobody needing you is left on it.
    mutating func update(_ board: AgentBoard, fire: Bool, after: AgentHold?) -> Action {
        let allNeeding = board.rows.filter { $0.state == .waiting || $0.state == .failed }
        var current: [String: BreakAgent.Wait] = [:]
        for row in allNeeding where current[row.id] == nil { current[row.id] = row.agent.wait }
        clicked = clicked.filter { current[$0.key] == $0.value }
        guard fire || isOpen else { return .none }
        let needing = allNeeding.filter { clicked[$0.id] != $0.agent.wait }
        let finished = board.rows.filter { $0.state == .finished }
        guard !needing.isEmpty else {
            let wasOpen = isOpen
            dismiss()
            return wasOpen ? .close : .none
        }
        let next = needing + finished
        let nextAfter = fire ? after : self.after
        var change = !isOpen ? AlertRefresh.relist : AlertRefresh.from(rows, to: next)
        if change == .none, nextAfter != self.after { change = .redraw }
        guard change != .none else { return .none }
        let wasOpen = isOpen
        isOpen = true
        rows = next
        self.after = nextAfter
        return .show(rows: needing, finished: finished, after: nextAfter, relist: change == .relist, sound: !wasOpen)
    }

    /// A click on an agent's row: that wait leaves the open alert's list. Ignored while the alert is closed.
    mutating func click(_ agent: BreakAgent) {
        guard isOpen, agent.needsYou else { return }
        clicked[agent.id] = agent.wait
    }

    /// Dismiss, or nobody left on the alert.
    mutating func dismiss() {
        isOpen = false
        rows = []
        after = nil
        clicked = [:]
    }
}

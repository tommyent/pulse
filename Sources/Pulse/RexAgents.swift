import Foundation
#if canImport(PulseCore)
import PulseCore
#endif
/// An agent another app runs, as Rex reports it: working, blocked (waiting for you), failed, or idle (idle or done).
struct BreakAgent: Equatable, Identifiable {
    enum App: String, CaseIterable {
        case claude = "claude-code", codex, antigravity, grok
        /// The name Rex reports: Grok Build runs as "grok-build".
        init?(rex name: String) { self.init(rawValue: name == "grok-build" ? "grok" : name) }
    }
    /// What a blocked agent waits for: approval, a typed answer, or a sign-in.
    enum Kind: String { case permission, question, auth }
    let id: String   // Rex's block id
    let app: App
    let blocked: Bool
    var idle = false
    var label = ""   // its pane's label, or for a pane nobody named, what the agent calls itself (`RexAgents.named`)
    var folder = ""  // the name of the folder it works in
    var msg = ""
    var done = false   // finished in the last `celebration`, and not looked at yet (Rex's "done"); idle too
    var failed = false   // Rex's "error": it failed and stopped
    var kind: Kind?      // only while blocked
    var host = ""        // the Rex host its pane is on, as `-S` takes it; "" is this Mac
    var session = ""     // its pane's Rex session and tab, for showing the pane
    var window = ""
    var since: Date?     // when it began waiting, failed, finished or went idle: the best time known
    var pid: Int32?      // the process that reported the status; a finished or failed one may have exited since
    /// Whether `since` is when the state began: Rex's time, or a change Pulse saw happen. false when a snapshot gave no
    /// time, so `since` is only when Pulse first saw the state (it still orders the rows and times the alert): then the
    /// state's age isn't shown, and nothing is read about the agent's process, whose number the time can't vouch for.
    var sinceKnown = true
    /// Whether `since` is only when Pulse saw this report arrive live, without Rex's time. For a change into the state
    /// that is when it began; for a report of a state Pulse already had (a new message) it says nothing about that.
    var sinceSeen = false
    /// The time this state was first reported with, once a later report of the same state has moved `since`: part of
    /// what makes it this wait (`Wait`, with `since` until then), so a wait whose start becomes known is still the
    /// same wait.
    var opened: Date?

    /// Waiting for you, or failed: the two states that count on the rail.
    var needsYou: Bool { blocked || failed }

    /// How long a finished agent celebrates. Rex keeps "done" until the pane is looked at, hours later sometimes;
    /// after this it sleeps like any idle agent.
    static let celebration: TimeInterval = 15 * 60
    /// Who gets a place first on the break screen: those who need you, then working, then idle.
    var rank: Int { needsYou ? 0 : idle ? 2 : 1 }

    /// A report that repeats a state (a wait, a failure, a finish or an idle spell: a new message, a snapshot read
    /// again) is the same state: it keeps the time it was first reported with (`opened`, so it stays the same wait),
    /// and the best start known for it: a known time over one that isn't, and of two alike the earlier. A report seen
    /// arriving live without Rex's time is no change into the state, so its time vouches for nothing here: the age
    /// stays unknown and the alert's minutes keep counting from the first sighting. One from another process or app
    /// in the same pane is a new state, even of the same kind.
    func keepingWait(of old: BreakAgent?) -> BreakAgent {
        guard let old, let began = old.since, let now = since, old.blocked == blocked, old.failed == failed,
              old.idle == idle, old.done == done, old.kind == kind, old.app == app, old.pid == pid else { return self }
        let reportKnown = sinceKnown && !sinceSeen
        let keepOld = old.sinceKnown == reportKnown ? began <= now : old.sinceKnown
        var kept = self
        if keepOld {
            kept.since = began
            kept.sinceKnown = old.sinceKnown
            kept.sinceSeen = old.sinceSeen
        }
        // the first-reported time stays the wait's, once the start has moved from it
        kept.opened = old.opened ?? (kept.since == began ? nil : began)
        return kept
    }

    /// Fills `spots` floating places with agents, then the pet's `helpers`; when some don't fit, the last place says
    /// how many (`more`), so it holds no agent. With no places at all, everyone not walking counts as `more`.
    static func crowd(_ agents: [BreakAgent], lanes: Int, spots: Int, helpers: Int)
        -> (shown: (walkers: [BreakAgent], floaters: [BreakAgent], hidden: [BreakAgent]), helpers: Int, more: Int) {
        func fit(_ n: Int) -> (shown: (walkers: [BreakAgent], floaters: [BreakAgent], hidden: [BreakAgent]), helpers: Int, more: Int) {
            let shown = onScreen(agents, lanes: lanes, slots: n)
            let fitted = min(helpers, max(0, n - shown.floaters.count))
            return (shown, fitted, shown.hidden.count + helpers - fitted)
        }
        let all = fit(spots)
        return all.more > 0 && spots > 0 ? fit(spots - 1) : all
    }

    /// Who the break screen draws: Claude and Codex agents walk in `lanes`; everyone else floats as a ring in
    /// `slots`, other apps first, then the agents the lanes had no room for. Each app that has an agent gets its
    /// best one in first (so busy Claude agents can't hide every Codex one), then the rest by rank. `hidden`: who
    /// didn't fit even there, by rank.
    static func onScreen(_ agents: [BreakAgent], lanes: Int, slots: Int) -> (walkers: [BreakAgent], floaters: [BreakAgent], hidden: [BreakAgent]) {
        let ranked = agents.sorted { ($0.rank, $0.id) < ($1.rank, $1.id) }
        func fill(_ group: [BreakAgent], _ n: Int) -> [BreakAgent] {
            var out = Array(App.allCases.compactMap { app in group.first { $0.app == app } }.prefix(n))
            for a in group where out.count < n && !out.contains(a) { out.append(a) }
            return out.sorted { ($0.rank, $0.id) < ($1.rank, $1.id) }   // by id within a rank, so places don't swap
        }
        let walkers = fill(ranked.filter { $0.app == .claude || $0.app == .codex }, lanes)
        let walking = Set(walkers.map(\.id))
        let others = ranked.filter { !walking.contains($0.id) }
        let floaters = fill(others.filter { $0.app != .claude && $0.app != .codex }, slots)
        let ringed = floaters + others.filter { $0.app == .claude || $0.app == .codex }.prefix(max(0, slots - floaters.count))
        let shown = walking.union(ringed.map(\.id))
        return (walkers, ringed, ranked.filter { !shown.contains($0.id) })
    }
}

extension UserDefaults {
    /// Stand-in agents for testing without Rex: `defaults write io.github.tommyent.pulse simulatedAgents "claude-code working,
    /// claude-code blocked permission 12, codex error"`. Each is an app and a state, then if wanted what a blocked one waits for
    /// (permission, question, auth) and how many minutes ago its state began. Also works as `--args -simulatedAgents "…"`.
    @objc dynamic var simulatedAgents: String? { string(forKey: "simulatedAgents") }
}

/// The servers the reader follows, each with the number of its current start. A host that was let go and taken up
/// again is a new start, so a retry still pending from the old one must not start a second stream beside the new one.
struct WatchedServers {
    private var starts: [String: Int] = [:]
    private var count = 0
    var servers: [String] { Array(starts.keys) }
    func contains(_ server: String) -> Bool { starts[server] != nil }
    func isCurrent(_ server: String, start: Int) -> Bool { starts[server] == start }
    mutating func watch(_ server: String) -> Int {
        count += 1
        starts[server] = count
        return count
    }
    mutating func unwatch(_ server: String) { starts[server] = nil }
    mutating func removeAll() { starts = [:] }   // the count goes on: an old start never matches a later one
}

/// Numbers requests so that only the latest counts: a newer click on a row makes an older one stale.
final class LatestRequest: @unchecked Sendable {
    private let lock = NSLock()
    private var latest = 0
    func next() -> Int { lock.withLock { latest += 1; return latest } }
    func isLatest(_ request: Int) -> Bool { lock.withLock { latest == request } }
}

/// The end of a pipe's last read that isn't a whole line yet.
private final class Unread: @unchecked Sendable { var data = Data() }

/// Reads the agents Rex reports (https://www.superlogical.com/rex) while someone wants them: the rail's agents ring all
/// day, a break while it's on screen. One snapshot of every pane and Rex's event stream from just before it, until nobody
/// does. Every call passes `--autostart=false`, so Pulse never starts a Rex server; when Rex is missing or not running,
/// `agents` stays empty. This Mac's server and each host Rex connects to (`rex hosts`) are read on their own, so a host
/// that's off doesn't hold up or reset the others.
@MainActor
final class RexAgents: ObservableObject {
    /// Stand-in agents used by Pulse Preview (never calls Rex, no waiting/failed agents that would alert).
    static let previewDefaultSimulation = "claude-code working, codex working, claude-code idle"

    /// Where a pane is: its label ("" when nobody named it), its session and its tab, from the snapshot.
    struct Place: Equatable { var label = "", session = "", window = "" }
    /// What an agent's process says of itself: its terminal's title, which is its session's name, and its folder.
    struct Own: Equatable { var title = "", folder = "", pid: Int32? }

    @Published private(set) var agents: [BreakAgent] = []
    /// Each server's agents, by its `-S` value ("" is this Mac's).
    private var found: [String: [BreakAgent]] = [:] {
        didSet {
            var seen = Set<String>()   // a host that is this Mac under another name reports the same panes
            agents = found.keys.sorted().flatMap { found[$0] ?? [] }.filter { seen.insert($0.id).inserted }
        }
    }
    private var watching = WatchedServers()   // the servers followed: their stream is up, or waiting to start again
    private var streams: [String: Process] = [:]
    private var places: [String: [String: Place]] = [:]   // each server's panes by block id, as its latest snapshot had them
    private var own: [String: Own] = [:]   // what each agent says of itself, by block id
    private var pending: [String: [(String, BreakAgent?)]] = [:] // events that arrive while a server's snapshot runs, applied after it
    private var pendingViews: [String: Set<String>] = [:]        // sessions whose layout changed while a snapshot ran, refreshed after it
    private var reading: [String: Int] = [:]   // each server's latest snapshot: an older one still running is dropped when it ends
    private var generation = 0
    private var users: Set<String> = []   // who wants the agents read
    private var rex: URL?
    private var asked: Set<String> = []   // panes the snapshot didn't have, each read for once
    private var readingSoon: Set<String> = []   // servers with that read already on its way
    private var placeRefreshes: [String: [String: Task<Void, Never>]] = [:]   // server → session → single in-flight refresh
    private var dirtyPlaces: [String: Set<String>] = [:]                      // sessions needing one trailing refresh
    private var simulation: NSKeyValueObservation?
    private let flavor: PulseFlavor
    private let find: (() -> URL?)?

    /// `find`: where the `rex` command is. In production (`nil`), only `.real` looks up Rex; tests can inject a scratch wrapper.
    init(flavor: PulseFlavor = .current, find: (() -> URL?)? = nil) {
        self.flavor = flavor
        self.find = find
    }

    /// Reads while anyone wants it, and stops with the last one.
    func want(_ on: Bool, for user: String) {
        let was = !users.isEmpty
        if on { users.insert(user) } else { users.remove(user) }
        if users.isEmpty, was { stop() } else if !users.isEmpty, !was { start() }
    }

    private func start() {
        stop()
        if flavor.isPreview {
            if simulation == nil {
                simulation = UserDefaults.standard.observe(\.simulatedAgents) { [weak self] _, _ in
                    Task { @MainActor in
                        if let self, !self.users.isEmpty { self.start() }
                    }
                }
            }
            agents = Self.simulated(UserDefaults.standard.simulatedAgents ?? Self.previewDefaultSimulation)
            return
        }
        guard (PulseFlavor.current.isRealApp && flavor.isRealApp) || find != nil else { return }
        if simulation == nil {
            // KVO also sees `defaults write` from another process: the stand-ins can change while the ring is on
            simulation = UserDefaults.standard.observe(\.simulatedAgents) { [weak self] _, _ in
                Task { @MainActor in
                    if let self, !self.users.isEmpty { self.start() }
                }
            }
        }
        if let simulated = UserDefaults.standard.simulatedAgents {
            agents = Self.simulated(simulated)
            return
        }
        let locator = find ?? { RexAgents.executable() }
        guard let rex = locator() else { return }
        self.rex = rex
        generation += 1
        let mine = generation
        watch(rex, "", mine)
        watchHosts(rex, mine)
        // shortcut: a full read every 10 minutes picks up a renamed pane and anything the stream missed, and the list
        // of hosts is read again with it; follow Rex's layout events instead if that ever proves too slow
        Task { @MainActor in
            while generation == mine {
                try? await Task.sleep(for: .seconds(600))
                guard generation == mine else { return }
                for server in watching.servers { read(rex, server, mine, again: false) }
                watchHosts(rex, mine)
            }
        }
    }

    /// The hosts Rex connects to. Read at the start, when Rex says its list changed, whenever this Mac's stream
    /// starts over and with every 10-minute read: a host added since is watched too, and one removed is let go. A
    /// listed host that can't be reached yet is watched all the same; its stream keeps trying.
    private func watchHosts(_ rex: URL, _ mine: Int) {
        Task.detached(priority: .utility) {
            let listed = Self.run(rex, ["hosts", "list", "--json"]).map(Self.hosts(fromList:))
            await MainActor.run {
                guard self.generation == mine, let listed else { return }   // a list that couldn't be read changes nothing
                for host in listed where !self.watching.contains(host) { self.watch(rex, host, mine) }
                for gone in self.watching.servers where !gone.isEmpty && !listed.contains(gone) { self.unwatch(gone) }
            }
        }
    }

    /// The stream starts first, so a change during the snapshot isn't lost.
    private func watch(_ rex: URL, _ server: String, _ mine: Int) {
        follow(rex, server, start: watching.watch(server))
        read(rex, server, mine, again: true)
    }

    /// A host that is no longer in Rex's list: its stream ends and its agents go.
    private func unwatch(_ server: String) {
        watching.unwatch(server)
        streams.removeValue(forKey: server)?.terminate()
        placeRefreshes.removeValue(forKey: server)?.values.forEach { $0.cancel() }
        dirtyPlaces[server] = nil
        pending[server] = nil
        pendingViews[server] = nil
        places[server] = nil
        found[server] = nil
    }

    /// A snapshot, with the events that arrive while it runs applied after it. The stream may not have subscribed yet
    /// during the first one, so a second read 3 s later catches a change that fell in between.
    private func read(_ rex: URL, _ server: String, _ mine: Int, again: Bool) {
        reading[server, default: 0] += 1
        let read = reading[server]
        pending[server] = []   // what an older snapshot had buffered is in this newer one
        // keep queued layout work across overlapping snapshots, plus any active lookup whose result this snapshot invalidates
        if let active = placeRefreshes[server]?.keys, !active.isEmpty {
            pendingViews[server, default: []].formUnion(active)
        }
        Task.detached(priority: .utility) {
            let snapshot = Self.snapshot(rex, server)
            await MainActor.run {
                guard self.generation == mine, self.reading[server] == read, self.watching.contains(server) else { return }
                if let (agents, places) = snapshot {
                    self.places[server] = places   // replaced, not added to: closed panes go, renamed ones are renamed
                    let before = self.found[server] ?? []
                    self.found[server] = agents.map { agent in self.named(agent.keepingWait(of: before.first { $0.id == agent.id })) }
                } else if self.streams[server]?.isRunning != true {
                    self.found[server] = []   // the server is gone; with its stream still up, one failed read changes nothing
                }
                let later = self.pending.removeValue(forKey: server) ?? []
                for (block, agent) in later { self.apply(server, block, agent) }
                let moved = self.pendingViews.removeValue(forKey: server) ?? []
                for session in moved { self.refreshPlacesSoon(rex, server, session: session, mine: mine) }
                self.readOwn(rex, server, self.found[server] ?? [])
                guard again else { return }
                Task { @MainActor in
                    try? await Task.sleep(for: .seconds(3))
                    if self.generation == mine { self.read(rex, server, mine, again: false) }
                }
            }
        }
    }

    func stop() {
        generation += 1
        streams.values.forEach { $0.terminate() }   // Foundation collects the ended process: none is left as a zombie
        streams = [:]
        placeRefreshes.values.flatMap(\.values).forEach { $0.cancel() }
        placeRefreshes = [:]
        dirtyPlaces = [:]
        watching.removeAll()
        pending = [:]
        pendingViews = [:]
        found = [:]
        places = [:]
        own = [:]
        asked = []
        readingSoon = []
    }

    // MARK: the event stream

    /// A stream that ends on its own while it's wanted, or can't be started, starts again: after `retry` seconds,
    /// twice as long each time up to a minute, and from 2 s again once one has run for a minute. With Rex not running
    /// that's one short `rex` call a minute.
    private func follow(_ rex: URL, _ server: String, start: Int, retry: Double = 2) {
        let p = Process()
        p.executableURL = rex
        p.arguments = ["--autostart=false"] + Self.target(server) + ["events", "--all", "--json"]
        p.environment = Self.childEnvironment()
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        let started = (try? p.run()) != nil
        if started {
            // never two streams for one server: a Process that is only dropped leaves its child running
            if let old = streams[server], old.isRunning { old.terminate() }
            streams[server] = p
        }
        let mine = generation, began = Date()
        // ends when stop() terminates the process and its pipe closes
        Task.detached(priority: .utility) { [self] in
            if started {
                for await line in Self.lines(of: out.fileHandleForReading) {
                    // the stream carries every server event: only the few Pulse acts on are parsed
                    if server.isEmpty, line.contains("\"hosts_changed\"") {
                        await MainActor.run { if generation == mine { watchHosts(rex, mine) } }
                        continue
                    }
                    if line.contains("\"session_view_changed\""),
                       let session = Self.viewChangedSession(fromEvent: Data(line.utf8)) {
                        await MainActor.run {
                            guard generation == mine, watching.isCurrent(server, start: start) else { return }
                            refreshPlacesSoon(rex, server, session: session, mine: mine)
                        }
                        continue
                    }
                    if line.contains("\"title_changed\""), let new = Self.title(fromEvent: Data(line.utf8)) {
                        await MainActor.run {
                            guard generation == mine, watching.isCurrent(server, start: start) else { return }
                            retitle(server, new.block, new.title, pid: new.pid)
                        }
                        continue
                    }
                    guard line.contains("program_status") || line.contains("block_closed"),
                          let update = Self.update(fromEvent: Data(line.utf8)) else { continue }
                    await MainActor.run {
                        // not from a stream whose host was let go: a line it still had on the way would put the
                        // host's agent back, or land on the snapshot of a host that is being followed again
                        guard generation == mine, watching.isCurrent(server, start: start) else { return }
                        apply(server, update.0, update.1)
                    }
                }   // the pipe closed: the stream is over
            }
            // it ended on its own while it's still wanted: start it again and read again, so nothing freezes
            let lived = started ? Date().timeIntervalSince(began) : 0
            try? await Task.sleep(for: .seconds(retry))
            await MainActor.run {
                // not if the host was let go meanwhile, even if it's being followed again: that start has its own stream
                guard generation == mine, watching.isCurrent(server, start: start) else { return }
                follow(rex, server, start: start, retry: Self.nextRetry(after: retry, lived: lived))
                read(rex, server, mine, again: true)   // a second read once the new stream has surely subscribed
                if server.isEmpty { watchHosts(rex, mine) }
            }
        }
    }

    /// A pipe's lines as they arrive, until it closes. Read on the handle's own queue, never through `FileHandle.bytes`:
    /// Foundation reads every `bytes` sequence on one serial queue with a blocking read, so a server with nothing to
    /// say held up every other server's events until it spoke, and the ring missed agents at work.
    nonisolated static func lines(of pipe: FileHandle) -> AsyncStream<String> {
        AsyncStream { continuation in
            let unread = Unread()
            pipe.readabilityHandler = { handle in   // one call at a time for a handle
                let data = handle.availableData
                guard !data.isEmpty else {   // the pipe closed
                    handle.readabilityHandler = nil
                    return continuation.finish()
                }
                unread.data.append(data)
                while let end = unread.data.firstIndex(of: 0x0A) {
                    continuation.yield(String(decoding: unread.data[..<end], as: UTF8.self))
                    unread.data = Data(unread.data[(end + 1)...])
                }
            }
        }
    }

    /// How long to wait before the start after next: 2 s once a stream has run for a minute, else twice as long as
    /// last time, up to a minute.
    nonisolated static func nextRetry(after retry: Double, lived: TimeInterval) -> Double {
        lived > 60 ? 2 : min(retry * 2, 60)
    }

    private func apply(_ server: String, _ block: String, _ agent: BreakAgent?) {
        if pending[server] != nil { pending[server]?.append((block, agent)); return }
        var list = found[server] ?? []
        let old = list.first { $0.id == block }
        list.removeAll { $0.id == block }
        if var agent {
            let place = places[server]?[block]
            agent.host = server
            if agent.session.isEmpty { agent.session = place?.session ?? "" }
            agent.window = place?.window ?? ""
            agent = named(agent.keepingWait(of: old))
            list.append(agent)
            if place == nil { readSoon(server, for: block) }
        } else {
            own[block] = nil
        }
        found[server] = list
        if let rex, let agent = list.last, agent.id == block, old?.pid != agent.pid || old == nil { readOwn(rex, server, [agent]) }
    }

    /// The agent with its name and folder: the name its pane was given, else the one its session goes by.
    private func named(_ agent: BreakAgent) -> BreakAgent {
        var a = agent
        let own = self.own[a.id].flatMap { $0.pid == a.pid ? $0 : nil } ?? Own()   // not the last agent's in the same pane
        let label = places[a.host]?[a.id]?.label ?? ""
        a.label = label.isEmpty ? Self.name(fromTitle: own.title, folder: own.folder) : label
        a.folder = own.folder
        return a
    }

    private func rename(_ server: String, _ block: String) {
        guard let i = found[server]?.firstIndex(where: { $0.id == block }), let agent = found[server]?[i] else { return }
        let new = named(agent)
        if new != agent { found[server]?[i] = new }   // a title that only turns its mark changes nothing
    }

    /// An agent's title changed: `/rename` in Claude Code, or the name it gives a new session itself. A title that
    /// another program in the pane set isn't the agent's.
    private func retitle(_ server: String, _ block: String, _ title: String, pid: Int32?) {
        guard let agent = found[server]?.first(where: { $0.id == block }), agent.pid == pid else { return }
        if own[block]?.pid != pid || own[block] == nil { own[block] = Own(pid: pid) }
        own[block]?.title = title
        rename(server, block)
    }

    /// Reads what each of these agents says of itself, one after another. A title that arrives meanwhile is the newer one.
    private func readOwn(_ rex: URL, _ server: String, _ agents: [BreakAgent]) {
        let mine = generation, before = own
        Task.detached(priority: .utility) {
            for agent in agents {
                let old = before[agent.id].flatMap { $0.pid == agent.pid ? $0 : nil } ?? Own(pid: agent.pid)
                let read = Self.own(rex, agent, on: server, old: old)
                await MainActor.run {
                    guard self.generation == mine,
                          self.found[server]?.contains(where: { $0.id == agent.id && $0.pid == agent.pid }) == true else { return }
                    let now = self.own[agent.id]
                    self.own[agent.id] = read
                    if let now, now.pid == agent.pid, now.title != old.title { self.own[agent.id]?.title = now.title }
                    self.rename(server, agent.id)
                }
            }
        }
    }

    /// A pane opened since the snapshot has no label yet: one more read 2 s on. Panes that appear together share
    /// that one read, and each pane asks for it once.
    private func readSoon(_ server: String, for block: String) {
        guard let rex, asked.insert(block).inserted, readingSoon.insert(server).inserted else { return }
        let mine = generation
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(2))
            guard generation == mine else { return }
            readingSoon.remove(server)
            read(rex, server, mine, again: false)
        }
    }

    /// Rex sends `session_view_changed` when a pane moves, swaps or is renamed (and on focus changes). Keeps at most
    /// one debounced `block ls` in flight per host and session; events arriving during a lookup mark the session dirty
    /// for one trailing refresh so the final change is applied without overlapping remote reads.
    private func refreshPlacesSoon(_ rex: URL, _ server: String, session: String, mine: Int) {
        if pending[server] != nil {
            pendingViews[server, default: []].insert(session)
            return
        }
        if placeRefreshes[server]?[session] != nil {
            dirtyPlaces[server, default: []].insert(session)
            return
        }
        placeRefreshes[server, default: [:]][session] = Task { @MainActor [weak self] in
            defer { if !Task.isCancelled { self?.placeRefreshes[server]?[session] = nil } }
            while true {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, !Task.isCancelled, self.generation == mine, self.watching.contains(server) else { return }
                self.dirtyPlaces[server]?.remove(session)
                if self.pending[server] != nil {
                    self.pendingViews[server, default: []].insert(session)
                    return
                }
                let read = self.reading[server, default: 0]
                let fresh = await Task.detached(priority: .utility) { Self.sessionPlaces(rex, session: session, on: server) }.value
                guard !Task.isCancelled, self.generation == mine, self.watching.contains(server) else { return }
                // a snapshot that started during this refresh queues this session for replay once it finishes
                if let fresh, self.reading[server, default: 0] == read, self.pending[server] == nil {
                    var updated = (self.places[server] ?? [:]).filter { $0.value.session != session }
                    updated.merge(fresh) { _, new in new }
                    self.places[server] = updated
                    if let list = self.found[server] {
                        let refreshed = list.map { agent -> BreakAgent in
                            guard let place = fresh[agent.id] else { return agent }
                            var a = agent
                            a.session = place.session; a.window = place.window
                            return self.named(a)
                        }
                        if refreshed != list { self.found[server] = refreshed }
                    }
                }
                if self.dirtyPlaces[server]?.remove(session) == nil { return }
            }
        }
    }

    // MARK: finding and calling rex

    /// Where Pulse looks for `rex`: the usual CLI folders, then Rex's own app folder. Apps opened from Finder don't
    /// get the shell's PATH.
    nonisolated static func executable(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL? {
        let candidates = [
            home.appending(path: ".local/bin/rex"),
            URL(fileURLWithPath: "/opt/homebrew/bin/rex"),
            URL(fileURLWithPath: "/usr/local/bin/rex"),
            home.appending(path: "Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex"),
        ]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    /// Session IDs on `server` from `rex api call session.list`. nil when that server can't be reached.
    nonisolated private static func sessionIDs(_ rex: URL, on server: String) -> [String]? {
        guard let list = run(rex, ["api", "call", "session.list"], on: server),
              let sessions = (try? JSONSerialization.jsonObject(with: list) as? [String: Any])?["sessions"] as? [[String: Any]]
        else { return nil }
        return sessions.compactMap { argumentID($0["session_id"]) }
    }

    /// One session's terminal panes from `rex block ls -s <session> --json`. nil when the call failed or didn't parse.
    nonisolated private static func sessionPlaces(_ rex: URL, session: String, on server: String = "") -> [String: Place]? {
        guard let ls = run(rex, ["block", "ls", "-s", session, "--json"], on: server),
              let blocks = (try? JSONSerialization.jsonObject(with: ls) as? [String: Any])?["blocks"] as? [[String: Any]]
        else { return nil }
        var out: [String: Place] = [:]
        for block in blocks {
            guard let id = argumentID(block["block_id"]), let flavor = block["flavor"] as? String,
                  flavor.hasPrefix("com.superlogical.terminal") else { continue }
            let label = block["label"] as? String ?? ""
            let given = !flavor.hasSuffix(".\(label)")   // Rex calls a new pane by its kind, "shell": nobody's name for it
            out[id] = Place(label: given ? label : "", session: session, window: block["window_id"] as? String ?? "")
        }
        return out
    }

    /// Every session's terminal panes on `server` and the agent status each reports. nil when that server isn't
    /// running or can't be reached. A host's panes carry its name in `host`, apart from their label: "fix-tests" on
    /// "studio".
    nonisolated static func snapshot(_ rex: URL, _ server: String) -> ([BreakAgent], [String: Place])? {
        guard let sessions = sessionIDs(rex, on: server) else { return nil }
        var found: [BreakAgent] = [], places: [String: Place] = [:]
        for session in sessions {
            guard let sessionPlaces = sessionPlaces(rex, session: session, on: server) else { continue }
            for (id, place) in sessionPlaces.sorted(by: { $0.key < $1.key }) {
                places[id] = place
                guard let status = run(rex, ["block", "call", "-s", session, "-b", id, "program_status"], on: server),
                      var agent = agent(fromStatus: status, block: id) else { continue }
                agent.label = place.label
                agent.host = server
                agent.session = session
                agent.window = place.window
                found.append(agent)
            }
        }
        return (found, places)
    }

    /// What the agent says of itself, from its pane's title and its process's folder. A part that can't be read stays
    /// as `old` has it.
    nonisolated private static func own(_ rex: URL, _ agent: BreakAgent, on server: String, old: Own) -> Own {
        func call(_ method: String) -> [String: Any]? {
            run(rex, ["block", "call", "-s", agent.session, "-b", agent.id, method], on: server)
                .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        }
        var own = old
        if let title = call("title"), pid(title["owner"]) == agent.pid { own.title = title["title"] as? String ?? "" }
        if let running = call("process") {
            let all = [running["foreground"], running["child"]].compactMap { $0 as? [String: Any] }
                + (running["ancestors"] as? [[String: Any]] ?? [])
            if let cwd = all.first(where: { pid($0) == agent.pid })?["cwd"] as? String {
                let last = cwd.split { $0 == "/" || $0 == "\\" }.last.map(String.init) ?? cwd
                own.folder = cwd == running["home"] as? String ? "~" : plain(last)
            }
        }
        return own
    }

    /// The process number in a record's owner, or in a process's own entry.
    nonisolated private static func pid(_ record: Any?) -> Int32? {
        ((record as? [String: Any])?["pid"] as? Int).flatMap(Int32.init(exactly:))
    }

    /// A terminal's title as a name: without the mark a program turns in front of it while it works ("✳ ", "⠋ "), and
    /// without the folder Codex can put at its end, which the row shows on its own.
    nonisolated static func name(fromTitle title: String, folder: String) -> String {
        var words = plain(title).split(whereSeparator: \.isWhitespace)
        if words.count > 1, !words[0].contains(where: { $0.isLetter || $0.isNumber }) { words.removeFirst() }
        let name = words.joined(separator: " "), end = " | \(folder)"
        return !folder.isEmpty && name.hasSuffix(end) ? String(name.dropLast(end.count)) : name
    }

    // MARK: showing a pane

    /// Resolves an agent's current session and tab right before showing it, so a pane moved since the last snapshot
    /// doesn't land on its old tab. One bounded `rex block ls` on the pane's known session covers the common case;
    /// if the pane isn't there, the server's other sessions are checked too. Returns nil when the pane is gone or
    /// `current()` turns false.
    nonisolated static func resolve(_ agent: BreakAgent, rex: URL, current: () -> Bool = { true }) -> BreakAgent? {
        func applying(_ place: Place) -> BreakAgent {
            var fresh = agent; fresh.session = place.session; fresh.window = place.window; return fresh
        }
        if let place = sessionPlaces(rex, session: agent.session, on: agent.host)?[agent.id] { return applying(place) }
        guard current(), let sessions = sessionIDs(rex, on: agent.host) else { return nil }
        for session in sessions where session != agent.session {
            guard current() else { return nil }
            if let place = sessionPlaces(rex, session: session, on: agent.host)?[agent.id] { return applying(place) }
        }
        return nil
    }

    /// Brings an agent's pane forward as far as the `rex` command can: the pane's current session and tab are looked
    /// up first, then the pane gets the focus in its session, and the Rex app on this Mac is asked to go to that
    /// session and tab. The app does that only with its Remote Control setting on. The caller then brings Rex to the
    /// front. `current` is asked before each request: once it says no (a newer click), nothing more is sent.
    nonisolated static func show(_ agent: BreakAgent, rex: URL, thisMac: String, current: () -> Bool = { true }) {
        guard argumentID(agent.session) != nil, argumentID(agent.id) != nil, !agent.host.hasPrefix("-"), current() else { return }
        guard let fresh = resolve(agent, rex: rex, current: current), current() else { return }
        guard run(rex, ["block", "focus", "-s", fresh.session, fresh.id], on: agent.host) != nil, current() else { return }
        let here = run(rex, ["client", "ls", "--json"]).flatMap(localApp(fromList:))
        // a pane on another host is shown by this Mac's app too: it's asked through that host's server, where it is
        // one of the network clients
        let client: String?
        if agent.host.isEmpty {
            client = here?.id
        } else {
            guard current() else { return }
            client = run(rex, ["client", "ls", "--json"], on: agent.host).flatMap { remoteApp(fromList: $0, label: here?.label ?? thisMac) }
        }
        guard let client, current() else { return }
        _ = run(rex, ["-C", client] + selectArguments(fresh), on: agent.host)
    }

    /// The Rex app's own action for going to a session, and to the pane's tab when the snapshot knew it.
    nonisolated static func selectArguments(_ agent: BreakAgent) -> [String] {
        ["do", "session.select", "session_id=\(agent.session)"] + (agent.window.isEmpty ? [] : ["window_id=\(agent.window)"])
    }

    /// The Rex apps in `rex client ls --json`: each one's id, its label, and whether it's on that server's own Mac
    /// (connected over the local socket).
    nonisolated private static func apps(fromList data: Data) -> [(id: String, label: String, onServersMac: Bool)] {
        let clients = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["clients"] as? [[String: Any]] ?? []
        return clients.compactMap { client in
            guard let info = client["info"] as? [String: Any], info["kind"] as? String == "app",
                  let id = argumentID(client["client_id"]) else { return nil }
            return (id, info["label"] as? String ?? "", (client["principal"] as? [String: Any])?["transport"] as? String == "unix")
        }
    }

    /// This Mac's Rex app in the client list of this Mac's own server: the app on the local socket.
    nonisolated static func localApp(fromList data: Data) -> (id: String, label: String)? {
        apps(fromList: data).first { $0.onServersMac }.map { ($0.id, $0.label) }
    }

    /// This Mac's Rex app in the client list of another host's server. There it's a network client: the app on that
    /// server's local socket is the host's own and is never asked. `label` is the one this Mac's app has on its own
    /// server (or this Mac's name); with no app under it, the only network app there is, and with several, none.
    nonisolated static func remoteApp(fromList data: Data, label: String) -> String? {
        let network = apps(fromList: data).filter { !$0.onServersMac }
        return (network.first { !label.isEmpty && $0.label == label } ?? (network.count == 1 ? network[0] : nil))?.id
    }

    /// This Mac's name, which Rex's app on it also goes by: "Sam's MacBook Air". "" when macOS has none.
    nonisolated static var thisMac: String { Host.current().localizedName ?? "" }

    nonisolated private static func target(_ server: String) -> [String] { server.isEmpty ? [] : ["-S", server] }

    nonisolated private static func childEnvironment() -> [String: String] {
        let allowed = Set(["HOME", "PATH", "TMPDIR", "LANG", "USER", "LOGNAME", "SSH_AUTH_SOCK",
                           "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "all_proxy", "no_proxy",
                           "SSL_CERT_FILE", "SSL_CERT_DIR", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "NODE_EXTRA_CA_CERTS",
                           "REX_SERVER", "REX_HOME", "REX_RUNTIME_DIR"])
        return ProcessInfo.processInfo.environment.filter { allowed.contains($0.key) || $0.key.hasPrefix("LC_") }
    }

    /// One short `rex` call to `server`: its output, or nil on failure or after 5 s.
    nonisolated private static func run(_ rex: URL, _ args: [String], on server: String = "") -> Data? {
        let p = Process()
        p.executableURL = rex
        p.arguments = ["--autostart=false", "--timeout", "3s"] + target(server) + args
        p.environment = childEnvironment()
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        guard (try? p.run()) != nil else { return nil }
        let killer = DispatchWorkItem { p.terminate() }
        DispatchQueue.global().asyncAfter(deadline: .now() + 5, execute: killer)
        let data = out.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        killer.cancel()
        return p.terminationStatus == 0 ? data : nil
    }

    // MARK: parsing (the checks cover these)

    nonisolated private static func argumentID(_ value: Any?) -> String? {
        guard let id = value as? String, !id.isEmpty, !id.hasPrefix("-") else { return nil }
        return id
    }

    /// `rex hosts list --json`: the other Rex servers this Mac connects to, by the label `-S` takes.
    nonisolated static func hosts(fromList data: Data) -> [String] {
        let hosts = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["hosts"] as? [[String: Any]] ?? []
        return hosts.compactMap { argumentID(($0["host"] as? [String: Any])?["label"]) }
    }

    /// `program_status`'s reply: its root record, the one without an id.
    nonisolated static func agent(fromStatus data: Data, block: String) -> BreakAgent? {
        guard let records = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["records"] as? [[String: Any]],
              let root = records.first(where: { ($0["id"] as? String ?? "").isEmpty }) else { return nil }
        return agent(fromRecord: root, block: block)
    }

    /// `live`: the record comes with a change Pulse saw happen (an event), so without Rex's time its state began `now`.
    /// From a snapshot, a state without Rex's time began some time before: `since` is `now`, but not known.
    nonisolated static func agent(fromRecord record: [String: Any], block: String, now: Date = .now, live: Bool = false) -> BreakAgent? {
        guard let name = record["app"] as? String ?? record["effective_app"] as? String,
              let app = BreakAgent.App(rex: name) else { return nil }
        let msg = plain(record["msg"] as? String ?? "")
        let at = (record["updated_at"] as? String).flatMap(date)
        var agent: BreakAgent
        switch record["state"] as? String {
        case "working": agent = BreakAgent(id: block, app: app, blocked: false, msg: msg)
        case "blocked":
            agent = BreakAgent(id: block, app: app, blocked: true, msg: msg,
                               kind: (record["kind"] as? String).flatMap(BreakAgent.Kind.init(rawValue:)), since: at ?? now)
        case "error": agent = BreakAgent(id: block, app: app, blocked: false, msg: msg, failed: true, since: at ?? now)
        case "idle": agent = BreakAgent(id: block, app: app, blocked: false, idle: true, since: at ?? now)
        case "done":
            agent = BreakAgent(id: block, app: app, blocked: false, idle: true, msg: msg,
                               done: at.map { now.timeIntervalSince($0) < BreakAgent.celebration } ?? true, since: at ?? now)
        default: return nil   // states Rex adds later
        }
        // the process that reported the status, which the idle rows' context is found through
        agent.pid = pid(record["owner"])
        agent.sinceKnown = agent.since == nil || at != nil || live   // only a time that isn't the start is unknown
        agent.sinceSeen = agent.since != nil && at == nil && live
        return agent
    }

    /// A status line is untrusted text from whatever runs in the pane. Pulse shows it as plain text, without the
    /// invisible formatting characters (direction overrides and the like) that could reorder the words around it. A
    /// line break stays one ("\n"), so the first line can still be told from the rest, and a tab is a space.
    nonisolated static func plain(_ text: String) -> String {
        var out = String.UnicodeScalarView()
        for character in text {
            if character.isNewline { out.append("\n"); continue }
            if character.isWhitespace { out.append(" "); continue }
            out.append(contentsOf: character.unicodeScalars.filter {
                $0.properties.generalCategory != .format && $0.properties.generalCategory != .control
            })
        }
        return String(out)
    }

    /// Rex's times, such as "2026-10-26T01:35:14.24817-04:00".
    nonisolated static func date(_ text: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f.date(from: text) ?? ISO8601DateFormatter().date(from: text)
    }

    /// A `session_view_changed` line of `rex events --all --json`: the session whose panes or tabs changed.
    /// nil for every other event.
    nonisolated static func viewChangedSession(fromEvent line: Data) -> String? {
        guard let top = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              top["type"] as? String == "session_event",
              let session = top["payload"] as? [String: Any],
              let id = argumentID(session["session_id"]),
              let event = session["event"] as? [String: Any],
              event["type"] as? String == "session_view_changed"
        else { return nil }
        return id
    }

    /// A `title_changed` line of `rex events --all --json`: the pane, its new title and the process that set it. nil for
    /// every other event.
    nonisolated static func title(fromEvent line: Data) -> (block: String, title: String, pid: Int32?)? {
        guard let top = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              let event = (top["payload"] as? [String: Any])?["event"] as? [String: Any],
              let blockEvent = event["payload"] as? [String: Any], blockEvent["name"] as? String == "title_changed",
              let block = argumentID(blockEvent["block_id"]), let payload = blockEvent["payload"] as? [String: Any],
              let title = payload["title"] as? String else { return nil }
        return (block, title, pid(payload["owner"]))
    }

    /// A line of `rex events --all --json`: (block, its agent now, or nil when its program stopped reporting or its pane
    /// closed). nil for every other event.
    nonisolated static func update(fromEvent line: Data) -> (String, BreakAgent?)? {
        guard let top = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              top["type"] as? String == "session_event",
              let session = top["payload"] as? [String: Any],
              let event = session["event"] as? [String: Any],
              let blockEvent = event["payload"] as? [String: Any],
              let block = argumentID(blockEvent["block_id"]) else { return nil }
        let sessionID = session["session_id"] as? String ?? ""
        guard !sessionID.hasPrefix("-") else { return nil }
        if event["type"] as? String == "block_closed" { return (block, nil) }
        guard event["type"] as? String == "block_event", let payload = blockEvent["payload"] as? [String: Any] else { return nil }
        switch blockEvent["name"] as? String {
        case "program_status_changed":
            guard (payload["id"] as? String ?? "").isEmpty, let record = payload["record"] as? [String: Any] else { return nil }
            var agent = agent(fromRecord: record, block: block, live: true)
            agent?.session = sessionID
            return (block, agent)
        case "program_status_removed":
            guard (payload["ids"] as? [String])?.contains("") ?? true else { return nil }
            return (block, nil)
        default:
            return nil
        }
    }

    /// "claude-code working, codex blocked permission 12" → stand-in agents labelled with their position. After the
    /// app and the state come, in either order, what a blocked one waits for and how many minutes ago its state began.
    nonisolated static func simulated(_ text: String, now: Date = .now) -> [BreakAgent] {
        text.split(separator: ",").enumerated().compactMap { i, item in
            let parts = item.split(separator: " ").map(String.init)
            guard parts.count >= 1 else { return nil }
            var record = ["app": parts[0], "state": parts.count > 1 ? parts[1] : "working", "msg": "Stand-in agent \(i + 1)"]
            let extras = parts.dropFirst(2)
            if let kind = extras.first(where: { BreakAgent.Kind(rawValue: $0) != nil }) { record["kind"] = kind }
            let minutesAgo = extras.compactMap { Double($0) }.first ?? 0
            return agent(fromRecord: record, block: "simulated-\(i)", now: now.addingTimeInterval(-minutesAgo * 60), live: true)
                .map { var a = $0; a.label = "\(parts[0]) \(i + 1)"; a.folder = "sample"; return a }
        }
    }
}

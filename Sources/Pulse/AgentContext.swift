import Darwin
import Foundation

/// How full an idle agent's context is, read from the agent's own session data on this Mac. Rex's status doesn't
/// carry it, so each app is read its own way, and only where the pane leads to one session with certainty:
///
/// - Claude Code notes each running session under its process number (`~/.claude/sessions/<pid>.json`); the session's
///   transcript ends with the tokens of its last reply. The transcript doesn't say how large the model's context is,
///   so Claude's shows as tokens, not as a percentage.
/// - Codex keeps its session file open while it runs; the file's token counts name the model's context size.
/// - Grok keeps its session's event log open; `signals.json` beside it holds the tokens and the context size.
/// - Antigravity: nothing known to read.
///
/// Nothing is shown for an agent on another Mac, for one whose process has gone (or whose process number now belongs
/// to something started later), or when the process leads to no session or to more than one.
///
/// The pop-up reads Codex's session file the same way for an agent waiting on a question (`codexAsks`): Codex tells Rex
/// nothing about what it waits on. Only the question's text, never an approval's reason or command.
struct AgentContext: Equatable {
    var tokens: Int
    var window: Int?   // nil when the session data doesn't say how large the model's context is

    /// "Context 71%", or "Context 719k tokens" where only the tokens are known. Rounded down, as Grok rounds its own.
    var text: String {
        if let window, window > 0 { return "Context \(min(100, tokens * 100 / window))%" }
        if tokens >= 1_000_000 { return "Context \(tokens / 1_000_000).\(tokens % 1_000_000 / 100_000)M tokens" }
        return tokens >= 1000 ? "Context \(tokens / 1000)k tokens" : "Context \(tokens) tokens"
    }

    /// What Pulse asks macOS about an agent's process. Neither needs a permission for the user's own processes. A check
    /// hands in its own.
    struct Processes {
        var started: (Int32) -> Date?        // nil when the process is gone
        var openFiles: (Int32) -> [String]
        static let live = Processes(started: AgentContext.started, openFiles: AgentContext.openFiles)
    }

    static func read(_ agent: BreakAgent, home: URL = FileManager.default.homeDirectoryForCurrentUser,
                     processes: Processes = .live) -> AgentContext? {
        guard let pid = process(of: agent, processes) else { return nil }
        switch agent.app {
        case .claude:
            guard let record = try? Data(contentsOf: home.appending(path: ".claude/sessions/\(pid).json")),
                  let session = claudeSession(fromRecord: record, pid: pid),
                  let transcript = claudeTranscript(session, home: home) else { return nil }
            // a reply's line is usually near the end; one long tool result can push it further back
            return tail(transcript, 512 << 10).flatMap(claudeContext) ?? tail(transcript, 4 << 20).flatMap(claudeContext)
        case .codex:
            return codexSession(pid, processes).flatMap { tail($0, 512 << 10) }.flatMap(codexContext)
        case .grok:
            let logs = Set(processes.openFiles(pid).filter { $0.contains("/.grok/sessions/") && $0.hasSuffix("/events.jsonl") })
            guard logs.count == 1, let log = logs.first else { return nil }
            let signals = URL(fileURLWithPath: log).deletingLastPathComponent().appending(path: "signals.json")
            return (try? Data(contentsOf: signals)).flatMap(grokContext)
        case .antigravity:
            return nil
        }
    }

    /// Which idle agents' context has been looked for. Each is read once for its idle spell, found or not: at rest
    /// neither its context nor the reason nothing was found changes, and a miss costs megabytes of transcript.
    struct Reads {
        private var spells: [String: Date] = [:]   // block → the idle spell (when it began) already read for

        /// Forgets the agents that are no longer idle, or went idle anew, and returns the ones still to read: on this
        /// Mac, with a process and a time to check it by.
        mutating func wanted(among idle: [BreakAgent]) -> [BreakAgent] {
            let now = Dictionary(idle.compactMap { agent in agent.since.map { (agent.id, $0) } }) { first, _ in first }
            spells = spells.filter { now[$0.key] == $0.value }
            return idle.filter { $0.host.isEmpty && $0.pid != nil && $0.since != nil && $0.sinceKnown && spells[$0.id] == nil }
        }

        /// Whether a number read earlier still belongs to the agent's idle spell.
        func covers(_ id: String) -> Bool { spells[id] != nil }

        mutating func read(_ agent: BreakAgent) { spells[agent.id] = agent.since }
    }

    /// The process that reported the agent's status, on this Mac and still running: one started after the report only
    /// shares its number. Only with a start the agent's time can vouch for (`sinceKnown`): when Pulse first saw a
    /// state from a snapshot without Rex's time, a process started between the report and that sighting would pass.
    static func process(of agent: BreakAgent, _ processes: Processes) -> Int32? {
        guard agent.host.isEmpty, agent.sinceKnown, let pid = agent.pid, let since = agent.since,
              let started = processes.started(pid), started <= since else { return nil }
        return pid
    }

    // MARK: what a waiting agent asks

    /// The question a Codex agent on this Mac waits on, which Codex doesn't tell Rex, read from its own session file
    /// and tied to the pane as its context is. Only for a question: an approval's reason and its command are never
    /// read. nil whenever it can't be told with certainty.
    static func codexAsks(_ agent: BreakAgent, processes: Processes = .live) -> String? {
        guard agent.app == .codex, agent.blocked, agent.kind == .question,
              let pid = process(of: agent, processes), let file = codexSession(pid, processes) else { return nil }
        // the end of the file, and once more a longer one when the current turn began before it
        for bytes in [512 << 10, 4 << 20] {
            guard let (data, whole) = tailOf(file, bytes) else { return nil }
            if whole || codexTurnEdge(in: data) { return codexPending(data, kind: agent.kind) }
        }
        return nil
    }

    /// From a Codex session file's tail, the question a question wait is for: `request_user_input`'s first question,
    /// only when that is certain. The current turn has to be verified, read back from the end: every record of it
    /// readable (a record still being written isn't), up to the `task_started` that opened it, with no end of a turn
    /// after that. In it, a call with an output of its id is answered, and the question must be the only unanswered
    /// one. nil in every other case: a turn that ended, a turn whose start isn't in the tail (or a file with none), a
    /// record that can't be read, a question or an output without a call id (it can't be paired, so which question is
    /// open can't be told), two questions, and any wait but a question. A nil is never kept: the wait reads again.
    static func codexPending(_ tail: Data, kind: BreakAgent.Kind?) -> String? {
        guard kind == .question else { return nil }
        var answered = Set<String>(), requests: [String?] = []
        for line in tail.split(separator: 0x0A).reversed() {
            guard let entry = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return nil }
            let item = entry["payload"] as? [String: Any], type = item?["type"] as? String
            switch entry["type"] as? String {
            case "event_msg":
                if type == "task_complete" || type == "turn_aborted" { return nil }   // the turn has ended
                guard type == "task_started" else { continue }
                // a helper's nested turn starts only in its own file; one here wouldn't be this turn's start
                if let root = item?["root_turn_id"] as? String, let turn = item?["turn_id"] as? String, root != turn { return nil }
                return requests.count == 1 ? requests[0] : nil
            case "response_item":
                guard let item, let type else { continue }
                let call = (item["call_id"] as? String).flatMap { $0.isEmpty ? nil : $0 }
                if type.hasSuffix("_output") {
                    guard let call else { return nil }   // an answer that can't be paired
                    answered.insert(call)
                    continue
                }
                // other records (messages, reasoning, other tools' calls) don't need an id here
                guard type == "function_call" || type == "custom_tool_call", item["name"] as? String == "request_user_input" else { continue }
                guard let call else { return nil }   // a question that can't be paired with its answer
                if !answered.contains(call) { requests.append(codexQuestion(item)) }
            default:
                continue
            }
        }
        return nil   // no turn start in the tail
    }

    private static let turnEdges: Set<String> = ["task_started", "task_complete", "turn_aborted"]

    /// Whether a tail holds a turn's start or end, so the current turn's calls are all in it.
    static func codexTurnEdge(in tail: Data) -> Bool {
        let marker = Data(#""event_msg""#.utf8)
        return tail.split(separator: 0x0A).contains { line in
            guard line.range(of: marker) != nil, let entry = try? JSONSerialization.jsonObject(with: line) as? [String: Any], entry["type"] as? String == "event_msg",
                  let type = (entry["payload"] as? [String: Any])?["type"] as? String else { return false }
            return turnEdges.contains(type)
        }
    }

    /// `request_user_input`'s first question, from its JSON arguments.
    private static func codexQuestion(_ call: [String: Any]) -> String? {
        guard call["type"] as? String == "function_call", let arguments = call["arguments"] as? String,
              let fields = (try? JSONSerialization.jsonObject(with: Data(arguments.utf8))) as? [String: Any],
              let question = ((fields["questions"] as? [[String: Any]])?.first)?["question"] as? String,
              !question.isEmpty else { return nil }
        return question
    }

    // MARK: Claude Code

    /// `~/.claude/sessions/<pid>.json`: the id of the session that process runs, when the record is that process's own.
    static func claudeSession(fromRecord data: Data, pid: Int32) -> String? {
        guard let record = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              record["pid"] as? Int == Int(pid), let id = record["sessionId"] as? String,
              !id.isEmpty, id.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" }) else { return nil }   // a file name, never a path
        return id
    }

    /// The session's transcript: `<session>.jsonl` in the one project folder that has it. nil when it's in none, or in
    /// several: an old copy left in another folder can't be told from the live one. Every folder is looked in, the
    /// one named after the working folder included.
    static func claudeTranscript(_ session: String, home: URL) -> URL? {
        let projects = home.appending(path: ".claude/projects"), fm = FileManager.default
        let found = ((try? fm.contentsOfDirectory(atPath: projects.path)) ?? [])
            .map { projects.appending(path: $0).appending(path: "\(session).jsonl") }
            .filter { fm.fileExists(atPath: $0.path) }
        return found.count == 1 ? found[0] : nil
    }

    /// The tokens of the last reply in the main conversation (a helper's replies are its own context): what was sent,
    /// read from and written to the cache, and what came back.
    static func claudeContext(_ tail: Data) -> AgentContext? {
        for line in tail.split(separator: 0x0A).reversed() {
            guard let entry = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
                  entry["type"] as? String == "assistant", entry["isSidechain"] as? Bool != true,
                  let usage = (entry["message"] as? [String: Any])?["usage"] as? [String: Any] else { continue }
            let tokens = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"]
                .reduce(0) { $0 + (usage[$1] as? Int ?? 0) }
            if tokens > 0 { return AgentContext(tokens: tokens, window: nil) }   // Pulse's own notices carry none
        }
        return nil
    }

    // MARK: Codex

    /// The conversation's own session file among those the process holds open; nil with none, or more than one. A
    /// file that can't be told apart might be a second conversation: then none either.
    static func codexSession(_ pid: Int32, _ processes: Processes) -> URL? {
        let files = processes.openFiles(pid).filter { $0.contains("/.codex/sessions/") && $0.hasSuffix(".jsonl") }
        let kinds = files.map { codexIsOwnThread(firstLine(URL(fileURLWithPath: $0))) }
        guard !kinds.contains(nil) else { return nil }
        let own = zip(files, kinds).filter { $0.1 == true }.map { $0.0 }
        return own.count == 1 ? URL(fileURLWithPath: own[0]) : nil
    }

    /// A session file's first line: true for a conversation started on its own (the terminal app's, an editor's or
    /// `codex exec`'s, with no parent, whether the field is left out or null), false for a helper's thread, which the
    /// same process also keeps open, and nil for anything else: a line that can't be read, isn't the session's own
    /// description, or doesn't say enough to tell.
    static func codexIsOwnThread(_ firstLine: Data?) -> Bool? {
        guard let firstLine, let entry = try? JSONSerialization.jsonObject(with: firstLine) as? [String: Any],
              entry["type"] as? String == "session_meta", let meta = entry["payload"] as? [String: Any],
              let id = meta["id"] as? String, !id.isEmpty else { return nil }
        let parent = meta["parent_thread_id"]
        if let parent = parent as? String, !parent.isEmpty { return false }
        if let source = meta["source"] as? [String: Any] { return source["subagent"] != nil ? false : nil }
        guard parent == nil || parent is NSNull, let source = meta["source"] as? String,
              ["cli", "vscode", "exec"].contains(source) else { return nil }
        return true
    }

    /// The last token count: the tokens of the latest request against the model's context size.
    static func codexContext(_ tail: Data) -> AgentContext? {
        for line in tail.split(separator: 0x0A).reversed() {
            guard let entry = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
                  entry["type"] as? String == "event_msg", let payload = entry["payload"] as? [String: Any],
                  payload["type"] as? String == "token_count", let info = payload["info"] as? [String: Any],
                  let tokens = (info["last_token_usage"] as? [String: Any])?["total_tokens"] as? Int,
                  let window = info["model_context_window"] as? Int, window > 0 else { continue }
            return AgentContext(tokens: tokens, window: window)
        }
        return nil
    }

    // MARK: Grok

    /// `signals.json` in the session's folder.
    static func grokContext(_ signals: Data) -> AgentContext? {
        guard let record = try? JSONSerialization.jsonObject(with: signals) as? [String: Any],
              let tokens = record["contextTokensUsed"] as? Int, let window = record["contextWindowTokens"] as? Int, window > 0 else { return nil }
        return AgentContext(tokens: tokens, window: window)
    }

    // MARK: files and processes

    /// The last `bytes` of a file, from the first whole line in them.
    static func tail(_ url: URL, _ bytes: Int) -> Data? { tailOf(url, bytes)?.data }

    /// The same, and whether it is the whole file.
    static func tailOf(_ url: URL, _ bytes: Int) -> (data: Data, whole: Bool)? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let size = try? handle.seekToEnd() else { return nil }
        let from = size > UInt64(bytes) ? size - UInt64(bytes) : 0
        guard (try? handle.seek(toOffset: from)) != nil, let data = try? handle.readToEnd() else { return nil }
        guard from > 0 else { return (data, true) }
        return data.firstIndex(of: 0x0A).map { (data[data.index(after: $0)...], false) }
    }

    /// A file's first line, when it ends within the first megabyte (Codex's holds its whole instructions).
    static func firstLine(_ url: URL) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: 1 << 20), let end = data.firstIndex(of: 0x0A) else { return nil }
        return data[..<end]
    }

    /// When a process started; nil when there is none with that number.
    static func started(_ pid: Int32) -> Date? {
        var info = proc_bsdinfo()
        let size = Int32(MemoryLayout<proc_bsdinfo>.size)
        guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size else { return nil }
        return Date(timeIntervalSince1970: Double(info.pbi_start_tvsec) + Double(info.pbi_start_tvusec) / 1_000_000)
    }

    /// The paths of the files a process has open.
    static func openFiles(_ pid: Int32) -> [String] {
        let needed = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, nil, 0)
        guard needed > 0 else { return [] }
        let each = MemoryLayout<proc_fdinfo>.size
        var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: Int(needed) / each + 16)   // some may open meanwhile
        let got = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, &fds, Int32(fds.count * each))
        guard got > 0 else { return [] }
        return fds.prefix(Int(got) / each).compactMap { fd in
            guard fd.proc_fdtype == UInt32(PROX_FDTYPE_VNODE) else { return nil }
            var info = vnode_fdinfowithpath()
            let size = Int32(MemoryLayout<vnode_fdinfowithpath>.size)
            guard proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDVNODEPATHINFO, &info, size) == size else { return nil }
            return withUnsafePointer(to: &info.pvip.vip_path) {
                $0.withMemoryRebound(to: CChar.self, capacity: Int(MAXPATHLEN)) { String(cString: $0) }
            }
        }
    }
}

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
/// The pop-up reads Codex's session file the same way for a waiting agent (`codexAsks`): Codex tells Rex nothing about
/// what it waits on.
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
            return idle.filter { $0.host.isEmpty && $0.pid != nil && $0.since != nil && spells[$0.id] == nil }
        }

        /// Whether a number read earlier still belongs to the agent's idle spell.
        func covers(_ id: String) -> Bool { spells[id] != nil }

        mutating func read(_ agent: BreakAgent) { spells[agent.id] = agent.since }
    }

    /// The process that reported the agent's status, on this Mac and still running: one started after the report only
    /// shares its number.
    static func process(of agent: BreakAgent, _ processes: Processes) -> Int32? {
        guard agent.host.isEmpty, let pid = agent.pid, let since = agent.since,
              let started = processes.started(pid), started <= since else { return nil }
        return pid
    }

    // MARK: what a waiting agent asks

    /// What a waiting Codex agent on this Mac asks, which Codex doesn't tell Rex: the reason it gave for a command it
    /// wants to run, or its question, read from its own session file and tied to the pane as its context is. Never
    /// the command, which the file holds raw, secrets and all. nil when it can't be told with certainty.
    static func codexAsks(_ agent: BreakAgent, processes: Processes = .live) -> String? {
        guard agent.app == .codex, agent.blocked, agent.kind == .permission || agent.kind == .question,
              let pid = process(of: agent, processes), let file = codexSession(pid, processes) else { return nil }
        return tail(file, 512 << 10).flatMap { codexPending($0, kind: agent.kind) }
    }

    /// From a Codex session file's tail, what the request a wait of `kind` is for asks: for an approval, the reason
    /// (`justification`) of a command asked to run outside the sandbox; for a question, `request_user_input`'s first
    /// question. Only calls of the current turn count (after its `task_started`; none once it has ended), and a call
    /// with an output of its id is answered. It must be the only unanswered request of that kind, else which one waits
    /// can't be told: nil, as for a sign-in, a kind Rex didn't give, or a request that asks nothing readable.
    static func codexPending(_ tail: Data, kind: BreakAgent.Kind?) -> String? {
        guard kind == .permission || kind == .question else { return nil }
        var answered = Set<String>(), requests: [String?] = []
        for line in tail.split(separator: 0x0A).reversed() {
            guard let entry = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
                  let item = entry["payload"] as? [String: Any], let type = item["type"] as? String else { continue }
            if entry["type"] as? String == "event_msg" {
                if ["task_started", "task_complete", "turn_aborted"].contains(type) { break }   // the turn's edge
                continue
            }
            guard entry["type"] as? String == "response_item", let call = item["call_id"] as? String else { continue }
            if type.hasSuffix("_output") { answered.insert(call); continue }
            guard type == "function_call" || type == "custom_tool_call", !answered.contains(call) else { continue }
            let name = item["name"] as? String, asking = name == "request_user_input"
            // an approval may be for any other tool call still under way; only a question is one of these
            guard asking == (kind == .question) else { continue }
            requests.append(asking ? codexQuestion(item) : codexReason(item))
        }
        return requests.count == 1 ? requests[0] : nil
    }

    /// `request_user_input`'s first question, from its JSON arguments.
    private static func codexQuestion(_ call: [String: Any]) -> String? {
        guard call["type"] as? String == "function_call", let arguments = call["arguments"] as? String,
              let fields = (try? JSONSerialization.jsonObject(with: Data(arguments.utf8))) as? [String: Any],
              let question = ((fields["questions"] as? [[String: Any]])?.first)?["question"] as? String,
              !question.isEmpty else { return nil }
        return question
    }

    /// The reason for a command asked to run outside the sandbox: `exec_command`'s JSON arguments, or in code mode an
    /// `exec` script whose one tool call is `exec_command` with its object written out (`codeCall`). Both must ask for
    /// `require_escalated` and give the reason as a plain string; any other call asks nothing that can be read.
    private static func codexReason(_ call: [String: Any]) -> String? {
        var fields: [String: String?] = [:]
        switch (call["type"] as? String, call["name"] as? String) {
        case ("function_call", "exec_command"):
            guard let arguments = call["arguments"] as? String,
                  let json = (try? JSONSerialization.jsonObject(with: Data(arguments.utf8))) as? [String: Any] else { return nil }
            for key in ["sandbox_permissions", "justification"] { fields[key] = json[key] as? String }
        case ("custom_tool_call", "exec"):
            guard let script = call["input"] as? String, let made = codeCall(script), made.tool == "exec_command" else { return nil }
            fields = made.fields
        default: return nil
        }
        guard fields["sandbox_permissions"] == "require_escalated", let reason = fields["justification"] ?? nil,
              !reason.isEmpty else { return nil }
        return reason
    }

    /// The one tool call a code-mode script makes (`tools.<name>(…)`) and, when its first argument is an object
    /// written out in place, that object's properties: a string's value, nil for any other value. The script is read
    /// as JavaScript reads it, so text in strings, templates, comments and regular expressions never counts as code.
    /// nil when the script makes no call or more than one, uses `tools` in any other way, spreads into the object,
    /// names a property twice, or can't be read to its end.
    static func codeCall(_ script: String) -> (tool: String, fields: [String: String?])? {
        guard let tokens = JSTokens(script).all else { return nil }
        var calls: [(tool: String, at: Int)] = []
        for (i, token) in tokens.enumerated() where token == .word("tools") {
            guard i + 3 < tokens.count, tokens[i + 1] == .mark("."), case let .word(tool) = tokens[i + 2],
                  tokens[i + 3] == .mark("(") else { return nil }   // `tools[…]`, `tools?.…`, `const t = tools`
            calls.append((tool, i + 4))
        }
        guard calls.count == 1, let (tool, at) = calls.first else { return nil }
        guard at < tokens.count, tokens[at] == .mark("{") else { return (tool, [:]) }
        var fields: [String: String?] = [:], i = at + 1
        while i < tokens.count, tokens[i] != .mark("}") {
            let key: String
            switch tokens[i] {
            case let .word(name): key = name
            case let .string(name?): key = name
            default: return nil   // a spread, a computed name
            }
            guard i + 1 < tokens.count, tokens[i + 1] == .mark(":"), fields[key] == nil else { return nil }
            // the value: everything up to the next comma or the object's end at this depth
            var end = i + 2, depth = 0
            while end < tokens.count {
                if case let .mark(m) = tokens[end] {
                    if depth == 0, m == "," || m == "}" { break }
                    if "([{".contains(m) { depth += 1 } else if ")]}".contains(m) { depth -= 1 }
                }
                end += 1
            }
            guard end < tokens.count else { return nil }
            if end == i + 3, case let .string(value) = tokens[i + 2] { fields[key] = .some(value) } else { fields[key] = .some(nil) }
            i = tokens[end] == .mark(",") ? end + 1 : end
        }
        return i < tokens.count ? (tool, fields) : nil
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
    static func tail(_ url: URL, _ bytes: Int) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let size = try? handle.seekToEnd() else { return nil }
        let from = size > UInt64(bytes) ? size - UInt64(bytes) : 0
        guard (try? handle.seek(toOffset: from)) != nil, let data = try? handle.readToEnd() else { return nil }
        guard from > 0 else { return data }
        return data.firstIndex(of: 0x0A).map { data[data.index(after: $0)...] }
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

/// A code-mode script as JavaScript's tokens, as far as `AgentContext.codeCall` needs them: names, strings (with their
/// value when it can be read), and single marks; comments and whitespace go. A template's `${…}` expressions are code,
/// read in place before the template itself, a string without a value; a regular expression is a string without a
/// value too. `all` is nil for a script that can't be read to its end (an unclosed string, comment or template).
private struct JSTokens {
    enum Token: Equatable { case word(String), string(String?), mark(Character) }
    private let s: [Character]
    private var i = 0

    init(_ script: String) { s = Array(script) }

    var all: [Token]? { var reader = self; return reader.code(until: false) }

    /// Tokens from here to the end, or with `brace`, to the `}` that closes a template's `${`.
    private mutating func code(until brace: Bool) -> [Token]? {
        var out: [Token] = [], depth = 0
        while i < s.count {
            let c = s[i], next = i + 1 < s.count ? s[i + 1] : nil
            if c.isWhitespace { i += 1; continue }
            if c == "/", next == "/" { while i < s.count, !s[i].isNewline { i += 1 }; continue }
            if c == "/", next == "*" {
                i += 2
                while i + 1 < s.count, !(s[i] == "*" && s[i + 1] == "/") { i += 1 }
                guard i + 1 < s.count else { return nil }
                i += 2; continue
            }
            if c == "\"" || c == "'" { guard let t = quoted(c) else { return nil }; out.append(t); continue }
            if c == "`" { guard let t = template(into: &out) else { return nil }; out.append(t); continue }
            if c == "/", Self.regexMayFollow(out.last) { guard skipRegex() else { return nil }; out.append(.string(nil)); continue }
            if c.isLetter || c.isNumber || c == "_" || c == "$" {
                var word = ""
                while i < s.count, s[i].isLetter || s[i].isNumber || s[i] == "_" || s[i] == "$" { word.append(s[i]); i += 1 }
                out.append(.word(word)); continue
            }
            if c == "{" { depth += 1 }
            if c == "}" {
                if brace, depth == 0 { i += 1; return out }
                depth -= 1
            }
            out.append(.mark(c)); i += 1
        }
        return brace ? nil : out
    }

    /// A '…' or "…" string, its value as JavaScript reads it where JSON reads it the same way.
    private mutating func quoted(_ quote: Character) -> Token? {
        var raw = "", j = i + 1
        while j < s.count, s[j] != quote {
            if s[j].isNewline { return nil }
            if s[j] == "\\" { guard j + 1 < s.count else { return nil }; raw.append(s[j]); j += 1 }
            raw.append(s[j]); j += 1
        }
        guard j < s.count else { return nil }
        i = j + 1
        let json = quote == "\"" ? raw : raw.replacingOccurrences(of: "\\'", with: "'").replacingOccurrences(of: "\"", with: "\\\"")
        return .string(try? JSONSerialization.jsonObject(with: Data("\"\(json)\"".utf8), options: .fragmentsAllowed) as? String)
    }

    /// A `…` template: its value when it is plain text, its `${…}` expressions' tokens added to `out`.
    private mutating func template(into out: inout [Token]) -> Token? {
        var raw = "", plain = true, j = i + 1
        while j < s.count, s[j] != "`" {
            if s[j] == "\\" { plain = false; j += 2; continue }
            if s[j] == "$", j + 1 < s.count, s[j + 1] == "{" {
                plain = false
                i = j + 2
                guard let inner = code(until: true) else { return nil }
                out += inner
                j = i; continue
            }
            raw.append(s[j]); j += 1
        }
        guard j < s.count else { return nil }
        i = j + 1
        return .string(plain ? raw : nil)
    }

    /// A `/` starts a regular expression where a value is expected: at the start, after a mark other than a closing
    /// one, or after a word that is a keyword. Elsewhere it divides.
    private static func regexMayFollow(_ last: Token?) -> Bool {
        switch last {
        case nil: true
        case let .mark(m): !")]}".contains(m)
        case let .word(w): ["return", "typeof", "case", "do", "else", "in", "of", "new", "delete", "void", "throw", "yield", "await"].contains(w)
        case .string: false
        }
    }

    private mutating func skipRegex() -> Bool {
        var j = i + 1, inClass = false
        while j < s.count {
            let c = s[j]
            if c.isNewline { return false }
            if c == "\\" { j += 2; continue }
            if c == "[" { inClass = true } else if c == "]" { inClass = false } else if c == "/", !inClass { break }
            j += 1
        }
        guard j < s.count else { return false }
        j += 1
        while j < s.count, s[j].isLetter { j += 1 }   // its flags
        i = j
        return true
    }
}

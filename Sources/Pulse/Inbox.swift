import Foundation

/// The Plannotator Inbox ring without any UI or system calls: what it shows, read from the Inbox window's own thread
/// list. The checks compile this file alone.
///
/// The list is the window's, not a published API: the section ids, each row's `thread_id`, and for the card its
/// question, subject, project, time and Mac are read, each only if it's there. A list without any of the three sections
/// below is unreadable, never a quiet 0.
struct InboxBoard: Equatable {
    /// Threads in the Inbox's "Stopped on you", "Holding up work" and "Waiting on you", each thread once.
    var stopped = 0, holding = 0, waiting = 0
    /// Those threads, in the Inbox's order: the card's rows.
    var threads: [Thread] = []

    enum Tone { case waiting, holding, stopped }

    /// One thread waiting on you, as the card lists it. Its words are the agents': shown as plain text, never Markdown.
    struct Thread: Equatable, Identifiable {
        let id: String
        let tone: Tone
        /// What waits on you: the open question, else the thread's subject or name.
        let title: String
        let project: String?
        /// When its oldest open question was asked; nil when none is open (a plan waiting for Start, say).
        let since: Date?
        /// The linked Mac it's on; nil for this Mac's.
        let mac: String?

        /// "pulse · 4 min · on Mac mini": the card's line under the title.
        func detail(now: Date) -> String {
            [project, since.map { InboxBoard.age(now.timeIntervalSince($0)) }, mac.map { "on \($0)" }]
                .compactMap { $0 }.joined(separator: " · ")
        }
    }

    init() {}

    init?(list data: Data) {
        guard let list = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let sections = list["sections"] as? [[String: Any]]
        else { return nil }
        let known = ["stopped", "holding", "waiting"]
        guard sections.contains(where: { known.contains($0["id"] as? String ?? "") }) else { return nil }
        // the linked Macs' names, by their Inbox's id; this Mac's threads carry none
        let here = list["self"] as? String
        var macs: [String: String] = [:]
        for mac in list["machines"] as? [[String: Any]] ?? [] {
            if let id = mac["id"] as? String, id != here, let name = Self.text(mac["name"]) { macs[id] = name }
        }
        var seen = Set<String>()
        for id in known {   // the window's order, so a thread listed twice counts where it shows first
            for section in sections where section["id"] as? String == id {
                for row in section["threads"] as? [[String: Any]] ?? [] {
                    guard let thread = row["thread_id"] as? String, !thread.isEmpty, seen.insert(thread).inserted else { continue }
                    let tone: Tone
                    switch id {
                    case "stopped": stopped += 1; tone = .stopped
                    case "holding": holding += 1; tone = .holding
                    default: waiting += 1; tone = .waiting
                    }
                    let title = Self.text((row["questions"] as? [String: Any])?["prompt"]) ?? Self.text(row["subject"])
                        ?? Self.text(row["thread_name"]) ?? "A thread"
                    threads.append(Thread(id: thread, tone: tone, title: title,
                                          project: Self.text((row["project"] as? [String: Any])?["name"]),
                                          // how long it has waited: since its oldest open question; a plan or a message
                                          // waiting with none has no date in the list, so no age, as an agent's unknown start
                                          since: Self.date(row["waiting_since"]),
                                          mac: (row["machine"] as? String).flatMap { macs[$0] }))
                }
            }
        }
    }

    /// A string worth showing, on one line; nil for anything else.
    private static func text(_ value: Any?) -> String? {
        let words = (value as? String)?.split(whereSeparator: \.isWhitespace).joined(separator: " ") ?? ""
        return words.isEmpty ? nil : words
    }

    private static func date(_ value: Any?) -> Date? {
        guard let text = value as? String else { return nil }
        return (try? Date.ISO8601FormatStyle(includingFractionalSeconds: true).parse(text)) ?? (try? Date.ISO8601FormatStyle().parse(text))
    }

    /// How long, as the agents card words it: "4 min", "1 hr 20 min", "2 days 3 hr".
    static func age(_ seconds: TimeInterval) -> String {
        let minutes = max(0, Int(seconds / 60)), hours = minutes / 60, days = hours / 24
        return minutes < 60 ? "\(minutes) min"
            : days < 1 ? (minutes % 60 == 0 ? "\(hours) hr" : "\(hours) hr \(minutes % 60) min")
            : "\(days) day\(days == 1 ? "" : "s")" + (hours % 24 == 0 ? "" : " \(hours % 24) hr")
    }

    /// Pulse Preview's board: one thread holding up work, two waiting, a teal 3; without `holding`, the two waiting
    /// alone, an orange 2. Sample words, no one's Inbox.
    static func sample(now: Date, holding: Bool = true) -> InboxBoard {
        var board = InboxBoard()
        board.holding = holding ? 1 : 0
        board.waiting = 2
        board.threads = [
            Thread(id: "sample-1", tone: .holding, title: "Ship the new icon in this build?", project: "sample-app",
                   since: now.addingTimeInterval(-4 * 60), mac: nil),
            Thread(id: "sample-2", tone: .waiting, title: "Which of the two landing page layouts?", project: "sample-site",
                   since: now.addingTimeInterval(-38 * 60), mac: nil),
            Thread(id: "sample-3", tone: .waiting, title: "Keep the old settings file after the move?", project: "sample-app",
                   since: now.addingTimeInterval(-3 * 3600), mac: "Mac mini"),
        ].filter { holding || $0.tone != .holding }
        return board
    }

    /// The number under the ring: every thread waiting on you.
    var number: Int { stopped + holding + waiting }
    /// A thread stopped on you over one holding up work over one waiting alone; nil when nothing waits (`Tone.colour` in the app).
    var tone: Tone? { stopped > 0 ? .stopped : holding > 0 ? .holding : waiting > 0 ? .waiting : nil }
    /// The tick on the tucked rail, as the agents ring's: 4 pt for each thread, up to 20; none at 0.
    var tick: Double { number == 0 ? 0 : min(20, 4 + 4 * Double(number)) }

    /// What VoiceOver reads for the ring.
    var spoken: String {
        let parts = [stopped > 0 ? "\(stopped) stopped on you" : "", holding > 0 ? "\(holding) holding up work" : "",
                     waiting > 0 ? "\(waiting) waiting on you" : ""].filter { !$0.isEmpty }
        return parts.isEmpty ? "Nothing waiting on you" : parts.joined(separator: ", ")
    }

    /// The list's address from the running Inbox's record (`~/.plannotator/inbox/inbox.json`), on every linked Mac
    /// (`machines=1`). `localhost`, never 127.0.0.1: since macOS 14, App Transport Security refuses plain HTTP to an IP
    /// address but not to an unqualified name.
    static func listURL(fromRecord data: Data) -> URL? {
        port(fromRecord: data).flatMap { URL(string: "http://localhost:\($0)/api/inbox/threads?archived=exclude&snoozed=exclude&machines=1") }
    }

    /// The Inbox's live feed, the one its window listens to: every change here, and on the linked Macs (`machines=1`),
    /// and snoozes starting and ending (`snoozes=1`: they write no record). No `window`: the Inbox counts only a stream
    /// that names one as an open window, for its notifications and for `--open <thread>`.
    static func feedURL(fromRecord data: Data) -> URL? {
        port(fromRecord: data).flatMap { URL(string: "http://localhost:\($0)/api/inbox/events?machines=1&snoozes=1") }
    }

    /// Whether a feed event can move a thread in or out of the waiting sections, so the list is read again: a record
    /// here or on a linked Mac, the linked Macs' snapshot, a snooze, and `hello`, which opens every stream (a reconnect
    /// catches up). Not the Inbox's own status, the linked Macs' outbox or their delivery states.
    static func refreshes(on event: some StringProtocol) -> Bool {
        ["hello", "record", "machine", "machines", "snoozes"].contains(String(event))
    }

    /// A thread id Pulse may hand to `plannotator inbox --open`: Plannotator's own pattern (letters, digits, `_`, `-`,
    /// up to 128), and never starting with `-`, which would read as an option.
    static func isThreadID(_ id: String) -> Bool {
        !id.isEmpty && id.count <= 128 && !id.hasPrefix("-")
            && id.unicodeScalars.allSatisfy { $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "_" || $0 == "-") }
    }

    static func port(fromRecord data: Data) -> Int? {
        guard let port = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["port"] as? Int,
              (1...65535).contains(port) else { return nil }
        return port
    }

    /// Whether the person has turned the Inbox on here, by Plannotator's own rule: its `inbox/turned-on` mark (`mark`;
    /// nil when there is none) unless it says `"on": false`, and with no mark, whether an Inbox has run here
    /// (`inbox/inbox.json`). Pulse offers the ring only then, so its click is never the run that turns the Inbox on,
    /// which connects the agents Plannotator finds.
    static func turnedOn(mark: Data?, ran: Bool) -> Bool {
        guard let mark else { return ran }
        return ((try? JSONSerialization.jsonObject(with: mark)) as? [String: Any])?["on"] as? Bool != false
    }

    /// Whether a Chromium web app's start address (its shim's `CrAppModeShortcutURL`) is this Inbox: the app comes
    /// forward on a click, where `plannotator inbox --open` would open another browser tab.
    static func isInboxApp(start: String, port: Int) -> Bool {
        guard let url = URL(string: start), url.scheme == "http" else { return false }
        return ["localhost", "127.0.0.1"].contains(url.host ?? "") && url.port == port
    }
}

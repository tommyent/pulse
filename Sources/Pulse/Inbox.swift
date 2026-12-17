import Foundation

/// The Plannotator Inbox ring without any UI or system calls: what it shows, read from the Inbox window's own thread
/// list. The checks compile this file alone.
///
/// The list is the window's, not a published API: only the section ids and each row's `thread_id` are read, and a
/// list without any of the three sections below is unreadable, never a quiet 0.
struct InboxBoard: Equatable {
    /// Threads in the Inbox's "Stopped on you", "Holding up work" and "Waiting on you", each thread once.
    var stopped = 0, holding = 0, waiting = 0

    enum Tone { case quiet, holding, stopped }

    init() {}

    init?(list data: Data) {
        guard let sections = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["sections"] as? [[String: Any]]
        else { return nil }
        let known = ["stopped", "holding", "waiting"]
        guard sections.contains(where: { known.contains($0["id"] as? String ?? "") }) else { return nil }
        var seen = Set<String>()
        for id in known {   // the window's order, so a thread listed twice counts where it shows first
            for section in sections where section["id"] as? String == id {
                for row in section["threads"] as? [[String: Any]] ?? [] {
                    guard let thread = row["thread_id"] as? String, !thread.isEmpty, seen.insert(thread).inserted else { continue }
                    switch id {
                    case "stopped": stopped += 1
                    case "holding": holding += 1
                    default: waiting += 1
                    }
                }
            }
        }
    }

    /// The number under the ring: every thread waiting on you.
    var number: Int { stopped + holding + waiting }
    /// Red while a thread is stopped on you, orange while one holds up work.
    var tone: Tone { stopped > 0 ? .stopped : holding > 0 ? .holding : .quiet }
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

    /// What a click does. A web app is only a window on the Inbox's address, and the address's record outlives the
    /// Inbox: unless the Inbox has just answered, it is started first (`plannotator inbox --background`). With no web
    /// app, `plannotator inbox --open` starts it if need be and opens it in a browser tab.
    enum Click: Equatable { case app, startThenApp, browser }

    static func click(hasApp: Bool, answering: Bool) -> Click {
        hasApp ? (answering ? .app : .startThenApp) : .browser
    }

    /// Whether a Chromium web app's start address (its shim's `CrAppModeShortcutURL`) is this Inbox: the app comes
    /// forward on a click, where `plannotator inbox --open` would open another browser tab.
    static func isInboxApp(start: String, port: Int) -> Bool {
        guard let url = URL(string: start), url.scheme == "http" else { return false }
        return ["localhost", "127.0.0.1"].contains(url.host ?? "") && url.port == port
    }
}

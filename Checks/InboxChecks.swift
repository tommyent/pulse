// Run: swiftc Sources/Pulse/Inbox.swift Checks/InboxChecks.swift -o /tmp/pulse-inbox-check && /tmp/pulse-inbox-check
import Foundation

@main
enum InboxChecks {
    static func main() {
        // The Inbox window's list, trimmed: the sections in its order, rows with more fields than Pulse reads.
        let list = Data("""
        {"serverSession":"s","version":"0.29.37","extra":{"ignored":true},
         "sections":[
          {"id":"stopped","title":"Stopped on you","threads":[{"thread_id":"t1","subject":"Sign in","unseen":1}]},
          {"id":"holding","title":"Holding up work","threads":[{"thread_id":"t2"},{"thread_id":"t3"}]},
          {"id":"waiting","title":"Waiting on you","threads":[{"thread_id":"t4"},{"thread_id":"t2"},{"subject":"no id"}]},
          {"id":"new","title":"New since you looked","threads":[{"thread_id":"t5"}]},
          {"id":"quiet","title":"Quiet","threads":[{"thread_id":"t6"}]},
          {"id":"later","title":"A section a newer Inbox adds","threads":[{"thread_id":"t7"}]}
         ]}
        """.utf8)
        guard let board = InboxBoard(list: list) else { fatalError("a list with the known sections must parse") }
        // waiting on you = stopped + holding + waiting, each thread once (t2 again in waiting), rows without an id left out
        assert(board.stopped == 1 && board.holding == 2 && board.waiting == 1, "\(board)")
        assert(board.number == 4)
        assert(board.tone == .stopped)
        assert(board.tick == 20)
        assert(board.spoken == "1 stopped on you, 2 holding up work, 1 waiting on you", board.spoken)

        // colour: red only for a stop, orange for a hold, plain for waiting alone
        let holding = InboxBoard(list: Data(#"{"sections":[{"id":"stopped","threads":[]},{"id":"holding","threads":[{"thread_id":"a"}]}]}"#.utf8))
        assert(holding?.tone == .holding && holding?.number == 1 && holding?.tick == 8)
        let waiting = InboxBoard(list: Data(#"{"sections":[{"id":"waiting","threads":[{"thread_id":"a"},{"thread_id":"b"}]}]}"#.utf8))
        assert(waiting?.tone == .quiet && waiting?.number == 2 && waiting?.tick == 12)

        // nothing waiting: 0, no tick
        let empty = InboxBoard(list: Data(#"{"sections":[{"id":"stopped","threads":[]},{"id":"holding","threads":[]},{"id":"waiting","threads":[]},{"id":"quiet","threads":[{"thread_id":"q"}]}]}"#.utf8))
        assert(empty == InboxBoard() && empty?.number == 0 && empty?.tick == 0)
        assert(empty?.spoken == "Nothing waiting on you")

        // a format Pulse doesn't know is unreadable, never a quiet 0
        assert(InboxBoard(list: Data("not json".utf8)) == nil)
        assert(InboxBoard(list: Data(#"{"threads":[]}"#.utf8)) == nil)
        assert(InboxBoard(list: Data(#"{"sections":[{"id":"quiet","threads":[]}]}"#.utf8)) == nil)
        assert(InboxBoard(list: Data(#"{"sections":{"waiting":[]}}"#.utf8)) == nil)

        // the running Inbox's record names its port; the list is read from localhost, never an IP address (ATS)
        let record = Data(#"{"v":1,"pid":1,"port":64846,"url":"http://localhost:64846/","token":"secret"}"#.utf8)
        assert(InboxBoard.listURL(fromRecord: record)?.absoluteString
               == "http://localhost:64846/api/inbox/threads?archived=exclude&snoozed=exclude&machines=1")
        assert(InboxBoard.listURL(fromRecord: Data(#"{"port":0}"#.utf8)) == nil)
        assert(InboxBoard.listURL(fromRecord: Data(#"{"port":70000}"#.utf8)) == nil)
        assert(InboxBoard.listURL(fromRecord: Data(#"{"port":"64846"}"#.utf8)) == nil)
        assert(InboxBoard.listURL(fromRecord: Data("{}".utf8)) == nil)
        assert(InboxBoard.port(fromRecord: record) == 64846 && InboxBoard.port(fromRecord: Data("{}".utf8)) == nil)

        // offered only where the person turned the Inbox on (Plannotator's rule), so a click never turns it on and connects agents
        assert(!InboxBoard.turnedOn(mark: nil, ran: false), "never run here, no mark: off")
        assert(InboxBoard.turnedOn(mark: nil, ran: true), "an Inbox ran here: on")
        assert(!InboxBoard.turnedOn(mark: Data(#"{"on":false,"by":"settings"}"#.utf8), ran: true), "turned off: off, though it ran")
        assert(InboxBoard.turnedOn(mark: Data(#"{"on":true,"by":"update-existing","at":"2026-11-19T22:27:00Z"}"#.utf8), ran: false))
        assert(InboxBoard.turnedOn(mark: Data("not json".utf8), ran: false), "an unreadable mark counts as on, as Plannotator reads it")

        // the Inbox installed as a web app: its shim's start address is this Inbox's port on this Mac
        assert(InboxBoard.isInboxApp(start: "http://localhost:64846/", port: 64846))
        assert(InboxBoard.isInboxApp(start: "http://127.0.0.1:64846/#thread=t1", port: 64846))
        assert(!InboxBoard.isInboxApp(start: "http://localhost:64847/", port: 64846), "another port")
        assert(!InboxBoard.isInboxApp(start: "http://mini.example.ts.net:64846/", port: 64846), "another Mac's Inbox")
        assert(!InboxBoard.isInboxApp(start: "https://localhost:64846/", port: 64846))
        assert(!InboxBoard.isInboxApp(start: "http://localhost/", port: 64846))

        // a click: the web app while the Inbox answers; after a stop the record (and the app's match) remains, so start it first
        assert(InboxBoard.click(hasApp: true, answering: true) == .app)
        assert(InboxBoard.click(hasApp: true, answering: false) == .startThenApp, "a stale record must not open a dead window")
        assert(InboxBoard.click(hasApp: false, answering: true) == .browser)
        assert(InboxBoard.click(hasApp: false, answering: false) == .browser)

        print("Inbox checks passed: waiting count from the stopped, holding and waiting sections, colour, tick, unreadable formats, list URL, turned on, the Inbox app, what a click does")
    }
}

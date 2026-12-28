// Run: swiftc Sources/Pulse/Inbox.swift Sources/Pulse/Arrivals.swift Sources/Pulse/InboxLaunch.swift Checks/InboxChecks.swift -o /tmp/pulse-inbox-check && /tmp/pulse-inbox-check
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

        // tone: a stop over a hold over waiting alone (red, teal, orange: `Tone.colour`)
        let holding = InboxBoard(list: Data(#"{"sections":[{"id":"stopped","threads":[]},{"id":"holding","threads":[{"thread_id":"a"}]}]}"#.utf8))
        assert(holding?.tone == .holding && holding?.number == 1 && holding?.tick == 8)
        let waiting = InboxBoard(list: Data(#"{"sections":[{"id":"waiting","threads":[{"thread_id":"a"},{"thread_id":"b"}]}]}"#.utf8))
        assert(waiting?.tone == .waiting && waiting?.number == 2 && waiting?.tick == 12)

        // nothing waiting: 0, no tick, no tone
        let empty = InboxBoard(list: Data(#"{"sections":[{"id":"stopped","threads":[]},{"id":"holding","threads":[]},{"id":"waiting","threads":[]},{"id":"quiet","threads":[{"thread_id":"q"}]}]}"#.utf8))
        assert(empty == InboxBoard() && empty?.number == 0 && empty?.tick == 0 && empty?.tone == nil && InboxBoard().tone == nil)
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

        // the card's rows: in the Inbox's order, each once; the open question first, then the subject, then the name;
        // the project, when its oldest open question was asked, and a linked Mac's name (this Mac's threads carry none)
        let rows = InboxBoard(list: Data("""
        {"self":"ibx_here",
         "machines":[{"id":"ibx_here","name":"air","self":true},{"id":"ibx_mini","name":"Mac  mini"}],
         "sections":[
          {"id":"holding","threads":[{"thread_id":"h1","subject":"Beta","thread_name":"Beta release","machine":"ibx_mini",
            "project":{"id":"p1","name":"meantime"},"waiting_since":"2026-12-17T14:08:15.673Z","last_agent_at":"2026-12-17T16:00:00Z",
            "questions":{"open":1,"prompt":"Which version\\nshould the beta be?","holds_up":["the beta"]}}]},
          {"id":"waiting","threads":[
            {"thread_id":"w1","subject":"  ","thread_name":"Plan","machine":"ibx_here","waiting_since":null,"plan_waiting":true,
             "last_agent_at":"2026-12-17T14:00:00Z","questions":{"open":0,"prompt":null}},
            {"thread_id":"w2","machine":"ibx_gone","project":{"name":""},"waiting_since":"yesterday"},
            {"thread_id":"w3","waiting_since":"2026-12-17T14:00:00Z"},
            {"thread_id":"h1","subject":"listed twice"}]},
          {"id":"new","threads":[{"thread_id":"n1","subject":"a report: not on the card"}]}
         ]}
        """.utf8))
        guard let rows else { fatalError("a list with rows must parse") }
        assert(rows.threads.map(\.id) == ["h1", "w1", "w2", "w3"], "\(rows.threads.map(\.id))")
        assert(rows.threads.map(\.tone) == [.holding, .waiting, .waiting, .waiting])
        assert(rows.threads.map(\.title) == ["Which version should the beta be?", "Plan", "A thread", "A thread"], "\(rows.threads.map(\.title))")
        assert(rows.threads.map(\.project) == ["meantime", nil, nil, nil])
        assert(rows.threads.map(\.mac) == ["Mac mini", nil, nil, nil], "linked Mac named, this Mac and an unknown one not")
        let asked = Date(timeIntervalSince1970: 1_797_516_495.673)   // 2026-12-17T14:08:15.673Z
        // since the oldest open question, not the agent's later messages
        assert(abs((rows.threads[0].since ?? .distantPast).timeIntervalSince(asked)) < 0.001, "\(String(describing: rows.threads[0].since))")
        assert(rows.threads[1].since == nil, "a plan waits with no question: no age, not the agent's last message")
        assert(rows.threads[2].since == nil, "an unreadable date")
        assert(rows.threads[3].since == Date(timeIntervalSince1970: 1_797_516_000), "without fractional seconds too")
        assert(rows.threads[0].detail(now: asked.addingTimeInterval(4 * 60 + 59)) == "meantime · 4 min · on Mac mini")
        assert(rows.threads[2].detail(now: asked) == "")
        assert(InboxBoard.age(-30) == "0 min" && InboxBoard.age(3600) == "1 hr" && InboxBoard.age(4800) == "1 hr 20 min")
        assert(InboxBoard.age(86_400) == "1 day" && InboxBoard.age(2 * 86_400 + 3 * 3600 + 59) == "2 days 3 hr")
        let sample = InboxBoard.sample(now: asked)
        assert(sample.number == sample.threads.count && sample.tone == .holding)
        let plain = InboxBoard.sample(now: asked, holding: false)   // Preview's other arrival: an orange 2
        assert(plain.number == 2 && plain.threads.count == 2 && plain.tone == .waiting)

        // the live feed: same port, never a window; the events that can move a thread, and only those
        assert(InboxBoard.feedURL(fromRecord: record)?.absoluteString == "http://localhost:64846/api/inbox/events?machines=1&snoozes=1")
        assert(InboxBoard.feedURL(fromRecord: Data(#"{"port":0}"#.utf8)) == nil)
        for event in ["hello", "record", "machine", "machines", "snoozes"] { assert(InboxBoard.refreshes(on: event), event) }
        for event in ["status", "outbox", "deliveries", "heartbeat", "reach", "", "Record"] { assert(!InboxBoard.refreshes(on: event), event) }

        // a thread id handed to `plannotator inbox --open`: Plannotator's pattern, never an option
        assert(InboxBoard.isThreadID("msg_01MA210M2EB6SWRDRJWQMRZBKF") && InboxBoard.isThreadID("thr-1"))
        for id in ["", "--open", "-x", "a b", "a;b", "ä", String(repeating: "a", count: 129)] { assert(!InboxBoard.isThreadID(id), id) }

        // the pulse: only something that joins counts, an unreadable source keeps the last reading, and it ends at rest
        var arrivals = Arrivals()
        assert(arrivals.update(["a"]))                   // the first waiting thread
        assert(!arrivals.update(["a"]))                  // still the same one
        assert(!arrivals.update(nil))                    // the Inbox can't be read: no change
        assert(!arrivals.update(["a"]))                  // back, as it was
        assert(arrivals.update(["a", "b"]))              // another joins
        assert(!arrivals.update(["b"]))                  // one leaves
        assert(arrivals.update(["c"]))                   // one leaves as another joins: the count stays, still new
        assert(!arrivals.update([]))
        assert(arrivals.update(["c"]))                   // answered, then asked again
        // the single ring: of the rings that need you, the one something new joined last; with none, the last that did
        let rings = ["agents", "inbox", "claude"], start = Date(timeIntervalSince1970: 0)
        var focus = RingFocus()
        func ring(_ needs: [String: Set<String>], on: [String] = rings, hold: Bool = false, at seconds: Double) -> String? {
            focus.update(RingAttention(rings: on, needs: needs), hold: hold, now: start.addingTimeInterval(seconds))
            return focus.ring
        }
        assert(ring(["agents": [], "inbox": []], at: 0) == "agents")               // nothing has needed you yet: the rail's first
        assert(ring(["agents": [], "inbox": ["t1"]], at: 1) == "inbox")
        assert(ring(["agents": ["a"], "inbox": ["t1"]], at: 2) == "agents")        // newer than the thread still waiting
        assert(ring(["agents": ["a"], "inbox": ["t1", "t2"]], at: 3) == "inbox")   // another thread joins
        assert(ring(["agents": ["a"], "inbox": ["t2"]], at: 4) == "inbox")         // one answered: nothing new anywhere
        assert(ring(["agents": ["a"], "inbox": []], at: 5) == "agents")            // all answered: the agent still waits
        assert(ring(["agents": [], "inbox": []], at: 6) == "agents")               // nobody waits: it stays on the last one
        assert(ring(["agents": [], "inbox": ["t3"]], hold: true, at: 7) == "agents")   // never swapped under the pointer
        assert(ring(["agents": [], "inbox": ["t3"]], at: 8) == "inbox")            // the pointer left
        assert(ring(["agents": []], at: 9) == "inbox")                             // the Inbox can't be read: as it was
        assert(ring(["claude": ["week"]], at: 10) == "claude")
        assert(ring(["claude": ["week"]], on: ["agents", "inbox"], at: 11) == "inbox")   // Claude's ring switched off
        assert(ring(["inbox": []], on: [], at: 12) == nil)
        focus = RingFocus()
        assert(ring(["agents": ["a"], "inbox": ["t1"], "claude": ["week"]], at: 0) == "agents")   // all at once: the rail's order
        assert(Arrivals.swell(at: 0) == 0 && Arrivals.swell(at: -1) == 0 && Arrivals.swell(at: Arrivals.length + 1) == 0)
        assert(abs(Arrivals.swell(at: Arrivals.period / 2) - 1) < 1e-9)
        assert(Arrivals.swell(at: Arrivals.length - 0.001) < 0.001)   // no jump as it stops
        assert(Arrivals.length / Arrivals.period == (Arrivals.length / Arrivals.period).rounded())

        // Plannotator, and the Inbox server it leaves running, count as their own, not as Pulse's (Vitals, Activity
        // Monitor): macOS's own answer to who is responsible for the child
        typealias Responsible = @convention(c) (pid_t) -> pid_t
        guard let found = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid")
        else { fatalError("this macOS has no responsibility_get_pid_responsible_for_pid to check with") }
        let responsible = unsafeBitCast(found, to: Responsible.self)
        guard let child = InboxLaunch.spawn(URL(fileURLWithPath: "/bin/sleep"), ["30"], environment: [:])
        else { fatalError("couldn't start /bin/sleep") }
        let owner = responsible(child)
        kill(child, SIGTERM)
        var raw: Int32 = 0
        waitpid(child, &raw, 0)
        assert(owner == child, "the child counts as \(owner)'s (this check is \(getpid())), not its own")
        assert(InboxLaunch.status(raw) == SIGTERM)
        // run: the exit code reaches `done`, as Process's terminationStatus did; a missing program doesn't start
        final class Box: @unchecked Sendable { var code: Int32 = -1 }
        let box = Box(), exited = DispatchSemaphore(value: 0)
        let started = InboxLaunch.run(URL(fileURLWithPath: "/bin/sh"), ["-c", "exit 3"], environment: [:]) { box.code = $0; exited.signal() }
        assert(started && exited.wait(timeout: .now() + 10) == .success && box.code == 3, "exit status \(box.code)")
        let missing = InboxLaunch.run(URL(fileURLWithPath: "/nonexistent/plannotator"), [], environment: [:])
        assert(!missing)

        print("Inbox checks passed: waiting count from the stopped, holding and waiting sections, colour, tick, unreadable formats, list URL, turned on, the Inbox app, the card's rows, the live feed, thread ids, arrivals and the pulse, Plannotator started as its own process")
    }
}

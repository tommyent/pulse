// Run from the project: swiftc Sources/Pulse/Breaks.swift Sources/Pulse/RexAgents.swift Sources/Pulse/Agents.swift Sources/Pulse/AgentContext.swift Sources/Pulse/MicrophoneWatch.swift Checks/AgentChecks.swift -o /tmp/pulse-agent-check && /tmp/pulse-agent-check
import CoreAudio
import Foundation

@main
enum AgentChecks {
    static let t0 = Date(timeIntervalSinceReferenceDate: 800_000_000)
    static func at(_ minutes: Double) -> Date { t0.addingTimeInterval(minutes * 60) }
    static func json(_ s: String) -> Data { Data(s.utf8) }

    static func waiting(_ id: String, _ app: BreakAgent.App = .claude, since: Double, kind: BreakAgent.Kind? = nil) -> BreakAgent {
        BreakAgent(id: id, app: app, blocked: true, kind: kind, since: at(since))
    }
    static func failed(_ id: String, _ app: BreakAgent.App = .grok, since: Double) -> BreakAgent {
        BreakAgent(id: id, app: app, blocked: false, failed: true, since: at(since))
    }
    static func finished(_ id: String, _ app: BreakAgent.App = .claude, since: Double) -> BreakAgent {
        BreakAgent(id: id, app: app, blocked: false, idle: true, done: true, since: at(since))
    }
    static func working(_ id: String, _ app: BreakAgent.App = .codex) -> BreakAgent { BreakAgent(id: id, app: app, blocked: false) }

    static func main() {
        parsing()
        events()
        board()
        quietRules()
        keyboard()
        byMac()
        reader()
        removedHost()
        names()
        movedPane()
        snapshotLayoutRace()
        failedSnapshotLayoutRace()
        coalescedPlaceRefresh()
        context()
        notifier()
        alert()
        popup()
        popupLine()
        popupPath()
        codexAsks()
        microphone()
        timing()
        settingsAndRex()
        print("Agent checks passed: Rex's error state and kind, closed panes, waits kept across reports, the card's order and counts, "
              + "the card by Mac, the bubbles, idle agents and their context, the quiet rules and a break on screen, one alert for each wait, alert clicks leaving only the rest open, which Rex app is asked and what a row click sends, the card's keys, "
            + "the pop-up's rows, closes and lines, from Rex's record to the pop-up, a waiting Codex agent's question and never an approval's reason, a microphone starting or stopping, "
            + "a wait whose start becomes known, off by default, and the ring only with Rex")
    }

    static func alert() {
        let now = at(20)
        let a = waiting("a", .claude, since: 10, kind: .permission)
        let b = waiting("b", .codex, since: 12, kind: .question)
        let f = finished("f", .claude, since: 18)
        let w = working("w")
        let two = AgentBoard([a, b, f, w], now: now)

        // Two waiting: opens with both and sounds once.
        var alert = AgentAlert()
        assert(!alert.isOpen)
        let opened = alert.update(two, fire: true, after: nil)
        guard case let .show(openRows, openFinished, openAfter, true, true) = opened else {
            fatalError("expected alert to open with sound: \(opened)")
        }
        assert(alert.isOpen && openRows.map(\.id) == ["a", "b"] && openFinished.map(\.id) == ["f"] && openAfter == nil)

        // Click one: it leaves the alert's list; the other stays open, relisted with no second sound.
        alert.click(a)
        let afterFirst = alert.update(two, fire: false, after: nil)
        guard case let .show(leftRows, leftFinished, _, true, false) = afterFirst else {
            fatalError("expected alert to stay open with b left: \(afterFirst)")
        }
        assert(alert.isOpen && leftRows.map(\.id) == ["b"] && leftFinished.map(\.id) == ["f"])
        assert(alert.update(two, fire: false, after: nil) == .none, "clicked wait stays out without redundant redraw")

        // Learning the clicked wait's start time keeps the same BreakAgent.Wait, so it stays out.
        var aKnown = waiting("a", .claude, since: 8, kind: .permission)
        aKnown.opened = a.since
        assert(aKnown.wait == a.wait)
        assert(alert.update(AgentBoard([aKnown, b, f], now: now), fire: false, after: nil) == .none)

        // Clicking a working agent doesn't touch the open alert.
        alert.click(w)
        assert(alert.update(two, fire: false, after: nil) == .none)

        // Same remaining agent changing its message redraws in place, never relists.
        var bMsg = b
        bMsg.msg = "Run tests?"
        let redrawn = alert.update(AgentBoard([a, bMsg, f], now: now), fire: false, after: nil)
        guard case let .show(redrawRows, _, _, false, false) = redrawn else {
            fatalError("expected in-place redraw: \(redrawn)")
        }
        assert(redrawRows.map(\.id) == ["b"])

        // A new wait arrives after a click (new agent c, and a waiting anew): both show while old clicked a stayed out.
        let c = waiting("c", .grok, since: 19, kind: .auth)
        let withC = alert.update(AgentBoard([a, bMsg, c, f], now: now), fire: false, after: nil)
        guard case let .show(cRows, _, _, true, false) = withC else {
            fatalError("expected new agent c to show: \(withC)")
        }
        assert(cRows.map(\.id) == ["b", "c"])

        let aNew = waiting("a", .claude, since: 19.5, kind: .permission)
        let withANew = alert.update(AgentBoard([aNew, bMsg, c, f], now: now), fire: false, after: nil)
        guard case let .show(aNewRows, _, _, true, false) = withANew else {
            fatalError("expected new wait for a to show: \(withANew)")
        }
        assert(aNewRows.map(\.id) == ["b", "c", "a"])

        // Click until nobody is left: the last click closes the alert.
        alert.click(bMsg)
        alert.click(c)
        let oneLeft = alert.update(AgentBoard([aNew, bMsg, c, f], now: now), fire: false, after: nil)
        guard case let .show(lastRows, _, _, true, false) = oneLeft else {
            fatalError("expected only aNew left: \(oneLeft)")
        }
        assert(alert.isOpen && lastRows.map(\.id) == ["a"])

        alert.click(aNew)
        assert(alert.update(AgentBoard([aNew, bMsg, c, f], now: now), fire: false, after: nil) == .close)
        assert(!alert.isOpen)
        assert(alert.update(AgentBoard([aNew, bMsg, c, f], now: now), fire: false, after: nil) == .none)

        // A new wait arriving after the alert closed opens a fresh alert with sound.
        let d = waiting("d", .claude, since: 15, kind: .permission)
        let reopened = alert.update(AgentBoard([d], now: now), fire: true, after: .call)
        guard case let .show(reopenRows, _, reopenAfter, true, true) = reopened else {
            fatalError("expected fresh alert after close: \(reopened)")
        }
        assert(alert.isOpen && reopenRows.map(\.id) == ["d"] && reopenAfter == .call)

        // Dismiss closes and forgets clicked waits for the next alert.
        let bothAgain = AgentBoard([a, b], now: now)
        alert.dismiss()
        assert(!alert.isOpen)
        _ = alert.update(bothAgain, fire: true, after: nil)
        alert.click(a)
        _ = alert.update(bothAgain, fire: false, after: nil)
        alert.dismiss()
        assert(!alert.isOpen)
        let afterDismiss = alert.update(bothAgain, fire: true, after: nil)
        guard case let .show(dismissRows, _, _, true, true) = afterDismiss else {
            fatalError("expected both agents on next alert after dismiss: \(afterDismiss)")
        }
        assert(dismissRows.map(\.id) == ["a", "b"])

        // Closes once nobody remaining needs you (even if the already-clicked agent is still waiting).
        alert.click(a)
        _ = alert.update(bothAgain, fire: false, after: nil)
        assert(alert.update(AgentBoard([a, working("b")], now: now), fire: false, after: nil) == .close)
        assert(!alert.isOpen)

        // Clicking an agent while the alert is closed (e.g. from the card or pop-up) never suppresses a later alert.
        alert.click(a)
        let later = alert.update(AgentBoard([a], now: now), fire: true, after: nil)
        guard case let .show(laterRows, _, _, true, true) = later else {
            fatalError("click while closed must not suppress later alert: \(later)")
        }
        assert(laterRows.map(\.id) == ["a"])
    }

    static func popup() {
        var p = AgentPopup()
        let now = at(20)
        // who needs you, in the card's order: the longest wait first, then the failures; nobody else
        let agents = [working("w"), waiting("q", .codex, since: 19, kind: .question), finished("f", since: 18),
                      waiting("a", since: 12, kind: .permission), failed("x", since: 15),
                      BreakAgent(id: "i", app: .grok, blocked: false, idle: true, since: at(1))]
        let board = AgentBoard(agents, now: now)
        assert(p.rows(board, held: false).map(\.id) == ["a", "q", "x"])
        // a quiet rule holds it: nobody listed, and afterwards they all are again
        assert(p.rows(board, held: true).isEmpty && p.rows(board, held: false).map(\.id) == ["a", "q", "x"])
        // a click on a row closes it for that wait; the × for everyone it lists
        p.close([board.rows.first { $0.id == "a" }!.agent])
        assert(p.rows(board, held: false).map(\.id) == ["q", "x"])
        p.close(p.rows(board, held: false).map(\.agent))
        assert(p.rows(board, held: false).isEmpty, "closed for everyone it listed")
        // a new wait opens it again: a new agent, or the same one waiting anew (a new time)
        let again = AgentBoard(agents.map { $0.id == "a" ? waiting("a", since: 19.5, kind: .permission) : $0 } + [waiting("n", .grok, since: 19.8, kind: .auth)], now: now)
        assert(p.rows(again, held: false).map(\.id) == ["a", "n"])
        // a closed wait is forgotten once it ends
        var c = AgentPopup()
        c.close([board.rows.first { $0.id == "q" }!.agent])
        assert(c.rows(board, held: false).map(\.id) == ["a", "x"])
        let ended = AgentBoard(agents.filter { $0.id != "q" }, now: now)
        _ = c.rows(ended, held: false)
        assert(c.rows(board, held: false).map(\.id) == ["a", "q", "x"], "q's wait ended while closed: it was forgotten")
        // a failure whose × in the card was clicked isn't in the board, so not in the pop-up either
        var fresh = AgentPopup()
        assert(fresh.rows(AgentBoard(agents, dismissed: ["x": failed("x", since: 15).wait], now: now), held: false).map(\.id) == ["a", "q"])
        // VoiceOver reads each wait once, a new wait of the same agent again, and one that ended and came back again
        let rows = fresh.rows(board, held: false)
        assert(fresh.unannounced(rows).map(\.id) == ["a", "q", "x"] && fresh.unannounced(rows).isEmpty)
        assert(fresh.unannounced(fresh.rows(again, held: false)).map(\.id) == ["a", "n"])
        _ = fresh.rows(AgentBoard(agents.filter { $0.id != "q" && $0.id != "a" }, now: now), held: false)
        assert(fresh.unannounced(fresh.rows(board, held: false)).map(\.id) == ["a", "q"], "both waits ended: read out again")

        // a hold that starts and ends over the same waits: listed again after it, a close kept, nothing read out again
        var h = AgentPopup()
        let before = h.rows(board, held: false)
        _ = h.unannounced(before)
        h.close([before[0].agent])
        assert(h.rows(board, held: true).isEmpty, "held: nobody listed")
        let after = h.rows(board, held: false)
        assert(after.map(\.id) == ["q", "x"] && h.unannounced(after).isEmpty)

        assert(AgentPopup.more(1) == "1 more needs you" && AgentPopup.more(3) == "3 more need you")
        // the state in short words
        func row(_ agent: BreakAgent) -> AgentBoard.Row { AgentBoard([agent], now: now).rows[0] }
        assert(row(waiting("a", since: 17, kind: .permission)).shortState(now) == "Approval · 3 min")
        assert(row(waiting("a", since: 19.5, kind: .question)).shortState(now) == "Question · just now", "a known age under a minute")
        let untimed = BreakAgent(id: "a", app: .codex, blocked: true, kind: .question)
        assert(row(untimed).shortState(now) == "Question" && row(untimed).stateText(now) == "Asks a question", "no time, no age")
        assert(row(waiting("a", since: 14, kind: .auth)).shortState(now) == "Sign-in · 6 min")
        assert(row(waiting("a", since: 0)).shortState(now) == "Waiting · 20 min")
        assert(row(waiting("a", since: -100, kind: .permission)).shortState(now) == "Approval · 2 hr")
        assert(row(failed("x", since: 11)).shortState(now) == "Failed · 9 min ago")
    }

    static func popupLine() {
        let line = AgentPopup.line
        // Claude Code's lead-ins go: the state already says "Approval" or "Question"
        assert(line("approve Bash: npm test -- --watch=false") == "Bash: npm test -- --watch=false")
        assert(line("answer: Which colour should the new button be? (Teal · Amber · Plum)") == "Which colour should the new button be? (Teal · Amber · Plum)")
        assert(line("Approve the plan") == "Approve the plan", "only Claude's own lead-in, as it writes it")
        // one line: the first, runs of space folded, invisible formatting gone
        assert(line("  first   line \t here\nsecond line") == "first line here")
        assert(line("a\u{202E}b\u{200B}c") == "abc" && line("") == "" && line("\n\n") == "")
        // a blank first line stays blank: the notes under it are never promoted (fix round 2, item 4)
        assert(line("\nFixture note") == "" && line("\r\nFixture note") == "" && line("  \nFixture note") == "")
        assert(line("First\r\nSecond") == "First" && line("First\rSecond") == "First")
        // at most 200 characters
        let long = line(String(repeating: "x", count: 500))
        assert(long.count == 200 && long.hasSuffix("…"))
        assert(line(String(repeating: "y", count: 200)) == String(repeating: "y", count: 200))
        // Pulse masks nothing (the owner's decision in fix round 3): Claude Code's own redaction shows as Claude wrote it,
        // and a line an agent sent with a value in it shows as sent
        assert(line("approve Bash: curl -s -H 'Authorization: [REDACTED]' https://example.invalid/ping")
            == "Bash: curl -s -H 'Authorization: [REDACTED]' https://example.invalid/ping")
        assert(line(#"export API_TOKEN="[REDACTED]" && run"#) == #"export API_TOKEN="[REDACTED]" && run"#)
        assert(line("deploy --env staging token=fixture-value-1234 now") == "deploy --env staging token=fixture-value-1234 now")
        // a very long first line is read only up to `readable` characters, then shortened like any long line: never
        // nothing (fix round 4, item 3); one that thins down to a short line after the cut still says it was cut
        for count in [AgentPopup.readable, AgentPopup.readable + 1, 50_000] {
            let shown = line(String(repeating: "x", count: count))
            assert(shown.count == AgentPopup.longest && shown.hasSuffix("…"), "\(count) → \(shown.count)")
        }
        assert(line(String(repeating: " ", count: AgentPopup.readable - 2) + "abc") == "ab…")
        assert(line(String(repeating: " ", count: AgentPopup.readable + 5)).isEmpty)
        assert(line("Short first line\n" + String(repeating: "y", count: 50_000)) == "Short first line")
        // plain words stay as they are
        for plain in ["Sign in to Grok to continue", "Trust this folder?", "Write fake token to parent probe.env",
                      "Which password manager should we support?", "Bash: npm run build -- --clean"] {
            assert(line(plain) == plain, plain)
        }
    }

    /// From Rex's record to what the pop-up shows, through the same code the monitor runs: the parser, the board, the
    /// pop-up's rows and lines, and a Codex read that finishes after the pane changed hands.
    static func popupPath() {
        let now = at(20)
        func event(_ block: String, _ record: String) -> BreakAgent {
            let line = #"{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"block_event","payload":{"block_id":"\#(block)","name":"program_status_changed","payload":{"id":"","record":\#(record)}}}}}"#
            return RexAgents.update(fromEvent: json(line))!.1!
        }
        // a Grok question with notes under it: the first line only, its words not run together (the review's point 4)
        let grok = event("g", #"{"app":"grok","state":"blocked","kind":"question","msg":"Select a colour\nLocal fixture notes\tmore","updated_at":"2026-11-25T10:00:00Z"}"#)
        assert(grok.msg == "Select a colour\nLocal fixture notes more")
        assert(RexAgents.plain("a\tb\r\nc\u{2028}d") == "a b\nc\nd")
        // a blank first line, through the same parser: no line, never the notes under it (fix round 2, item 4)
        let blank = event("k", #"{"app":"grok","state":"blocked","kind":"question","msg":"\r\nFixture note","updated_at":"2026-11-25T10:00:30Z"}"#)
        var b = AgentPopup()
        let blankRows = b.rows(AgentBoard([blank], now: now), held: false)
        assert(b.lines(blankRows).isEmpty, "\(b.lines(blankRows))")
        // a wait already under way when Pulse reads Rex's snapshot, with no time from Rex: its age isn't known, so the
        // row and VoiceOver say no age; not "just now", and not counting from when Pulse looked (fix round 4, item 2)
        func status(_ record: String) -> BreakAgent { RexAgents.agent(fromStatus: json(#"{"records":[\#(record)]}"#), block: "s")! }
        let untimedRecord = #"{"id":"","app":"codex","state":"blocked","kind":"question"}"#
        let seen = Date(), firstSnapshot = status(untimedRecord)
        let snapshotRow = AgentBoard([firstSnapshot], now: seen).rows[0]
        for later in [20.0, 600] {
            assert(snapshotRow.shortState(seen + later) == "Question" && snapshotRow.stateText(seen + later) == "Asks a question",
                   "\(snapshotRow.shortState(seen + later)) / \(snapshotRow.stateText(seen + later))")
        }
        assert(AgentBoard([status(#"{"id":"","app":"grok","state":"error"}"#)], now: seen).rows[0].stateText(seen + 60) == "Failed")
        // read again, still without a time: still unknown, still the first sighting's place in the order
        let reread = status(untimedRecord).keepingWait(of: firstSnapshot)
        assert(!reread.sinceKnown && reread.since == firstSnapshot.since)
        // a known start is kept when a later snapshot of the same wait lacks the time
        let timed = status(#"{"id":"","app":"codex","state":"blocked","kind":"question","updated_at":"2026-11-25T10:00:00Z"}"#)
        let refreshed = status(untimedRecord).keepingWait(of: timed)
        assert(refreshed.sinceKnown && refreshed.since == timed.since)
        assert(AgentBoard([refreshed], now: timed.since!).rows[0].shortState(timed.since! + 180) == "Question · 3 min")
        // a change seen as it happens, with no time from Rex: it began when it was seen
        let observed = event("o", #"{"app":"codex","state":"blocked","kind":"question"}"#)
        assert(observed.sinceKnown && AgentBoard([observed], now: Date()).rows[0].shortState(Date()) == "Question · just now")
        let claude = event("c", #"{"app":"claude-code","state":"blocked","kind":"permission","msg":"approve Bash: npm run build","updated_at":"2026-11-25T10:01:00Z"}"#)
        // Codex's line comes from its own session file on this Mac, never from Rex, here or on another Mac (point 9)
        var codex = event("x", #"{"app":"codex","state":"blocked","kind":"question","msg":"Rex's words for Codex","updated_at":"2026-11-25T10:02:00Z","owner":{"pid":41}}"#)
        codex.host = ""
        var remote = event("r", #"{"app":"codex","state":"blocked","kind":"question","msg":"Rex's words on another Mac","updated_at":"2026-11-25T10:03:00Z","owner":{"pid":77}}"#)
        remote.host = "studio"
        let gravity = event("a", #"{"app":"antigravity","state":"blocked","msg":"Antigravity's words","updated_at":"2026-11-25T10:04:00Z"}"#)
        var p = AgentPopup()
        let board = AgentBoard([grok, claude, codex, remote, gravity], now: now)
        let rows = p.rows(board, held: false)
        assert(rows.map(\.id) == ["g", "c", "x", "r", "a"])
        assert(p.lines(rows) == ["g": "Select a colour", "c": "Bash: npm run build"], "\(p.lines(rows))")
        // only the rows shown are read and worked out: three, then "2 more need you"
        assert(p.codexReads(rows, visible: true, now: now).map(\.id) == ["x"], "the remote Codex row isn't read, nor rows past the third")
        p.found("Which build should run?", for: codex, in: board)
        assert(p.lines(rows) == ["g": "Select a colour", "c": "Bash: npm run build", "x": "Which build should run?"])
        var reversed = p
        assert(reversed.lines(Array(rows.reversed())) == ["x": "Which build should run?"], "lines only for the three rows shown")
        // a Codex approval is never read and has no line, whatever Rex carries (fix round 2, option b)
        var approval = event("y", #"{"app":"codex","state":"blocked","kind":"permission","msg":"Rex's words for an approval","updated_at":"2026-11-25T10:05:00Z","owner":{"pid":43}}"#)
        approval.host = ""
        var v = AgentPopup()
        let approving = v.rows(AgentBoard([approval], now: now), held: false)
        assert(approving.first?.shortState(now) == "Approval · just now" && v.codexReads(approving, visible: true, now: now).isEmpty)
        v.found("A reason read anyway", for: approval, in: AgentBoard([approval], now: now))
        assert(v.lines(approving).isEmpty)

        // reads: three for a wait, 2 s apart at least; none while one is found
        var q = AgentPopup()
        let only = q.rows(AgentBoard([codex], now: now), held: false)
        assert(q.codexReads(only, visible: true, now: now).count == 1 && q.codexReads(only, visible: true, now: now + 1).isEmpty, "2 s apart")
        assert(q.codexReads(only, visible: true, now: now + 2).count == 1 && q.codexReads(only, visible: true, now: now + 4).count == 1)
        assert(q.codexReads(only, visible: true, now: now + 60).isEmpty, "three for a wait")
        assert(q.codexReads(q.rows(AgentBoard([codex], now: now), held: true), visible: true, now: now + 60).isEmpty, "none while held")
        // a wait that starts behind a card: not one read while the card hides the pop-up, then its three once the pop-up
        // shows (fix round 2, item 7)
        var hidden = AgentPopup()
        let behind = hidden.rows(AgentBoard([codex], now: now), held: false)
        assert(hidden.codexReads(behind, visible: false, now: now).isEmpty && hidden.codexReads(behind, visible: false, now: now + 10).isEmpty)
        assert(hidden.codexReads(behind, visible: true, now: now + 20).count == 1, "the card closed: read now")
        assert(hidden.codexReads(behind, visible: true, now: now + 22).count == 1 && hidden.codexReads(behind, visible: true, now: now + 24).count == 1)
        assert(hidden.codexReads(behind, visible: true, now: now + 30).isEmpty, "three in all, none spent behind the card")

        // another process takes the pane with the same kind of wait (the review's point 2): a new wait, with its own
        // time, shown though the old one was closed, read out again, and nothing of the old one's kept
        let first = BreakAgent(id: "b", app: .codex, blocked: true, kind: .question, since: at(1), pid: 41)
        let next = BreakAgent(id: "b", app: .codex, blocked: true, kind: .question, since: at(2), pid: 42)
        assert(next.keepingWait(of: first).since == at(2), "another process: its own time")
        var later = next; later.since = at(3); later.msg = "again"
        assert(later.keepingWait(of: next).since == at(2), "the same process again keeps it")
        let grokThere = BreakAgent(id: "b", app: .grok, blocked: true, kind: .question, since: at(4), pid: 42)
        assert(grokThere.keepingWait(of: next).since == at(4), "another app")
        var r = AgentPopup()
        let before = AgentBoard([first], now: now)
        _ = r.unannounced(r.rows(before, held: false))
        assert(r.codexReads(r.rows(before, held: false), visible: true, now: now).map(\.pid) == [41])
        r.found("Old owner's question?", for: first, in: before)
        r.close([first])
        let after = AgentBoard([next.keepingWait(of: first)], now: now)
        let taken = r.rows(after, held: false)
        assert(taken.map(\.id) == ["b"], "closed for the old wait only")
        assert(r.lines(taken).isEmpty, "the old wait's question isn't the new one's")
        assert(r.unannounced(taken).map(\.id) == ["b"], "read out again")
        assert(r.codexReads(taken, visible: true, now: now).map(\.pid) == [42], "read afresh, for the new process")
        // a read that finishes after the pane changed hands, or after the reading stopped, is dropped
        var s = AgentPopup()
        let reading = s.codexReads(s.rows(before, held: false), visible: true, now: now)
        let changed = s.rows(after, held: false)
        s.found("Old owner's question?", for: reading[0], in: after)
        assert(s.lines(changed).isEmpty, "finished after the owner changed")
        s.found("Too late", for: next, in: AgentBoard())
        assert(s.lines(changed).isEmpty, "finished after the reading stopped")
        // only the short line is kept, never the question as read: a long one is cut
        s.found("Which " + String(repeating: "z", count: 1000), for: next, in: after)
        assert(s.lines(changed)["b"]?.count == AgentPopup.longest)
        let kept = String(reflecting: s)
        assert(!kept.contains(String(repeating: "z", count: 300)), kept)
    }

    /// A wait first seen in a snapshot without Rex's time, whose start is learnt later (fix round 5): nothing is read
    /// about its process until its time can vouch for it, and it stays the same wait, with its start corrected.
    static func timing() {
        let seen = t0
        func s(_ seconds: Double) -> Date { seen.addingTimeInterval(seconds) }
        func record(_ state: String = "blocked", pid: Int = 41, start: Double? = nil) -> [String: Any] {
            var data: [String: Any] = ["app": "codex", "state": state, "kind": "question", "owner": ["pid": pid]]
            if let start { data["updated_at"] = ISO8601DateFormatter().string(from: s(start)) }
            return data
        }
        func read(_ data: [String: Any], at seconds: Double, live: Bool = false) -> BreakAgent {
            RexAgents.agent(fromRecord: data, block: "b", now: s(seconds), live: live)!
        }
        func text(_ agent: BreakAgent, _ seconds: Double) -> String { AgentBoard([agent], now: s(seconds)).rows[0].stateText(s(seconds)) }
        let untimed = read(record(), at: 0)
        let corrected = read(record(start: -120), at: 310).keepingWait(of: untimed)
        assert(!untimed.sinceKnown && corrected.sinceKnown && corrected.since == s(-120) && corrected.wait == untimed.wait)
        assert(read(record(), at: 100).keepingWait(of: untimed) == untimed, "a plain repeat changes nothing")
        assert(read(record(pid: 42, start: 305), at: 310).keepingWait(of: untimed).wait != untimed.wait, "another process: another wait")

        // item 1: an untimed sighting can't vouch for the process: no read, no try spent, until a time can
        let before = AgentContext.Processes(started: { _ in s(-60) }, openFiles: { _ in [] })   // began after the real start
        assert(AgentContext.process(of: untimed, before) == nil && AgentContext.process(of: corrected, before) == nil)
        let earlier = AgentContext.Processes(started: { _ in s(-600) }, openFiles: { _ in [] })
        assert(AgentContext.process(of: untimed, earlier) == nil && AgentContext.process(of: corrected, earlier) == 41)
        var reads = AgentPopup()
        let untimedRows = reads.rows(AgentBoard([untimed], now: s(0)), held: false)
        assert(reads.codexReads(untimedRows, visible: true, now: s(0)).isEmpty && reads.codexReads(untimedRows, visible: true, now: s(10)).isEmpty)
        let knownRows = reads.rows(AgentBoard([corrected], now: s(310)), held: false)
        for later in [310.0, 312, 314] { assert(reads.codexReads(knownRows, visible: true, now: s(later)).count == 1, "all three tries left") }
        let observed = read(record(), at: 0, live: true)
        assert(observed.sinceKnown && AgentContext.process(of: observed, earlier) == 41, "a change seen live vouches for it")
        var idleReads = AgentContext.Reads()
        assert(idleReads.wanted(among: [read(record("idle"), at: 0)]).isEmpty && idleReads.wanted(among: [read(record("idle"), at: 0, live: true)]).count == 1)

        // item 2: the same wait after its start is learnt: closed stays closed, read out once, alerted once
        var p = AgentPopup()
        _ = p.unannounced(p.rows(AgentBoard([untimed], now: s(0)), held: false))
        p.close([untimed])
        let after = p.rows(AgentBoard([corrected], now: s(310)), held: false)
        assert(after.isEmpty && p.unannounced(after).isEmpty)
        assert(text(untimed, 310) == "Asks a question" && text(corrected, 310) == "Asks a question · 7 min")
        var notifier = AgentNotifier()
        let alerts = [(untimed, 0.0), (untimed, 299), (untimed, 300), (untimed, 301), (corrected, 310)].map { agent, at in
            notifier.step([agent], now: s(at), settings: AgentSettings(), hold: nil).alert
        }
        assert(alerts == [false, false, true, false, false], "\(alerts)")
        // an alert not yet due falls due as soon as an earlier start is learnt
        var early = AgentNotifier()
        assert(!early.step([untimed], now: s(100), settings: AgentSettings(), hold: nil).alert)
        let learnt = read(record(start: -400), at: 110).keepingWait(of: untimed)
        assert(early.step([learnt], now: s(110), settings: AgentSettings(), hold: nil).alert)
        // a cleared failure stays cleared
        let failure = read(record("error"), at: 0)
        let confirmed = read(record("error", start: -120), at: 310).keepingWait(of: failure)
        assert(AgentBoard([confirmed], dismissed: [failure.id: failure.wait], now: s(310)).rows.isEmpty)
        // the review's notes: a known time ahead of this Mac's clock keeps its knownness and its wait through an
        // untimed refresh; an idle spell or a finish seen live keeps its age through one
        let ahead = read(record(start: 60), at: 0)
        let aheadAgain = read(record(), at: 20).keepingWait(of: ahead)
        assert(aheadAgain.sinceKnown && aheadAgain.since == s(60) && aheadAgain.wait == ahead.wait)
        let idleSpell = read(record("idle"), at: 0, live: true)
        assert(text(read(record("idle"), at: 600).keepingWait(of: idleSpell), 600) == "Idle · 10 min")
        let finish = read(record("done"), at: 0, live: true)
        assert(text(read(record("done"), at: 600).keepingWait(of: finish), 960) == "Idle · 16 min", "past its 15 minutes, as without the refresh")

        // item 3: the open alert redraws when what its rows show changes, though the agents are the same
        let unknownRows = AgentBoard([untimed], now: s(310)).rows
        let equalDate = read(record(start: 0), at: 310).keepingWait(of: untimed)
        assert(AlertRefresh.from(unknownRows, to: unknownRows) == .none)
        assert(AlertRefresh.from(unknownRows, to: AgentBoard([equalDate], now: s(310)).rows) == .redraw, "an age learnt")
        let another = RexAgents.agent(fromRecord: record(), block: "c", now: s(0))!
        assert(AlertRefresh.from(unknownRows, to: AgentBoard([untimed, another], now: s(310)).rows) == .relist, "another agent")

        // fix round 6, item 1: a Codex question read against one start answers nothing once the start is learnt or
        // corrected (the process it vouched for may not qualify): the line is dropped, a read under way is discarded,
        // and the wait is read again, with three tries afresh. Its identity, and what was done for it, stays.
        let seenLive = read(record(), at: 0, live: true)
        let rexStart = read(record(start: -120), at: 10).keepingWait(of: seenLive)
        assert(rexStart.since == s(-120) && rexStart.wait == seenLive.wait)
        var cache = AgentPopup()
        let liveRows = cache.rows(AgentBoard([seenLive], now: s(0)), held: false)
        assert(cache.codexReads(liveRows, visible: true, now: s(0)).count == 1)
        cache.found("Which colour?", for: seenLive, in: AgentBoard([seenLive], now: s(0)))
        assert(cache.lines(liveRows)["b"] == "Which colour?")
        let rexRows = cache.rows(AgentBoard([rexStart], now: s(10)), held: false)
        assert(cache.lines(rexRows).isEmpty, "the line read against the old start is dropped")
        for later in [10.0, 12, 14] { assert(cache.codexReads(rexRows, visible: true, now: s(later)).count == 1, "read again, three tries") }
        var underWay = AgentPopup()
        _ = underWay.codexReads(underWay.rows(AgentBoard([seenLive], now: s(0)), held: false), visible: true, now: s(0))
        let correctedRows = underWay.rows(AgentBoard([rexStart], now: s(10)), held: false)
        underWay.found("Which colour?", for: seenLive, in: AgentBoard([rexStart], now: s(10)))
        assert(underWay.lines(correctedRows).isEmpty, "a read finishing after the correction is discarded")
        underWay.found("Which size?", for: rexStart, in: AgentBoard([rexStart], now: s(10)))
        assert(underWay.lines(correctedRows)["b"] == "Which size?", "a read against the new start counts")

        // item 2: a message arriving live for a wait Pulse already has, without Rex's time, is no change into the
        // wait: the age stays unknown and the alert's five minutes count from the first sighting
        var withMessage = record()
        withMessage["msg"] = "Status refreshed"
        let messageUpdate = read(withMessage, at: 290, live: true).keepingWait(of: untimed)
        assert(!messageUpdate.sinceKnown && messageUpdate.since == s(0) && messageUpdate.wait == untimed.wait)
        assert(text(messageUpdate, 300) == "Asks a question")
        var firstSighting = AgentNotifier()
        _ = firstSighting.step([untimed], now: s(0), settings: AgentSettings(), hold: nil)
        assert(firstSighting.step([messageUpdate], now: s(300), settings: AgentSettings(), hold: nil).alert, "due 5 min after the first sighting")
        assert(read(withMessage, at: 290, live: true).keepingWait(of: seenLive).since == s(0), "a known start stays too")
        assert(seenLive.sinceKnown && text(seenLive, 20) == "Asks a question · just now", "a change into the wait seen live is its start")

        // item 3: the same agents in another order (an age learnt moves a row up) redraw the open alert, never relist it
        func on(_ block: String, start: Double?) -> BreakAgent {
            var fields: [String: Any] = ["state": "blocked", "kind": "question", "app": "codex"]
            if let start { fields["updated_at"] = ISO8601DateFormatter().string(from: s(start)) }
            return RexAgents.agent(fromRecord: fields, block: block, now: s(0))!
        }
        let a = on("A", start: nil), b = on("B", start: -180), aLearnt = on("A", start: -360).keepingWait(of: a)
        let beforeOrder = AgentBoard([a, b], now: s(0)).rows, afterOrder = AgentBoard([aLearnt, b], now: s(0)).rows
        assert(beforeOrder.map(\.id) == ["B", "A"] && afterOrder.map(\.id) == ["A", "B"])
        assert(AlertRefresh.from(beforeOrder, to: afterOrder) == .redraw)
    }

    /// The call rule's microphone, heard as it changes: each audio process's input flag (what the rule reads), with
    /// CoreAudio's notifications sent by hand.
    static func microphone() {
        MainActor.assumeIsolated {
            final class Fake {
                var processes: [AudioObjectID] = [10, 20]   // 10 plays music, 20 is a call app
                var listeners: [AudioObjectID: [AudioObjectPropertySelector: () -> Void]] = [:]
                var refused: Set<AudioObjectID> = []
                var stopped: [AudioObjectID] = []
                var inputs: [AudioObjectID: String] = [:]
            }
            func audio(_ fake: Fake) -> MicrophoneWatch.Audio {
                MicrophoneWatch.Audio(
                    processes: { fake.processes },
                    recordingApp: { fake.inputs[$0].map { MicrophoneWatch.Audio.isCallClient(path: $0) } ?? false },
                    listen: { object, selector, call in
                        guard !fake.refused.contains(object) else { return nil }
                        fake.listeners[object, default: [:]][selector] = call
                        return { _, _ in }
                    },
                    stop: { object, selector, _ in fake.listeners[object]?[selector] = nil; fake.stopped.append(object) })
            }
            let fake = Fake()
            var heard = 0
            let watch = MicrophoneWatch(audio(fake), changed: { heard += 1 })
            func notify(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector) { fake.listeners[object]?[selector]?() }
            assert(watch.hearsList && watch.heard == [10, 20])
            // the call app starts its microphone while the music keeps playing on the same device, and stops it: the
            // input flag the call rule reads changes both times, and both are heard (fix round 2, item 5). Before, only
            // whether a device ran anywhere was listened to, which output already held true: neither was heard.
            notify(20, kAudioProcessPropertyIsRunningInput)
            assert(heard == 1)
            notify(20, kAudioProcessPropertyIsRunningInput)
            assert(heard == 2)
            assert(fake.listeners.values.allSatisfy { $0.keys.allSatisfy { [kAudioProcessPropertyIsRunningInput, kAudioHardwarePropertyProcessObjectList].contains($0) } },
                   "nothing listens to devices running: output is never what's heard")
            // an app opens audio and another quits: the new one is heard, the gone one let go; a listener that couldn't
            // be added is tried again at the next change, and isn't counted as heard meanwhile
            fake.refused = [40]
            fake.processes = [20, 30, 40]
            notify(MicrophoneWatch.system, kAudioHardwarePropertyProcessObjectList)
            assert(watch.heard == [20, 30] && fake.stopped == [10] && heard == 3)
            notify(30, kAudioProcessPropertyIsRunningInput)
            assert(heard == 4)
            fake.refused = []
            notify(MicrophoneWatch.system, kAudioHardwarePropertyProcessObjectList)
            assert(watch.heard == [20, 30, 40] && heard == 5)
            // the process list refused at first: the processes there are still heard, and the list is tried again when
            // one of them changes, catching up on a process that came meanwhile (the review's note on round 2)
            let late = Fake()
            late.refused = [MicrophoneWatch.system]
            var lateHeard = 0
            let lateWatch = MicrophoneWatch(audio(late), changed: { lateHeard += 1 })
            assert(!lateWatch.hearsList && lateWatch.heard == [10, 20])
            late.listeners[20]?[kAudioProcessPropertyIsRunningInput]?()
            assert(!lateWatch.hearsList && lateHeard == 1, "still refused")
            late.refused = []
            late.processes = [10, 20, 50]
            late.listeners[20]?[kAudioProcessPropertyIsRunningInput]?()
            assert(lateWatch.hearsList && lateWatch.heard == [10, 20, 50] && lateHeard == 2)

            let speech = "/System/Library/PrivateFrameworks/CoreSpeech.framework/corespeechd"
            let app = "/Applications/Dictation.app/Contents/MacOS/Dictation"
            let browser = "/Applications/Browser.app/Contents/Frameworks/AudioHelper"
            let input = Fake()
            input.inputs = [10: speech]
            var now: TimeInterval = 0
            let calls = MicrophoneWatch(audio(input), uptime: { now })
            now = 60
            assert(!calls.callActive(), "a system service can keep input running throughout playback")
            func change(_ id: AudioObjectID, _ path: String?) {
                input.inputs[id] = path
                input.listeners[id]?[kAudioProcessPropertyIsRunningInput]?()
            }
            change(20, app)
            now = 69.5
            assert(!calls.callActive(), "short dictation during playback")
            change(20, nil)
            now = 70
            change(20, app)
            now = 76
            change(10, browser)
            now = 79
            change(20, nil)
            now = 85.9
            assert(!calls.callActive(), "overlapping or repeated bursts cannot pool their time")
            now = 86
            assert(calls.callActive(), "the browser helper has now recorded continuously for ten seconds")
            change(10, browser)
            assert(calls.callActive(), "a repeated input notification keeps an ongoing call qualified")
            change(10, nil)
            assert(!calls.callActive(), "release on stop")
            assert(MicrophoneWatch.Audio.isCallClient(path: "/System/Applications/FaceTime.app/Contents/MacOS/FaceTime"))
            assert(MicrophoneWatch.Audio.isCallClient(path: "/usr/libexec/avconferenced"))
            assert(MicrophoneWatch.Audio.isCallClient(path: "/System/Library/Frameworks/WebKit.framework/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU"))
            assert(!MicrophoneWatch.Audio.isCallClient(path: "/System/Library/CoreServices/Siri.app/Contents/MacOS/Siri"))
            assert(MicrophoneWatch.Audio.isCallClient(path: "/Applications/Example.app/Wrapper/Example.app/Example"))

            var settings = BreakSettings()
            settings.enabled = true
            settings.longEnabled = false
            for lateCall in [true, false] {
                let start = Date(timeIntervalSinceReferenceDate: now)
                var schedule = BreakSchedule(settings: settings, now: start.addingTimeInterval(-settings.microEvery))
                assert(schedule.tick(now: start, idle: 0, voiceActive: calls.callActive()) == .countdown(.micro))
                now += 25
                if lateCall { change(20, browser) }
                assert(schedule.tick(now: start.addingTimeInterval(25), idle: 0, voiceActive: calls.callActive()) == nil)
                now += 5
                let event = schedule.tick(now: start.addingTimeInterval(30), idle: 0, voiceActive: calls.appRecording())
                assert(event == (lateCall ? .end(.micro, nil, due: start) : .start(.micro)))
                change(20, nil)
            }
            let missed = Fake()
            missed.refused = [20]
            missed.inputs = [20: browser]
            let polling = MicrophoneWatch(audio(missed), uptime: { now })
            now += 60
            assert(!polling.callActive(), "two isolated reads cannot establish a call after a listener failure")
            now += 5
            assert(!polling.callActive())
            now += 5
            assert(polling.callActive(), "regular checks still detect sustained input without the listener")
        }
    }

    static func codexAsks() {
        let fm = FileManager.default, home = fm.temporaryDirectory.appending(path: "pulse-asks-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: home) }
        let secret = "sk-fake-0000TESTONLY"
        let meta = #"{"type":"session_meta","payload":{"id":"t1","source":"cli"}}"#
        let reason = "Do you approve running the command outside the read-only sandbox to write probe.env?"
        // approvals, which are never read: in code mode a script with its reason and a command that holds a secret
        let exec = #"{"type":"response_item","payload":{"type":"custom_tool_call","status":"completed","call_id":"c1","name":"exec","input":"text(await tools.exec_command({cmd:\"printf 'API_TOKEN=\#(secret)' > probe.env\",sandbox_permissions:\"require_escalated\",justification:\"\#(reason)\"}))\n"}}"#
        let output = #"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c1","output":"Exit code 0"}}"#
        let question = #"{"type":"response_item","payload":{"type":"function_call","name":"request_user_input","call_id":"c2","arguments":"{\"questions\":[{\"header\":\"Database\",\"id\":\"db\",\"question\":\"Which database should the new table go in?\",\"options\":[{\"label\":\"Main\",\"description\":\"The main one.\"}]}]}"}}"#
        let plainCall = #"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"c3","arguments":"{\"cmd\":\"curl -H 'Authorization: Bearer \#(secret)' https://example.invalid\",\"sandbox_permissions\":\"require_escalated\",\"justification\":\"Needs the network to reach the API\"}"}}"#
        let bare = #"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"c4","name":"exec","input":"text(await tools.exec_command({cmd:\"echo \#(secret)\"}))"}}"#
        let noise = [#"{"type":"event_msg","payload":{"type":"item_completed"}}"#, #"{"type":"response_item","payload":{"type":"message","status":"completed"}}"#,
                     #"{"type":"token_usage_record","payload":{}}"#]
        func turn(_ edge: String) -> String { #"{"type":"event_msg","payload":{"type":"\#(edge)","turn_id":"u1"}}"# }
        let started = turn("task_started"), complete = turn("task_complete"), aborted = turn("turn_aborted")
        func file(_ lines: [String]) -> String {
            let url = home.appending(path: ".codex/sessions/2026/11/25/rollout-\(UUID().uuidString).jsonl")
            try! fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try! Data((lines.joined(separator: "\n") + "\n").utf8).write(to: url)
            return url.path
        }
        var open: [String] = []
        let running = AgentContext.Processes(started: { _ in at(0) }, openFiles: { _ in open })
        func waiting(_ kind: BreakAgent.Kind?) -> BreakAgent { BreakAgent(id: "b", app: .codex, blocked: true, kind: kind, since: at(10), pid: 4242) }
        func asks(_ agent: BreakAgent = waiting(.question), _ processes: AgentContext.Processes? = nil) -> String? {
            AgentContext.codexAsks(agent, processes: processes ?? running)
        }
        func pending(_ lines: [String], _ kind: BreakAgent.Kind? = .question) -> String? {
            AgentContext.codexPending(Data(lines.joined(separator: "\n").utf8), kind: kind)
        }
        let asked = "Which database should the new table go in?", schema = "Which schema should the new table go in?"
        let question2 = question.replacingOccurrences(of: #""call_id":"c2""#, with: #""call_id":"c5""#)
            .replacingOccurrences(of: "Which database", with: "Which schema")
        let answer = #"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c2","output":"Main"}}"#
        let note = #"{"type":"response_item","payload":{"type":"function_call","name":"record_note","call_id":"n","arguments":"{\"justification\":\"Fixture note\"}"}}"#
        let noted = #"{"type":"response_item","payload":{"type":"function_call_output","call_id":"n","output":"OK"}}"#

        // a question wait: its first question, whatever else the turn does
        open = [file([meta, started] + noise + [exec, output, question] + noise)]
        assert(asks() == asked)
        // an approval is never read, whatever is pending: its row has no line (fix round 2, option b); nor a sign-in,
        // a wait of no kind, or a question read for a wait of another kind
        for lines in [[meta, started, exec], [meta, started, plainCall], [meta, started, question], [meta, started, note]] {
            open = [file(lines)]
            assert(asks(waiting(.permission)) == nil, "\(lines)")
        }
        open = [file([meta, started, question])]
        assert(asks(waiting(.auth)) == nil && asks(waiting(nil)) == nil)
        assert(pending([meta, started, question], .permission) == nil && pending([meta, started, question], nil) == nil)
        // nothing once the question has its answer, nor once the turn has ended or was stopped
        assert(pending([meta, started, question, answer]) == nil)
        assert(pending([meta, started, question, complete]) == nil && pending([meta, started, question, aborted]) == nil)
        // an older turn's question left without an answer is never taken for this turn's
        assert(pending([meta, started, question, aborted, started]) == nil, "the new question not on disk yet: not the old one")
        assert(pending([meta, started, question, aborted, started, question2]) == schema)
        // in this turn, other work beside a question doesn't hide it (the review's parallel case)
        assert(pending([meta, started, question, note, noted]) == asked && pending([meta, started, question, exec]) == asked)
        // two open questions: which one the wait is for can't be told
        assert(pending([meta, started, question, question2]) == nil)
        // only from a verified, readable turn (fix round 3, item 2): its start must be read, and found as a start, not
        // the end of an earlier turn; a tail or a file with no turn start gives nothing
        assert(pending([question, note, noted]) == nil && pending([meta, question]) == nil, "no turn start")
        assert(pending([started, question, note, noted]) == asked)
        assert(pending([meta, started, complete, question]) == nil, "a question after a completed turn, no fresh start")
        assert(pending([meta, started, aborted, question]) == nil, "after a stopped turn")
        // every record of the turn readable: one still being written (or broken) means nothing, wherever it is in the
        // turn; one before the turn's start doesn't matter
        let halfWritten = String(question2.dropLast(12))
        assert(pending([meta, started, question, halfWritten]) == nil && pending([meta, started, "not json", question]) == nil)
        assert(pending(["not json", started, question]) == asked)
        // a question or an answer without a usable call id can't be paired: which question is open can't be told, so
        // nothing (fix round 4, item 1); records that never carry an id (messages, reasoning) are no matter
        let noID = question2.replacingOccurrences(of: #""call_id":"c5","#, with: "")
        let emptyID = question2.replacingOccurrences(of: #""call_id":"c5""#, with: #""call_id":"""#)
        let idlessAnswer = #"{"type":"response_item","payload":{"type":"function_call_output","output":"Main"}}"#
        let reasoning = #"{"type":"response_item","payload":{"type":"reasoning","summary":[]}}"#
        assert(noID != question2 && emptyID != question2)
        assert(pending([meta, started, question, noID]) == nil && pending([meta, started, noID]) == nil && pending([meta, started, question, emptyID]) == nil)
        assert(pending([meta, started, question, idlessAnswer]) == nil)
        assert(pending([meta, started, reasoning, question, reasoning] + noise) == asked)
        // the same through the file reader and the pop-up: nothing taken, nothing kept, and the wait reads again
        open = [file([meta, started, question, noID])]
        let unpaired = waiting(.question), unpairedBoard = AgentBoard([unpaired], now: at(11))
        var unpairedPopup = AgentPopup()
        let unpairedRows = unpairedPopup.rows(unpairedBoard, held: false)
        _ = unpairedPopup.codexReads(unpairedRows, visible: true, now: at(11))
        unpairedPopup.found(asks(unpaired), for: unpaired, in: unpairedBoard)
        assert(unpairedPopup.lines(unpairedRows).isEmpty && unpairedPopup.codexReads(unpairedRows, visible: true, now: at(11) + 2).count == 1)
        // a helper's nested turn start isn't this turn's
        let nested = #"{"type":"event_msg","payload":{"type":"task_started","turn_id":"n1","root_turn_id":"r1"}}"#
        let rootStart = #"{"type":"event_msg","payload":{"type":"task_started","turn_id":"r1","root_turn_id":"r1"}}"#
        assert(pending([meta, nested, question]) == nil && pending([meta, rootStart, question]) == asked)
        // the review's case through the pop-up: a second question still being written. Nothing is taken, nothing kept,
        // and the wait reads again; once both questions are written, there are two: still nothing
        let path = file([meta, started, question, halfWritten])
        open = [path]
        let agent = waiting(.question), board = AgentBoard([agent], now: at(11))
        var popup = AgentPopup()
        let rows = popup.rows(board, held: false)
        assert(popup.codexReads(rows, visible: true, now: at(11)).count == 1 && asks(agent) == nil)
        popup.found(asks(agent), for: agent, in: board)
        assert(popup.lines(rows).isEmpty && popup.codexReads(rows, visible: true, now: at(11) + 2).count == 1, "nothing kept, read again")
        try! Data(([meta, started, question, question2].joined(separator: "\n") + "\n").utf8).write(to: URL(fileURLWithPath: path))
        popup.found(asks(agent), for: agent, in: board)
        assert(asks(agent) == nil && popup.lines(rows).isEmpty)
        // through the file reader itself: two questions with a long message between them, so the turn's start is past
        // the first 512 KB; one question in a turn that began there; and a turn whose start is past even the longer read
        let filler = #"{"type":"response_item","payload":{"type":"message","content":"\#(String(repeating: "a", count: 600_000))"}}"#
        open = [file([meta, started, question, filler, question2])]
        assert(asks() == nil, "two questions in the turn, the first one before the short read")
        open = [file([meta, started, filler, question2])]
        assert(asks() == schema, "the longer read reaches the turn's start")
        let huge = #"{"type":"response_item","payload":{"type":"message","content":"\#(String(repeating: "b", count: 4_300_000))"}}"#
        open = [file([meta, started, question, huge, question2])]
        assert(asks() == nil, "the turn's start is past both reads")
        let cut = AgentContext.tailOf(URL(fileURLWithPath: open[0]), 512 << 10)!
        assert(!cut.whole && AgentContext.codexPending(cut.data, kind: .question) == nil)
        assert(AgentContext.tailOf(URL(fileURLWithPath: file([meta, started, question])), 512 << 10)!.whole)
        // nothing from a command or an approval's reason ever comes out, whatever is pending and whatever the wait
        for lines in [[meta, started, exec], [meta, started, plainCall], [meta, started, bare], [meta, started, exec, question],
                      [meta, started, plainCall, question], [meta, started, exec, output]] {
            open = [file(lines)]
            for kind in [BreakAgent.Kind.permission, .question] {
                let said = asks(waiting(kind)) ?? ""
                assert(!said.contains(secret) && !said.contains("printf") && !said.contains("curl") && !said.contains("echo")
                       && !said.contains(reason) && !said.contains("Needs the network"), "\(lines)")
            }
        }
        // tied to the pane as the context is, or nothing: another Mac, a process started after the wait, none at all,
        // two conversations open, a helper's thread only; and only for a waiting Codex agent
        open = [file([meta, started, question])]
        assert(asks() == asked)
        assert(asks(BreakAgent(id: "b", app: .codex, blocked: true, kind: .question, host: "studio", since: at(10), pid: 4242)) == nil)
        assert(asks(waiting(.question), .init(started: { _ in at(10.5) }, openFiles: { _ in open })) == nil)
        assert(asks(BreakAgent(id: "b", app: .codex, blocked: true, kind: .question, since: at(10))) == nil, "no process")
        assert(asks(BreakAgent(id: "b", app: .codex, blocked: false, since: at(10), pid: 4242)) == nil, "not waiting")
        assert(asks(BreakAgent(id: "b", app: .claude, blocked: true, kind: .question, since: at(10), pid: 4242)) == nil)
        open = [file([meta, started, question]), file([meta, started, question2])]
        assert(asks() == nil, "two conversations open")
        open = [file([#"{"type":"session_meta","payload":{"id":"t2","parent_thread_id":"t1","source":{"subagent":{}}}}"#, started, question])]
        assert(asks() == nil, "a helper's thread only")
        // which file is the conversation's own (the review's point 6): a root with no parent, written out as null or
        // left out, the same; anything that doesn't say enough is unknown, and then no file is taken
        let nullParent = #"{"type":"session_meta","payload":{"id":"t3","source":"cli","parent_thread_id":null}}"#
        open = [file([nullParent, started, question])]
        assert(asks() == asked, "a null parent is no parent")
        open = [file([meta, started, question]), file([nullParent, started, question])]
        assert(asks() == nil, "two roots, one written with a null parent: two conversations")
        open = [file([#"{"type":"session_meta","payload":{}}"#, started, question])]
        assert(asks() == nil, "a description that says nothing isn't the conversation's own")
        open = [file([meta, started, question]), file([#"{"type":"session_meta","payload":{"id":"t4"}}"#, started, question])]
        assert(asks() == nil, "an incomplete one beside a known root")
        func own(_ payload: String) -> Bool? { AgentContext.codexIsOwnThread(Data(#"{"type":"session_meta","payload":\#(payload)}"#.utf8)) }
        assert(own(#"{"id":"t","source":"cli","parent_thread_id":null}"#) == true && own(#"{"id":"t","source":"cli"}"#) == true)
        assert(own(#"{"id":"t","source":"vscode"}"#) == true && own(#"{"id":"t","source":"exec"}"#) == true)
        assert(own(#"{"id":"t","source":{"subagent":{"thread_spawn":{}}},"parent_thread_id":"p"}"#) == false)
        assert(own(#"{"id":"t","source":"cli","parent_thread_id":"p"}"#) == false)
        assert(own("{}") == nil && own(#"{"id":"t"}"#) == nil && own(#"{"source":"cli"}"#) == nil)
        assert(own(#"{"id":"t","source":"mcp"}"#) == nil && own(#"{"id":"t","source":{"other":{}}}"#) == nil)
        assert(own(#"{"id":"t","source":"cli","parent_thread_id":""}"#) == nil)
        assert(AgentContext.codexPending(Data(), kind: .question) == nil && AgentContext.codexPending(Data("not json\n".utf8), kind: .question) == nil)
    }

    static func parsing() {
        let stamp = "2026-10-26T01:35:14.24817-04:00", began = RexAgents.date(stamp)!
        func record(_ state: String, _ more: [String: Any] = [:]) -> [String: Any] {
            ["app": "claude-code", "state": state, "updated_at": stamp].merging(more) { _, new in new }
        }
        // error: kept as failed, with its line and when it failed; it needs you without being blocked
        let error = RexAgents.agent(fromRecord: record("error", ["msg": "Stopped: rate limit"]), block: "b", now: began + 600)
        assert(error == BreakAgent(id: "b", app: .claude, blocked: false, msg: "Stopped: rate limit", failed: true, since: began))
        assert(error?.needsYou == true && error?.rank == 0 && error?.idle == false)
        // kind: what a blocked agent waits for; one Rex adds later counts as none, and it means nothing off a blocked agent
        for (kind, expected) in [("permission", BreakAgent.Kind.permission), ("question", .question), ("auth", .auth)] {
            let blocked = RexAgents.agent(fromRecord: record("blocked", ["kind": kind]), block: "b")
            assert(blocked?.kind == expected && blocked?.blocked == true && blocked?.since == began)
        }
        assert(RexAgents.agent(fromRecord: record("blocked", ["kind": "someday"]), block: "b")?.kind == nil)
        assert(RexAgents.agent(fromRecord: record("blocked"), block: "b")?.kind == nil)
        assert(RexAgents.agent(fromRecord: record("working", ["kind": "permission"]), block: "b")?.kind == nil)
        assert(RexAgents.agent(fromRecord: record("error", ["kind": "permission"]), block: "b")?.kind == nil)
        // an event without a time has just happened
        assert(RexAgents.agent(fromRecord: ["app": "codex", "state": "blocked"], block: "b", now: at(3))?.since == at(3))
        assert(RexAgents.agent(fromRecord: ["app": "codex", "state": "error"], block: "b", now: at(3))?.since == at(3))
        // a finished agent keeps its line and its time; a state Rex adds later is still nothing
        let done = RexAgents.agent(fromRecord: record("done", ["msg": "All checks pass"]), block: "b", now: began + 60)
        assert(done?.done == true && done?.msg == "All checks pass" && done?.since == began)
        assert(RexAgents.agent(fromRecord: record("someday"), block: "b") == nil)
        // a status line is shown as plain text: direction overrides and other invisible formatting are dropped
        assert(RexAgents.plain("Run \u{202E}txt.exe\u{202C} now\u{200B}?\u{7}") == "Run txt.exe now?")
        assert(RexAgents.plain("Reading 14 files — 60%") == "Reading 14 files — 60%")
        assert(RexAgents.agent(fromRecord: record("blocked", ["msg": "Approve\u{202E}?"]), block: "b")?.msg == "Approve?")

        // stand-ins: an app and a state, then what a blocked one waits for and how long ago, in either order
        let fake = RexAgents.simulated("claude-code blocked permission 12, codex blocked 4 question, grok error 9, codex done 20, claude-code", now: at(30))
        assert(fake.map(\.kind) == [.permission, .question, nil, nil, nil])
        assert(fake.map(\.since) == [at(18), at(26), at(21), at(10), nil])
        assert(fake[2].failed && fake[3].done && !fake[4].needsYou && fake.map(\.label) == ["claude-code 1", "codex 2", "grok 3", "codex 4", "claude-code 5"])
    }

    static func events() {
        func sessionEvent(_ type: String, _ payload: String) -> Data {
            json(#"{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"\#(type)","payload":\#(payload)}}}"#)
        }
        func status(_ record: String) -> Data {
            sessionEvent("block_event", #"{"block_id":"b9","creator_name":"com.superlogical.terminal","name":"program_status_changed","payload":{"id":"","record":\#(record),"reason":"report"}}"#)
        }
        let errored = RexAgents.update(fromEvent: status(#"{"state":"error","app":"grok-build","msg":"Stopped"}"#))
        assert(errored?.0 == "b9" && errored?.1?.failed == true && errored?.1?.app == .grok && errored?.1?.msg == "Stopped")
        let asks = RexAgents.update(fromEvent: status(#"{"state":"blocked","kind":"question","app":"codex","msg":"Which URL?"}"#))
        assert(asks?.1?.kind == .question && asks?.1?.blocked == true)
        // the event names its session, so a pane opened after the snapshot can still be shown
        assert(asks?.1?.session == "session:s1" && errored?.1?.session == "session:s1")
        // a closed pane takes its agent with it: a failed or finished record otherwise outlives its program
        let closed = RexAgents.update(fromEvent: sessionEvent("block_closed", #"{"block_id":"b9"}"#))
        assert(closed?.0 == "b9" && closed?.1 == nil)
        assert(RexAgents.update(fromEvent: sessionEvent("block_created", #"{"block_id":"b9"}"#)) == nil)
        assert(RexAgents.update(fromEvent: sessionEvent("window_closed", #"{"window_id":"w1"}"#)) == nil)
        // lines as `rex events --all --json` printed them on 2026-11-12, from a pane whose program asked, failed and exited
        let block = "block:01a1d08f-f035-76ae-814a-7f77abff4755"
        let realAsk = RexAgents.update(fromEvent: json(#"{"type":"session_event","payload":{"session_id":"session:01a1d08f-f035-71cc-865a-c065e08b8e11","event":{"type":"block_event","payload":{"block_id":"block:01a1d08f-f035-76ae-814a-7f77abff4755","creator_name":"com.superlogical.terminal","name":"program_status_changed","payload":{"id":"","record":{"state":"blocked","kind":"question","app":"claude-code","effective_app":"claude-code","msg":"Which URL?","updated_at":"2026-11-12T11:20:59.735235-05:00","owner":{"pid":34906,"name":"bash"}},"reason":"report"}}}}}"#))
        assert(realAsk?.0 == block && realAsk?.1?.kind == .question && realAsk?.1?.since == RexAgents.date("2026-11-12T11:20:59.735235-05:00"))
        let realError = RexAgents.update(fromEvent: json(#"{"type":"session_event","payload":{"session_id":"session:01a1d08f-f035-71cc-865a-c065e08b8e11","event":{"type":"block_event","payload":{"block_id":"block:01a1d08f-f035-76ae-814a-7f77abff4755","creator_name":"com.superlogical.terminal","name":"program_status_changed","payload":{"id":"","record":{"state":"error","app":"claude-code","effective_app":"claude-code","msg":"Stopped: rate limit","updated_at":"2026-11-12T11:21:01.753752-05:00","owner":{"pid":34906,"name":"bash"}},"reason":"report"}}}}}"#))
        assert(realError?.1?.failed == true && realError?.1?.msg == "Stopped: rate limit" && realError?.1?.session == "session:01a1d08f-f035-71cc-865a-c065e08b8e11")
        // Rex kept that failure after the program exited, and said nothing more until the pane closed
        let realClose = RexAgents.update(fromEvent: json(#"{"type":"session_event","payload":{"session_id":"session:01a1d08f-f035-71cc-865a-c065e08b8e11","event":{"type":"block_closed","payload":{"block_id":"block:01a1d08f-f035-76ae-814a-7f77abff4755"}}}}"#))
        assert(realClose?.0 == block && realClose?.1 == nil)
        // Rex emits session_view_changed when a pane moves, swaps or is renamed
        let viewChanged = RexAgents.viewChangedSession(fromEvent: json(#"{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}"#))
        assert(viewChanged == "session:s1")
        assert(RexAgents.viewChangedSession(fromEvent: sessionEvent("block_closed", #"{"block_id":"b9"}"#)) == nil)
        assert(RexAgents.viewChangedSession(fromEvent: json(#"{"type":"hosts_changed"}"#)) == nil)
        assert(RexAgents.viewChangedSession(fromEvent: json(#"{"type":"session_event","payload":{"session_id":"-invalid","event":{"type":"session_view_changed"}}}"#)) == nil)
        assert(RexAgents.update(fromEvent: sessionEvent("block_closed", #"{"block_id":"-invalid"}"#)) == nil)

        // a wait that is reported again (a new line, a snapshot read again) keeps the time it began
        let first = waiting("b", since: 0, kind: .permission)
        var again = waiting("b", since: 7, kind: .permission); again.msg = "Still waiting"
        assert(again.keepingWait(of: first).since == at(0) && again.keepingWait(of: first).msg == "Still waiting")
        assert(again.keepingWait(of: nil).since == at(7))
        assert(waiting("b", since: 7, kind: .question).keepingWait(of: first).since == at(7), "another kind of wait is a new wait")
        assert(failed("b", since: 7).keepingWait(of: first).since == at(7), "failing after a wait is new")
        assert(failed("b", since: 7).keepingWait(of: failed("b", since: 2)).since == at(2))
        assert(working("b").keepingWait(of: first).since == nil)
        assert(waiting("b", since: 7).keepingWait(of: working("b")).since == at(7), "it ran in between: a new wait")

        // showing a pane: it is always this Mac's Rex app that is asked. The two lists have the shape `rex client ls
        // --json` gave on two Macs on 2026-11-12, with made-up names: each server lists its own Mac's app on the local
        // socket and the other Mac's as a network client.
        let here = json(#"{"clients":[{"client_id":"client:studio-app","info":{"kind":"app","label":"Studio Mac"},"principal":{"kind":"tailscale","transport":"tailscale"}},{"client_id":"client:desk-app","info":{"kind":"app","label":"Desk Mac"},"principal":{"kind":"peer","transport":"unix"}},{"client_id":"client:socket","principal":{"kind":"peer","transport":"unix"}},{"client_id":"client:cli","info":{"kind":"cli"},"principal":{"transport":"unix"}}]}"#)
        let mine = RexAgents.localApp(fromList: here)
        assert(mine?.id == "client:desk-app" && mine?.label == "Desk Mac", "on this Mac's server: the app on the local socket")
        let there = json(#"{"clients":[{"client_id":"client:studio-own","info":{"kind":"app","label":"Studio Mac"},"principal":{"kind":"peer","transport":"unix"}},{"client_id":"client:desk-visiting","info":{"kind":"app","label":"Desk Mac"},"principal":{"kind":"tailscale","transport":"tailscale"}},{"client_id":"client:cli","info":{"kind":"cli"},"principal":{"transport":"unix"}}]}"#)
        assert(RexAgents.remoteApp(fromList: there, label: "Desk Mac") == "client:desk-visiting",
               "on the other Mac's server: this Mac's app, a network client there, not that Mac's own app on its socket")
        // the other Mac's own app is never asked, even when the labels can't settle it
        assert(RexAgents.remoteApp(fromList: there, label: "Studio Mac") == "client:desk-visiting")
        assert(RexAgents.remoteApp(fromList: there, label: "Unknown") == "client:desk-visiting" && RexAgents.remoteApp(fromList: there, label: "") == "client:desk-visiting")
        let onlyTheirs = json(#"{"clients":[{"client_id":"client:studio-own","info":{"kind":"app","label":"Studio Mac"},"principal":{"transport":"unix"}}]}"#)
        assert(RexAgents.remoteApp(fromList: onlyTheirs, label: "Studio Mac") == nil, "this Mac's app isn't connected there: nobody is asked")
        let three = json(#"{"clients":[{"client_id":"client:own","info":{"kind":"app","label":"Studio Mac"},"principal":{"transport":"unix"}},{"client_id":"client:a","info":{"kind":"app","label":"Travel Mac"},"principal":{"transport":"tailscale"}},{"client_id":"client:b","info":{"kind":"app","label":"Desk Mac"},"principal":{"transport":"tailscale"}}]}"#)
        assert(RexAgents.remoteApp(fromList: three, label: "Desk Mac") == "client:b", "among several network apps: the one with this Mac's label")
        assert(RexAgents.remoteApp(fromList: three, label: "Unknown") == nil, "several network apps and no way to tell: none is asked")
        assert(RexAgents.localApp(fromList: there)?.id == "client:studio-own" && RexAgents.localApp(fromList: three)?.label == "Studio Mac")
        let noApp = json(#"{"clients":[{"client_id":"client:cli","info":{"kind":"cli"},"principal":{"transport":"unix"}},{"client_id":"-invalid","info":{"kind":"app"},"principal":{"transport":"unix"}}]}"#)
        assert(RexAgents.localApp(fromList: noApp) == nil && RexAgents.remoteApp(fromList: noApp, label: "Desk Mac") == nil)
        assert(RexAgents.localApp(fromList: json("not json")) == nil && RexAgents.remoteApp(fromList: json("not json"), label: "x") == nil)
        // a stream that keeps ending is started again more and more slowly, up to once a minute
        assert(RexAgents.nextRetry(after: 2, lived: 0) == 4 && RexAgents.nextRetry(after: 32, lived: 5) == 60 && RexAgents.nextRetry(after: 60, lived: 59) == 60)
        assert(RexAgents.nextRetry(after: 60, lived: 61) == 2, "one that ran for a minute starts over quickly")
        var placed = waiting("block:1", since: 0); placed.session = "session:s1"; placed.window = "window:w1"
        assert(RexAgents.selectArguments(placed) == ["do", "session.select", "session_id=session:s1", "window_id=window:w1"])
        placed.window = ""
        assert(RexAgents.selectArguments(placed) == ["do", "session.select", "session_id=session:s1"])
    }

    static func board() {
        let idle = BreakAgent(id: "idle", app: .codex, blocked: false, idle: true)
        let stale = finished("stale", since: 0)   // finished 20 minutes ago, never looked at
        let agents = [working("w2", .claude), finished("d1", since: 9), failed("f1", since: 11), waiting("b2", .codex, since: 16, kind: .question),
                      idle, working("w1"), waiting("b1", since: 8, kind: .permission), finished("d2", .antigravity, since: 17), stale]
        let board = AgentBoard(agents, now: at(20))
        // the order: waiting for you (the longest wait on top), failed, just finished (the latest first), working,
        // then the idle ones
        assert(board.rows.map(\.id) == ["b1", "b2", "f1", "d2", "d1", "w1", "w2", "stale", "idle"], "\(board.rows.map(\.id))")
        assert(board.rows.map(\.state) == [.waiting, .waiting, .failed, .finished, .finished, .working, .working, .idle, .idle])
        assert(board.active.map(\.id) == ["b1", "b2", "f1", "d2", "d1", "w1", "w2"])
        // the count: waiting plus failed; finished, working and idle agents aren't in it
        assert(board.needsYou == 3 && board.needing.map(\.id) == ["b1", "b2", "f1"])
        assert(board.tone == .failed && board.justFinished && board.summary == "3 need you · 2 working")
        assert(board.spoken == "2 waiting for you, 1 failed, 2 just finished, 2 working, 2 idle")
        // more than four agents: three bubbles, those who need you first, and how many more, the idle ones among them
        assert(board.bubbles.apps == [.claude, .codex, .grok] && board.bubbles.colour == 3 && board.bubbles.more == 6, "\(board.bubbles)")
        assert(board.rows[0].stateText(at(20)) == "Asks permission · 12 min" && board.rows[1].stateText(at(20)) == "Asks a question · 4 min")
        assert(board.rows[2].stateText(at(20)) == "Failed · 9 min ago" && board.rows[3].stateText(at(20)) == "Finished · 3 min ago")
        assert(board.rows[5].stateText(at(20)) == "Working")
        assert(AgentBoard.Row(agent: waiting("x", since: 0, kind: .auth), state: .waiting).stateText(at(125)) == "Asks you to sign in · 2 hr 5 min")
        assert(AgentBoard.Row(agent: waiting("x", since: 0), state: .waiting).stateText(at(0.5)) == "Waiting for you · just now")
        assert(AgentBoard.Row(agent: waiting("x", since: 0), state: .waiting).stateText(at(120)) == "Waiting for you · 2 hr")
        assert(AgentBoard.Row(agent: failed("x", since: 0), state: .failed).stateText(at(0.2)) == "Failed · just now")
        assert(AgentBoard.Row(agent: waiting("x", since: 5), state: .waiting).stateText(at(0)) == "Waiting for you · just now", "a clock ahead on another Mac")

        // failed stays until its × is clicked, and comes back when it fails again
        let cleared = AgentBoard(agents, dismissed: ["f1": failed("f1", since: 11).wait], now: at(20))
        assert(cleared.needsYou == 2 && cleared.tone == .waiting && !cleared.rows.contains { $0.id == "f1" })
        assert(AgentBoard(agents, dismissed: ["f1": failed("f1", since: 10).wait], now: at(20)).needsYou == 3, "a later failure isn't the one cleared")
        // finished: a tick for 15 minutes, never counted
        let later = AgentBoard([finished("d1", since: 9)], now: at(23.9))
        assert(later.justFinished && later.needsYou == 0 && later.tone == .quiet && later.summary == "1 finished")
        let unseen = AgentBoard([finished("d1", since: 9)], now: at(24))   // after that it's one of the idle
        assert(unseen.rows.map(\.state) == [.idle] && !unseen.justFinished && unseen.active.isEmpty)
        // waiting clears by itself: an agent Rex reports working again is only working
        let answered = AgentBoard([working("b1", .claude), waiting("b2", since: 16)], now: at(20))
        assert(answered.needsYou == 1 && answered.tone == .waiting && answered.summary == "1 needs you · 1 working")
        let quiet = AgentBoard([working("w1"), working("w2", .claude)], now: at(20))
        assert(quiet.tone == .quiet && quiet.needsYou == 0 && !quiet.justFinished && quiet.summary == "2 working" && quiet.tick == 0)
        assert(quiet.bubbles.apps == [.codex, .claude] && quiet.bubbles.colour == 2 && quiet.bubbles.more == 0)
        // the number under the ring: how many are working, until one needs you; then how many need you, on a ring
        // that is orange or red. (It was only ever who needs you: "0" under a grey ring with two agents at work.)
        assert(quiet.number == 2 && quiet.spoken == "2 working", "\(quiet.number)")
        assert(answered.number == 1 && answered.tone == .waiting, "one waits and one works: the one who waits")
        assert(board.number == 3 && board.tone == .failed && cleared.number == 2 && cleared.tone == .waiting)
        assert(AgentBoard([working("w1"), working("w2"), working("w3"), finished("d1", since: 19), idle], now: at(20)).number == 3)
        // nobody working or waiting: 0, which is then true. Finished and idle agents aren't in it
        assert(later.number == 0 && unseen.number == 0 && AgentBoard().number == 0 && AgentBoard().spoken == "No active agents")
        // idle agents are grey bubbles in the ring, and nothing more: no number, no colour, no tick on the sliver
        let resting = AgentBoard([idle, stale], now: at(20))
        assert(resting.rows.map(\.id) == ["stale", "idle"] && resting.active.isEmpty)
        assert(resting.bubbles.apps == [.claude, .codex] && resting.bubbles.colour == 0 && resting.bubbles.more == 0, "\(resting.bubbles)")
        assert(resting.needsYou == 0 && resting.number == 0 && resting.needing.isEmpty && resting.tone == .quiet && !resting.justFinished && resting.tick == 0)
        assert(resting.summary == "2 idle" && resting.spoken == "No active agents, 2 idle")
        assert(AgentBoard([working("w1"), idle], now: at(20)).summary == "1 working", "the header names the idle only when nobody else is there")
        // the longest idle first, by the time Rex gives for the idle or finished state; one with no time last
        func rested(_ id: String, since: Double?) -> BreakAgent {
            BreakAgent(id: id, app: .claude, blocked: false, idle: true, since: since.map(at))
        }
        let idlers = AgentBoard([rested("m", since: 100), rested("a-unknown", since: nil), rested("z", since: 0), finished("old-finish", since: 40),
                                 rested("y", since: 0)], now: at(200))
        assert(idlers.rows.map(\.id) == ["y", "z", "old-finish", "m", "a-unknown"], "\(idlers.rows.map(\.id))")
        assert(idlers.rows.map { $0.stateText(at(200)) } == ["Idle · 3 hr 20 min", "Idle · 3 hr 20 min", "Idle · 2 hr 40 min", "Idle · 1 hr 40 min", "Idle"])
        // a bubble for every agent, from none to seven in every mix: the active ones first, in colour (two at work
        // are two bubbles, never one plain icon), then the idle ones, grey. Past four agents, three bubbles and the
        // rest as "+N"; with up to three active, those are the idle agents not drawn
        for total in 0...7 {
            for busy in 0...total {
                let agents = (0..<busy).map { working("w\($0)", .claude) } + (busy..<total).map { rested("i\($0)", since: 0) }
                let shown = AgentBoard(agents.reversed(), now: at(20)).bubbles, drawn = total > 4 ? 3 : total
                assert(shown.apps.count == drawn && shown.more == total - drawn && shown.colour == min(busy, drawn), "\(busy) of \(total): \(shown)")
                if busy <= 3 { assert(shown.more == (total - busy) - (drawn - shown.colour), "\(busy) of \(total): +N is the idle agents not drawn") }
            }
        }
        // colour before grey whatever order Rex gave them in: who needs you, who finished, who works, then the idle
        let mixed = AgentBoard([idle, working("w", .claude), waiting("b", .grok, since: 16), finished("d", .antigravity, since: 17), rested("r", since: 0)], now: at(20))
        assert(mixed.bubbles.apps == [.grok, .antigravity, .claude] && mixed.bubbles.colour == 3 && mixed.bubbles.more == 2, "\(mixed.bubbles)")
        let fitted = AgentBoard([rested("r", since: 5), idle, working("w", .codex), waiting("b", .grok, since: 16)], now: at(20))
        assert(fitted.bubbles.apps == [.grok, .codex, .claude, .codex] && fitted.bubbles.colour == 2 && fitted.bubbles.more == 0, "\(fitted.bubbles)")
        assert(fitted.number == 1 && fitted.tone == .waiting && AgentBoard([working("w"), idle, rested("r", since: 0)], now: at(20)).number == 1, "idle agents aren't in the number")
        func idleText(_ minutes: Double) -> String { AgentBoard.Row(agent: rested("x", since: 0), state: .idle).stateText(at(minutes)) }
        assert(idleText(0.5) == "Idle" && idleText(41) == "Idle · 41 min" && idleText(120) == "Idle · 2 hr" && idleText(134) == "Idle · 2 hr 14 min")
        // past a day it's days and hours: the stale ones stand out by that alone
        assert(idleText(24 * 60) == "Idle · 1 day" && idleText(28 * 60 + 5) == "Idle · 1 day 4 hr" && idleText(51 * 60 + 12) == "Idle · 2 days 3 hr")
        // the time comes from Rex's record, for an idle state as for a finished one
        let stamp = "2026-10-26T01:35:14.24817-04:00", began = RexAgents.date(stamp)!
        let reported = RexAgents.agent(fromRecord: ["app": "codex", "state": "idle", "updated_at": stamp, "owner": ["pid": 4242, "name": "codex"]], block: "b")
        assert(reported?.idle == true && reported?.since == began && reported?.pid == 4242)
        assert(AgentBoard([reported!], now: began + 134 * 60).rows[0].stateText(began + 134 * 60) == "Idle · 2 hr 14 min")
        assert(AgentBoard() == AgentBoard([], now: at(0)))
        let four = AgentBoard([working("a"), working("b"), working("c"), waiting("d", .grok, since: 0)], now: at(1))
        assert(four.bubbles.apps == [.grok, .codex, .codex, .codex] && four.bubbles.colour == 4 && four.bubbles.more == 0, "four fit; the one who needs you is in front")
        // the minimized rail's tick: 4 pt for each who needs you, up to the rings' longest
        assert(AgentBoard([waiting("a", since: 0)], now: at(1)).tick == 8 && board.tick == 16)
        assert(AgentBoard((0..<9).map { waiting("a\($0)", since: 0) }, now: at(1)).tick == 20)

        // a lone agent sits on a disc like the others, so it can't pass for its app's usage ring: one disc in the
        // middle, larger than any of several, its icon (0.66 of the disc) about as large as the plain icon was
        let lone = AgentBoard.bubblePlaces(1)
        assert(lone.centres.count == 1 && lone.centres[0].x == 0 && lone.centres[0].y == 0)
        assert(lone.diameter > AgentBoard.bubblePlaces(2).diameter && lone.diameter * 0.66 >= 0.36, "a lone agent's disc: \(lone.diameter)")
        // every bubble stays inside the ring's inner edge, and neighbours overlap without one hiding another
        for count in 1...4 {
            let places = AgentBoard.bubblePlaces(count)
            assert(places.centres.count == count)
            for c in places.centres { assert((c.x * c.x + c.y * c.y).squareRoot() + places.diameter / 2 <= 0.44, "\(count) bubbles") }
            for (i, a) in places.centres.enumerated() {
                for b in places.centres.dropFirst(i + 1) {
                    let apart = ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).squareRoot()
                    assert(apart > places.diameter * 0.7, "\(count) bubbles: one covers more than a third of another")
                }
            }
        }
    }

    static func reader() {
        // a host leaves Rex's list while its dead stream waits to start again, and is back before the wait is over:
        // the old start's retry no longer counts, so only the new start has a stream
        var watching = WatchedServers()
        let local = watching.watch(""), first = watching.watch("studio")
        assert(watching.isCurrent("studio", start: first) && watching.contains("studio") && Set(watching.servers) == ["", "studio"])
        watching.unwatch("studio")
        assert(!watching.isCurrent("studio", start: first) && !watching.contains("studio"))
        let second = watching.watch("studio")
        assert(second != first && !watching.isCurrent("studio", start: first) && watching.isCurrent("studio", start: second))
        assert(watching.isCurrent("", start: local), "the other servers' starts stay as they were")
        watching.removeAll()
        assert(watching.servers.isEmpty && watching.watch("studio") != second, "a start from before a stop never matches a later one")

        // a server with nothing to say doesn't hold up another server's events: two pipes, the first never written to.
        // (Read through `FileHandle.bytes`, the second one's lines never came: the ring missed an agent at work.)
        final class Heard: @unchecked Sendable { var lines: [String] = [] }
        let quiet = Pipe(), busy = Pipe(), heard = Heard(), arrived = DispatchSemaphore(value: 0), ended = DispatchSemaphore(value: 0)
        Task.detached { for await _ in RexAgents.lines(of: quiet.fileHandleForReading) {} }
        Thread.sleep(forTimeInterval: 0.2)   // the quiet one is waiting to read first
        Task.detached {
            for await line in RexAgents.lines(of: busy.fileHandleForReading) {
                heard.lines.append(line)
                if line == "four" { arrived.signal() }
            }
            ended.signal()
        }
        // lines that arrive together, and one that arrives in two parts
        for part in ["one\ntwo\nthr", "ee\n", "four\n"] {
            Thread.sleep(forTimeInterval: 0.2)
            busy.fileHandleForWriting.write(Data(part.utf8))
        }
        assert(arrived.wait(timeout: .now() + 5) == .success, "lines come as they are written, not when the pipe closes")
        try! busy.fileHandleForWriting.close()   // the stream ends with its pipe
        assert(ended.wait(timeout: .now() + 5) == .success, "a quiet stream held up another stream's lines")
        assert(heard.lines == ["one", "two", "three", "four"], "\(heard.lines)")

        // two clicks: only the latest counts
        let clicks = LatestRequest()
        let a = clicks.next()
        assert(clicks.isLatest(a))
        let b = clicks.next()
        assert(!clicks.isLatest(a) && clicks.isLatest(b))

        // what a row click sends to Rex, through a stand-in for the rex command that notes each call
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-show-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        let rex = dir.appending(path: "rex"), log = dir.appending(path: "calls.log")
        let oldAuthSocket = ProcessInfo.processInfo.environment["SSH_AUTH_SOCK"]
        setenv("SSH_AUTH_SOCK", dir.appending(path: "ssh-agent.sock").path, 1)
        setenv("PULSE_REX_TEST_SECRET", "private", 1)
        setenv("LC_PULSE_REX_TEST", "locale", 1)
        defer {
            if let oldAuthSocket { setenv("SSH_AUTH_SOCK", oldAuthSocket, 1) }
            else { unsetenv("SSH_AUTH_SOCK") }
            unsetenv("PULSE_REX_TEST_SECRET")
            unsetenv("LC_PULSE_REX_TEST")
        }
        try! Data(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        [ "$SSH_AUTH_SOCK" = "$here/ssh-agent.sock" ] || exit 1
        [ "${PULSE_REX_TEST_SECRET-absent}" = absent ] && [ "$LC_PULSE_REX_TEST" = locale ] || exit 1
        echo "$*" >> "$here/calls.log"
        case "$*" in
            *"-S studio client ls"*) cat "$here/there.json" ;;
            *"-S studio block ls -s session:s2"*) cat "$here/studio-s2.json" ;;
            *"client ls"*)
                [ -e "$here/overtake-on-local-client" ] && touch "$here/overtaken"
                cat "$here/here.json" ;;
            *"block ls -s session:s1"*) cat "$here/s1.json" ;;
            *"block ls -s session:s3"*) cat "$here/s3.json" ;;
            *"api call session.list"*) cat "$here/sessions.json" ;;
            *"block focus"*"block:b5"*) exit 1 ;;
        esac
        """#.utf8).write(to: rex)
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: rex.path)
        try! Data(#"{"clients":[{"client_id":"client:studio-app","info":{"kind":"app","label":"Studio Mac"},"principal":{"transport":"tailscale"}},{"client_id":"client:desk-app","info":{"kind":"app","label":"Desk Mac"},"principal":{"transport":"unix"}}]}"#.utf8).write(to: dir.appending(path: "here.json"))
        try! Data(#"{"clients":[{"client_id":"client:studio-own","info":{"kind":"app","label":"Studio Mac"},"principal":{"transport":"unix"}},{"client_id":"client:desk-visiting","info":{"kind":"app","label":"Desk Mac"},"principal":{"transport":"tailscale"}}]}"#.utf8).write(to: dir.appending(path: "there.json"))
        try! Data(#"{"blocks":[{"block_id":"block:b1","label":"pane","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"},{"block_id":"block:b4","label":"detached","flavor":"com.superlogical.terminal.shell"},{"block_id":"block:b5","label":"closing","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"},{"block_id":"-invalid-block","flavor":"com.superlogical.terminal.shell"}]}"#.utf8).write(to: dir.appending(path: "s1.json"))
        try! Data(#"{"blocks":[{"block_id":"block:b3","label":"moved","flavor":"com.superlogical.terminal.shell","window_id":"window:w3"}]}"#.utf8).write(to: dir.appending(path: "s3.json"))
        try! Data(#"{"blocks":[{"block_id":"block:b2","label":"far","flavor":"com.superlogical.terminal.shell","window_id":"window:w9"}]}"#.utf8).write(to: dir.appending(path: "studio-s2.json"))
        try! Data(#"{"sessions":[{"session_id":"session:s1"},{"session_id":"session:s3"},{"session_id":"-invalid-session"}]}"#.utf8).write(to: dir.appending(path: "sessions.json"))
        func calls() -> [String] {
            defer { try? fm.removeItem(at: log) }
            return ((try? String(contentsOf: log, encoding: .utf8)) ?? "").split(separator: "\n")
                .map { $0.replacingOccurrences(of: "--autostart=false --timeout 3s ", with: "") }
        }
        // stale window_id: the pane moved from w1 to w2 since the snapshot, so show resolves w2 before selecting
        var near = waiting("block:b1", since: 0); near.session = "session:s1"; near.window = "window:w1"
        var far = waiting("block:b2", since: 0); far.session = "session:s2"; far.window = "window:old"; far.host = "studio"
        RexAgents.show(near, rex: rex, thisMac: "Unknown")
        assert(calls() == ["block ls -s session:s1 --json", "block focus -s session:s1 block:b1", "client ls --json",
                           "-C client:desk-app do session.select session_id=session:s1 window_id=window:w2"])
        // a pane on the other Mac: resolved and focused there, and this Mac's app is asked through that host's server
        RexAgents.show(far, rex: rex, thisMac: "Unknown")
        assert(calls() == ["-S studio block ls -s session:s2 --json", "-S studio block focus -s session:s2 block:b2",
                           "client ls --json", "-S studio client ls --json",
                           "-S studio -C client:desk-visiting do session.select session_id=session:s2 window_id=window:w9"])
        // a pane that moved to another session is found across sessions before focusing and selecting
        var crossSession = waiting("block:b3", since: 0); crossSession.session = "session:s1"; crossSession.window = "window:w1"
        RexAgents.show(crossSession, rex: rex, thisMac: "Unknown")
        assert(calls() == ["block ls -s session:s1 --json", "api call session.list", "block ls -s session:s3 --json",
                           "block focus -s session:s3 block:b3", "client ls --json",
                           "-C client:desk-app do session.select session_id=session:s3 window_id=window:w3"])
        // a detached pane drops its stale window_id instead of jumping to an old tab
        var detached = waiting("block:b4", since: 0); detached.session = "session:s1"; detached.window = "window:w1"
        RexAgents.show(detached, rex: rex, thisMac: "Unknown")
        assert(calls() == ["block ls -s session:s1 --json", "block focus -s session:s1 block:b4", "client ls --json",
                           "-C client:desk-app do session.select session_id=session:s1"])
        // a closed pane absent from every session sends neither focus nor session.select
        var gone = waiting("block:gone", since: 0); gone.session = "session:s1"; gone.window = "window:w1"
        RexAgents.show(gone, rex: rex, thisMac: "Unknown")
        assert(calls() == ["block ls -s session:s1 --json", "api call session.list", "block ls -s session:s3 --json"])
        // if focus fails (e.g. the pane closed between resolve and focus), no session is selected
        var closing = waiting("block:b5", since: 0); closing.session = "session:s1"; closing.window = "window:w1"
        RexAgents.show(closing, rex: rex, thisMac: "Unknown")
        assert(calls() == ["block ls -s session:s1 --json", "block focus -s session:s1 block:b5"])
        // a click that a newer one has overtaken sends nothing more: none at all, or none after the request under way
        RexAgents.show(near, rex: rex, thisMac: "Unknown") { false }
        assert(calls().isEmpty)
        var asked = 0
        RexAgents.show(near, rex: rex, thisMac: "Unknown") { asked += 1; return asked == 1 }
        assert(calls() == ["block ls -s session:s1 --json"])
        asked = 0
        RexAgents.show(near, rex: rex, thisMac: "Unknown") { asked += 1; return asked <= 2 }
        assert(calls() == ["block ls -s session:s1 --json", "block focus -s session:s1 block:b1"])
        // a remote click overtaken during the local client lookup skips the remote client lookup too
        try! Data().write(to: dir.appending(path: "overtake-on-local-client"))
        RexAgents.show(far, rex: rex, thisMac: "Unknown") { !fm.fileExists(atPath: dir.appending(path: "overtaken").path) }
        try? fm.removeItem(at: dir.appending(path: "overtake-on-local-client"))
        try? fm.removeItem(at: dir.appending(path: "overtaken"))
        assert(calls() == ["-S studio block ls -s session:s2 --json", "-S studio block focus -s session:s2 block:b2",
                           "client ls --json"])
        var unplaced = near; unplaced.session = ""
        RexAgents.show(unplaced, rex: rex, thisMac: "Unknown")
        assert(calls().isEmpty, "a stand-in agent has no pane to show")
        let (_, places) = RexAgents.snapshot(rex, "")!
        assert(places["block:b1"] != nil && places["-invalid-block"] == nil)
        assert(!calls().contains { $0.contains("-invalid") }, "invalid session and block IDs must not reach the CLI")
    }

    /// The card groups its rows by Mac once agents are on more than one: this Mac first, then each host by its label,
    /// each with today's order and its own counts. The ring, its number and its bubbles stay on all of them.
    static func byMac() {
        func on(_ host: String, _ agent: BreakAgent) -> BreakAgent { var a = agent; a.host = host; return a }
        let idle = BreakAgent(id: "here-idle", app: .codex, blocked: false, idle: true, since: at(0))
        let agents = [working("here-w"), idle, on("studio", waiting("studio-b", since: 16)), on("studio", working("studio-w", .claude)),
                      on("annex", finished("annex-d", .antigravity, since: 17)), waiting("here-b", .grok, since: 18)]
        let board = AgentBoard(agents, now: at(20))
        // the ring's order is unchanged: who needs you first, on whichever Mac
        assert(board.rows.map(\.id) == ["studio-b", "here-b", "annex-d", "here-w", "studio-w", "here-idle"], "\(board.rows.map(\.id))")
        // the card's: this Mac, then the hosts by label, each in that order
        assert(board.macs.map(\.host) == ["", "annex", "studio"], "\(board.macs.map(\.host))")
        assert(board.macs.map { $0.board.rows.map(\.id) } == [["here-b", "here-w", "here-idle"], ["annex-d"], ["studio-b", "studio-w"]])
        assert(board.card.rows.map(\.id) == ["here-b", "here-w", "here-idle", "annex-d", "studio-b", "studio-w"], "\(board.card.rows.map(\.id))")
        // each header's counts are that Mac's alone
        assert(board.macs.map(\.board.summary) == ["1 needs you · 1 working", "1 finished", "1 needs you · 1 working"], "\(board.macs.map(\.board.summary))")
        // the ring still counts every Mac
        assert(board.number == 2 && board.summary == "2 need you · 2 working" && board.tone == .waiting && board.bubbles.more == 3)
        // one Mac with agents, a remote one too: no sections, and the card is as it was
        let one = AgentBoard([on("studio", working("a")), on("studio", waiting("b", since: 10))], now: at(20))
        assert(one.macs.isEmpty && one.card.rows.map(\.id) == ["b", "a"])
        assert(AgentBoard([working("a"), idle], now: at(20)).macs.isEmpty && AgentBoard().macs.isEmpty && AgentBoard().card.rows.isEmpty)
        // a host label as long as a sentence is a section like any other
        let long = String(repeating: "a-very-long-host-label-", count: 4)
        assert(AgentBoard([working("a"), on(long, working("b"))], now: at(20)).macs.map(\.host) == ["", long])

        // the keyboard opens on who needs you most, as without Macs: the longest wait, here the other Mac's older one
        // below this Mac's newer one; then it goes up and down the card as it's listed and stops at its ends
        var keys = AgentCardSelection()
        assert(keys.row(in: board)?.id == "studio-b" && keys.press(.enter, in: board) == .show(board.rows[0].agent),
               "Return right after the shortcut shows the longest wait, whichever Mac it's on")
        var seen: [String] = []
        for _ in 0..<2 {
            assert(keys.press(.down, in: board) == .select)
            seen.append(keys.row(in: board)!.id)
        }
        assert(seen == ["studio-w", "studio-w"], "\(seen)")
        seen = []
        for _ in 0..<6 {
            assert(keys.press(.up, in: board) == .select)
            seen.append(keys.row(in: board)!.id)
        }
        assert(seen == ["studio-b", "annex-d", "here-idle", "here-w", "here-b", "here-b"], "\(seen)")
        let quietHere = AgentBoard([working("here-w"), on("studio", waiting("studio-b", since: 16))], now: at(20))
        assert(quietHere.card.rows.map(\.id) == ["here-w", "studio-b"] && AgentCardSelection().row(in: quietHere)?.id == "studio-b",
               "the agent who waits, not this Mac's working one above it")
    }

    /// The agents card under the keyboard, once its shortcut has opened it.
    static func keyboard() {
        // the shortcut opens the agents card, and closes it only when that card is the one open
        assert(AgentCardSelection.shortcutOpens(cardVisible: false, sideCard: nil) && AgentCardSelection.shortcutOpens(cardVisible: false, sideCard: "agents"))
        assert(AgentCardSelection.shortcutOpens(cardVisible: true, sideCard: nil) && AgentCardSelection.shortcutOpens(cardVisible: true, sideCard: "battery"),
               "over a usage card or the battery's, it opens the agents card")
        assert(!AgentCardSelection.shortcutOpens(cardVisible: true, sideCard: "agents"), "pressed again, it closes the card")

        let idle = BreakAgent(id: "i", app: .codex, blocked: false, idle: true, since: at(0))
        let agents = [working("w"), idle, waiting("b", since: 16), finished("d", since: 17)]
        let board = AgentBoard(agents, now: at(20))
        assert(board.rows.map(\.id) == ["b", "d", "w", "i"])
        var keys = AgentCardSelection()
        // it opens on the first row, who needs you most, and Return there is a click on that row
        assert(keys.row(in: board)?.id == "b" && keys.press(.enter, in: board) == .show(board.rows[0].agent))
        // ↓ goes through the rows as listed, the idle ones last, and stops at the end
        var seen: [String] = []
        for _ in 0..<5 {
            assert(keys.press(.down, in: board) == .select)
            seen.append(keys.row(in: board)!.id)
        }
        assert(seen == ["d", "w", "i", "i", "i"], "\(seen)")
        assert(keys.press(.enter, in: board) == .show(idle), "Return shows the selected agent, an idle one too")
        // ↑ goes back and stops at the first
        seen = []
        for _ in 0..<5 {
            assert(keys.press(.up, in: board) == .select)
            seen.append(keys.row(in: board)!.id)
        }
        assert(seen == ["w", "d", "b", "b", "b"], "\(seen)")
        // the selection is the agent, not its place: when the rows move, it moves with them
        _ = keys.press(.down, in: board)
        _ = keys.press(.down, in: board)
        assert(keys.row(in: board)?.id == "w")
        let moved = AgentBoard([waiting("w", .codex, since: 19), idle, waiting("b", since: 16), finished("d", since: 17)], now: at(20))
        assert(moved.rows.map(\.id) == ["b", "w", "d", "i"] && keys.row(in: moved)?.id == "w" && keys.press(.enter, in: moved) == .show(moved.rows[1].agent))
        assert(keys.press(.down, in: moved) == .select && keys.row(in: moved)?.id == "d")
        // an agent that left the card: back to the first row
        var fewer = moved
        fewer.rows.removeAll { $0.id == "d" }
        assert(keys.row(in: fewer)?.id == "b" && keys.press(.down, in: fewer) == .select && keys.row(in: fewer)?.id == "w")
        // Escape closes the card, wherever the selection is; an empty card has nothing to choose or show
        assert(keys.press(.escape, in: board) == .close)
        var none = AgentCardSelection()
        let empty = AgentBoard()
        assert(none.row(in: empty) == nil && none.press(.down, in: empty) == nil && none.press(.up, in: empty) == nil && none.press(.enter, in: empty) == nil)
        assert(none.press(.escape, in: empty) == .close)
    }

    /// The reader itself, against a stand-in for the rex command: a host is taken out of Rex's list while its stream
    /// still has a line on the way. That line must not put the host's agent back on the rail.
    static func removedHost() {
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-hosts-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func status(_ block: String) -> String {
            #"{"type":"session_event","payload":{"session_id":"session:s9","event":{"type":"block_event","payload":{"block_id":""# + block
                + #"","name":"program_status_changed","payload":{"id":"","record":{"state":"working","app":"codex"}}}}}}"# + "\n"
        }
        // the host's stream says one line at once and, when Pulse ends it, one more: a line left in the pipe. This
        // Mac's stream says the list of hosts changed once the file `changed` is there.
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        case "$*" in
            *"-S studio events"*)
                trap 'kill $!; cat "$here/last-line.json"; echo "studio ended" >> "$here/calls.log"; exit 0' TERM
                cat "$here/first-line.json"
                sleep 600 & wait ;;
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/changed" ]; do sleep 0.1; done
                echo '{"type":"hosts_changed"}'
                sleep 600 & wait ;;
            *"hosts list"*) cat "$here/hosts.json" ;;
            *"session.list"*) echo '{"sessions":[]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        write(#"{"hosts":[{"host":{"label":"studio"}}]}"#, "hosts.json")
        write(status("block:early"), "first-line.json")
        write(status("block:late"), "last-line.json")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            // lets the reader's work on the main thread run, until `done` or for `seconds`
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            rex.want(true, for: "check")
            let followed = wait(10) { rex.agents.map(\.id) == ["block:early"] }
            assert(followed, "a followed host's line is applied: \(rex.agents.map(\.id))")
            write(#"{"hosts":[]}"#, "hosts.json")
            write("", "changed")
            let ended = wait(10) { ((try? String(contentsOf: dir.appending(path: "calls.log"), encoding: .utf8)) ?? "").contains("studio ended") }
            assert(ended, "a host that left the list has its stream ended")
            _ = wait(1)   // time for the last line to arrive
            assert(rex.agents.isEmpty, "a line from a removed host's stream put its agent back: \(rex.agents.map(\.id))")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    /// An agent in a pane nobody named goes by its session's name, with its folder, and a rename shows as Rex reports it.
    /// A name given to the pane wins; a title from another program in the pane is nobody's name.
    static func names() {
        assert(RexAgents.name(fromTitle: "✳ fix-tests", folder: "site") == "fix-tests")
        assert(RexAgents.name(fromTitle: "⠋ Water the plants | site", folder: "site") == "Water the plants")
        assert(RexAgents.name(fromTitle: "Water | plants", folder: "site") == "Water | plants")
        assert(RexAgents.name(fromTitle: "(draft) a\nb", folder: "") == "(draft) a b" && RexAgents.name(fromTitle: "", folder: "site").isEmpty)
        var agent = waiting("a", since: 0); agent.label = "fix-tests"; agent.folder = "site"
        assert(AgentBoard([agent], now: at(1)).rows[0].folder == " site")
        agent.label = "site"
        assert(AgentBoard([agent], now: at(1)).rows[0].folder.isEmpty, "a name that is the folder's shows once")

        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-names-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func blocks(_ label: String) {
            write(#"{"blocks":[{"block_id":"block:b1","label":"\#(label)","flavor":"com.superlogical.terminal.shell","window_id":"window:w1"}]}"#, "blocks.json")
        }
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        title() { echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"block_event","payload":{"block_id":"block:b1","name":"title_changed","payload":{"title":"'"$1"'","owner":{"pid":'"$2"'}}}}}}'; }
        case "$*" in
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/renamed" ]; do sleep 0.05; done
                title "second name" 7; title "someone@desk:~" 8
                while [ ! -e "$here/labelled" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'
                sleep 600 & wait ;;
            *"hosts list"*) echo '{"hosts":[]}' ;;
            *"session.list"*) echo '{"sessions":[{"session_id":"session:s1"}]}' ;;
            *"block ls -s session:s1"*) cat "$here/blocks.json" ;;
            *"program_status"*) echo '{"records":[{"app":"claude-code","state":"working","owner":{"pid":7}}]}' ;;
            *"block:b1 title"*) echo '{"title":"first name","owner":{"pid":7}}' ;;
            *"block:b1 process"*)
                echo "read" >> "$here/process.log"
                echo '{"home":"/Users/sam","foreground":{"pid":9,"cwd":"/tmp"},"ancestors":[{"pid":7,"cwd":"/Users/sam/work/site"}]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        blocks("shell")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            func reads() -> Int { ((try? String(contentsOf: dir.appending(path: "process.log"), encoding: .utf8)) ?? "").split(separator: "\n").count }
            rex.want(true, for: "check")
            // both startup reads done, so only the event can bring the second name
            let named = wait(10) { reads() >= 2 && rex.agents.first?.label == "first name" && rex.agents.first?.folder == "site" }
            assert(named, "the session's own name and folder, not \"shell\": \(rex.agents)")
            _ = wait(0.5)
            write("", "renamed")
            assert(wait(3) { rex.agents.first?.label == "second name" }, "a rename shows from Rex's event: \(rex.agents)")
            _ = wait(0.5)
            assert(rex.agents.first?.label == "second name", "another program's title isn't the agent's: \(rex.agents)")
            blocks("mine")
            write("", "labelled")
            assert(wait(5) { rex.agents.first?.label == "mine" && rex.agents.first?.folder == "site" }, "the pane's own name wins: \(rex.agents)")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    /// A pane moved to another tab after the initial snapshot: `session_view_changed` refreshes its cached tab and
    /// label without waiting for the 10-minute snapshot.
    static func movedPane() {
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-moved-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func statusCount() -> Int {
            ((try? String(contentsOf: dir.appending(path: "status.log"), encoding: .utf8)) ?? "").split(separator: "\n").count
        }
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        case "$*" in
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/moved" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'
                sleep 600 & wait ;;
            *"hosts list"*) echo '{"hosts":[]}' ;;
            *"session.list"*) echo '{"sessions":[{"session_id":"session:s1"}]}' ;;
            *"block ls -s session:s1"*) cat "$here/blocks.json" ;;
            *"program_status"*)
                echo "status" >> "$here/status.log"
                echo '{"records":[{"app":"claude-code","state":"blocked","kind":"question","msg":"Ready?"}]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        write(#"{"blocks":[{"block_id":"block:b1","label":"old","flavor":"com.superlogical.terminal.shell","window_id":"window:w1"}]}"#, "blocks.json")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            rex.want(true, for: "check")
            // wait for both startup snapshots (t=0 and t=3 s) so the 3 s retry can't satisfy the move assertion
            let settled = wait(10) { statusCount() >= 2 && rex.agents.first?.window == "window:w1" && rex.agents.first?.label == "old" }
            assert(settled, "both startup snapshots placed block:b1 in w1: \(rex.agents) (statuses: \(statusCount()))")
            let before = statusCount()
            write(#"{"blocks":[{"block_id":"block:b1","label":"moved","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"}]}"#, "blocks.json")
            write("", "moved")
            let refreshed = wait(5) { rex.agents.first?.window == "window:w2" && rex.agents.first?.label == "moved" }
            assert(refreshed, "session_view_changed should refresh the pane's tab and label: \(rex.agents)")
            assert(statusCount() == before, "move refresh must not run another program_status snapshot (\(statusCount()) vs \(before))")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    /// A layout change that arrives while a snapshot is still reading pane statuses is re-read after the snapshot
    /// publishes, so the snapshot can't undo the move back to the old tab.
    static func snapshotLayoutRace() {
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-snap-race-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func statusCount() -> Int {
            ((try? String(contentsOf: dir.appending(path: "status.log"), encoding: .utf8)) ?? "").split(separator: "\n").count
        }
        func lsLog() -> [String] {
            ((try? String(contentsOf: dir.appending(path: "ls.log"), encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        }
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        case "$*" in
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/moved" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'
                sleep 600 & wait ;;
            *"hosts list"*) echo '{"hosts":[]}' ;;
            *"session.list"*) echo '{"sessions":[{"session_id":"session:s1"}]}' ;;
            *"block ls -s session:s1"*)
                if [ -e "$here/release-status" ]; then
                    echo "after" >> "$here/ls.log"
                else
                    echo "before" >> "$here/ls.log"
                fi
                cat "$here/blocks.json"
                touch "$here/ls-done" ;;
            *"program_status"*)
                echo "status" >> "$here/status.log"
                while [ ! -e "$here/release-status" ]; do sleep 0.05; done
                echo '{"records":[{"app":"claude-code","state":"blocked","kind":"question","msg":"Ready?"}]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        write(#"{"blocks":[{"block_id":"block:b1","label":"old","flavor":"com.superlogical.terminal.shell","window_id":"window:w1"}]}"#, "blocks.json")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            rex.want(true, for: "check")
            assert(wait(10) { fm.fileExists(atPath: dir.appending(path: "ls-done").path) && statusCount() == 1 }, "snapshot read block ls and blocked in program_status")
            // pane moves while snapshot is still blocked in program_status; hold past the 500 ms debounce
            write(#"{"blocks":[{"block_id":"block:b1","label":"moved","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"}]}"#, "blocks.json")
            write("", "moved")
            _ = wait(0.9)
            assert(lsLog() == ["before"], "event lookup must wait for the in-flight snapshot: \(lsLog())")
            write("", "release-status")
            let refreshed = wait(2.5) { rex.agents.first?.window == "window:w2" && rex.agents.first?.label == "moved" }
            assert(refreshed, "layout change during snapshot should be re-read right after it publishes: \(rex.agents)")
            assert(lsLog() == ["before", "after"], "event lookup should run after the snapshot is released: \(lsLog())")
            assert(statusCount() == 1, "must not rely on the 3 s second snapshot (saw \(statusCount()) status reads)")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    /// A layout lookup already in flight when a snapshot starts is discarded by the revision guard; even if that
    /// snapshot's `session.list` fails, the queued session replays once it finishes so the move isn't lost.
    static func failedSnapshotLayoutRace() {
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-failed-snap-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func statusCount() -> Int {
            ((try? String(contentsOf: dir.appending(path: "status.log"), encoding: .utf8)) ?? "").split(separator: "\n").count
        }
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        case "$*" in
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/moved" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'
                sleep 600 & wait ;;
            *"hosts list"*) echo '{"hosts":[]}' ;;
            *"session.list"*)
                if [ -e "$here/fail-session-list" ]; then
                    touch "$here/snapshot2-failed"
                    exit 1
                fi
                echo '{"sessions":[{"session_id":"session:s1"}]}' ;;
            *"block ls -s session:s1"*)
                if [ -e "$here/hold-ls" ] && [ ! -e "$here/hold-used" ]; then
                    touch "$here/hold-used" "$here/ls-started"
                    while [ ! -e "$here/release-ls" ]; do sleep 0.05; done
                    cat "$here/blocks.json"
                    touch "$here/ls-returned"
                else
                    cat "$here/blocks.json"
                fi ;;
            *"program_status"*)
                echo "status" >> "$here/status.log"
                echo '{"records":[{"app":"claude-code","state":"blocked","kind":"question","msg":"Ready?"}]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        write(#"{"blocks":[{"block_id":"block:b1","label":"old","flavor":"com.superlogical.terminal.shell","window_id":"window:w1"}]}"#, "blocks.json")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            rex.want(true, for: "check")
            assert(wait(10) { statusCount() == 1 && rex.agents.first?.window == "window:w1" && rex.agents.first?.label == "old" },
                   "first snapshot placed block:b1 in w1: \(rex.agents)")
            // move pane and hold the resulting layout lookup while the 3 s retry snapshot fails in session.list
            write(#"{"blocks":[{"block_id":"block:b1","label":"moved","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"}]}"#, "blocks.json")
            write("", "hold-ls")
            write("", "fail-session-list")
            write("", "moved")
            assert(wait(5) { fm.fileExists(atPath: dir.appending(path: "ls-started").path) }, "layout lookup started and held")
            assert(wait(6) { fm.fileExists(atPath: dir.appending(path: "snapshot2-failed").path) }, "retry snapshot failed in session.list")
            _ = wait(0.2)
            write("", "release-ls")
            assert(wait(2) { fm.fileExists(atPath: dir.appending(path: "ls-returned").path) }, "held layout lookup returned w2")
            let refreshed = wait(5) { rex.agents.first?.window == "window:w2" && rex.agents.first?.label == "moved" }
            assert(refreshed, "layout refresh should replay after failed snapshot without another event: \(rex.agents)")
            assert(statusCount() == 1, "failed snapshot must not have run a second program_status read (saw \(statusCount()))")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    /// Repeated layout events during a slow `block ls` never overlap lookups for the same session, and a trailing
    /// refresh still applies the final change.
    static func coalescedPlaceRefresh() {
        let fm = FileManager.default, dir = fm.temporaryDirectory.appending(path: "pulse-coalesce-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        func write(_ text: String, _ name: String) { try! Data(text.utf8).write(to: dir.appending(path: name)) }
        func statusCount() -> Int {
            ((try? String(contentsOf: dir.appending(path: "status.log"), encoding: .utf8)) ?? "").split(separator: "\n").count
        }
        write(#"""
        #!/bin/sh
        here="$(dirname "$0")"
        case "$*" in
            *"events"*)
                trap 'kill $!; exit 0' TERM
                while [ ! -e "$here/ev1" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'
                while [ ! -e "$here/ev2" ]; do sleep 0.05; done
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":7}}}}'
                sleep 0.6
                echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":8}}}}'
                sleep 600 & wait ;;
            *"hosts list"*) echo '{"hosts":[]}' ;;
            *"session.list"*) echo '{"sessions":[{"session_id":"session:s1"}]}' ;;
            *"block ls -s session:s1"*)
                if ! mkdir "$here/ls.active" 2>/dev/null; then
                    echo "overlap" >> "$here/overlap.log"
                fi
                if [ -e "$here/slow-once" ] && [ ! -e "$here/slow-used" ]; then
                    touch "$here/slow-used" "$here/ls1-started"
                    while [ ! -e "$here/release-ls1" ]; do sleep 0.05; done
                    cat "$here/mid.json"
                else
                    cat "$here/blocks.json"
                fi
                rmdir "$here/ls.active" 2>/dev/null || true ;;
            *"program_status"*)
                echo "status" >> "$here/status.log"
                echo '{"records":[{"app":"claude-code","state":"blocked","kind":"question","msg":"Ready?"}]}' ;;
        esac
        """#, "rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.appending(path: "rex").path)
        write(#"{"blocks":[{"block_id":"block:b1","label":"old","flavor":"com.superlogical.terminal.shell","window_id":"window:w1"}]}"#, "blocks.json")
        write(#"{"blocks":[{"block_id":"block:b1","label":"mid","flavor":"com.superlogical.terminal.shell","window_id":"window:w2"}]}"#, "mid.json")
        MainActor.assumeIsolated {
            let rex = RexAgents(find: { dir.appending(path: "rex") })
            func wait(_ seconds: Double, until done: () -> Bool = { false }) -> Bool {
                let end = Date().addingTimeInterval(seconds)
                while Date() < end, !done() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
                return done()
            }
            rex.want(true, for: "check")
            assert(wait(10) { statusCount() >= 2 && rex.agents.first?.window == "window:w1" }, "both startup snapshots ran")
            write("", "slow-once")
            write("", "ev1")
            assert(wait(5) { fm.fileExists(atPath: dir.appending(path: "ls1-started").path) }, "first refresh in flight")
            // two more events arrive 600 ms apart while the first lookup is still blocked
            write(#"{"blocks":[{"block_id":"block:b1","label":"final","flavor":"com.superlogical.terminal.shell","window_id":"window:w3"}]}"#, "blocks.json")
            write("", "ev2")
            _ = wait(0.9)   // past another 500 ms debounce while lookup #1 is still in flight
            write("", "release-ls1")
            let settled = wait(5) { rex.agents.first?.window == "window:w3" && rex.agents.first?.label == "final" }
            assert(settled, "trailing refresh should apply final tab and label: \(rex.agents)")
            assert(!fm.fileExists(atPath: dir.appending(path: "overlap.log").path), "must not overlap block ls lookups for the same session")
            assert(statusCount() == 2, "must not run another program_status read")
            rex.want(false, for: "check")
            _ = wait(0.3)
        }
    }

    static func quietRules() {
        let s = AgentSettings()
        // Rex in front holds nothing: the app in front isn't one of the rules' inputs
        func hold(_ s: AgentSettings = s, locked: Bool = false, onBreak: Bool = false, voice: Bool = false,
                  mic: Bool = false) -> AgentHold? {
            AgentHold.current(s, locked: locked, onBreak: onBreak, voiceCall: voice, microphone: { mic })
        }
        assert(hold() == nil)
        assert(hold(locked: true, onBreak: true, voice: true, mic: true) == .locked)
        assert(hold(onBreak: true, voice: true, mic: true) == .onBreak)
        assert(hold(voice: true, mic: true) == .voiceCall && hold(mic: true) == .call)
        // each switch turns its own rule off; a break on screen has none
        var off = s; off.holdWhileLocked = false; off.holdDuringCalls = false
        assert(hold(off, locked: true, voice: true, mic: true) == nil)
        assert(hold(off, locked: true, onBreak: true) == .onBreak)
        // a break holds while it's on screen, and for 3 s after it, until the app that was in front is back
        assert(hold(onBreak: true) == .onBreak)
        assert(AgentHold.breakHolds(onScreen: true, ended: .distantPast, now: at(0)))
        assert(AgentHold.breakHolds(onScreen: false, ended: at(0), now: at(0.04)) && !AgentHold.breakHolds(onScreen: false, ended: at(0), now: at(0.06)))
        assert(!AgentHold.breakHolds(onScreen: false, ended: .distantPast, now: at(0)))
        var calls = s; calls.holdDuringCalls = false
        assert(hold(calls, voice: true, mic: true) == nil && hold(calls, locked: true) == .locked)
        // the microphone is only read when no rule before it holds
        var reads = 0
        _ = AgentHold.current(s, locked: true, onBreak: false, voiceCall: false, microphone: { reads += 1; return true })
        _ = AgentHold.current(s, locked: false, onBreak: true, voiceCall: false, microphone: { reads += 1; return true })
        _ = AgentHold.current(s, locked: false, onBreak: false, voiceCall: true, microphone: { reads += 1; return true })
        _ = AgentHold.current(calls, locked: false, onBreak: false, voiceCall: false, microphone: { reads += 1; return true })
        assert(reads == 0)

        // a call holds only the sound: the pop-up lists them as usual; the other rules hold it, the sound and the alert
        assert(!AgentHold.call.holdsAll && !AgentHold.voiceCall.holdsAll)
        assert(AgentHold.locked.holdsAll && AgentHold.onBreak.holdsAll)
        var p = AgentPopup()
        let board = AgentBoard([waiting("a", since: 0), failed("x", since: 1)], now: at(6))
        assert(p.rows(board, held: AgentHold.call.holdsAll).map(\.id) == ["a", "x"] && p.rows(board, held: AgentHold.voiceCall.holdsAll).count == 2)
        assert(p.rows(board, held: AgentHold.onBreak.holdsAll).isEmpty && p.rows(board, held: AgentHold.locked.holdsAll).isEmpty)

        // what the card and the later alert say; the ring's bell shows for a call while a sound is chosen (below)
        assert(AgentHold.call.line == "The sound waits for your call to end")
        assert(AgentHold.voiceCall.line == "The sound waits for your voice call to end")
        assert(AgentHold.locked.line == nil && AgentHold.onBreak.line == nil)
        assert(!AgentHold.onBreak.shown && AgentHold.onBreak.after == "During your break")
        assert(AgentHold.call.shown && AgentHold.voiceCall.shown && !AgentHold.locked.shown)
        assert(AgentHold.locked.after == "While the screen was locked")
        // a call held neither the pop-up nor the alert: the alert has no line for it
        assert(AgentHold.call.after == nil && AgentHold.voiceCall.after == nil)
        // the ring and the card explain a call only while a sound is chosen, the one thing it holds (its alert just comes silent)
        assert(AgentHold.explained(.call, sound: true) == .call && AgentHold.explained(.voiceCall, sound: true) == .voiceCall)
        assert(AgentHold.explained(.call, sound: false) == nil && AgentHold.explained(.voiceCall, sound: false) == nil)
        assert(AgentHold.explained(.locked, sound: true) == nil && AgentHold.explained(.onBreak, sound: true) == nil)
        assert(AgentHold.explained(nil, sound: true) == nil)
    }

    static func notifier() {
        typealias R = AgentNotifier.Result
        let s = AgentSettings()   // no sound, the alert after 5 minutes
        let a = waiting("a", since: 0), b = waiting("b", since: 3), f = failed("f", since: 4)

        // the alert: once a wait passes 5 minutes, then never again for that wait
        var n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: s, hold: nil) == R())
        assert(n.step([a], now: at(4.9), settings: s, hold: nil) == R())
        assert(n.step([a, b], now: at(5), settings: s, hold: nil) == R(alert: true))
        assert(n.step([a, b], now: at(6), settings: s, hold: nil) == R() && n.step([a, b], now: at(60), settings: s, hold: nil) == R())
        assert(n.step([a, b], now: at(8), settings: s, hold: nil) == R(), "b was in a's alert: it gets no second one")
        // a failed agent is announced the same way; one that joins later gets its own
        assert(n.step([a, b, f], now: at(8.5), settings: s, hold: nil) == R())
        assert(n.step([a, b, f], now: at(9), settings: s, hold: nil) == R(alert: true))
        // answered and waiting again: a new wait, a new alert
        assert(n.step([b, f], now: at(10), settings: s, hold: nil) == R())
        let again = waiting("a", since: 11)
        assert(n.step([again, b, f], now: at(15.9), settings: s, hold: nil) == R())
        assert(n.step([again, b, f], now: at(16), settings: s, hold: nil) == R(alert: true))

        // while the screen is locked, three agents come to need you, no alert until it unlocks, then one
        n = AgentNotifier()
        assert(n.step([], now: at(0), settings: s, hold: nil) == R())
        assert(n.step([waiting("m1", since: 15)], now: at(15), settings: s, hold: .locked) == R())
        assert(n.step([waiting("m1", since: 15)], now: at(21), settings: s, hold: .locked) == R(), "due, and held")
        let three = [waiting("m1", since: 15), waiting("m2", since: 26), failed("m3", since: 45)]
        assert(n.step(three, now: at(50), settings: s, hold: .locked) == R())
        assert(n.step(three, now: at(85), settings: s, hold: nil) == R(alert: true, after: .locked))
        assert(n.step(three, now: at(86), settings: s, hold: nil) == R(), "one alert, not one for each")
        // answered during the hold: nothing afterwards
        n = AgentNotifier()
        assert(n.step([a], now: at(6), settings: s, hold: .locked) == R())
        assert(n.step([], now: at(7), settings: s, hold: .locked) == R() && n.step([], now: at(8), settings: s, hold: nil) == R())
        assert(n.step([b], now: at(9), settings: s, hold: nil) == R(alert: true), "a later wait isn't blamed on the old hold")
        // a locked screen holds it too
        n = AgentNotifier()
        assert(n.step([a], now: at(6), settings: s, hold: .locked) == R())
        assert(n.step([a], now: at(7), settings: s, hold: .locked) == R())
        assert(n.step([a], now: at(8), settings: s, hold: nil) == R(alert: true, after: .locked))
        // a break on screen: nothing fires or counts as announced during it; one alert once it's over
        var loudly = s; loudly.sound = "Glass"
        for settings in [s, loudly] {
            n = AgentNotifier()
            assert(n.step([a], now: at(7), settings: settings, hold: .onBreak) == R())
            assert(n.step([a, b], now: at(9), settings: settings, hold: .onBreak) == R(), "nor for one who starts waiting during it")
            assert(n.step([a, b], now: at(12), settings: settings, hold: nil) == R(alert: true, after: .onBreak))
            assert(n.step([a, b], now: at(13), settings: settings, hold: nil) == R(), "once")
        }
        // a wait that hasn't reached 5 minutes when the hold ends still waits its 5 minutes
        n = AgentNotifier()
        assert(n.step([a], now: at(2), settings: s, hold: .locked) == R() && n.step([a], now: at(3), settings: s, hold: nil) == R())
        assert(n.step([a], now: at(5), settings: s, hold: nil) == R(alert: true))

        // the alert switched off, or a longer wait chosen
        var noAlert = s; noAlert.waitAlert = false
        n = AgentNotifier()
        assert(n.step([a], now: at(60), settings: noAlert, hold: nil) == R())
        var slow = s; slow.waitMinutes = 15
        assert(n.step([a], now: at(14), settings: slow, hold: nil) == R() && n.step([a], now: at(15), settings: slow, hold: nil) == R(alert: true))

        // the sound: once as a wait begins, when one is chosen
        var loud = s; loud.sound = "Glass"
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: nil) == R(sound: true))
        assert(n.step([a], now: at(1), settings: loud, hold: nil) == R())
        assert(n.step([a, b], now: at(3), settings: loud, hold: nil) == R(sound: true))
        assert(n.step([a, b], now: at(5), settings: loud, hold: nil) == R(alert: true), "the alert has the system sound: no second one")
        // held, the sound waits: one afterwards for everyone, or none when the alert comes instead
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: .locked) == R())
        assert(n.step([a, b], now: at(3), settings: loud, hold: .locked) == R())
        assert(n.step([a, b], now: at(4), settings: loud, hold: nil) == R(sound: true))
        assert(n.step([a, b], now: at(4.5), settings: loud, hold: nil) == R())
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: .locked) == R())
        assert(n.step([a], now: at(6), settings: loud, hold: nil) == R(alert: true, after: .locked))
        assert(n.step([a], now: at(7), settings: loud, hold: nil) == R())
        // with no sound chosen, a held wait owes none
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: noAlert, hold: .locked) == R() && n.step([a], now: at(1), settings: noAlert, hold: nil) == R())

        // a call (the microphone in use, or a Pulse voice call) holds only the sound: the alert comes on time without
        // its system sound, and the sound chosen plays once the call is over
        for call in [AgentHold.call, .voiceCall] {
            n = AgentNotifier()
            assert(n.step([a], now: at(0), settings: loud, hold: call) == R(), "the sound waits")
            assert(n.step([a, b], now: at(3), settings: loud, hold: call) == R())
            assert(n.step([a, b], now: at(5), settings: loud, hold: call) == R(alert: true, quiet: true), "the alert on time, silent")
            assert(n.step([a, b], now: at(6), settings: loud, hold: call) == R())
            assert(n.step([a, b], now: at(7), settings: loud, hold: nil) == R(sound: true), "the sound once the call is over")
            assert(n.step([a, b], now: at(8), settings: loud, hold: nil) == R(), "once")
        }
        // with no sound chosen the alert still comes, silent, and nothing is owed
        n = AgentNotifier()
        assert(n.step([a], now: at(5), settings: s, hold: .call) == R(alert: true, quiet: true) && n.step([a], now: at(6), settings: s, hold: nil) == R())
        // a call that ends as the alert falls due: the alert, with its system sound, stands for the sound owed
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: .call) == R() && n.step([a], now: at(5), settings: loud, hold: nil) == R(alert: true))
        assert(n.step([a], now: at(6), settings: loud, hold: nil) == R())
        // a lock that held the alert ends during a call: the alert comes then, silent, and says the lock held it
        n = AgentNotifier()
        assert(n.step([a], now: at(6), settings: s, hold: .locked) == R())
        assert(n.step([a], now: at(7), settings: s, hold: .call) == R(alert: true, after: .locked, quiet: true))
        // a call that turns into a lock: the sound still waits, now with the pop-up and the alert, until it unlocks
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: .call) == R() && n.step([a], now: at(5), settings: loud, hold: .locked) == R())
        assert(n.step([a], now: at(6), settings: loud, hold: nil) == R(alert: true, after: .locked))
        // answered during a call: nothing owed
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: .call) == R() && n.step([], now: at(1), settings: loud, hold: .call) == R())
        assert(n.step([], now: at(2), settings: loud, hold: nil) == R())
        // a sound held back belongs to its wait (the review's finding 1): a sounded before the hold, b starts and is
        // answered during it while a still waits; afterwards nothing plays, as b's wait is gone and a's has sounded
        for hold in [AgentHold.call, .locked] {
            n = AgentNotifier()
            assert(n.step([a], now: at(0), settings: loud, hold: nil) == R(sound: true))
            assert(n.step([a, b], now: at(1), settings: loud, hold: hold) == R() && n.step([a], now: at(2), settings: loud, hold: hold) == R())
            assert(n.step([a], now: at(3), settings: loud, hold: nil) == R(), "no second sound for a")
        }
        // and one that is still waiting when the hold ends gets its sound, once
        n = AgentNotifier()
        assert(n.step([a], now: at(0), settings: loud, hold: nil) == R(sound: true) && n.step([a, b], now: at(1), settings: loud, hold: .call) == R())
        assert(n.step([a, b], now: at(2), settings: loud, hold: nil) == R(sound: true) && n.step([a, b], now: at(3), settings: loud, hold: nil) == R())
    }

    /// An idle agent's context, from made-up session data in a scratch home folder.
    static func context() {
        // what the card says
        assert(AgentContext(tokens: 73_060, window: 258_400).text == "Context 28%" && AgentContext(tokens: 184_187, window: 256_000).text == "Context 71%")
        assert(AgentContext(tokens: 300_000, window: 256_000).text == "Context 100%")
        assert(AgentContext(tokens: 113_400, window: nil).text == "Context 113k tokens" && AgentContext(tokens: 1_250_000, window: nil).text == "Context 1.2M tokens")
        assert(AgentContext(tokens: 900, window: nil).text == "Context 900 tokens" && AgentContext(tokens: 5, window: 0).text == "Context 5 tokens")

        let fm = FileManager.default, home = fm.temporaryDirectory.appending(path: "pulse-context-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: home) }
        func write(_ text: String, _ path: String) -> URL {
            let url = home.appending(path: path)
            try! fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try! Data(text.utf8).write(to: url)
            return url
        }
        func idle(_ app: BreakAgent.App, pid: Int32? = 4242, since: Double? = 10, host: String = "") -> BreakAgent {
            BreakAgent(id: "b", app: app, blocked: false, idle: true, host: host, since: since.map(at), pid: pid)
        }
        var open: [String] = []
        let running = AgentContext.Processes(started: { _ in at(0) }, openFiles: { _ in open })
        func read(_ agent: BreakAgent, _ processes: AgentContext.Processes? = nil) -> AgentContext? {
            AgentContext.read(agent, home: home, processes: processes ?? running)
        }

        // Claude Code: the process's own session record, then the end of that session's transcript
        let session = "0f0e0d0c-1111-2222-3333-444455556666"
        let record = write(#"{"pid":4242,"sessionId":"\#(session)","cwd":"/Users/example/code/app","status":"idle"}"#, ".claude/sessions/4242.json")
        let transcript = [
            #"{"type":"user","message":{"role":"user","content":"hello"}}"#,
            #"{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":9,"cache_read_input_tokens":1000,"cache_creation_input_tokens":0,"output_tokens":5}}}"#,
            #"{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":12,"cache_read_input_tokens":80000,"cache_creation_input_tokens":3000,"output_tokens":988}}}"#,
            #"{"type":"assistant","isSidechain":true,"message":{"usage":{"input_tokens":5,"cache_read_input_tokens":999999,"cache_creation_input_tokens":0,"output_tokens":1}}}"#,
            #"{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":0,"output_tokens":0}}}"#,
            #"{"type":"system","subtype":"turn_duration"}"#,
        ].joined(separator: "\n") + "\n"
        let named = write(transcript, ".claude/projects/-Users-example-code-app/\(session).jsonl")
        // the last reply of the main conversation: not a helper's, not a notice without tokens
        assert(read(idle(.claude)) == AgentContext(tokens: 84_000, window: nil))
        // a second copy of the session in another folder: an old one can't be told from the live one, even when one
        // of the two is in the folder named after the working folder
        let stray = write(transcript.replacingOccurrences(of: "80000", with: "70000"), ".claude/projects/old-place/\(session).jsonl")
        assert(read(idle(.claude)) == nil, "the same session's transcript in two folders")
        try! fm.removeItem(at: stray)
        assert(read(idle(.claude)) == AgentContext(tokens: 84_000, window: nil))
        assert(AgentContext.claudeSession(fromRecord: Data(#"{"pid":7,"sessionId":"abc-1"}"#.utf8), pid: 7) == "abc-1")
        assert(AgentContext.claudeContext(Data("not json\n".utf8)) == nil && AgentContext.claudeContext(Data()) == nil)
        // no certain match, nothing shown: the process gone; its number reused by something started after the status;
        // a pane on another Mac; no process or no time in the status; a record that is another process's
        assert(read(idle(.claude), .init(started: { _ in nil }, openFiles: { _ in [] })) == nil)
        assert(read(idle(.claude), .init(started: { _ in at(10.5) }, openFiles: { _ in [] })) == nil)
        assert(read(idle(.claude, host: "studio")) == nil && read(idle(.claude, pid: nil)) == nil && read(idle(.claude, since: nil)) == nil)
        assert(read(idle(.claude, pid: 4243)) == nil, "no record for that process")
        _ = write(#"{"pid":9999,"sessionId":"\#(session)"}"#, ".claude/sessions/4243.json")
        assert(read(idle(.claude, pid: 4243)) == nil, "the record names another process")
        assert(AgentContext.claudeSession(fromRecord: Data(#"{"pid":7,"sessionId":"../../etc/x"}"#.utf8), pid: 7) == nil, "a session id is a file name, never a path")
        // the transcript is found by its session's name when its folder isn't named after the working folder,
        // and not at all when it's in two folders or in none
        try! fm.moveItem(at: named, to: write("", ".claude/projects/renamed/placeholder").deletingLastPathComponent().appending(path: "\(session).jsonl"))
        assert(read(idle(.claude)) == AgentContext(tokens: 84_000, window: nil))
        _ = write(transcript, ".claude/projects/elsewhere/\(session).jsonl")
        assert(read(idle(.claude)) == nil, "two transcripts with one name")
        try! fm.removeItem(at: home.appending(path: ".claude/projects"))
        assert(read(idle(.claude)) == nil)
        _ = record

        // Codex: the session file the process holds open that is the conversation itself, not a helper's thread
        let own = write(#"{"type":"session_meta","payload":{"id":"t1","cwd":"/Users/example/code/app","source":"cli"}}"# + "\n"
            + #"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":50000},"model_context_window":258400}}}"# + "\n"
            + #"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":67285554},"last_token_usage":{"input_tokens":72863,"total_tokens":73060},"model_context_window":258400}}}"# + "\n"
            + #"{"type":"event_msg","payload":{"type":"task_complete","time_to_first_token_ms":7862}}"# + "\n",
            ".codex/sessions/2026/11/12/rollout-a.jsonl").path
        let helper = write(#"{"type":"session_meta","payload":{"id":"t2","parent_thread_id":"t1","source":{"subagent":{}}}}"# + "\n"
            + #"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":999},"model_context_window":258400}}}"# + "\n",
            ".codex/sessions/2026/11/12/rollout-b.jsonl").path
        open = [home.appending(path: ".codex/logs.sqlite").path, helper, own]
        assert(read(idle(.codex)) == AgentContext(tokens: 73_060, window: 258_400))
        let second = write(#"{"type":"session_meta","payload":{"id":"t3","source":"cli"}}"# + "\n", ".codex/sessions/2026/11/12/rollout-c.jsonl").path
        open = [own, second]
        assert(read(idle(.codex)) == nil, "two conversations open in one process: which is the pane's can't be told")
        // an open session file whose first line can't be read (it doesn't end within the first megabyte) might be a
        // second conversation: nothing is shown, whatever the other file says
        let unreadable = write(String(repeating: "x", count: (1 << 20) + 64) + "\n"
            + #"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":11000},"model_context_window":100000}}}"# + "\n",
            ".codex/sessions/2026/11/12/rollout-d.jsonl").path
        open = [own, unreadable]
        assert(read(idle(.codex)) == nil, "one file that can't be told apart")
        open = [unreadable]
        assert(read(idle(.codex)) == nil)
        let notMeta = write(#"{"type":"something_else","payload":{}}"# + "\n", ".codex/sessions/2026/11/12/rollout-e.jsonl").path
        open = [own, notMeta]
        assert(read(idle(.codex)) == nil, "nor when a first line isn't the session's own description")
        assert(AgentContext.codexIsOwnThread(nil) == nil && AgentContext.codexIsOwnThread(Data("{}".utf8)) == nil)
        open = [helper]
        assert(read(idle(.codex)) == nil)
        open = []
        assert(read(idle(.codex)) == nil)
        assert(AgentContext.codexContext(Data(#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#.utf8)) == nil)

        // Grok: signals.json beside the event log the process holds open
        let events = write("{}\n", ".grok/sessions/%2FUsers%2Fexample%2Fcode%2Fapp/s1/events.jsonl").path
        _ = write(#"{"turnCount":7,"contextWindowUsage":71,"contextTokensUsed":184187,"contextWindowTokens":256000}"#, ".grok/sessions/%2FUsers%2Fexample%2Fcode%2Fapp/s1/signals.json")
        open = [home.appending(path: ".grok/logs/unified.jsonl").path, events]
        assert(read(idle(.grok)) == AgentContext(tokens: 184_187, window: 256_000) && read(idle(.grok))?.text == "Context 71%")
        open = [events, write("{}\n", ".grok/sessions/other/s2/events.jsonl").path]
        assert(read(idle(.grok)) == nil, "two sessions open")
        open = [write("{}\n", ".grok/sessions/other/s3/events.jsonl").path]
        assert(read(idle(.grok)) == nil, "no signals file")
        // Antigravity: nothing known to read
        open = [own, events]
        assert(read(idle(.antigravity)) == nil)

        // reading the end of a long file starts at a whole line
        let long = write("first line\nsecond line\nthird line\n", "long.txt")
        assert(AgentContext.tail(long, 15).map { String(decoding: $0, as: UTF8.self) } == "third line\n")
        assert(AgentContext.tail(long, 1000).map { String(decoding: $0, as: UTF8.self) } == "first line\nsecond line\nthird line\n")
        assert(AgentContext.firstLine(long).map { String(decoding: $0, as: UTF8.self) } == "first line" && AgentContext.tail(home.appending(path: "none"), 10) == nil)

        // each idle agent is looked up once for its idle spell, found or not: a miss would otherwise cost megabytes of
        // transcript every half minute while the card is open
        func resting(_ id: String, since: Double? = 10, pid: Int32? = 4242, host: String = "") -> BreakAgent {
            BreakAgent(id: id, app: .claude, blocked: false, idle: true, host: host, since: since.map(at), pid: pid)
        }
        var reads = AgentContext.Reads()
        let all = [resting("a"), resting("b"), resting("far", host: "studio"), resting("no-pid", pid: nil), resting("no-time", since: nil)]
        let firstAsk = reads.wanted(among: all).map(\.id)
        assert(firstAsk == ["a", "b"], "only agents on this Mac with a process and a time: \(firstAsk)")
        reads.read(all[0])   // whether or not a number was found
        assert(reads.covers("a") && !reads.covers("b"))
        let secondAsk = reads.wanted(among: all).map(\.id)
        assert(secondAsk == ["b"], "a miss isn't read again while the agent stays idle: \(secondAsk)")
        reads.read(all[1])
        let thirdAsk = reads.wanted(among: all).map(\.id)
        assert(thirdAsk.isEmpty)
        // it ran and went idle again: a new spell, looked up again; the other one's stays
        let anew = reads.wanted(among: [resting("a", since: 30), resting("b")]).map(\.id)
        assert(anew == ["a"] && !reads.covers("a") && reads.covers("b"))
        // no longer idle: forgotten, and looked up afresh when it rests again
        let afterLeaving = reads.wanted(among: []).map(\.id)
        assert(afterLeaving.isEmpty && !reads.covers("b"))
        let back = reads.wanted(among: [resting("b")]).map(\.id)
        assert(back == ["b"])

        // what macOS says about a process: this check's own
        let me = getpid(), mine = fm.temporaryDirectory.appending(path: "pulse-open-\(UUID().uuidString).txt")
        try! Data("x".utf8).write(to: mine)
        defer { try? fm.removeItem(at: mine) }
        let handle = try! FileHandle(forReadingFrom: mine)
        defer { try? handle.close() }
        let launched = AgentContext.started(me)
        assert(launched != nil && launched! <= Date() && Date().timeIntervalSince(launched!) < 600, "\(String(describing: launched))")
        assert(AgentContext.openFiles(me).contains { $0.hasSuffix(mine.lastPathComponent) }, "the file this check holds open")
        assert(AgentContext.started(Int32.max) == nil && AgentContext.openFiles(Int32.max).isEmpty, "no such process")
    }

    static func settingsAndRex() {
        // off by default; no sound, the alert after 5 minutes, every quiet rule on
        let d = AgentSettings()
        assert(!d.showOnRail && d.sound.isEmpty && d.waitAlert && d.waitMinutes == 5 && d.holdDuringCalls && d.holdWhileLocked)
        assert(AgentSettings.waitChoices.contains(d.waitMinutes))
        var changed = d; changed.showOnRail = true; changed.sound = "Glass"; changed.waitMinutes = 10; changed.holdDuringCalls = false
        assert(try! JSONDecoder().decode(AgentSettings.self, from: JSONEncoder().encode(changed)) == changed)
        // a value this version can't read costs only that value
        let partial = try! JSONDecoder().decode(AgentSettings.self, from: json(#"{"showOnRail":true,"sound":7,"waitMinutes":0,"holdWhileLocked":"no","later":1}"#))
        assert(partial.showOnRail && partial.sound.isEmpty && partial.waitMinutes == 1 && partial.holdWhileLocked)
        assert(try! JSONDecoder().decode(AgentSettings.self, from: json("{}")) == d)
        // a saved state.json that still carries the retired holdWhilePaused key keeps every other value and drops it on re-encode
        let legacy = try! JSONDecoder().decode(
            AgentSettings.self,
            from: json(#"{"showOnRail":true,"sound":"Submarine","waitAlert":false,"waitMinutes":15,"holdWhilePaused":true,"holdDuringCalls":false,"holdWhileLocked":false}"#)
        )
        assert(legacy.showOnRail == true, "expected showOnRail=true, got \(legacy.showOnRail)")
        assert(legacy.sound == "Submarine", "expected sound=Submarine, got \(legacy.sound)")
        assert(legacy.waitAlert == false, "expected waitAlert=false, got \(legacy.waitAlert)")
        assert(legacy.waitMinutes == 15, "expected waitMinutes=15, got \(legacy.waitMinutes)")
        assert(legacy.holdDuringCalls == false, "expected holdDuringCalls=false, got \(legacy.holdDuringCalls)")
        assert(legacy.holdWhileLocked == false, "expected holdWhileLocked=false, got \(legacy.holdWhileLocked)")
        let reencoded = try! JSONSerialization.jsonObject(with: JSONEncoder().encode(legacy)) as! [String: Any]
        assert(reencoded["holdWhilePaused"] == nil, "re-encoded AgentSettings must drop retired holdWhilePaused key: \(reencoded)")

        // without Rex there is no ring, whatever the switch says
        assert(!changed.onRail(rexFound: false) && changed.onRail(rexFound: true) && !d.onRail(rexFound: true))
        // finding Rex: the rex command in a folder Pulse looks in, by file checks alone
        let fm = FileManager.default, home = fm.temporaryDirectory.appending(path: "pulse-agents-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: home) }
        let systemWide = fm.isExecutableFile(atPath: "/opt/homebrew/bin/rex") || fm.isExecutableFile(atPath: "/usr/local/bin/rex")
        assert(RexAgents.executable(home: home) == nil || systemWide)
        let bin = home.appending(path: ".local/bin")
        try! fm.createDirectory(at: bin, withIntermediateDirectories: true)
        try! Data("#!/bin/sh\n".utf8).write(to: bin.appending(path: "rex"))
        assert(RexAgents.executable(home: home) == nil || systemWide, "a file that can't be run isn't Rex")
        try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.appending(path: "rex").path)
        assert(RexAgents.executable(home: home)?.path == bin.appending(path: "rex").path)
    }
}

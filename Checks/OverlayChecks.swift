// Run: swiftc Sources/Pulse/DockGeometry.swift Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Checks/OverlayChecks.swift -o /tmp/pulse-overlay-check && /tmp/pulse-overlay-check
import Foundation
import CoreGraphics
import SwiftUI

@main
enum OverlayChecks {
    /// Which window each part of a ring draws, and what VoiceOver reads for it.
    static func ringChecks() {
        func w(_ id: String, _ p: Double?, _ label: String? = nil, resets: Date? = nil) -> UsageWindow {
            UsageWindow(id: id, label: label ?? id, percentUsed: p, resetsAt: resets)
        }
        let h5 = "session_5h_five_hour", week = "weekly_all_seven_day", fable = "weekly_model_Fable"
        let opus = "weekly_model_seven_day_opus", sonnet = "weekly_model_seven_day_sonnet"
        let argon = "weekly_model_gemini-argon-wtu-weekly"
        let cases: [(String, [UsageWindow], outer: String?, inner: String?, disc: String?)] = [
            ("Ultra today", [w(week, 57), w(fable, 0)], week, fable, nil),
            ("Ultra", [w(week, 40), w(fable, 80)], week, fable, nil),
            ("Max", [w(h5, 10), w(week, 40), w(fable, 80)], h5, week, fable),
            ("Max, Fable at 0 keeps its disc", [w(h5, 10), w(week, 40), w(fable, 0)], h5, week, fable),
            ("Max, idle: a blank 5-hour keeps its slot", [w(h5, nil), w(week, 40), w(fable, 80)], h5, week, fable),
            ("Max, Fable unknown: a blank disc", [w(h5, 10), w(week, 40), w(fable, nil)], h5, week, fable),
            ("weekly, two caps: the fullest first, not the first listed", [w(week, 40), w(opus, 0), w(sonnet, 90)], week, sonnet, opus),
            ("Max, two caps", [w(h5, 10), w(week, 40), w(opus, 0), w(sonnet, 90)], h5, week, sonnet),
            ("unknown isn't zero", [w(week, 40), w(opus, nil), w(sonnet, 0)], week, sonnet, opus),
            ("three caps: the emptiest waits", [w(h5, 10), w(week, 40), w(opus, 0), w(sonnet, 90), w(fable, 5)], h5, week, sonnet),
            ("only an unknown cap holds the slot", [w(week, 40), w(fable, nil)], week, fable, nil),
            ("an unknown weekly keeps its slot", [w(h5, 10), w(week, nil), w(fable, 80)], h5, week, fable),
            ("Antigravity's Gemini pool", [w("gemini-5h", 0), w("gemini-weekly", 1), w(argon, 99)], "gemini-5h", "gemini-weekly", argon),
            ("Antigravity's other pool", [w("3p-5h", 0), w("3p-weekly", 0)], "3p-5h", "3p-weekly", nil),
            ("Grok's products aren't limits", [w("period_all", 61), w("period_GrokBuild", 38), w("period_GrokBot", 23), w("period_GrokChat", 1)], "period_all", nil, nil),
            ("one window", [w("weekly_all", 89)], "weekly_all", nil, nil),
            ("a provider's only limit is monthly", [w("monthly_all", 12)], "monthly_all", nil, nil),
            ("three general limits: the third is the disc", [w("session_5h", 10), w("weekly_all", 30), w("monthly_all", 50)], "session_5h", "weekly_all", "monthly_all"),
            ("no windows", [], nil, nil, nil),
            ("a cap listed first still comes after the general limit", [w(fable, 80), w(week, 40)], week, fable, nil),
        ]
        for (name, windows, outer, inner, disc) in cases {
            assert(windows.outerArc?.id == outer, "\(name): outer \(windows.outerArc?.id ?? "none")")
            assert(windows.innerArc?.id == inner, "\(name): inner \(windows.innerArc?.id ?? "none")")
            assert(windows.disc?.id == disc, "\(name): disc \(windows.disc?.id ?? "none")")
            let drawn = [windows.outerArc?.id, windows.innerArc?.id, windows.disc?.id].compactMap { $0 }
            assert(Set(drawn).count == drawn.count, "\(name) draws a window twice: \(drawn)")
        }

        // A tucked tick turns fully red only for the account's longest limit; a session or a model's cap gets a dot instead.
        assert([w(h5, 10), w(week, 99)].longestLimitSpent, "a spent week")
        assert([w("period_all", 98), w("period_GrokBuild", 40)].longestLimitSpent, "Grok's one limit")
        assert(![w(h5, 100), w(week, 40)].longestLimitSpent, "a spent session isn't the week")
        assert(![w("gemini-5h", 0), w("gemini-weekly", 1), w(argon, 100)].longestLimitSpent, "a model's cap isn't the week")
        assert(![w("period_all", 61), w("period_GrokBuild", 100)].longestLimitSpent, "a product's share isn't the week")
        assert(![w(fable, 100)].longestLimitSpent && ![UsageWindow]().longestLimitSpent, "only a cap, or nothing at all")

        // One ring per pool, in the order reported. A later pool can be switched off; an account with nothing still has its ring.
        func tagged(_ id: String, _ p: Double?, _ pool: String) -> UsageWindow { UsageWindow(id: id, label: id, percentUsed: p, resetsAt: nil, pool: pool) }
        let gemini = [tagged("gemini-5h", 0, "Gemini"), tagged("gemini-weekly", 1, "Gemini"), tagged(argon, 99, "Gemini")]
        let idle = gemini + [tagged("3p-5h", 0, "Claude and GPT"), tagged("3p-weekly", 0, "Claude and GPT")]
        assert(idle.pools.map(\.count) == [3, 2])
        assert(idle.ringPools().map(\.index) == [0, 1], "an unused pool keeps its ring: with what's left on, it reads full")
        assert(idle.ringPools()[0].windows.disc?.id == argon && idle.ringPools()[1].windows.outerArc?.id == "3p-5h")
        let hidden = idle.ringPools { $0 == "Claude and GPT" }
        assert(hidden.map(\.index) == [0], "switched off: no ring")
        assert(idle.ringPools { $0 == "Gemini" }.map(\.index) == [0, 1], "the first pool goes with its account's switch")
        let fullSecond = [tagged("gemini-5h", 0, "Gemini"), tagged("3p-weekly", 99, "Claude and GPT")]
        assert(fullSecond.ringPools { $0 == "Claude and GPT" }.map(\.index) == [0], "a switched-off pool stays off even near its limit")
        assert([UsageWindow]().pools.count == 1 && [UsageWindow]().ringPools().map(\.index) == [0], "no numbers yet: still one ring")
        assert([w("weekly_all", 89)].ringPools { _ in true }.map(\.index) == [0], "no pool named: one ring, nothing to switch off")

        let now = Date(timeIntervalSinceReferenceDate: 800_000_000), soon = now.addingTimeInterval(36 * 60)
        let max = [w(h5, 10, "Current session", resets: soon), w(week, 40, "All models"), w(fable, 80, "Fable")]
        assert(max.spokenValue(remaining: false, now: now) == "Current session 10% used, resets in 36 min; All models 40% used; Fable 80% used")
        assert(max.spokenValue(remaining: true, now: now) == "Current session has 90% left, resets in 36 min; All models has 60% left; Fable has 20% left")
        let grok = [w("period_all", 61, "Credits", resets: soon), w("period_GrokBuild", 38, "Grok Build"), w("period_GrokBot", 23, "GrokBot")]
        assert(grok.spokenValue(remaining: true, now: now) == "Credits has 39% left, resets in 36 min", "products stay on the card")
        let twoFullCaps = [w(h5, 10, "Current session"), w(week, 40, "All models"), w(sonnet, 99, "Sonnet"), w(opus, 98, "Opus")]
        assert(twoFullCaps.spokenValue(remaining: false, now: now) == "Current session 10% used; All models 40% used; Sonnet 99% used, near its limit; Opus 98% used, near its limit",
               "a window the ring doesn't draw is still named when the badge stands for it")
        assert([w(week, nil, "All models", resets: now.addingTimeInterval(-60))].spokenValue(remaining: false, now: now) == "All models reset since the last update")
        assert([w(week, nil, "All models")].spokenValue(remaining: false, now: now).isEmpty)
    }

    static func main() {
        ringChecks()
        // Include a display left of the main screen and one above it.
        for screen in [CGRect(x: 0, y: 25, width: 1440, height: 875),
                       CGRect(x: -1920, y: 0, width: 1920, height: 1080),
                       CGRect(x: 0, y: 1080, width: 1440, height: 900)] {
            for edge in DockEdge.allCases {
                let drop = edge.anchor(of: screen.insetBy(dx: 2, dy: 2))
                assert(DockEdge.nearest(to: drop, in: screen) == edge)
                let collapsed = edge.frame(size: CGSize(width: 68, height: 148), anchor: drop, in: screen)
                let expanded = edge.frame(size: CGSize(width: 440, height: 320), anchor: drop, in: screen)
                assert(screen.contains(collapsed) && screen.contains(expanded))
                assert(edge.anchor(of: collapsed) == edge.anchor(of: expanded))
                for point in [screen.origin, CGPoint(x: screen.maxX, y: screen.maxY)] {
                    let grown = edge.frame(size: expanded.size, anchor: point, in: screen)
                    assert(screen.contains(grown))
                    // Dropped in a corner, the rail grows away from it only, so it shrinks back into the same spot...
                    let small = edge.frame(size: collapsed.size, anchor: point, in: screen)
                    assert(edge.isVertical ? grown.minY == small.minY || grown.maxY == small.maxY
                                           : grown.minX == small.minX || grown.maxX == small.maxX, "\(edge) grows out of its corner")
                    // ...as long as the dropped point is kept: the grown frame's own anchor would move it out of the corner
                    assert(edge.frame(size: collapsed.size, anchor: edge.anchor(of: grown), in: screen) != small)
                }
                assert(edge.isVertical == (edge == .left || edge == .right))
                assert((try! JSONDecoder().decode(DockEdge.self, from: JSONEncoder().encode(edge))) == edge)
            }
        }
        // A throw docks where it is heading; a slow release docks to the nearest edge. The wide screen matters: from its
        // middle the top and bottom are nearer than the sides, so nearest-edge alone turned sideways throws upward.
        for air in [CGRect(x: 0, y: 0, width: 1710, height: 1070), CGRect(x: -1710, y: 400, width: 1710, height: 1070)] {
            let mid = CGPoint(x: air.midX, y: air.midY)
            func lands(_ p: CGPoint, _ dx: CGFloat, _ dy: CGFloat, on current: DockEdge) -> (edge: DockEdge, point: CGPoint, tuck: Bool) {
                DockEdge.landing(from: p, velocity: CGVector(dx: dx, dy: dy), current: current, in: air)
            }
            // a rail from the top, dragged to mid-screen and thrown sideways, reaches the far side, not the top or bottom
            assert(lands(mid, 1500, 200, on: .top).edge == .right, "sideways throw from mid-screen reaches the far side")
            assert(lands(mid, -1500, -200, on: .bottom).edge == .left)
            assert(lands(CGPoint(x: air.maxX - 30, y: mid.y), -900, 120, on: .right).edge == .left, "a rail thrown off the right edge crosses over")
            let up = lands(CGPoint(x: mid.x, y: air.minY + 150), 120, 1500, on: .bottom)
            assert(up.edge == .top, "bottom-to-top throw lands on top")
            assert(up.point.y == air.maxY && abs(up.point.x - (mid.x + 120 * (air.height - 150) / 1500)) < 0.5,
                   "it lands where its path meets the edge")
            assert(lands(CGPoint(x: mid.x, y: air.minY + 150), 0, 120, on: .top).edge == .bottom, "a slow drop stays nearest")
            assert(lands(CGPoint(x: air.maxX - 200, y: mid.y), -150, 0, on: .left).edge == .right)
            let still = lands(CGPoint(x: mid.x + 100, y: air.maxY - 50), 0, 0, on: .right)
            assert(still.edge == .top && still.point == CGPoint(x: mid.x + 100, y: air.maxY - 50))
            assert(lands(CGPoint(x: air.maxX + 40, y: mid.y), 0, 0, on: .right).point.x == air.maxX, "a release past the edge stays on the screen")
            // Slow drops use diagonal zones: each edge owns the triangle between it and the screen's centre, so a rail drawn
            // in from a side goes back to it until past the centre line (at mid-height), however wide the screen.
            for h in [0.35, 0.5, 0.65] as [CGFloat] {
                let y = air.minY + air.height * h
                assert(lands(CGPoint(x: air.maxX - air.width * 0.3, y: y), 40, 0, on: .right).edge == .right, "30% in from the right at \(h) docks right")
                assert(lands(CGPoint(x: air.minX + air.width * 0.3, y: y), -40, 0, on: .left).edge == .left, "30% in from the left at \(h) docks left")
            }
            assert(lands(CGPoint(x: air.maxX - air.width * 0.6, y: mid.y), 0, 0, on: .right).edge == .left, "60% in from the right docks left")
            assert(lands(CGPoint(x: mid.x, y: air.maxY - air.height * 0.1), 0, 0, on: .right).edge == .top, "near the top centre docks top")
            assert(lands(CGPoint(x: mid.x + 200, y: air.minY + air.height * 0.1), 0, 0, on: .left).edge == .bottom)
            // Sliding the rail along its own edge and letting go while moving is a reposition: it keeps the edge and coasts.
            let slid = lands(CGPoint(x: air.maxX - 60, y: mid.y), 150, -1500, on: .right)
            assert(slid.edge == .right && abs(slid.point.y - (mid.y - 150)) < 0.5, "a fast slide down the right edge stays right")
            assert(lands(CGPoint(x: mid.x, y: air.maxY - 80), 1800, -300, on: .top).edge == .top, "a slide along the top stays on top")
            assert(lands(CGPoint(x: air.maxX - 60, y: mid.y), 150, -1500, on: .top).edge == .bottom, "the same throw near another edge goes where it heads")
            assert(lands(CGPoint(x: air.maxX - 300, y: mid.y), 150, -1500, on: .right).edge == .bottom, "pulled out of its edge, it is thrown")
        }
        // Tuck: a fast throw into the edge the rail is on, released near it, tucks the rail. An ordinary drop near the
        // edge, a slide along it, a throw from further out, toward another edge or away never does. Rotated to all edges.
        for (edge, near, into, along) in [(DockEdge.right, CGPoint(x: 1650, y: 500), CGVector(dx: 1, dy: 0), CGVector(dx: 0, dy: 1)),
                                          (.left, CGPoint(x: 60, y: 500), CGVector(dx: -1, dy: 0), CGVector(dx: 0, dy: 1)),
                                          (.top, CGPoint(x: 800, y: 1010), CGVector(dx: 0, dy: 1), CGVector(dx: 1, dy: 0)),
                                          (.bottom, CGPoint(x: 800, y: 60), CGVector(dx: 0, dy: -1), CGVector(dx: 1, dy: 0))] {
            let air = CGRect(x: 0, y: 0, width: 1710, height: 1070)
            func v(_ i: CGFloat, _ a: CGFloat) -> CGVector { CGVector(dx: into.dx * i + along.dx * a, dy: into.dy * i + along.dy * a) }
            assert(edge.tucks(from: near, velocity: v(1500, 300), in: air), "\(edge): a throw into its own edge tucks")
            assert(!edge.tucks(from: near, velocity: v(150, 0), in: air), "\(edge): an ordinary drop near the edge doesn't")
            assert(!edge.tucks(from: near, velocity: v(300, 1500), in: air), "\(edge): a slide along the edge doesn't")
            assert(!edge.tucks(from: near, velocity: v(-1500, 0), in: air), "\(edge): a throw away from the edge doesn't")
            let far = CGPoint(x: near.x - into.dx * 300, y: near.y - into.dy * 300)
            assert(!edge.tucks(from: far, velocity: v(1500, 0), in: air), "\(edge): a throw from 300 pt out re-docks instead")
            for other in DockEdge.allCases where other != edge {
                assert(!other.tucks(from: near, velocity: v(1500, 300), in: air), "\(edge): only the rail's own edge tucks")
            }
            // the tucked frame leaves exactly 7 pt of the rail (12 pt inside its frame) on screen, at the same spot along the edge
            let docked = edge.frame(size: edge.isVertical ? CGSize(width: 68, height: 228) : CGSize(width: 228, height: 68), anchor: near, in: air)
            let tucked = edge.tucked(docked, in: air)
            let rail = tucked.insetBy(dx: 12, dy: 12)
            assert(rail.intersection(air).width * rail.intersection(air).height == 7 * (edge.isVertical ? rail.height : rail.width),
                   "\(edge): 7 pt of the rail stay on screen, got \(rail.intersection(air))")
            assert(edge.isVertical ? tucked.midY == docked.midY : tucked.midX == docked.midX, "\(edge): tucking keeps its spot along the edge")
            // a break's countdown beside the rail makes the frame thicker inward: the rail's outer side, and so the sliver, stay put
            let thick = edge.frame(size: edge.isVertical ? CGSize(width: 330, height: 228) : CGSize(width: 228, height: 241), anchor: near, in: air)
            let thickTucked = edge.tucked(thick, in: air)
            assert(edge.anchor(of: thickTucked) == edge.anchor(of: tucked), "\(edge): the tucked outer edge doesn't depend on what's beside the rail")
        }
        // Real drags recorded on a 1710 x 1107 pt screen (menu bar 34 pt, Dock hidden): the last
        // 100 ms of each (time, x, y with y up) and the edge it started on. Before the pinned rule, every tuck here failed,
        // and the 19.37 s drag, slid sideways along the bottom, went to the left edge instead.
        let display = CGRect(x: 0, y: 0, width: 1710, height: 1107), usable = CGRect(x: 0, y: 0, width: 1710, height: 1073)
        let recorded: [(DockEdge, String, [(Double, CGFloat, CGFloat)])] = [
            (.top, "right", [(2.422, 1177, 561), (2.442, 1190, 557), (2.454, 1199, 555), (2.471, 1205, 554), (2.488, 1209, 554), (2.504, 1213, 553), (2.522, 1213, 553)]),
            (.right, "tuck", [(5.172, 1710, 654), (5.189, 1710, 668), (5.204, 1710, 672), (5.221, 1710, 669), (5.238, 1710, 660), (5.254, 1710, 651), (5.270, 1710, 643), (5.271, 1710, 643)]),
            (.right, "top", [(7.356, 1609, 636), (7.371, 1570, 658), (7.389, 1525, 688), (7.405, 1478, 723), (7.421, 1439, 754), (7.439, 1412, 776), (7.455, 1395, 789), (7.455, 1395, 789)]),
            (.top, "tuck", [(10.256, 1030, 998), (10.271, 1030, 1027), (10.288, 1030, 1070), (10.306, 1030, 1107), (10.326, 1033, 1107), (10.338, 1043, 1107), (10.354, 1060, 1107), (10.355, 1060, 1107)]),
            (.top, "left", [(13.854, 328, 695), (13.872, 123, 690), (13.889, 0, 671), (13.908, 0, 645), (13.922, 0, 627), (13.938, 0, 618), (13.939, 0, 618)]),
            (.left, "tuck", [(16.105, 0, 669), (16.122, 0, 662), (16.138, 0, 652), (16.155, 0, 645), (16.172, 0, 640), (16.188, 0, 636), (16.188, 0, 636)]),
            (.left, "tuck", [(17.570, 0, 612), (17.620, 0, 605), (17.638, 0, 598), (17.656, 0, 593), (17.656, 0, 593)]),
            (.left, "bottom", [(19.820, 656, 0), (19.838, 650, 0), (19.855, 647, 0), (19.904, 647, 0)]),
            (.left, "bottom", [(22.471, 537, 0), (22.506, 539, 0), (22.524, 545, 0), (22.539, 551, 0), (22.555, 551, 0)]),
            (.bottom, "tuck", [(25.388, 547, 0), (25.404, 549, 0), (25.405, 549, 0)]),
        ]
        for (current, want, samples) in recorded {
            var hand = ThrowTracker()
            for (t, x, y) in samples { hand.add(CGPoint(x: x, y: y), at: t) }
            let (t, x, y) = samples.last!
            let got = DockEdge.landing(from: CGPoint(x: x, y: y), velocity: hand.velocity(at: t), current: current, in: usable, display: display)
            assert(want == "tuck" ? got.tuck && got.edge == current : !got.tuck && got.edge.rawValue == want,
                   "the recorded drag at \(samples[0].0) s from \(current): wanted \(want), got \(got)")
        }
        // Pinned against another edge, the rail docks there; pinned against its own, it tucks; anywhere short of the
        // display's edge, slow, it docks as before.
        for edge in DockEdge.allCases {
            let onEdge = edge.anchor(of: display)
            for other in DockEdge.allCases {
                let got = DockEdge.landing(from: onEdge, velocity: .zero, current: other, in: usable, display: display)
                assert(got.edge == edge && got.tuck == (other == edge), "pinned at \(edge) from \(other): \(got)")
            }
            let short = edge.anchor(of: usable.insetBy(dx: 30, dy: 30))
            assert(!DockEdge.landing(from: short, velocity: .zero, current: edge, in: usable, display: display).tuck)
        }
        // Pushed into a corner, it docks there on its own edge (or the corner's first, coming from elsewhere) and never
        // tucks: the owner's throw into the top-right at 1710,1107 from the top tucked it out of sight.
        let corners: [(CGPoint, Set<DockEdge>)] = [(CGPoint(x: 0, y: 0), [.left, .bottom]), (CGPoint(x: 1710, y: 0), [.right, .bottom]),
                                                   (CGPoint(x: 0, y: 1107), [.left, .top]), (CGPoint(x: 1710, y: 1107), [.right, .top])]
        for (corner, edges) in corners {
            for current in DockEdge.allCases {
                let got = DockEdge.landing(from: corner, velocity: .zero, current: current, in: usable, display: display)
                assert(!got.tuck && edges.contains(got.edge) && (!edges.contains(current) || got.edge == current),
                       "pushed into \(corner) from \(current): \(got)")
            }
        }
        let owners = DockEdge.landing(from: CGPoint(x: 1710, y: 1107), velocity: CGVector(dx: 1461, dy: 0), current: .top, in: usable, display: display)
        assert(owners.edge == .top && !owners.tuck, "the owner's corner throw: \(owners)")
        // Pushed into the menu bar short of the display's top (a recorded push stopped at 1104 of 1107): 8 pt past
        // the usable screen is a push too. From another edge it docks there instead.
        assert(DockEdge.landing(from: CGPoint(x: 1118, y: 1104), velocity: .zero, current: .top, in: usable, display: display).tuck)
        let intoMenuBar = DockEdge.landing(from: CGPoint(x: 900, y: 1084), velocity: .zero, current: .left, in: usable, display: display)
        assert(intoMenuBar.edge == .top && !intoMenuBar.tuck)
        assert(!DockEdge.landing(from: CGPoint(x: 900, y: 1078), velocity: .zero, current: .top, in: usable, display: display).tuck,
               "5 pt into the menu bar is still an ordinary drop")
        // Already pulling away from the edge at release, it isn't a push.
        assert(!DockEdge.landing(from: CGPoint(x: 1710, y: 500), velocity: CGVector(dx: -900, dy: 0), current: .right, in: usable,
                                 display: display).tuck)
        // Sliding along the edge with the pointer pinned against it is still a push: three of the recorded tucks above slid at
        // about 330-430 pt/s, so a rule that checks for a slide first would lose them.
        // Speed comes from the drag's last moments: a pause before letting go is a drop, not a throw.
        var throwing = ThrowTracker()
        for i in 0...20 { throwing.add(CGPoint(x: 100 + 10 * CGFloat(i), y: 500), at: 1 + 0.008 * Double(i)) }
        let flung = throwing.velocity(at: 1.16)
        assert(abs(flung.dx - 1250) < 1 && flung.dy == 0, "10 pt every 8 ms is 1250 pt/s, got \(flung)")
        throwing.add(CGPoint(x: 300, y: 500), at: 1.3)
        assert(throwing.velocity(at: 1.3) == .zero, "held still for 140 ms before release")
        assert(ThrowTracker().velocity(at: 5) == .zero)
        // Each spring settles on its spot, and a hard throw never carries the rail through the screen edge.
        for name in ["snappy", "smooth", "bouncy"] {
            for (edge, from, v) in [(DockEdge.right, CGPoint(x: 900, y: 500), CGVector(dx: 4000, dy: 300)),
                                    (.top, CGPoint(x: 900, y: 100), CGVector(dx: -200, dy: 3000)),
                                    (.left, CGPoint(x: 60, y: 500), CGVector(dx: 0, dy: -1500)), (.bottom, CGPoint(x: 900, y: 40), .zero)] {
                let target = edge.frame(size: CGSize(width: 68, height: 148), anchor: edge.anchor(of: CGRect(x: 0, y: 0, width: 1710, height: 1070)),
                                        in: CGRect(x: 0, y: 0, width: 1710, height: 1070))
                var glide = RailGlide(center: AnimatablePair(from.x, from.y), velocity: AnimatablePair(v.dx, v.dy), target: target,
                                      edge: edge, spring: railSpring(name))
                func beyond() -> CGFloat {
                    switch edge {
                    case .right: glide.center.first - target.midX
                    case .left: target.midX - glide.center.first
                    case .top: glide.center.second - target.midY
                    case .bottom: target.midY - glide.center.second
                    }
                }
                let wall = max(16, beyond())   // a rail released past the wall only eases back from there
                var settled = false
                while !settled {
                    settled = glide.step(1.0 / 120)
                    assert(beyond() <= wall + 0.001, "\(name) \(edge): \(beyond()) pt through the wall")
                }
                assert(glide.elapsed < 1.5, "\(name) \(edge) took \(glide.elapsed) s")
                assert(abs(glide.center.first - target.midX) < 0.5 && abs(glide.center.second - target.midY) < 0.5)
            }
        }
        // A tuck slides in on its own spring, without bouncing back out of the edge (the sliver would bob).
        let tuckTarget = DockEdge.right.tucked(CGRect(x: 1638, y: 400, width: 68, height: 228), in: CGRect(x: 0, y: 0, width: 1710, height: 1070))
        var tucking = RailGlide(center: AnimatablePair(1672, 514), velocity: AnimatablePair(0, 0), target: tuckTarget, edge: .right,
                                spring: tuckSpring)
        var furthest = tucking.center.first
        while !tucking.step(1.0 / 120) {
            assert(tucking.center.first >= furthest - 0.01, "a tuck never comes back out: \(tucking.center.first) after \(furthest)")
            furthest = max(furthest, tucking.center.first)
        }
        assert(tucking.elapsed < 1)
        // A fast tuck (a sliver pulled out and flicked straight back, up to the 3200 pt/s cap) stops at its tucked spot and
        // never goes further in: the 7 pt sliver must not vanish. A 3200 pt/s tuck overshot by 16 pt before this. Every edge.
        let tuckScreen = CGRect(x: 0, y: 0, width: 1710, height: 1070)
        for edge in DockEdge.allCases {
            let size = edge.isVertical ? CGSize(width: 84, height: 262) : CGSize(width: 262, height: 84)
            let docked = edge.frame(size: size, anchor: edge.anchor(of: tuckScreen.insetBy(dx: 0, dy: 300)), in: tuckScreen)
            let spot = edge.tucked(docked, in: tuckScreen)
            let push = CGVector(dx: edge == .right ? 3200 : edge == .left ? -3200 : 0, dy: edge == .top ? 3200 : edge == .bottom ? -3200 : 0)
            var flick = RailGlide(center: AnimatablePair(docked.midX, docked.midY), velocity: AnimatablePair(push.dx, push.dy),
                                  target: spot, edge: edge, spring: tuckSpring, slack: 0)
            func depth() -> CGFloat { edge.into(CGVector(dx: flick.center.first - spot.midX, dy: flick.center.second - spot.midY)) }
            var done = false
            while !done {
                done = flick.step(1.0 / 120)
                assert(depth() <= 0.001, "\(edge): a fast tuck went \(depth()) pt past its spot")
            }
            assert(abs(depth()) < 0.5 && flick.elapsed < 1, "\(edge): settles on its spot")
        }
        // Minimized mid-morph (a countdown holds its box about a second): the glide leaves from the rail's own spot in the
        // box and slides into its tucked spot, on every edge. The tucked spot lies outside the box, so a glide that started
        // from the box kept the box as its target and landed back on it at the first frame, untucked.
        for edge in DockEdge.allCases {
            let size = edge.isVertical ? CGSize(width: 84, height: 262) : CGSize(width: 262, height: 84)
            let anchor = CGPoint(x: tuckScreen.midX, y: tuckScreen.midY)
            let docked = edge.frame(size: size, anchor: anchor, in: tuckScreen)
            let room = edge.isVertical ? CGSize(width: docked.width + 420, height: tuckScreen.height)
                                       : CGSize(width: tuckScreen.width, height: docked.height + 420)
            let morph = MorphPlacement()
            assert(morph.shown(size, panel: docked) == docked, "\(edge): no morph, the panel is where the rail is")
            morph.dock = (edge, anchor, tuckScreen, edge.frame(size: room, anchor: anchor, in: tuckScreen))
            let start = morph.shown(size, panel: morph.dock!.box), spot = edge.tucked(start, in: tuckScreen)
            assert(start == docked && !morph.dock!.box.contains(spot), "\(edge): the glide leaves from the rail, for a spot out of the box")
            var tuck = RailGlide(center: AnimatablePair(start.midX, start.midY), velocity: AnimatablePair(0, 0),
                                 target: spot, edge: edge, spring: tuckSpring, slack: 0)
            var frames = 0
            while !tuck.step(1.0 / 120) { frames += 1 }
            assert(frames > 1 && abs(tuck.center.first - spot.midX) < 0.5 && abs(tuck.center.second - spot.midY) < 0.5,
                   "\(edge): slides into its tucked spot")
        }
        // Released hanging past the edge (the pointer at the screen's bottom, a tall rail below it), the rail eases back in:
        // the wall starts where the rail is instead of snapping it 64 pt in one frame, as it did before this.
        let bottomSpot = CGRect(x: 442, y: 4, width: 262, height: 84)
        var hanging = RailGlide(center: AnimatablePair(652, -34), velocity: AnimatablePair(217, 0), target: bottomSpot, edge: .bottom,
                                spring: railSpring("bouncy"))
        var last = hanging.center, settledHanging = false
        while !settledHanging {
            settledHanging = hanging.step(1.0 / 120)
            assert(hypot(hanging.center.first - last.first, hanging.center.second - last.second) < 12, "no jump: \(last) -> \(hanging.center)")
            last = hanging.center
        }
        assert(abs(hanging.center.second - bottomSpot.midY) < 0.5 && hanging.elapsed < 1.5)
        // The docking display is found from the rail's own band, never from where most of the panel lies: tucked at the
        // edge display A shares with B, 49 pt of the 84 pt panel sit on B, yet it belongs to A. Docked, the same.
        let displayA = CGRect(x: 0, y: 0, width: 1710, height: 1107), displayB = CGRect(x: 1710, y: 0, width: 1920, height: 1080)
        let dockedOnA = DockEdge.right.frame(size: CGSize(width: 84, height: 262), anchor: CGPoint(x: 1710, y: 500), in: displayA)
        for frame in [dockedOnA, DockEdge.right.tucked(dockedOnA, in: displayA)] {
            let point = DockEdge.right.railPoint(of: frame)
            assert(displayA.contains(point) && !displayB.contains(point), "the rail's band is on A: \(point) for \(frame)")
        }
        let tuckedLeftOfB = DockEdge.left.tucked(DockEdge.left.frame(size: CGSize(width: 330, height: 262), anchor: CGPoint(x: 1710, y: 500),
                                                                     in: displayB), in: displayB)
        assert(displayB.contains(DockEdge.left.railPoint(of: tuckedLeftOfB)), "a thicker frame (a countdown inside) doesn't change it")
        // What stays visible: a rail at rest or tucked shows only on its docking display's usable area; dragged freely it
        // shows wherever a display's usable area is (across a shared edge, on both); entirely off them, nothing.
        let crossing = CGRect(x: 1680, y: 400, width: 84, height: 262)
        assert(visibleParts(of: crossing, in: [displayA]) == [CGRect(x: 1680, y: 400, width: 30, height: 262)])
        assert(visibleParts(of: crossing, in: [displayA, displayB])?.count == 2, "dragged across the shared edge: drawn on both")
        assert(visibleParts(of: dockedOnA, in: [displayA]) == nil, "fully on its display: no mask")
        assert(visibleParts(of: CGRect(x: 2000, y: 400, width: 84, height: 262), in: [displayA]) == [], "off its display: hidden, not unmasked")
        // The mask keeps those parts measured from the panel's top (its view is flipped), within the panel's own size: a top
        // tuck keeps its bottom 35 pt (the 7 pt sliver among them), a right tuck its left 35 pt, a bottom tuck its top.
        let usableAir = CGRect(x: 0, y: 0, width: 1710, height: 1073)
        let topTuck = CGRect(x: 1398, y: 1038, width: 308, height: 84), rightTuck = CGRect(x: 1675, y: 424, width: 84, height: 232)
        assert(visibleParts(of: topTuck, in: [usableAir])!.map { flippedRect(of: $0, in: topTuck) } == [CGRect(x: 0, y: 49, width: 308, height: 35)])
        assert(visibleParts(of: rightTuck, in: [usableAir])!.map { flippedRect(of: $0, in: rightTuck) } == [CGRect(x: 0, y: 0, width: 35, height: 232)])
        // A hover's morph: in the box, each size sits at its own docked spot. At rest (the panel fitting it) that is the
        // panel's origin, so ending a morph moves nothing; mid-edge the rail grows both ways about its middle, in a
        // corner only away from it.
        let small = CGSize(width: 84, height: 308), big = CGSize(width: 116, height: 489)
        for edge in [DockEdge.right, .left] {
            for (anchor, end) in [(CGPoint(x: 0, y: 536), "middle"), (CGPoint(x: 0, y: 0), "bottom"), (CGPoint(x: 0, y: 1073), "top")] {
                let at = CGPoint(x: edge == .right ? 1710 : 0, y: anchor.y)
                let rest = edge.frame(size: small, anchor: at, in: usableAir)
                assert(dockedOrigin(of: small, edge: edge, anchor: at, bounds: usableAir, in: rest) == .zero, "\(edge) \(end): a fitted panel")
                let box = edge.frame(size: CGSize(width: 84 + 420, height: 1073), anchor: at, in: usableAir)
                let a = dockedOrigin(of: small, edge: edge, anchor: at, bounds: usableAir, in: box)
                let b = dockedOrigin(of: big, edge: edge, anchor: at, bounds: usableAir, in: box)
                assert(edge == .right ? a.x + 84 == b.x + 116 : a.x == b.x, "\(edge) \(end): the outer side stays on the edge")
                switch end {
                case "middle": assert(a.y + 154 == b.y + 244.5, "grows both ways about its middle")
                case "bottom": assert(a.y + 308 == b.y + 489, "grows up from the bottom corner")
                default: assert(a.y == b.y, "grows down from the top corner")
                }
            }
        }
        let bottomTuck = CGRect(x: 700, y: -49, width: 308, height: 84)
        assert(visibleParts(of: bottomTuck, in: [usableAir])!.map { flippedRect(of: $0, in: bottomTuck) } == [CGRect(x: 0, y: 0, width: 308, height: 35)])
        // After a glide lands, the pointer decides what hover missed while it moved (exits during a glide are dropped).
        // Left during a peek: the peek ends. Still on the peeked rail: it counts as hovered. A tucked sliver never expands,
        // and a card that holds the keyboard keeps the rail out: the pet's, or the agents card its shortcut opened on
        // a tucked rail, where the pointer is nowhere near (it used to close as the rail landed).
        assert(hoverAfterLanding(pointerInside: false, tuckedAway: false, keyboardCard: false) == .collapse)
        assert(hoverAfterLanding(pointerInside: true, tuckedAway: false, keyboardCard: false) == .hover)
        assert(hoverAfterLanding(pointerInside: true, tuckedAway: true, keyboardCard: false) == .leave)
        assert(hoverAfterLanding(pointerInside: false, tuckedAway: false, keyboardCard: true) == .leave)
        // A rest on a tucked rail's sliver slides it out only if the pointer stays on the sliver. Passing over it to the
        // agents pop-up beside it, which is still inside the panel when the rest is over, isn't a rest: before, the end
        // of the rest asked only whether the pointer was in the panel, and the rail came out under the pop-up.
        var rest = SliverRest()
        let t = Date()
        assert(rest.pointer(onSliver: true, at: t), "on the sliver: a rest begins")
        let began = rest.began!
        assert(!rest.pointer(onSliver: true, at: t + 0.1), "moving on the sliver: the same rest")
        assert(!rest.pointer(onSliver: false, at: t + 0.2), "on to the pop-up")
        assert(!rest.lasted(since: began), "a quick pass over the sliver doesn't slide the rail out")
        assert(rest.pointer(onSliver: true, at: t + 0.3), "back on the sliver: a new rest, timed from now")
        assert(!rest.lasted(since: began) && rest.lasted(since: rest.began!))
        var dwell = SliverRest()
        _ = dwell.pointer(onSliver: true, at: t)
        _ = dwell.pointer(onSliver: true, at: t + 0.2)
        assert(dwell.lasted(since: t), "a full rest on the sliver does")
        _ = dwell.pointer(onSliver: false, at: t + 0.5)
        assert(dwell.began == nil, "out of the panel: no rest under way")
        // Two full rests in a row, the rail out and back between them. While it's out the pointer's moves aren't the
        // sliver's, so its leaving may never reach the rest; the first rest is used up as it ends, and the second
        // times its own. Before, the first one's start stayed, and the second rest never began.
        var twice = SliverRest()
        assert(twice.pointer(onSliver: true, at: t))
        assert(twice.lasted(since: t), "the first rest slides the rail out")
        let back = t + 3
        assert(twice.pointer(onSliver: true, at: back), "the pointer back on the sliver after the retuck: a second rest")
        assert(twice.lasted(since: back), "and it slides the rail out too")
        assert(!twice.lasted(since: back), "a rest is used once")
        // A card that held the keyboard closes (the pet's, or the agents card its shortcut opened): the keyboard goes
        // back to the app that lent it, by name. Deactivating Pulse alone left Pulse in front, for both cards.
        assert(keyboardAfterCard(pulseActive: true, otherCardHolds: false, ownWindowIsKey: false, lenderRunning: true) == .lender)
        assert(keyboardAfterCard(pulseActive: true, otherCardHolds: false, ownWindowIsKey: false, lenderRunning: false) == .deactivate,
               "the app that lent it has quit: Pulse just steps back")
        assert(keyboardAfterCard(pulseActive: false, otherCardHolds: false, ownWindowIsKey: false, lenderRunning: true) == .nothing,
               "a click in another app already took the keyboard")
        assert(keyboardAfterCard(pulseActive: true, otherCardHolds: true, ownWindowIsKey: false, lenderRunning: true) == .nothing,
               "the other card is open and keeps it")
        assert(keyboardAfterCard(pulseActive: true, otherCardHolds: false, ownWindowIsKey: true, lenderRunning: true) == .nothing,
               "a click went to Settings: it keeps the keyboard")
        // The short card leaves transparent window space above and below it.
        // Rotate the layout to exercise the same dismissal rules on all four edges.
        for turns in 0..<4 {
            let rotation = CGAffineTransform(rotationAngle: CGFloat(turns) * .pi / 2)
            let bounds = CGRect(x: 0, y: 0, width: 449, height: 323).applying(rotation)
            let rail = CGRect(x: 350, y: 12, width: 76, height: 300).applying(rotation)
            let card = CGRect(x: 12, y: 100, width: 320, height: 110).applying(rotation)
            for point in [CGPoint(x: 380, y: 155), CGPoint(x: 100, y: 155)] {
                assert(!overlayClickIsOutside(point.applying(rotation), in: bounds, rail: rail, card: card))
            }
            for point in [CGPoint(x: 100, y: 40), CGPoint(x: 100, y: 270)] {
                assert(overlayClickIsOutside(point.applying(rotation), in: bounds, rail: rail, card: card))
            }
            let gap = CGPoint(x: 340, y: 155).applying(rotation)
            assert(overlayClickIsOutside(gap, in: bounds, rail: rail, card: card))
            assert(overlayClickIsOutside(CGPoint(x: 100, y: 155).applying(rotation), in: bounds, rail: rail,
                                        card: nil))
            let activationClick = CGPoint(x: -1258, y: 762).applying(rotation)
            assert(!overlayClickIsOutside(activationClick, in: bounds, rail: rail, card: card))
        }
        // Reset labels: relative under a day, weekday under six days, weekday plus date beyond.
        let now = Date(timeIntervalSinceReferenceDate: 800_000_000)
        assert(resetLabel(now.addingTimeInterval(-1), now: now) == "Resetting…")
        assert(resetLabel(now.addingTimeInterval(5 * 60 + 10), now: now) == "Resets in 5 min")
        assert(resetLabel(now.addingTimeInterval(5 * 60 + 40), now: now) == "Resets in 6 min", "rounded, not cut off")
        assert(resetLabel(now.addingTimeInterval(10), now: now) == "Resets in 1 min", "never 0 min")
        assert(resetLabel(now.addingTimeInterval(59 * 60 + 50), now: now) == "Resets in 1h 0m", "never 60 min")
        assert(resetLabel(now.addingTimeInterval(2 * 3600 + 38 * 60 + 10), now: now) == "Resets in 2h 38m")
        // One reset, with the server's wobble either side of the minute, reads as one time (seen as 5:59 and 6:00 on one card).
        let onTheMinute = Date(timeIntervalSinceReferenceDate: 800_259_240)
        let wobbles = [-0.361, 0.484].map { resetLabel(onTheMinute.addingTimeInterval($0), now: now) }
        assert(wobbles[0] == wobbles[1], "\(wobbles)")
        assert(wobbles[0] == resetLabel(onTheMinute, now: now) && wobbles[0].contains(onTheMinute.formatted(.dateTime.hour().minute())))
        let soon = now.addingTimeInterval(3 * 86400), nextWeek = now.addingTimeInterval(7 * 86400 - 60)
        assert(!resetLabel(soon, now: now).contains(soon.formatted(.dateTime.month())), "under six days: weekday only")
        assert(resetLabel(nextWeek, now: now).contains(nextWeek.formatted(.dateTime.day())), "a week out names the date")
        assert(resetLabel(nextWeek, now: now).contains(nextWeek.formatted(.dateTime.hour().minute())), "time follows the locale")
        // The pet's transcript: content growing, twice in a row, keeps a reader at the bottom following; their own scroll decides.
        var following = true
        following = transcriptFollows(following, oldOffset: 740, offset: 740, visible: 260, content: 1100)
        following = transcriptFollows(following, oldOffset: 740, offset: 740, visible: 260, content: 1200)
        assert(following, "successive content growth keeps following")
        following = transcriptFollows(following, oldOffset: 940, offset: 600, visible: 260, content: 1200)
        assert(!following, "scrolling up stops following")
        following = transcriptFollows(following, oldOffset: 600, offset: 600, visible: 260, content: 1300)
        assert(!following, "new text never pulls back a reader who scrolled up")
        following = transcriptFollows(following, oldOffset: 600, offset: 1040, visible: 260, content: 1300)
        assert(following, "back at the bottom, it follows again")
        // Beside the rail: a card's middle and the break countdown's land on their own items (measured from the rail's
        // middle), within the rail's length, the countdown always past the card.
        let short: CGFloat = 238, cup: CGFloat = 91   // three small rings and the cup, 28 pt from the rail's end
        assert(besideRail(short, card: nil, countdown: (52, cup)) == (0, 91), "the countdown lines up with the cup")
        assert(besideRail(short, card: nil, countdown: (52, nil)) == (0, 0), "no cup on the rail: its middle")
        assert(besideRail(short, card: nil, countdown: (165, cup)) == (0, 36.5), "a wide one stops at the rail's end")
        assert(besideRail(117, card: nil, countdown: (165, 30)) == (0, 0), "wider than the rail: centred on it")
        assert(besideRail(340, card: (110, -132), countdown: nil) == (-115, 0), "a card alone, as before")
        assert(besideRail(340, card: (110, 40), countdown: nil) == (40, 0))
        assert(besideRail(340, card: (400, -132), countdown: nil) == (0, 0))
        // both: stacked, card first; each moves only away from the other
        let both = besideRail(short, card: (52, -91), countdown: (52, cup))
        assert(both == (-60, 60) && -31 + both.card == -91 && 31 + both.countdown == cup, "each at its own item")
        let tall = besideRail(short, card: (300, -91), countdown: (52, cup))
        assert(tall == (0, 0), "no room to move: the stack as it is")
        let low = besideRail(340, card: (110, 90), countdown: (52, 132))
        assert(low.card == 0 && low.countdown == 72, "a card low on the rail stays clear of the countdown")
        print("Overlay checks passed: docking, throws, tucks, glides, expansion, displays, persistence, pop-out dismissal, what's beside the rail, reset labels and transcript following")
    }
}

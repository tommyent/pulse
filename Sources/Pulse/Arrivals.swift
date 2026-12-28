import Foundation

/// What needs you on a ring (the Inbox's waiting threads, the agents' waits and failures), by key, so the ring can
/// pulse when something joins: `update` says whether a key is new since the last reading. A nil reading (the source
/// can't be read just now) keeps the last one, so a reconnect doesn't count everything again.
struct Arrivals {
    private var last: Set<String> = []

    mutating func update(_ now: Set<String>?) -> Bool {
        guard let now else { return false }
        defer { last = now }
        return !now.isSubset(of: last)
    }

    /// How long a ring pulses after an arrival before it's solid again: moving all day would cost CPU all day.
    static let length: TimeInterval = 15
    static let period: TimeInterval = 1.5

    /// How far the pulse has swelled `t` seconds after the arrival: from 0 up to 1 and back each `period`, and 0
    /// outside `length`, which is whole periods so it ends at rest.
    static func swell(at t: TimeInterval) -> Double {
        guard t > 0, t < length else { return 0 }
        return (1 - cos(2 * .pi * t / period)) / 2
    }
}

/// How much of the rail shows (right-click it to choose). Unset, it's small until the pointer is over it.
enum RailView: String, Codable { case single, expanded }

/// The rings on the rail, in its order, and what needs you on each, by key. A ring with no entry in `needs` can't be
/// read just now.
struct RingAttention: Equatable {
    var rings: [String] = []
    var needs: [String: Set<String>] = [:]
}

/// The ring a single-ring rail shows: of those that need you now, the one something new joined last. With none, it
/// stays on the last one that did; before any has, it's the rail's first.
struct RingFocus {
    private var arrivals: [String: Arrivals] = [:]
    private var since: [String: Date] = [:]   // the rings that need you now → when something last joined
    private(set) var ring: String?

    /// `hold`: the pointer or a card is on the ring, so it isn't swapped for another now.
    mutating func update(_ attention: RingAttention, hold: Bool, now: Date = .now) {
        for (id, what) in attention.needs {
            if arrivals[id, default: Arrivals()].update(what) { since[id] = now }
            if what.isEmpty { since[id] = nil }
        }
        guard !hold else { return }
        let needing = attention.rings.compactMap { id in since[id].map { (id: id, since: $0) } }
        if let latest = needing.max(by: { $0.since < $1.since }) {   // the first of equals, in the rail's order
            ring = latest.id
        } else if !attention.rings.contains(where: { $0 == ring }) {
            ring = attention.rings.first
        }
    }
}

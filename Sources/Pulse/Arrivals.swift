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

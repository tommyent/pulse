import AVFoundation
import AppKit
import Combine
import CoreAudio
import CoreGraphics
import SwiftUI
import os

private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "breaks")

extension UserDefaults {
    /// Starts a countdown for testing: `defaults write io.github.tommyent.pulse simulatedBreak long` (or `micro`).
    /// Use `backdrops` to cycle the backdrops during a simulated long break. Breaks must be on. Pulse consumes each write once.
    @objc dynamic var simulatedBreak: String? { string(forKey: "simulatedBreak") }
    /// Shows this text as every break's idea, for testing and screenshots: `defaults write io.github.tommyent.pulse simulatedIdea "…"`.
    var simulatedIdea: String? { string(forKey: "simulatedIdea") }
    /// Dresses every break as this holiday, for testing on any day: `defaults write io.github.tommyent.pulse simulatedHoliday thanksgiving`.
    var simulatedHoliday: String? { string(forKey: "simulatedHoliday") }
    /// Pins the scene for testing, using its BreakBackdrop raw value.
    var simulatedBreakBackdrop: BreakBackdrop? { string(forKey: "simulatedBreakBackdrop").flatMap(BreakBackdrop.init(rawValue:)) }
}

/// Runs the break schedule: a one-second clock while breaks are on, the countdown beside the rail, the overlay on
/// every screen, the idea and the agents on it.
@MainActor
final class BreakController: ObservableObject {
    static let shared = BreakController()
    enum Idea: Equatable { case hidden, shown(BreakIdea) }

    /// Published only when it changes: the rail redraws for the countdown, not every second.
    @Published private(set) var phase = BreakSchedule.Phase.working
    @Published private(set) var idea = Idea.hidden
    @Published private(set) var backdrop = BreakBackdrop.dusk
    @Published private(set) var history = BreakHistory()
    /// The holiday dressing this break's main screen, and its player once the video has loaded (or its still, with
    /// Reduce Motion on).
    @Published private(set) var holiday: BreakHoliday?
    @Published private(set) var holidayPlayer: AVPlayer?
    @Published private(set) var holidayStill: NSImage?
    private var holidayLooper: AVPlayerLooper?
    private var holidayWatch: NSKeyValueObservation?
    let rex = RexAgents()
    private(set) var breakStarted = Date()
    private var schedule = BreakSchedule(settings: BreakSettings(), now: .now)
    private weak var state: AppState?
    private var timer: Timer?
    private var panels: [NSPanel] = []
    /// The app in front when a break took the keyboard, which gets it back when the break ends; nil when Pulse itself
    /// was in front (Settings), which then keeps it.
    private var keyboardLender: NSRunningApplication?
    private var pillPanel: NSPanel?   // only while the rings are hidden
    private var recentIdeas: [String] = []   // break-ideas.json: the ideas last shown, oldest first
    private var lockedAt: Date?
    private var sleptAt: Date?
    private var cancellables: Set<AnyCancellable> = []
    private var observers: [NSObjectProtocol] = []
    private var simulation: NSKeyValueObservation?
    private var previewsBackdrops = false
    private var awayIdle = false     // no input has counted as time away; "back" is logged when input returns
    private var held: String?        // why a due break is waiting (a voice call, a locked screen), logged as it changes
    private var lastCall = Date.distantPast   // a call counts as input: on one, you're at the Mac, not away
    private var saved: BreakClocks?  // what break-clock.json holds
    private var sound: NSSound?      // kept until it has played

    private static let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appending(path: "Pulse")
    private static let clocksURL = dir.appending(path: "break-clock.json")
    private static let historyURL = dir.appending(path: "break-history.jsonl")
    private static let ideasURL = dir.appending(path: "break-ideas.json")

    var settings: BreakSettings { schedule.settings }
    var pausedUntil: Date? { schedule.pausedUntil }
    /// The screen is locked or the Mac asleep: nobody is looking.
    var away: Bool { lockedAt != nil || sleptAt != nil }
    /// A break covers every screen right now, above Pulse's alerts; and when the last one stopped doing so.
    var onScreen: Bool { !panels.isEmpty }
    private(set) var breakEnded = Date.distantPast
    func remaining(_ now: Date) -> (left: TimeInterval, total: TimeInterval) { schedule.remaining(now) ?? (0, 1) }
    var kind: BreakKind? {
        switch phase {
        case .working: nil
        case let .countdown(k, _), let .onBreak(k, _), let .paused(k, _): k
        }
    }

    /// For the menu bar menu: "Next: micro in 7 min". nil while breaks are off.
    func nextText(_ now: Date) -> String? {
        guard schedule.settings.enabled else { return nil }
        if !phase.isWorking { return "Break now" }
        if let until = schedule.pausedUntil, until > now {
            return "Breaks paused until \(until.formatted(date: .omitted, time: .shortened))"
        }
        if let held { return "Next: a break is waiting for \(held)" }
        let next = schedule.upcoming(now)
        return nextBreakText(micro: next.micro, long: next.long, now: now)
    }

    func attach(_ state: AppState) {
        self.state = state
        let now = Date()
        var loaded = BreakHistory(jsonLines: (try? Data(contentsOf: Self.historyURL)) ?? Data())
        if loaded.prune(now: now) { try? loaded.jsonLines.write(to: Self.historyURL, options: .atomic) }
        history = loaded
        recentIdeas = (try? JSONDecoder().decode([String].self, from: Data(contentsOf: Self.ideasURL))) ?? []
        schedule = BreakSchedule(settings: state.persisted.breaks, now: now)
        if schedule.settings.enabled { restoreClocks(now) }
        state.$persisted.map(\.breaks).removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] new in
                guard let self else { return }
                let old = schedule.settings
                if new.enabled && !old.enabled {
                    schedule = BreakSchedule(settings: new, now: .now)
                    log.notice("breaks turned on, clocks start now: \(Self.describe(new), privacy: .public)")
                } else {
                    if !new.enabled && old.enabled { log.notice("breaks turned off") }
                    if new.awayMode != old.awayMode { log.notice("time away now counts: \(Self.describe(new), privacy: .public)") }
                    schedule.settings = new
                }
                tick()
                updateClock()
            }
            .store(in: &cancellables)
        // the rings' own switch decides where the countdown shows
        state.$persisted.map(\.showOverlay).removeDuplicates().dropFirst()
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.placePill() }
            .store(in: &cancellables)

        let distributed = DistributedNotificationCenter.default()
        observers.append(distributed.addObserver(forName: .init("com.apple.screenIsLocked"), object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { BreakController.shared.wentAway(\.lockedAt) }
        })
        observers.append(distributed.addObserver(forName: .init("com.apple.screenIsUnlocked"), object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { BreakController.shared.cameBack(from: \.lockedAt) }
        })
        let workspace = NSWorkspace.shared.notificationCenter
        observers.append(workspace.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { BreakController.shared.wentAway(\.sleptAt) }
        })
        observers.append(workspace.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { BreakController.shared.cameBack(from: \.sleptAt) }
        })
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { BreakController.shared.quitting() }
        })
        // KVO here also sees `defaults write` from another process
        simulation = UserDefaults.standard.observe(\.simulatedBreak, options: [.initial]) { _, _ in
            Task { @MainActor in BreakController.shared.simulate() }
        }
    }

    // MARK: time away and restarts

    private func wentAway(_ key: ReferenceWritableKeyPath<BreakController, Date?>) {
        self[keyPath: key] = .now
        saveClocks(force: true)   // a sleep can end in a restart
        tick()                    // a countdown or a break on screen stops now
    }

    private func cameBack(from key: ReferenceWritableKeyPath<BreakController, Date?>) {
        guard let since = self[keyPath: key] else { return }
        self[keyPath: key] = nil
        let away = Date().timeIntervalSince(since), what = key == \BreakController.lockedAt ? "locked" : "asleep"
        if let e = schedule.away(away, now: .now) { handle(e, why: "\(what) for \(Int(away)) s") }
        else { log.notice("back after \(what, privacy: .public) for \(Int(away)) s: shorter than a break, the clocks carry on") }
    }

    /// Carries on from the clocks saved before Pulse last quit.
    private func restoreClocks(_ now: Date) {
        guard let data = try? Data(contentsOf: Self.clocksURL), let clocks = try? JSONDecoder().decode(BreakClocks.self, from: data) else {
            log.notice("breaks on at launch, clocks start now: \(Self.describe(self.schedule.settings), privacy: .public)")
            return
        }
        let quitFor = max(0, now.timeIntervalSince(clocks.savedAt))
        // asleep or off: a restart since the save means the Mac was down until it booted
        let downFor = Self.bootTime().map { $0 > clocks.savedAt ? $0.timeIntervalSince(clocks.savedAt) : 0 } ?? 0
        let event = schedule.restore(clocks, now: now, quitFor: quitFor, downFor: downFor)
        let next = schedule.upcoming(now), longIn = next.long.map { Int($0.timeIntervalSince(now)) } ?? -1
        log.notice("clocks restored after Pulse was quit for \(Int(quitFor)) s (the Mac down \(Int(downFor)) s): next micro in \(Int(next.micro.timeIntervalSince(now))) s, long in \(longIn) s")
        if let event { handle(event, why: "Pulse quit for \(Int(quitFor)) s") }
    }

    private func quitting() {
        if let e = schedule.skip(.now) { handle(e, why: "Pulse quit") }   // a break on screen is recorded as skipped
        saveClocks(force: true)
    }

    /// break-clock.json: written when a due time changes and once a minute, so a restart knows when Pulse stopped.
    private func saveClocks(force: Bool = false) {
        guard schedule.settings.enabled else { return }
        let now = Date(), c = schedule.clocks
        if !force, let saved, saved.nextMicro == c.nextMicro, saved.nextLong == c.nextLong, now.timeIntervalSince(saved.savedAt) < 60 { return }
        var fresh = c
        fresh.savedAt = now
        try? FileManager.default.createDirectory(at: Self.dir, withIntermediateDirectories: true)
        if let data = try? JSONEncoder().encode(fresh) { try? data.write(to: Self.clocksURL, options: .atomic) }
        saved = fresh
    }

    private func record(_ kind: BreakKind, due: Date, _ outcome: BreakSchedule.Outcome) {
        let r = BreakRecord(kind: kind, due: due, at: .now, outcome: outcome)
        history.add(r)
        do {
            try FileManager.default.createDirectory(at: Self.dir, withIntermediateDirectories: true)
            try BreakHistory.append(r, to: Self.historyURL)
        } catch {
            log.error("break history write failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    private static func bootTime() -> Date? {
        var tv = timeval(), size = MemoryLayout<timeval>.size, mib: [Int32] = [CTL_KERN, KERN_BOOTTIME]
        guard sysctl(&mib, 2, &tv, &size, nil, 0) == 0 else { return nil }
        return Date(timeIntervalSince1970: Double(tv.tv_sec) + Double(tv.tv_usec) / 1e6)
    }

    private static func describe(_ s: BreakSettings) -> String {
        "micro every \(Int(s.microEvery)) s for \(Int(s.microLength)) s, long "
            + (s.longEnabled ? "every \(Int(s.longEvery)) s for \(Int(s.longLength)) s" : "off")
            + (s.awayMode == .idle ? "; away: locked, asleep or 300 s idle" : "; away: only locked or asleep (fixed)")
    }

    private func simulate() {
        guard let name = UserDefaults.standard.simulatedBreak, schedule.settings.enabled else { return }
        let preview = name == "backdrops"
        guard let kind = preview ? .long : BreakKind(rawValue: name) else { return }
        UserDefaults.standard.removeObject(forKey: "simulatedBreak")   // one countdown per write, not one at every launch
        if let e = schedule.begin(kind, now: .now) {
            previewsBackdrops = preview
            handle(e, why: "simulatedBreak")
        }
        updateClock()
    }

    // MARK: the clock

    private func updateClock() {
        let needed = schedule.settings.enabled || phase != .working
        if needed, timer == nil {
            let t = Timer(timeInterval: 1, repeats: true) { _ in MainActor.assumeIsolated { BreakController.shared.tick() } }
            t.tolerance = 0.2
            RunLoop.main.add(t, forMode: .common)
            timer = t
        } else if !needed {
            timer?.invalidate()
            timer = nil
        }
    }

    private func tick() {
        let now = Date()
        // any input event: kCGAnyInputEventType
        let systemIdle = CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: CGEventType(rawValue: ~0)!)
        var idle = schedule.idleSinceBreak(systemIdle, now: now)
        let voice = CodexPetSession.shared.voiceState != .off, locked = lockedAt != nil || sleptAt != nil
        let previous = schedule.phase, enabled = schedule.settings.enabled, due = schedule.due(at: now) != nil
        // ~2 ms a read, so only when a call would change something: a break due or counting down, or time away
        let call = !voice && enabled && schedule.settings.waitForCalls
            && (due || previous.isCountdown || idle >= BreakSchedule.idleAway) && Self.microphoneInUse()
        if voice || call { lastCall = now }
        idle = min(idle, now.timeIntervalSince(lastCall))
        let waiting = enabled && previous == .working && due
            ? (locked ? "the screen to unlock" : voice ? "your voice call to end" : call ? "your call to end" : nil) : nil
        let event = schedule.tick(now: now, idle: idle, locked: locked, voiceActive: voice || call)
        if waiting != held {
            if let waiting { log.notice("break due but held: waiting for \(waiting, privacy: .public)") } else { log.notice("hold over") }
            held = waiting
        }
        if awayIdle, idle < BreakSchedule.idleAway || schedule.settings.awayMode == .fixed {
            log.notice("back from time away: input again, the clocks run from here")
            awayIdle = false
        }
        defer { saveClocks() }
        guard let event else {
            if previewsBackdrops && onScreen && !schedule.phase.isPaused {
                let r = remaining(now)
                let next = BreakBackdrop.preview(elapsed: r.total - r.left)
                if backdrop != next { backdrop = next }
            }
            return publish()
        }
        let why = switch (event, previous) {
        case (.start, _): "the countdown ran out"
        case (.end(_, .taken, _), _): "finished"
        case (.end(_, nil, _), _): locked ? "the screen locked" : voice ? "a Pulse voice call started" : "a call started"
        case (.end(_, .skipped, _), _): "breaks turned off"
        case (.away, _): "no input for \(Int(idle)) s"
        default: ""
        }
        if case .away = event { awayIdle = true }
        handle(event, why: why)
    }

    private func publish() { if phase != schedule.phase { phase = schedule.phase } }

    private func handle(_ event: BreakSchedule.Event, why: String = "") {
        publish()
        let now = Date(), next = schedule.upcoming(now)
        let nextLine = "next micro in \(Int(next.micro.timeIntervalSince(now))) s" + (next.long.map { ", long in \(Int($0.timeIntervalSince(now))) s" } ?? "")
        switch event {
        case let .countdown(k):
            log.notice("countdown: \(k.rawValue, privacy: .public) break in \(Int(BreakSchedule.countdown)) s\(why.isEmpty ? "" : " (" + why + ")", privacy: .public)")
            requestIdea(surprise: false)
            placePill()
        case let .start(k):
            let length = Int(schedule.settings.length(k))
            log.notice("break started: \(k.rawValue, privacy: .public) for \(length) s (\(why, privacy: .public))")
            placePill()
            showOverlay(k)
        case let .end(k, outcome, due):
            previewsBackdrops = false
            if let outcome {
                if let due { record(k, due: due, outcome) }
                log.notice("break ended: \(k.rawValue, privacy: .public) \(outcome.label, privacy: .public) (\(why, privacy: .public)); \(nextLine, privacy: .public)")
            } else {
                log.notice("break interrupted: \(k.rawValue, privacy: .public) (\(why, privacy: .public)), still due")
            }
            placePill()
            hideOverlay()
            idea = .hidden
        case let .away(counted):
            for k in [BreakKind.micro, .long] { if let due = counted[k] { record(k, due: due, .away) } }
            let kinds = counted.keys.map(\.rawValue).sorted().joined(separator: " and ")
            log.notice("time away counted as a \(kinds, privacy: .public) break (\(why, privacy: .public)); \(nextLine, privacy: .public)")
        }
        if let name = schedule.settings.sound(for: event) {
            sound?.stop()
            sound = BatterySounds.sound(name)   // played at the system output volume
            sound?.play()
            let when = if case .start = event { "starts" } else { "ends" }
            log.notice("sound: \(name, privacy: .public) as the break \(when, privacy: .public)")
        }
        saveClocks(force: true)
        updateClock()
    }

    // MARK: actions from the pill and the overlay

    func startNow() { if let e = schedule.startNow(.now) { handle(e, why: "clicked") } }
    func pause() { schedule.pause(.now); publish(); holidayPlayer?.pause(); log.notice("paused") }
    func resume() {
        schedule.resume(.now)
        publish()
        if holidayLooper != nil { holidayPlayer?.play() }   // with Reduce Motion the still stays still
        log.notice("resumed")
    }
    func snooze() {
        guard let e = schedule.snooze(.now) else { return }
        let why = if case .end(_, _, due: nil) = e { "Snooze" } else { "snoozed, back in \(Int(BreakSchedule.snooze)) s" }
        handle(e, why: why)
    }
    func backToWork() { if let e = schedule.backToWork(.now) { handle(e, why: "Back to Work") } }
    func skip(why: String = "Escape") { if let e = schedule.skip(.now) { handle(e, why: why) } }
    func reroll() { requestIdea(surprise: false) }
    func surprise() { requestIdea(surprise: true) }

    /// The rail's break cup menu: Pause, for a meeting without a call on this Mac; nil resumes.
    func pauseBreaks(for seconds: TimeInterval?) {
        objectWillChange.send()
        let event = schedule.pauseBreaks(for: seconds, now: .now)
        log.notice("\(seconds.map { "breaks paused for \(Int($0)) s" } ?? "breaks resumed", privacy: .public)")
        if let event { handle(event, why: "breaks paused") }
        else { saveClocks(force: true) }
    }

    /// Whether any app is recording from a microphone, as on a call. Reading it needs no microphone permission.
    static func microphoneInUse() -> Bool {
        let system = AudioObjectID(kAudioObjectSystemObject)
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyProcessObjectList,
                                                 mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr else { return false }
        var processes = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &processes) == noErr else { return false }
        address.mSelector = kAudioProcessPropertyIsRunningInput
        return processes.contains { process in
            var running: UInt32 = 0, size = UInt32(MemoryLayout<UInt32>.size)
            return AudioObjectGetPropertyData(process, &address, 0, nil, &size, &running) == noErr && running != 0
        }
    }

    /// Picks the break's idea from Pulse's list or the person's own. Reroll never brings back the one on screen.
    private func requestIdea(surprise: Bool) {
        let s = schedule.settings
        if let text = UserDefaults.standard.simulatedIdea, kind != nil { idea = .shown(BreakIdea(text: text)); return }
        guard s.ideas, let kind else { idea = .hidden; return }
        var recent = recentIdeas
        if case let .shown(current) = idea { recent.append(current.text) }
        var rng = SystemRandomNumberGenerator()
        idea = BreakIdeaList.pick(from: BreakIdeas.all.map { $0.fitting(s.length(kind)) }, level: surprise ? nil : s.ideaLevel, own: BreakIdeaList.own(s.ownIdeas),
                                  recent: recent, using: &rng).map(Idea.shown) ?? .hidden
        rememberShownIdea()
    }

    /// Saves the idea once it's on the break screen: one picked during a countdown that was skipped never counts.
    /// A `simulatedIdea` isn't saved.
    private func rememberShownIdea() {
        guard !panels.isEmpty, case let .shown(shown) = idea, UserDefaults.standard.simulatedIdea == nil else { return }
        recentIdeas = BreakIdeaList.remember(shown.text, in: recentIdeas)
        if let data = try? JSONEncoder().encode(recentIdeas) { try? data.write(to: Self.ideasURL, options: .atomic) }
    }

    // MARK: the countdown when the rings are hidden

    /// With the rings on screen the countdown grows out of the rail (OverlayView); without them it gets a panel of its
    /// own at the middle of the right edge.
    private func placePill() {
        guard let state, phase.isCountdown, state.persisted.showOverlay == false, let screen = NSScreen.main?.visibleFrame else {
            pillPanel?.close()
            pillPanel = nil
            return
        }
        guard pillPanel == nil else { return }
        let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.isReleasedWhenClosed = false
        let hosting = OverlayHostingView(rootView: BreakPill(controller: self, tail: .trailing).padding(12)
            .pulsePresentation(state))
        panel.contentView = hosting
        let size = CGSize(width: 220, height: 80)
        panel.setFrame(CGRect(x: screen.maxX - size.width - 4, y: screen.midY - size.height / 2, width: size.width, height: size.height), display: false)
        panel.orderFrontRegardless()
        pillPanel = panel
    }

    // MARK: the overlay on every screen

    private func showOverlay(_ kind: BreakKind) {
        guard let state else { return }
        hideOverlay()
        breakStarted = .now
        let s = schedule.settings
        let main = NSScreen.main ?? NSScreen.screens.first
        let agents = s.showAgents
        rex.want(agents, for: "break")
        let petOnRight = state.dock != .left
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        backdrop = pickBackdrop()
        holiday = s.holidays && !previewsBackdrops ? BreakHoliday.on(.now, simulated: UserDefaults.standard.simulatedHoliday) : nil
        if let holiday { startHoliday(holiday, still: reduceMotion) }
        for screen in NSScreen.screens {
            let panel = BreakPanel(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
            panel.isOpaque = false
            panel.backgroundColor = .clear
            panel.hasShadow = false
            panel.level = .screenSaver   // above the rings, alerts and full-screen apps
            panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
            panel.isReleasedWhenClosed = false
            // Default panel animation runs a ~275 ms per-display close animation that retains closed panels past the
            // closing event; a display finishing later can be left trapped in NSApp.run's outer autorelease pool.
            panel.animationBehavior = .none
            panel.contentView = OverlayHostingView(rootView: BreakOverlayView(
                controller: self, size: screen.frame.size,
                agents: agents && screen == main, holidayScreen: screen == main, showPet: state.showsPet,
                petOnRight: petOnRight).pulsePresentation(state))
            panel.setFrame(screen.frame, display: false)
            panel.orderFrontRegardless()
            panels.append(panel)
        }
        rememberShownIdea()
        // the keyboard, so Escape can end the break
        let front = NSWorkspace.shared.frontmostApplication
        keyboardLender = front == .current ? nil : front
        NSApp.activate(ignoringOtherApps: true)
        (panels.first { $0.screen == main } ?? panels.first)?.makeKey()
        if let first = panels.first {
            NSAccessibility.post(element: first, notification: .announcementRequested, userInfo: [
                .announcement: "Time to take a break: \(spokenDuration(s.length(kind)))",
                .priority: NSAccessibilityPriorityLevel.high.rawValue,
            ])
        }
    }

    private func pickBackdrop() -> BreakBackdrop {
        if previewsBackdrops { return .preview(elapsed: 0) }
        let defaults = UserDefaults.standard
        let last = defaults.string(forKey: "lastBreakBackdrop").flatMap(BreakBackdrop.init(rawValue:))
        var rng = SystemRandomNumberGenerator()
        let chosen = defaults.simulatedBreakBackdrop ?? BreakBackdrop.pick(after: last, using: &rng)
        defaults.set(chosen.rawValue, forKey: "lastBreakBackdrop")
        return chosen
    }

    /// Loads the holiday's video, then loops it from where the time left should start (a short break plays the
    /// ending). With Reduce Motion on, its still instead. If anything fails the break looks as on any other day.
    private func startHoliday(_ h: BreakHoliday, still: Bool) {
        func file(_ name: String, _ type: String) -> URL? { Bundle.pulseResources.url(forResource: "Resources/\(name)", withExtension: type) }
        if still {
            holidayStill = file("\(h.video)-poster", "jpg").flatMap(NSImage.init(contentsOf:))
            if holidayStill == nil { holiday = nil }
            log.notice("holiday \(h.name, privacy: .public): \(self.holidayStill == nil ? "no still in the app" : "its still, Reduce Motion is on", privacy: .public)")
            return
        }
        guard let url = file(h.video, "mp4") else {
            log.notice("holiday \(h.name, privacy: .public): its video isn't in the app")
            holiday = nil
            return
        }
        let started = breakStarted
        Task { [weak self] in
            let asset = AVURLAsset(url: url)
            let duration = try? await asset.load(.duration)
            guard let self, breakStarted == started, holiday == h, !panels.isEmpty else { return }
            guard let duration, duration.isNumeric, duration.seconds > 1 else {
                log.notice("holiday \(h.name, privacy: .public): the video didn't load")
                holiday = nil
                return
            }
            // from the time left now, not the break's length: loading took some of it
            let from = BreakHoliday.start(duration: duration.seconds, left: remaining(.now).left)
            // AVPlayerLooper throws on a range outside the item, so the range is built from its loaded duration
            let range = from > 0 ? CMTimeRange(start: CMTime(seconds: from, preferredTimescale: duration.timescale), end: duration) : .invalid
            let player = AVQueuePlayer()
            player.isMuted = true
            player.preventsDisplaySleepDuringVideoPlayback = false
            let looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(asset: asset), timeRange: range)
            // .initial: it may have failed already
            holidayWatch = looper.observe(\.status, options: [.initial]) { looper, _ in
                guard looper.status == .failed else { return }
                Task { @MainActor in BreakController.shared.holidayFailed(looper) }
            }
            holidayLooper = looper
            if !phase.isPaused { player.play() }
            withAnimation(.easeOut(duration: 1.2)) { self.holidayPlayer = player }
            log.notice("holiday \(h.name, privacy: .public): the video plays from \(Int(from)) s")
        }
    }

    /// Only this break's looper counts: a failure queued by an earlier break's is ignored.
    private func holidayFailed(_ looper: AVPlayerLooper) {
        guard holidayLooper === looper else { return }
        log.notice("holiday video failed, the break carries on without it: \(looper.error?.localizedDescription ?? "no reason given", privacy: .public)")
        stopHoliday()
    }

    private func stopHoliday() {
        holidayWatch = nil
        holidayLooper?.disableLooping()
        holidayPlayer?.pause()
        holidayLooper = nil
        holidayPlayer = nil
        holidayStill = nil
        holiday = nil
    }

    private func hideOverlay() {
        rex.want(false, for: "break")
        stopHoliday()
        guard !panels.isEmpty else { return }
        let closing = panels
        panels = []
        breakEnded = .now
        closing.forEach { $0.close() }
        // Wake NSApp.run so its outer autorelease pool drains even when a timer, sleep or lock ended the break
        // without another event reaching Pulse.
        if let wake = NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [],
                                         timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
            NSApp.postEvent(wake, atStart: false)
        }
        // The keyboard goes back to the app that had it, by name: deactivating alone left Pulse in front (pulse-2o0), as
        // it did for the cards. Nothing to do when another app took it during the break, or Pulse had it before.
        let lender = keyboardLender
        keyboardLender = nil
        guard NSApp.isActive else { return }
        if let lender, !lender.isTerminated {
            NSApp.yieldActivation(to: lender)
            lender.activate()
        } else if lender != nil {
            NSApp.deactivate()
        }
    }
}

/// Borderless panels refuse key status by default; the overlay takes it for Escape.
private final class BreakPanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

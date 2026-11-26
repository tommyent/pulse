import AppKit
import Combine
import CoreAudio
import SwiftUI
import os

private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "agents")

/// The agents ring's state: Rex's agents while the switch is on, the failures cleared with their ×, the quiet rule in
/// force, and Pulse's own sound and alert for agents that need you.
@MainActor
final class AgentsMonitor: ObservableObject {
    static let shared = AgentsMonitor()
    static let rexApp = "com.superlogical.rex"

    /// What the ring shows. Replaced only when it changes: the rail redraws for a change, not for the clock.
    @Published private(set) var board = AgentBoard()
    @Published private(set) var agents: [BreakAgent] = []
    /// The failures whose × was clicked, by block, each with the time that failure began.
    @Published private(set) var dismissed: [String: Date] = [:]
    /// The quiet rule that is holding a sound or an alert back while someone needs you; nil for the rules that show
    /// nothing (Rex in front, a locked screen).
    @Published private(set) var hold: AgentHold?
    /// Whether Pulse found the `rex` command on this Mac. Stand-in agents count, so the ring can be tried without Rex.
    @Published private(set) var rexFound = false
    /// Idle agents' context, by block, where their session data could be found (`AgentContext`).
    @Published private(set) var contexts: [String: AgentContext] = [:]
    /// The row the keyboard is on, while the shortcut has the card open.
    @Published private(set) var selection = AgentCardSelection()
    /// Why the card's shortcut isn't working, for Settings: it's the voice shortcut's, or it couldn't be registered.
    @Published var shortcutNote: String?
    /// Who the pop-up beside the ring lists (`AgentPopup.rows`): empty while nobody needs you, while a quiet rule
    /// holds, or once it was closed for everyone. The overlay hides it while a card is open.
    @Published private(set) var popup: [AgentBoard.Row] = []
    /// What each of them waits on, by block, as one line (`AgentPopup.line`).
    @Published private(set) var popupLines: [String: String] = [:]

    private var popupState = AgentPopup()
    private var readingAsks = false
    private var microphones: Set<AudioObjectID> = []   // the input devices watched for a call starting or ending
    private var watchingDevices = false

    private var contextReads = AgentContext.Reads()   // which idle agents have been looked up for their idle spell
    private var readingContexts = false
    private weak var state: AppState?
    private var settings = AgentSettings()
    private var notifier = AgentNotifier()
    private var timer: Timer?
    private var panel: NSPanel?
    private var alertShows: [String] = []   // the agents the open alert lists
    private var alertAfter: AgentHold?
    private var sound: NSSound?             // kept until it has played
    private var cancellables: Set<AnyCancellable> = []
    private let clicks = LatestRequest()
    private var showing: Task<Void, Never>?   // the latest row click's requests to Rex

    func attach(_ state: AppState) {
        self.state = state
        findRex()
        // with the rings hidden there's no ring to show: nothing is read, and nothing sounds
        state.$persisted.map { saved in
            var agents = saved.agents
            if !saved.showOverlay { agents.showOnRail = false }
            return agents
        }
        .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.apply($0) }
            .store(in: &cancellables)
        BreakController.shared.rex.$agents
            .receive(on: RunLoop.main)
            .sink { [weak self] in
                self?.agents = $0
                self?.update()
            }
            .store(in: &cancellables)
        // The quiet rules hold the pop-up: it goes as one starts, not at the next tick, and comes back as it ends. Each
        // is read after its own change (`receive(on:)`): Rex coming forward, a voice call, a break on screen or a pause
        // from the cup (BreakController's changes), the screen locking or the Mac sleeping, and a call's microphone.
        let workspace = NSWorkspace.shared.notificationCenter, distributed = DistributedNotificationCenter.default()
        Publishers.MergeMany(
            workspace.publisher(for: NSWorkspace.didActivateApplicationNotification).map { _ in () }.eraseToAnyPublisher(),
            workspace.publisher(for: NSWorkspace.willSleepNotification).map { _ in () }.eraseToAnyPublisher(),
            workspace.publisher(for: NSWorkspace.didWakeNotification).map { _ in () }.eraseToAnyPublisher(),
            distributed.publisher(for: .init("com.apple.screenIsLocked")).map { _ in () }.eraseToAnyPublisher(),
            distributed.publisher(for: .init("com.apple.screenIsUnlocked")).map { _ in () }.eraseToAnyPublisher(),
            CodexPetSession.shared.$voiceState.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            BreakController.shared.objectWillChange.map { _ in () }.eraseToAnyPublisher())
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.holdMayHaveChanged() }
            .store(in: &cancellables)
        watchMicrophones()
    }

    private func holdMayHaveChanged() { if board.needsYou > 0 { update() } }

    /// Every input device starting or stopping for any app (a call), and devices coming and going, is a quiet rule
    /// that may have started or ended. Only whether a device runs is heard, never what it records.
    private func watchMicrophones() {
        var devicesAddress = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                                        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        let system = AudioObjectID(kAudioObjectSystemObject)
        if !watchingDevices {   // the device list once; each device once
            watchingDevices = true
            AudioObjectAddPropertyListenerBlock(system, &devicesAddress, .main) { _, _ in
                MainActor.assumeIsolated { AgentsMonitor.shared.watchMicrophones() }
            }
        }
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(system, &devicesAddress, 0, nil, &size) == noErr else { return }
        var devices = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &devicesAddress, 0, nil, &size, &devices) == noErr else { return }
        for device in devices where !microphones.contains(device) {
            var streams = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams,
                                                     mScope: kAudioObjectPropertyScopeInput, mElement: kAudioObjectPropertyElementMain)
            var bytes: UInt32 = 0
            guard AudioObjectGetPropertyDataSize(device, &streams, 0, nil, &bytes) == noErr, bytes > 0 else { continue }
            var running = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyDeviceIsRunningSomewhere,
                                                     mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
            AudioObjectAddPropertyListenerBlock(device, &running, .main) { _, _ in
                MainActor.assumeIsolated { AgentsMonitor.shared.holdMayHaveChanged() }
            }
            microphones.insert(device)
        }
        holdMayHaveChanged()
    }

    /// Looks for Rex again: at launch, and when Settings opens, where a Rex installed since should show.
    func findRex() {
        let found = RexAgents.executable() != nil || UserDefaults.standard.simulatedAgents != nil
        guard found != rexFound else { return }
        rexFound = found
        apply(settings)
    }

    private var onRail: Bool { settings.onRail(rexFound: rexFound) }

    private func apply(_ new: AgentSettings) {
        settings = new
        BreakController.shared.rex.want(onRail, for: "rail")   // all day while the switch is on
        update()
    }

    /// Runs when the agents or the settings change, and on a timer while someone needs you or has just finished.
    private func update() {
        let now = Date()
        let kept = dismissed.filter { id, since in agents.contains { $0.id == id && $0.failed && $0.since == since } }
        if kept != dismissed { dismissed = kept }   // an agent that ran again can fail again
        let fresh = onRail ? AgentBoard(agents, dismissed: dismissed, now: now) : AgentBoard()
        if fresh != board { board = fresh }
        let needing = fresh.needing
        let rule = needing.isEmpty ? nil : currentHold(now)
        let holding = rule?.shown == true ? rule : nil   // it always holds the pop-up, whatever the sound and alert
        if holding != hold { hold = holding }
        let result = notifier.step(needing, now: now, settings: settings, hold: rule)
        if result.sound { play(settings.sound) }
        if result.alert { showAlert(after: result.after) } else if panel != nil { showAlert(after: alertAfter, again: true) }
        updatePopup(fresh, held: rule != nil, now: now)

        let every: TimeInterval? = needing.isEmpty ? (fresh.justFinished ? 30 : nil) : 5
        guard every != timer?.timeInterval else { return }
        timer?.invalidate()
        timer = every.map { seconds in
            let t = Timer(timeInterval: seconds, repeats: true) { _ in MainActor.assumeIsolated { AgentsMonitor.shared.update() } }
            t.tolerance = seconds / 5
            RunLoop.main.add(t, forMode: .common)
            return t
        }
    }

    private func currentHold(_ now: Date) -> AgentHold? {
        let breaks = BreakController.shared
        return AgentHold.current(settings, now: now, locked: breaks.away,
                                 onBreak: AgentHold.breakHolds(onScreen: breaks.onScreen, ended: breaks.breakEnded, now: now),
                                 voiceCall: CodexPetSession.shared.voiceState != .off, pausedUntil: breaks.pausedUntil,
                                 rexInFront: NSWorkspace.shared.frontmostApplication?.bundleIdentifier == Self.rexApp,
                                 microphone: BreakController.microphoneInUse)
    }

    private func play(_ name: String) {
        sound?.stop()
        sound = BatterySounds.sound(name)   // played at the system output volume
        sound?.play()
        log.notice("sound: \(name, privacy: .public) as an agent needs you")
    }

    // MARK: the alert

    /// One alert for everyone who needs you, with the system sound once. While it's open (`again`) it's redrawn as the
    /// list changes, centred for its new size without another sound, and closes once nobody needs you.
    private func showAlert(after: AgentHold?, again: Bool = false) {
        guard let state else { return }
        let needing = board.rows.filter { $0.state == .waiting || $0.state == .failed }
        let finished = board.rows.filter { $0.state == .finished }
        guard !needing.isEmpty else { return closeAlert() }
        let shows = (needing + finished).map(\.id)
        if panel != nil, shows == alertShows { return }
        let open = panel != nil
        panel?.close()
        alertShows = shows
        alertAfter = again ? alertAfter : after
        panel = AlertPanel.show(AgentsAlertView(rows: needing, finished: finished, after: alertAfter?.after,
                                                show: { [weak self] in self?.show($0) }, dismiss: { [weak self] in self?.closeAlert() }),
                                announcing: AgentsAlertView.title(needing.count), state: state)
        if !open {
            NSSound.beep()   // the alert sound chosen in System Settings → Sound
            log.notice("agents alert: \(needing.count) need you\(after.map { ", held by \($0)" } ?? "", privacy: .public)")
        }
    }

    private func closeAlert() {
        panel?.close()
        panel = nil
        alertShows = []
        alertAfter = nil
    }

    // MARK: the pop-up

    private func updatePopup(_ board: AgentBoard, held: Bool, now: Date) {
        let rows = popupState.rows(board, held: held)
        if rows != popup { popup = rows }
        readCodexAsks(now)
        refreshPopupLines()
        // it appears unasked, so VoiceOver says who is new; not while a card that lists them is open instead
        guard let state, !state.cardVisible, !state.petVisible else { return }
        let new = popupState.unannounced(rows)
        if !new.isEmpty {
            AccessibilityNotification.Announcement(new.map { "\($0.place), \($0.stateText(now))" }.joined(separator: ". ")).post()
        }
    }

    /// The pop-up's ×: closed for the waits and failures it lists now; a new one opens it again.
    func closePopup() {
        popupState.close(popup.map(\.agent))
        update()
    }

    /// Each shown row's second line (`AgentPopup.lines`).
    private func refreshPopupLines() {
        let lines = popupState.lines(popup)
        if lines != popupLines { popupLines = lines }
    }

    /// Reads what the waiting Codex agents the pop-up shows ask, from their session files, off the main thread
    /// (`AgentPopup.codexReads`). A result counts only for the wait it was read for, if that is still the agent's.
    private func readCodexAsks(_ now: Date) {
        guard !readingAsks else { return }
        let wanted = popupState.codexReads(popup, now: now)
        guard !wanted.isEmpty else { return }
        readingAsks = true
        Task.detached(priority: .utility) {
            let read = wanted.map { ($0, AgentContext.codexAsks($0)) }
            await MainActor.run {
                for (agent, text) in read { self.popupState.found(text, for: agent, in: self.board) }
                self.readingAsks = false
                self.refreshPopupLines()
            }
        }
    }

    // MARK: idle agents' context

    /// The open card asks for this every half minute. Each idle agent on this Mac is looked up once for its idle
    /// spell, found or not (`AgentContext.Reads`). Off the main thread, since it opens the agents' session files.
    func readContexts() {
        guard !readingContexts else { return }
        let wanted = contextReads.wanted(among: board.rows.filter { $0.state == .idle }.map(\.agent))
        let current = contexts.filter { contextReads.covers($0.key) }
        if current != contexts { contexts = current }   // an agent that ran again has a new context to read
        guard !wanted.isEmpty else { return }
        readingContexts = true
        Task.detached(priority: .utility) {
            let read = wanted.map { ($0, AgentContext.read($0)) }
            await MainActor.run {
                for (agent, context) in read {
                    self.contextReads.read(agent)
                    if let context { self.contexts[agent.id] = context }
                }
                self.readingContexts = false
            }
        }
    }

    // MARK: the card under the keyboard

    /// The shortcut opened the card: the keyboard starts on its first row.
    func resetSelection() { selection = AgentCardSelection() }

    /// A key in the card its shortcut opened: ↑ and ↓ choose a row, which VoiceOver is told; Return shows that pane
    /// exactly as a click on the row does; Escape closes the card.
    func key(_ key: AgentCardSelection.Key) {
        let now = Date(), board = AgentBoard(agents, dismissed: dismissed, now: now)
        switch selection.press(key, in: board) {
        case .select:
            if let row = selection.row(in: board) {
                AccessibilityNotification.Announcement(row.spoken(now, context: row.state == .idle ? contexts[row.id]?.text ?? "" : "")).post()
            }
        case let .show(agent): show(agent)
        case .close: state?.collapseOverlay()
        case nil: break
        }
    }

    // MARK: actions from the card and the alert

    /// The ×: clears Pulse's mark on a failed agent. Nothing changes in Rex.
    func clear(_ agent: BreakAgent) {
        guard agent.failed, let since = agent.since else { return }
        dismissed[agent.id] = since
        update()
    }

    /// A click on a row. Nothing is answered from Pulse: Rex comes to the front, and its pane is shown as far as the
    /// `rex` command can (`RexAgents.show`).
    func show(_ agent: BreakAgent) {
        state?.collapseOverlay()
        closeAlert()
        popupState.close([agent])   // seen: the pop-up doesn't list this wait again
        update()
        let rex = RexAgents.executable(), click = clicks.next(), earlier = showing
        // Only the latest click counts. An earlier one sends nothing more, and this one waits for whatever request
        // that one had under way, so the pane Rex ends on is the one clicked last.
        showing = Task { @MainActor [clicks] in
            await earlier?.value
            guard clicks.isLatest(click) else { return }
            // in front first, and asked only then: Rex's guide says its app may not act on a request in the background
            await Self.bringRexForward()
            guard let rex, clicks.isLatest(click) else { return }
            await Task.detached(priority: .userInitiated) {
                RexAgents.show(agent, rex: rex, thisMac: RexAgents.thisMac) { clicks.isLatest(click) }
            }.value
        }
    }

    /// Opens or activates Rex, then waits until it's the app in front: 3 s at most, after which it's asked anyway.
    private static func bringRexForward() async {
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: rexApp) else { return }
        _ = try? await NSWorkspace.shared.openApplication(at: app, configuration: NSWorkspace.OpenConfiguration())
        for _ in 0..<30 {
            if NSWorkspace.shared.frontmostApplication?.bundleIdentifier == rexApp { return }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }
}

import AppKit
import Combine
import SwiftUI
import os
#if canImport(PulseCore)
import PulseCore
#endif
private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "inbox")

/// The Plannotator Inbox ring's state: the Inbox window's thread list (`InboxBoard`), read again as soon as the Inbox's
/// live feed reports a change, and every two minutes in case the feed is down, while the switch is on. Pulse Preview
/// shows sample threads and reads nothing.
@MainActor
final class InboxMonitor: ObservableObject {
    static let shared = InboxMonitor()

    /// nil while the ring is off, before the first read, and while the Inbox isn't running or its list can't be read.
    @Published private(set) var board: InboxBoard?
    /// Whether Plannotator is on this Mac with its Inbox turned on: the switch is offered only then.
    @Published private(set) var found = false

    private weak var state: AppState?
    private var wanted = false
    private var timer: Timer?
    private var feed: Task<Void, Never>?
    private var soon: Task<Void, Never>?
    private var reading = false
    private var readAgain = false   // a change came in during a read: it may not be in that read's list
    private var loggedFormat = false
    private var arrivals = Arrivals()   // the waiting threads last read: one that joins makes the ring pulse
    private var cancellables: Set<AnyCancellable> = []
    nonisolated private static let session = URLSession(configuration: .ephemeral)

    private var on: Bool { wanted && found }

    func attach(_ state: AppState) {
        self.state = state
        findInbox()
        // with the rings hidden there's no ring to show: nothing is read
        state.$persisted.map { $0.showOverlay && $0.showInbox == true }
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] in
                self?.wanted = $0
                self?.apply()
            }
            .store(in: &cancellables)
        NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didWakeNotification)
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.read() }
            .store(in: &cancellables)
    }

    /// Looks for the Inbox again: at launch, and when Settings opens, where one turned on since should show.
    func findInbox() {
        let found: Bool = switch PulseFlavor.current {
        case .real: Self.executable() != nil && Self.turnedOn()
        case .preview: true
        case .inert: false
        }
        guard found != self.found else { return }
        self.found = found
        apply()
    }

    private func apply() {
        timer?.invalidate()
        timer = nil
        feed?.cancel()
        feed = nil
        guard on else {
            board = nil
            state?.clearArrival("inbox")
            return
        }
        switch PulseFlavor.current {
        case .real:
            read()
            let t = Timer(timeInterval: 120, repeats: true) { _ in MainActor.assumeIsolated { InboxMonitor.shared.read() } }
            t.tolerance = 20
            RunLoop.main.add(t, forMode: .common)
            timer = t
            feed = Task { await listen() }
        case .preview:
            // as if a thread arrived now and every 30 s, so the pulse can be seen: on the sample's teal 3, then on its two
            // plain waiting threads alone, an orange 2, so both colours can be seen; then all answered, an empty ring,
            // which leaves a rail of only what needs you
            previewArrival()
            let t = Timer(timeInterval: 30, repeats: true) { _ in MainActor.assumeIsolated { InboxMonitor.shared.previewArrival() } }
            RunLoop.main.add(t, forMode: .common)
            timer = t
        case .inert:
            board = nil
        }
    }

    private var previewTurn = 0

    private func previewArrival() {
        let fresh = previewTurn % 3 == 2 ? InboxBoard() : .sample(now: .now, holding: previewTurn % 3 == 0)
        previewTurn += 1
        board = fresh
        if fresh.number > 0 { state?.arrived("inbox") } else { state?.clearArrival("inbox") }
    }

    private func read() {
        guard on, PulseFlavor.current.isRealApp else { return }
        guard !reading else { return readAgain = true }
        reading = true
        Task {
            let (fresh, unknownFormat) = await Self.fetch()
            reading = false
            if unknownFormat, !loggedFormat {
                loggedFormat = true
                log.error("inbox: the Inbox's thread list isn't in a format Pulse knows")
            }
            guard on else { return }
            if fresh != board { board = fresh }
            if arrivals.update(fresh.map { Set($0.threads.map(\.id)) }) { state?.arrived("inbox") }
            else if fresh?.number ?? 0 == 0 { state?.clearArrival("inbox") }
            if readAgain {
                readAgain = false
                read()
            }
        }
    }

    /// The Inbox's live feed while the ring is on: each event that can move a thread reads the list again, half a second
    /// later so a burst is one read. When the feed ends (the Inbox stopped or restarted, on a port the record names
    /// again, or the Mac slept), it's opened again after 2 s, then up to 30 s between tries.
    private func listen() async {
        var pause = 2.0
        while !Task.isCancelled, on {
            if let record = try? Data(contentsOf: Self.folder.appending(path: "inbox.json")), let url = InboxBoard.feedURL(fromRecord: record),
               await Self.follow(url, change: { InboxMonitor.shared.readSoon() }) {
                pause = 2
            }
            try? await Task.sleep(for: .seconds(pause))
            pause = min(pause * 2, 30)
        }
    }

    /// One connection to the feed, read off the main thread until it ends (its events carry whole messages). True when
    /// it answered.
    nonisolated private static func follow(_ url: URL, change: @escaping @MainActor @Sendable () -> Void) async -> Bool {
        // the Inbox pings every 15 s: a minute without a byte is a dead connection
        var request = URLRequest(url: url, timeoutInterval: 60)
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        guard let (bytes, response) = try? await session.bytes(for: request), (response as? HTTPURLResponse)?.statusCode == 200
        else { return false }
        do {
            for try await line in bytes.lines where line.hasPrefix("event:") {
                if InboxBoard.refreshes(on: line.dropFirst(6).trimmingCharacters(in: .whitespaces)) { await change() }
            }
        } catch {}
        return true
    }

    private func readSoon() {
        guard soon == nil else { return }
        soon = Task {
            try? await Task.sleep(for: .milliseconds(500))
            soon = nil
            read()
        }
    }

    /// One read of the running Inbox's list. `unknownFormat`: it answered, but not with a list Pulse can read.
    // shortcut: the whole list (about 0.5 MB) each time; the window's `since=` delta would cut that if it ever matters.
    nonisolated private static func fetch() async -> (InboxBoard?, unknownFormat: Bool) {
        guard let data = try? Data(contentsOf: folder.appending(path: "inbox.json")), let url = InboxBoard.listURL(fromRecord: data)
        else { return (nil, false) }
        var request = URLRequest(url: url, timeoutInterval: 5)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        guard let (body, response) = try? await session.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return (nil, false) }
        let board = InboxBoard(list: body)
        return (board, board == nil)
    }

    /// The card's "Open the Inbox": the Inbox comes forward, in its own window when it's installed as a web app, else in
    /// a new browser tab by `plannotator inbox --open`.
    func open() {
        state?.collapseOverlay()
        guard PulseFlavor.current.isRealApp else { return }
        // never the run that turns the Inbox on, which connects agents: turned off since Pulse looked, the ring goes
        guard Self.turnedOn() else { return findInbox() }
        guard Self.inboxApp() != nil else { return Self.plannotator(["inbox", "--open"]) }
        // a web app is only a window on an address that outlives the Inbox: start it first (about 50 ms when it runs),
        // then match again, as a start can move the port; with no start or no match, a browser tab
        Self.plannotator(["inbox", "--background"]) { status in
            if status == 0, let app = Self.inboxApp() { Self.show(app) } else { Self.plannotator(["inbox", "--open"]) }
        }
    }

    /// A click on one of the card's threads: the Inbox shows it. `plannotator inbox --open <thread>` moves the Inbox window
    /// you used last here to the thread, or opens a browser tab at it when none is open; Pulse then brings the web app
    /// forward. A web app that isn't running opens at its list: `--open <thread>` would find no window yet and open a tab
    /// beside it. A linked Mac's thread isn't this Inbox's to show (`--open` exits 1): the Inbox comes forward as it is.
    func open(thread: String) {
        guard InboxBoard.isThreadID(thread) else { return open() }
        state?.collapseOverlay()
        guard PulseFlavor.current.isRealApp else { return }
        guard Self.turnedOn() else { return findInbox() }
        guard Self.inboxApp() != nil else {
            return Self.plannotator(["inbox", "--open", thread]) { if $0 != 0 { Self.plannotator(["inbox", "--open"]) } }
        }
        Self.plannotator(["inbox", "--background"]) { status in
            guard status == 0, let app = Self.inboxApp() else { return Self.plannotator(["inbox", "--open"]) }
            guard Self.isRunning(app) else { return Self.show(app) }
            Self.plannotator(["inbox", "--open", thread]) { _ in Self.show(app) }
        }
    }

    private static func isRunning(_ app: URL) -> Bool {
        guard let id = Bundle(url: app)?.bundleIdentifier else { return false }
        return !NSRunningApplication.runningApplications(withBundleIdentifier: id).isEmpty
    }

    private static func show(_ app: URL) {
        NSWorkspace.shared.openApplication(at: app, configuration: NSWorkspace.OpenConfiguration())
    }

    /// Runs Plannotator with only the environment it needs, as a process of its own (`InboxLaunch`), so the Inbox server
    /// it may leave running isn't counted as Pulse's; `then`, on the main actor, once it has exited.
    private static func plannotator(_ arguments: [String], then: (@MainActor @Sendable (Int32) -> Void)? = nil) {
        guard let executable = executable() else { return }
        let allowed: Set = ["HOME", "PATH", "TMPDIR", "LANG", "USER", "LOGNAME"]
        let environment = ProcessInfo.processInfo.environment.filter { allowed.contains($0.key) || $0.key.hasPrefix("LC_") }
        let done: (@Sendable (Int32) -> Void)? = then.map { then in { @Sendable status in Task { @MainActor in then(status) } } }
        if !InboxLaunch.run(executable, arguments, environment: environment, done: done) { log.error("inbox: couldn't run plannotator") }
    }

    /// The Inbox's web app for the port in its record, if one is installed.
    nonisolated private static func inboxApp() -> URL? {
        guard let record = try? Data(contentsOf: folder.appending(path: "inbox.json")), let port = InboxBoard.port(fromRecord: record)
        else { return nil }
        return webApp(port: port)
    }

    /// Plannotator's Inbox folder: its running Inbox's record and its turned-on mark.
    nonisolated private static let folder = FileManager.default.homeDirectoryForCurrentUser.appending(path: ".plannotator/inbox")

    nonisolated private static func turnedOn() -> Bool {
        let mark = folder.appending(path: "turned-on")
        // a mark that is there but can't be read counts as on, as Plannotator reads it
        let text = FileManager.default.fileExists(atPath: mark.path) ? (try? Data(contentsOf: mark)) ?? Data() : nil
        return InboxBoard.turnedOn(mark: text, ran: FileManager.default.fileExists(atPath: folder.appending(path: "inbox.json").path))
    }

    /// The Inbox installed as a Chromium web app (Chrome, Edge, Brave…): a shim in `~/Applications` or one of its
    /// browsers' `… Apps.localized` folders whose start address is this Inbox.
    nonisolated private static func webApp(port: Int) -> URL? {
        let fm = FileManager.default
        let apps = fm.homeDirectoryForCurrentUser.appending(path: "Applications")
        let list = { (folder: URL) in (try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] }
        let folders = [apps] + list(apps).filter { $0.pathExtension == "localized" }
        return folders.lazy.flatMap(list).first { app in
            guard app.pathExtension == "app",
                  let start = NSDictionary(contentsOf: app.appending(path: "Contents/Info.plist"))?["CrAppModeShortcutURL"] as? String
            else { return false }
            return InboxBoard.isInboxApp(start: start, port: port)
        }
    }

    nonisolated static func executable(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL? {
        let candidates = [
            home.appending(path: ".local/bin/plannotator"),
            URL(fileURLWithPath: "/opt/homebrew/bin/plannotator"),
            URL(fileURLWithPath: "/usr/local/bin/plannotator"),
        ]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }
}

/// The Inbox ring's icon: Plannotator's own mascot (`Resources/inbox-LICENSE.txt`), or a tray without the file. A PNG: a
/// detailed SVG can take about 80 ms to draw at each new size, too slow while the rail grows.
private let inboxMark = Bundle.pulseResources.url(forResource: "Resources/inbox", withExtension: "png").flatMap(NSImage.init(contentsOf:))

extension InboxBoard.Tone {
    /// The Inbox's colours on the ring, the tucked rail's tick and the card's rows (the owner's pick, 2026-12-19).
    var colour: Color {
        switch self {
        case .stopped: .red
        case .holding: .teal
        case .waiting: .orange   // waiting on you, neither stopped nor holding up work
        }
    }
}

/// The rail's Plannotator Inbox ring: filled while a thread waits on you, in its `Tone.colour`, and under it (grown) how
/// many threads wait on you; "–" while the Inbox can't be read.
struct InboxRing: View, Animatable {
    var animatableData: CGFloat { get { size } set { size = newValue } }   // as RingView's
    @Environment(\.pulseSkin) private var skin
    let board: InboxBoard?
    var size: CGFloat = 52
    var showCount = true
    var beside = false   // the number to the ring's right, not under it
    var arrived: Date?   // a thread joined the ones waiting on you: the ring pulses (`ArrivalPulse`)

    var body: some View {
        let tone = board?.tone?.colour
        let waits = tone != nil
        let layout = ringItemLayout(beside: beside, size: size)
        layout {
            let mark = Group {
                if let inboxMark {
                    Image(nsImage: inboxMark).resizable().interpolation(.high).scaledToFit()
                        .frame(width: size * 0.5, height: size * 0.5)
                } else {
                    Image(systemName: "tray.fill").font(.system(size: size * 0.3)).foregroundStyle(.primary)
                }
            }
            .opacity(waits ? 1 : 0.5)
            ZStack {
                if let groove = skin.groove {
                    // on the hub, raised, as the usage rings' logos
                    GrooveRing(groove: groove, size: size, colour: tone, outer: tone == nil ? nil : 100) { mark }
                } else {
                    if let tone { Circle().stroke(tone, lineWidth: size * 0.12) } else { RingTrack(lineWidth: size * 0.12) }
                    mark
                }
            }
            .frame(width: size, height: size)
            // answered while it pulses, with nothing left waiting: the pulse ends there, never a glow round an empty ring
            .modifier(ArrivalPulse(since: waits ? arrived : nil, colour: tone, size: size))
            if showCount {
                PercentText(text: board.map { "\($0.number)" } ?? "–", beside: beside, ring: size)
                    .foregroundStyle(skin.primary)
                    .transition(.railExtra)
            }
        }
    }
}

/// The Inbox ring's card, in the usage cards' bubble: each thread waiting on you, in the Inbox's order, with what it
/// asks, its project, how long it has waited, and the linked Mac it's on. A click on a row shows that thread in the
/// Inbox. Plain values, not the monitor, so it can be rendered on its own.
struct InboxCard: View {
    private static let most = 8   // past this many rows the list scrolls
    let board: InboxBoard?
    let openThread: (String) -> Void
    let openInbox: () -> Void
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil

    var body: some View {
        // every half minute: the times count up
        TimelineView(.periodic(from: .now, by: 30)) { context in
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Image(systemName: "tray.fill").font(.system(size: 13, weight: .semibold))
                    Text("Plannotator Inbox").font(.headline)
                    Spacer()
                    if let board, board.number > 0 {
                        Text("\(board.number) waiting").font(.caption).foregroundStyle(.pulseSecondary)
                    }
                }
                .foregroundStyle(Color.primary)
                if let board, !board.threads.isEmpty {
                    let rows = VStack(alignment: .leading, spacing: 1) {
                        ForEach(board.threads) { InboxThreadRow(thread: $0, now: context.date, open: openThread) }
                    }
                    Group {
                        // more than fit a small screen: they scroll, as the agents card's do
                        if board.threads.count > Self.most { ScrollView { rows }.frame(height: 400) } else { rows }
                    }
                    .padding(.horizontal, -8)   // a row's highlight reaches past the text's edges
                } else {
                    Text(board == nil ? "Pulse can't read the Inbox right now." : "Nothing is waiting on you.")
                        .font(.caption).foregroundStyle(.pulseSecondary)
                }
                Button(action: openInbox) {
                    Text("Open the Inbox")
                        .font(.caption.weight(.medium)).foregroundStyle(Color.accentColor)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(16)
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: tailEdge == .trailing || tailEdge == .leading ? 320 + BubbleShape.tailWidth : 320)
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
    }
}

private struct InboxThreadRow: View {
    let thread: InboxBoard.Thread
    let now: Date
    let open: (String) -> Void
    @State private var hovering = false

    var body: some View {
        let detail = thread.detail(now: now)
        let state = switch thread.tone { case .stopped: "Stopped on you"; case .holding: "Holding up work"; case .waiting: "Waiting on you" }
        Button { open(thread.id) } label: {
            HStack(alignment: .top, spacing: 8) {
                Circle()
                    .fill(thread.tone.colour)
                    .frame(width: 7, height: 7).padding(.top, 4)
                VStack(alignment: .leading, spacing: 2) {
                    // the agent's words: plain, never Markdown
                    Text(verbatim: thread.title).font(.system(size: 11, weight: .medium)).lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                    if !detail.isEmpty {
                        Text(verbatim: detail).font(.caption).lineLimit(1).foregroundStyle(.pulseSecondary)
                    }
                }
                Spacer(minLength: 0)
            }
            .foregroundStyle(.pulsePrimary)
            .padding(.vertical, 4).padding(.horizontal, 8)
            .background(Color.primary.opacity(hovering ? 0.1 : 0), in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help("Open in the Inbox")
        .accessibilityLabel([thread.title, state, detail].filter { !$0.isEmpty }.joined(separator: ", "))
        .accessibilityHint("Opens this thread in the Inbox")
    }
}

/// Settings › Agents: the Plannotator Inbox ring's switch, shown once the Inbox has been turned on here.
struct InboxSettingsSection: View {
    @Binding var on: Bool
    var preview: Bool = PulseStorage.isPreview

    var body: some View {
        Section("Plannotator Inbox") {
            LabeledContent {
                Toggle("Show the Plannotator Inbox on the rail", isOn: $on)
                    .labelsHidden().toggleStyle(.switch)
                    .accessibilityRepresentation {
                        Toggle("Show the Plannotator Inbox on the rail", isOn: $on).toggleStyle(.checkbox)
                    }
            } label: {
                Text("Show the Plannotator Inbox on the rail")
                Text(preview ? "Preview shows sample threads, not your Inbox. Every 30 seconds they change, as if one arrived or all were answered."
                     : "Counts the threads waiting on you, on this Mac and the Macs its Inbox links to: red when one is stopped on you, teal when one holds up work, orange for the rest. Click the ring to see them, and a thread on this Mac to open it in the Inbox. Pulse follows the Inbox’s changes as they happen and keeps only what the card shows of the waiting threads, and the ids that open them, in memory.")
            }
        }
    }
}

/// Settings › Agents: whether the agents and Inbox rings pulse for something new (`ArrivalPulse`). On by default.
struct PulseRingsSettingsSection: View {
    @Binding var on: Bool

    var body: some View {
        Section("When something new needs you") {
            LabeledContent {
                Toggle("Pulse the ring", isOn: $on)
                    .labelsHidden().toggleStyle(.switch)
                    .accessibilityRepresentation {
                        Toggle("Pulse the ring when something new needs you", isOn: $on).toggleStyle(.checkbox)
                    }
            } label: {
                Text("Pulse the ring")
                Text("The agents ring when an agent starts waiting or fails, and the Inbox ring when a thread starts waiting on you: it pulses for 15 seconds, then stays solid. Opening its card stops it. Never with Reduce Motion on.")
            }
        }
    }
}

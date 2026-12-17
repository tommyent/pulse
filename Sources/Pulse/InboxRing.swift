import AppKit
import Combine
import SwiftUI
import os
#if canImport(PulseCore)
import PulseCore
#endif
private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "inbox")

/// The Plannotator Inbox ring's state: the Inbox window's thread list (`InboxBoard`), read every half minute while the
/// switch is on. Pulse Preview shows sample numbers and reads nothing.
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
    private var reading = false
    private var loggedFormat = false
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
        guard on else { return board = nil }
        switch PulseFlavor.current {
        case .real:
            read()
            let t = Timer(timeInterval: 30, repeats: true) { _ in MainActor.assumeIsolated { InboxMonitor.shared.read() } }
            t.tolerance = 6
            RunLoop.main.add(t, forMode: .common)
            timer = t
        case .preview:
            var sample = InboxBoard()   // one holding up work, two waiting: an orange 3
            sample.holding = 1
            sample.waiting = 2
            board = sample
        case .inert:
            board = nil
        }
    }

    private func read() {
        guard on, PulseFlavor.current.isRealApp, !reading else { return }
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

    /// A click on the ring: the Inbox comes forward, in its own window when it's installed as a web app, else in a new
    /// browser tab by `plannotator inbox --open`. Never `--open <thread>`: that only switches a window already open,
    /// without bringing it forward, and refuses a thread from a linked Mac.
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

    private static func show(_ app: URL) {
        NSWorkspace.shared.openApplication(at: app, configuration: NSWorkspace.OpenConfiguration())
    }

    /// Runs Plannotator with only the environment it needs; `then`, on the main actor, once it has exited.
    private static func plannotator(_ arguments: [String], then: (@MainActor @Sendable (Int32) -> Void)? = nil) {
        guard let executable = executable() else { return }
        let p = Process()
        p.executableURL = executable
        p.arguments = arguments
        let allowed: Set = ["HOME", "PATH", "TMPDIR", "LANG", "USER", "LOGNAME"]
        p.environment = ProcessInfo.processInfo.environment.filter { allowed.contains($0.key) || $0.key.hasPrefix("LC_") }
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        if let then { p.terminationHandler = { p in let status = p.terminationStatus; Task { @MainActor in then(status) } } }
        do { try p.run() } catch { log.error("inbox: couldn't run plannotator: \(error.localizedDescription, privacy: .public)") }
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

/// The Inbox ring's icon, `Resources/inbox.png` once there is one, and a tray until then. A PNG: a detailed SVG can take
/// about 80 ms to draw at each new size, too slow while the rail grows.
private let inboxMark = Bundle.pulseResources.url(forResource: "Resources/inbox", withExtension: "png").flatMap(NSImage.init(contentsOf:))

/// The rail's Plannotator Inbox ring: red while a thread is stopped on you, orange while one holds up work, and under it
/// (grown) how many threads wait on you; "–" while the Inbox can't be read.
struct InboxRing: View, Animatable {
    var animatableData: CGFloat { get { size } set { size = newValue } }   // as RingView's
    @Environment(\.pulseSkin) private var skin
    let board: InboxBoard?
    var size: CGFloat = 52
    var showCount = true
    var beside = false   // the number to the ring's right, not under it

    var body: some View {
        let tone: Color? = switch board?.tone ?? .quiet { case .quiet: nil; case .holding: .orange; case .stopped: .red }
        let layout = ringItemLayout(beside: beside)
        layout {
            let mark = Group {
                if let inboxMark {
                    Image(nsImage: inboxMark).resizable().interpolation(.high).scaledToFit()
                        .frame(width: size * 0.5, height: size * 0.5)
                } else {
                    Image(systemName: "tray.fill").font(.system(size: size * 0.3)).foregroundStyle(.primary)
                }
            }
            .opacity((board?.number ?? 0) > 0 ? 1 : 0.5)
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
            if showCount {
                PercentText(text: board.map { "\($0.number)" } ?? "–", beside: beside)
                    .foregroundStyle(skin.primary)
                    .transition(.railExtra)
            }
        }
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
                Text(preview ? "Preview shows sample numbers, not your Inbox."
                     : "Counts the threads waiting on you, on this Mac and the Macs its Inbox links to: red when one is stopped on you, orange when one holds up work. Click the ring to open the Inbox. Pulse reads the Inbox’s thread list every 30 seconds and keeps only the counts, in memory.")
            }
        }
    }
}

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
    /// Whether Plannotator is on this Mac: the switch needs it.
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

    /// Looks for Plannotator again: at launch, and when Settings opens, where one installed since should show.
    func findInbox() {
        let found: Bool = switch PulseFlavor.current {
        case .real: Self.executable() != nil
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
        let record = FileManager.default.homeDirectoryForCurrentUser.appending(path: ".plannotator/inbox/inbox.json")
        guard let data = try? Data(contentsOf: record), let url = InboxBoard.listURL(fromRecord: data) else { return (nil, false) }
        var request = URLRequest(url: url, timeoutInterval: 5)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        guard let (body, response) = try? await session.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return (nil, false) }
        let board = InboxBoard(list: body)
        return (board, board == nil)
    }

    /// A click on the ring: Plannotator opens the Inbox, at the thread on top of the list when one waits (in the Inbox
    /// window used last, as `plannotator inbox --open <thread>` does).
    func open() {
        state?.collapseOverlay()
        guard PulseFlavor.current.isRealApp, let plannotator = Self.executable() else { return }
        let p = Process()
        p.executableURL = plannotator
        let thread = board?.first.flatMap { $0.hasPrefix("-") ? nil : $0 }   // an id, never an option
        p.arguments = ["inbox", "--open"] + (thread.map { [$0] } ?? [])
        let allowed: Set = ["HOME", "PATH", "TMPDIR", "LANG", "USER", "LOGNAME"]
        p.environment = ProcessInfo.processInfo.environment.filter { allowed.contains($0.key) || $0.key.hasPrefix("LC_") }
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        do { try p.run() } catch { log.error("inbox: couldn't run plannotator: \(error.localizedDescription, privacy: .public)") }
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

/// Settings › Agents: the Plannotator Inbox ring's switch.
struct InboxSettingsSection: View {
    @Binding var on: Bool
    let found: Bool
    var preview: Bool = PulseStorage.isPreview

    var body: some View {
        Section("Plannotator Inbox") {
            // the caption is outside the switch: a link in a disabled control couldn't be clicked
            LabeledContent {
                Toggle("Show the Plannotator Inbox on the rail", isOn: Binding(get: { on && found }, set: { on = $0 }))
                    .labelsHidden().toggleStyle(.switch)
                    .accessibilityRepresentation {
                        Toggle("Show the Plannotator Inbox on the rail", isOn: Binding(get: { on && found }, set: { on = $0 }))
                            .toggleStyle(.checkbox)
                    }
                    .disabled(!found)
            } label: {
                Text("Show the Plannotator Inbox on the rail")
                if preview {
                    Text("Preview shows sample numbers, not your Inbox.")
                } else if found {
                    Text("Counts the threads waiting on you, on this Mac and the Macs its Inbox links to: red when one is stopped on you, orange when one holds up work. Click the ring to open the Inbox. Pulse reads the Inbox’s thread list every 30 seconds and keeps only the counts and which thread is on top, in memory.")
                } else {
                    Text("Needs Plannotator, which Pulse didn't find on this Mac. [Get Plannotator…](https://github.com/backnotprop/plannotator)")
                }
            }
        }
    }
}

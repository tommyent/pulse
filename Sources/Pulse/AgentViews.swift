import SwiftUI
#if canImport(PulseCore)
import PulseCore
#endif

extension BreakAgent.App {
    var account: AccountID {
        switch self {
        case .claude: .claude
        case .codex: .codex
        case .antigravity: .antigravity
        case .grok: .grok
        }
    }
}

extension AgentBoard.Row {
    /// "fix-tests", or the app's name for a pane without a label.
    var pane: String { agent.label.isEmpty ? agent.app.account.displayName : agent.label }
    /// "fix-tests on studio" for a pane on another Mac.
    var place: String { agent.host.isEmpty ? pane : "\(pane) on \(agent.host)" }
    /// What VoiceOver reads for the row: its pane, its state, the agent's own line and an idle one's context.
    func spoken(_ now: Date, context: String = "") -> String {
        [place, stateText(now), agent.msg, context].filter { !$0.isEmpty }.joined(separator: ", ")
    }
}

/// The rail's agents ring: the agents' icons as overlapping bubbles that fill it, idle ones grey, the ring orange while one
/// waits for you and red when one has failed, a tick when one has just finished, and under it (grown) how many are
/// working, or once one needs you, how many do.
struct AgentsRing: View, Animatable {
    var animatableData: CGFloat { get { size } set { size = newValue } }   // as RingView's
    @Environment(\.pulseSkin) private var skin
    let board: AgentBoard
    var size: CGFloat = 52
    var showCount = true
    var beside = false   // the number to the ring's right, not under it
    var held = false     // a quiet rule is holding the sound and the alert

    var body: some View {
        let layout = ringItemLayout(beside: beside)
        layout {
            ZStack {
                if let groove = skin.groove {
                    let tone: Color? = switch board.tone { case .quiet: nil; case .waiting: .orange; case .failed: .red }
                    GrooveRing(groove: groove, size: size, colour: tone, outer: tone == nil ? nil : 100, hub: false) { EmptyView() }
                } else {
                    switch board.tone {
                    case .quiet: RingTrack(lineWidth: size * 0.12)
                    case .waiting: Circle().stroke(Color.orange, lineWidth: size * 0.12)
                    case .failed: Circle().stroke(Color.red, lineWidth: size * 0.12)
                    }
                }
                bubbles
            }
            .frame(width: size, height: size)
            .overlay(alignment: .topTrailing) { if board.justFinished { badge("checkmark") } }
            .overlay(alignment: .bottomTrailing) { if held { badge("bell.slash.fill") } }
            if showCount {
                PercentText(text: "\(board.number)", beside: beside)
                    .foregroundStyle(skin.primary)
                    .transition(.railExtra)
            }
        }
    }

    /// Each agent sits on its own disc, a lone one too: a plain icon would pass for its app's usage ring. The first,
    /// who needs you most, is in front. Active agents are in colour and idle ones grey, behind them. With no agent
    /// at all, a dimmed glyph keeps the rail's length.
    @ViewBuilder private var bubbles: some View {
        let shown = board.bubbles, count = shown.apps.count + (shown.more > 0 ? 1 : 0)
        if count == 0 {
            Image(systemName: "person.2.fill")
                .font(.system(size: size * 0.3))
                .foregroundStyle(Color.primary.opacity(0.5))
        } else {
            let places = AgentBoard.bubblePlaces(count), d = size * places.diameter
            ZStack {
                ForEach(Array(places.centres.enumerated()), id: \.offset) { i, centre in
                    Group {
                        if i < shown.apps.count {
                            icon(i, shown, size: d * 0.66)
                        } else {
                            // at the resting size there's room for the sign only
                            Text(size >= 40 ? "+\(shown.more)" : "+")
                                .font(.system(size: max(7, size * 0.15), weight: .bold))
                                .foregroundStyle(skin.groove?.bubbleInk?.color ?? Color(white: 0.87))
                                .fixedSize()
                        }
                    }
                    .frame(width: d, height: d)
                    .modifier(AgentDisc(groove: skin.groove))
                    .offset(x: size * centre.x, y: size * centre.y)
                    .zIndex(Double(count - i))
                }
            }
        }
    }

    /// An agent's app icon: in colour for an active agent, grey and dimmed for an idle one.
    private func icon(_ i: Int, _ shown: (apps: [BreakAgent.App], colour: Int, more: Int), size: CGFloat) -> some View {
        BrandIcon(account: shown.apps[i].account, size: size)
            .grayscale(i < shown.colour ? 0 : 1)
            .opacity(i < shown.colour ? 1 : 0.6)
    }

    /// An agent's disc: raised off the slab in Groove; in Classic a grey disc with a light rim over the icon and a dark
    /// edge, so overlapping discs read apart.
    private struct AgentDisc: ViewModifier {
        let groove: PulseSkin.Groove?
        func body(content: Content) -> some View {
            if let groove {
                content.background { GrooveBubble(groove: groove, fill: groove.bubbleFace) }
            } else {
                content
                    .background(Color(white: 0.12), in: Circle())
                    .overlay(Circle().strokeBorder(Color.white.opacity(0.3), lineWidth: 0.6))
                    .background(Circle().fill(PulsePalette.surface).padding(-1))
            }
        }
    }

    @ViewBuilder private func badge(_ symbol: String) -> some View {
        if skin.groove != nil {
            RingBadge(symbol: symbol, fill: Color(white: 0.3), size: size, weight: .bold, glyphScale: 0.15)
        } else {
            Image(systemName: symbol)
                .font(.system(size: max(6, size * 0.15), weight: .bold))
                .foregroundStyle(.white)
                .frame(width: max(11, size * 0.28), height: max(11, size * 0.28))
                .background(Color(white: 0.3), in: Circle())
                .background(Circle().fill(PulsePalette.surface).padding(-1))
                .accessibilityHidden(true).allowsHitTesting(false)
        }
    }
}

/// The agents ring's card: who needs you, who has just finished and who is working, on this Mac and the Macs Rex
/// connects to. A click on a row shows that pane in Rex; nothing is answered from Pulse.
/// Plain values, not the monitor, so it can be rendered on its own.
struct AgentsCard: View {
    private static let most = 10
    private struct Spot: Equatable { let id: String?, at: Int? }   // the keyboard's row and its place in the card
    let agents: [BreakAgent]
    var dismissed: [String: BreakAgent.Wait] = [:]
    var hold: AgentHold? = nil   // the quiet rule holding the sound and the alert
    var contexts: [String: AgentContext] = [:]   // idle agents' context, by block, where it could be read
    var selection: AgentCardSelection? = nil     // the keyboard's row, while the shortcut has the card open
    let show: (BreakAgent) -> Void
    let clear: (BreakAgent) -> Void
    var refresh: () -> Void = {}   // asks for the idle agents' context to be read; called while the card is open
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil

    var body: some View {
        // every half minute: waits and idle times count up, and a finished agent joins the idle ones after 15 minutes
        TimelineView(.periodic(from: .now, by: 30)) { context in
            let board = AgentBoard(agents, dismissed: dismissed, now: context.date)
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Image(systemName: "person.2.fill").font(.system(size: 13, weight: .semibold))
                    Text("Agents").font(.headline)
                    Spacer()
                    Text(board.summary).font(.caption).foregroundStyle(.pulseSecondary)
                }
                .foregroundStyle(Color.primary)
                if board.rows.isEmpty {
                    Text("No agents are open in Rex.").font(.caption).foregroundStyle(.pulseSecondary)
                } else {
                    let card = board.card, selected = selection?.row(in: board)?.id
                    let rows = AgentRows(rows: card.rows, now: context.date, contexts: contexts, selected: selected, show: show, clear: clear, macs: card.macs)
                    Group {
                        // more than fit a small screen: they scroll, and the keyboard's row stays in view, from the
                        // shortcut opening the card on a row far down, and when that row moves as states change
                        if board.rows.count > Self.most {
                            let spot = Spot(id: selected, at: selected.flatMap { id in card.rows.firstIndex { $0.id == id } })
                            ScrollViewReader { scroll in
                                ScrollView { rows }.frame(height: 400)
                                    .onChange(of: spot, initial: true) { _, spot in
                                        if let id = spot.id { scroll.scrollTo(AgentRows.Target(id: id)) }
                                    }
                            }
                        } else {
                            rows
                        }
                    }
                    .padding(.horizontal, -8)   // a row's highlight reaches past the text's edges
                    let time: (Date) -> String = { $0.formatted(date: .omitted, time: .shortened) }
                    if let line = hold?.line(time) {
                        Label(line, systemImage: "bell.slash.fill")
                            .font(.caption).foregroundStyle(.pulseSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .padding(16)
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: tailEdge == .trailing || tailEdge == .leading ? 320 + BubbleShape.tailWidth : 320)
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
        .task {
            // while the card is open: an idle agent's context is read once, and again only if it couldn't be found
            while !Task.isCancelled {
                refresh()
                try? await Task.sleep(for: .seconds(30))
            }
        }
    }
}

/// The pop-up beside the agents ring, in the usage cards' bubble: whoever needs you, from the moment they do, one row
/// each with what it waits on. It never takes the keyboard. A click on a row shows that pane in Rex, as the card's rows
/// do; the × in its corner (on hover, or always with VoiceOver) closes it until someone else needs you.
/// Plain values, not the monitor, so it can be rendered on its own.
struct AgentsPopup: View {
    static let width: CGFloat = 272
    let rows: [AgentBoard.Row]          // who needs you, in the card's order (`AgentPopup.rows`)
    var lines: [String: String] = [:]   // what each waits on, by block, as one line (`AgentPopup.line`)
    let show: (BreakAgent) -> Void
    let close: () -> Void
    var more: () -> Void = {}           // opens the agents card, for those past the first rows
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil
    @Environment(\.pulseSkin) private var skin
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var hovering = false

    var body: some View {
        let sideways = tailEdge == .leading || tailEdge == .trailing
        // every half minute: the waits count up
        TimelineView(.periodic(from: .now, by: 30)) { context in
            VStack(alignment: .leading, spacing: 1) {
                ForEach(rows.prefix(AgentPopup.most)) { row in
                    PopupRow(row: row, line: lines[row.id] ?? "", now: context.date, show: show)
                }
                if rows.count > AgentPopup.most {
                    Button(action: more) {
                        Text(AgentPopup.more(rows.count - AgentPopup.most))
                            .font(.caption).foregroundStyle(.pulseSecondary)
                            .padding(.horizontal, 8).padding(.vertical, 3)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Opens the agents card")
                }
            }
        }
        .padding(.vertical, 7).padding(.horizontal, 5)   // the rows' own padding is their highlight's
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: Self.width + (sideways ? BubbleShape.tailWidth : 0))
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
        // in the bubble's rounded corner, which its frame covers but the bubble doesn't: clicks there are the pop-up's
        .overlay(alignment: .topLeading) {
            if hovering || voiceOver {
                Button(action: close) {
                    Image(systemName: "xmark")
                        .font(.system(size: 7, weight: .bold))
                        .foregroundStyle(.pulsePrimary)
                        .frame(width: 15, height: 15)
                        .background(Circle().fill((skin.groove?.slab ?? skin.surface).color))
                        .overlay(Circle().strokeBorder(Color.primary.opacity(0.3), lineWidth: 0.6))
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .padding(.leading, tailEdge == .leading ? BubbleShape.tailWidth : 0)
                .padding(.top, tailEdge == .top ? BubbleShape.tailWidth : 0)
                .help("Close until another agent needs you")
                .accessibilityLabel("Close the agents pop-up")
            }
        }
        .onHover { hovering = $0 }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(AgentsAlertView.title(rows.count))
    }

    private struct PopupRow: View {
        let row: AgentBoard.Row
        let line: String
        let now: Date
        let show: (BreakAgent) -> Void
        @State private var hovering = false

        var body: some View {
            let agent = row.agent
            Button { show(agent) } label: {
                HStack(alignment: .top, spacing: 8) {
                    BrandIcon(account: agent.app.account, size: 15).padding(.top, 1)
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text("\(Text(row.pane).fontWeight(.medium))\(Text(agent.host.isEmpty ? "" : " on \(agent.host)").foregroundStyle(.pulseSecondary))")
                                .font(.system(size: 11)).lineLimit(1)
                            Spacer(minLength: 0)
                            Text(row.shortState(now)).font(.caption).lineLimit(1).fixedSize()
                                .foregroundStyle(row.state == .failed ? Color.red : Color.orange)
                        }
                        if !line.isEmpty {
                            // untrusted text, cut to one line: plain, never Markdown
                            Text(verbatim: line).font(.caption).lineLimit(1).truncationMode(.tail)
                                .foregroundStyle(.pulseSecondary)
                        }
                    }
                }
                .foregroundStyle(.pulsePrimary)
                .padding(.vertical, 4).padding(.horizontal, 8)
                .background(Color.primary.opacity(hovering ? 0.1 : 0), in: RoundedRectangle(cornerRadius: 9))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }
            .help("Show in Rex")
            .accessibilityLabel([row.place, row.stateText(now), line].filter { !$0.isEmpty }.joined(separator: ", "))
            .accessibilityHint("Shows this pane in Rex")
        }
    }
}

/// The card's and the alert's rows: a line between those who need you and the rest, and the idle ones under their own
/// heading. With agents on more than one Mac, each Mac's rows come under a header with its counts: "This Mac", then each
/// other Mac by its Rex label.
struct AgentRows: View {
    let rows: [AgentBoard.Row]
    let now: Date
    var contexts: [String: AgentContext] = [:]
    var selected: String? = nil   // the row the keyboard is on
    let show: (BreakAgent) -> Void
    var clear: ((BreakAgent) -> Void)? = nil   // the × on a failed row; the alert has none
    var macs: [(host: String, board: AgentBoard)] = []   // the card's sections (`AgentBoard.card`), whose rows `rows` lists

    var body: some View {
        let sections = Dictionary(uniqueKeysWithValues: macs.map { ($0.host, $0.board) })
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.element.id) { i, row in
                let starts = i == 0 || rows[i - 1].agent.host != row.agent.host   // with one Mac, only the first row
                let mac = starts ? sections[row.agent.host].map { (host: row.agent.host, board: $0) } : nil   // a section's header
                let idleStarts = row.state == .idle && (starts || rows[i - 1].state != .idle)
                if i > 0, mac != nil || idleStarts || (rows[i - 1].agent.needsYou && !row.agent.needsYou) {
                    Rectangle().fill(Color.white.opacity(0.12)).frame(height: 1)
                        .padding(.horizontal, 8).padding(.vertical, 1)
                        .accessibilityHidden(true)
                }
                if let mac {
                    // a long name gives way, its counts never do; the computer marks a Mac, so "Idle · 1" under it
                    // doesn't read as another one. This Mac's computer name is often its owner's, so it isn't shown
                    HStack(spacing: 0) {
                        Image(systemName: "desktopcomputer").padding(.trailing, 5).accessibilityHidden(true)
                        Text(mac.host.isEmpty ? "This Mac" : mac.host).lineLimit(1).truncationMode(.middle)
                        Text(" · \(mac.board.summary)").lineLimit(1).fixedSize()
                    }
                    .modifier(RowsHeading())
                }
                if idleStarts, !starts {   // with nobody else in the card or the Mac, its header already says how many
                    Text("Idle · \(rows[i...].prefix { $0.agent.host == row.agent.host }.count)").modifier(RowsHeading())
                }
                AgentRow(row: row, now: now, context: contexts[row.id], selected: row.id == selected, onHost: macs.isEmpty,
                         show: show, clear: clear)
                    .id(Target(id: row.id))
            }
        }
        .padding(.vertical, -5)   // the rows' own padding is their highlight's
    }

    /// A row itself, for `scrollTo`. Its bare id also names its whole ForEach entry, which begins with the rule and the
    /// headers above it: scrolled to by that, the row stopped below the view.
    struct Target: Hashable { let id: String }

    private struct RowsHeading: ViewModifier {
        func body(content: Content) -> some View {
            content
                .font(.caption.weight(.semibold)).foregroundStyle(.pulseSecondary)
                .padding(.horizontal, 8).padding(.top, 6).padding(.bottom, 2)
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
        }
    }
}

private struct AgentRow: View {
    let row: AgentBoard.Row
    let now: Date
    var context: AgentContext? = nil   // an idle agent's, where it could be read
    var selected = false               // the keyboard is on this row
    var onHost = true                  // "on studio" after a pane on another Mac; not under that Mac's header
    let show: (BreakAgent) -> Void
    let clear: ((BreakAgent) -> Void)?
    @State private var hovering = false

    var body: some View {
        let agent = row.agent, state = row.stateText(now), clears = row.state == .failed && clear != nil
        let context = row.state == .idle ? context?.text ?? "" : ""
        Button { show(agent) } label: {
            HStack(alignment: .top, spacing: 8) {
                BrandIcon(account: agent.app.account, size: 17).padding(.top, 1)
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 8) {
                        Text("\(Text(row.pane).fontWeight(.medium))\(Text(agent.host.isEmpty || !onHost ? "" : " on \(agent.host)").foregroundStyle(.pulseSecondary.opacity(0.8)))")
                            .font(.system(size: 11)).lineLimit(1)
                        Spacer(minLength: 0)
                        Text(state).font(.caption).lineLimit(1).fixedSize()
                            .foregroundStyle(row.state == .waiting ? AnyShapeStyle(Color.orange) : row.state == .failed ? AnyShapeStyle(Color.red) : AnyShapeStyle(.pulseSecondary))
                    }
                    // the agent's own line, as plain text; a failed row keeps the line for its ×; an idle one's context
                    // sits at its end, under the idle time
                    if !agent.msg.isEmpty || clears || !context.isEmpty {
                        HStack(spacing: 8) {
                            Text(verbatim: agent.msg.isEmpty ? " " : agent.msg)
                                .lineLimit(1).padding(.trailing, clears ? 21 : 0)
                            Spacer(minLength: 0)
                            if !context.isEmpty { Text(context).lineLimit(1).fixedSize() }
                        }
                        .font(.caption).foregroundStyle(.pulseSecondary.opacity(0.82))
                    }
                }
            }
            .foregroundStyle(Color.primary)
            .opacity(row.state == .working || row.state == .idle ? 0.78 : 1)
            .padding(.vertical, 5).padding(.horizontal, 8)
            .background(Color.white.opacity(selected ? 0.18 : hovering ? 0.1 : 0), in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help("Show in Rex")
        .accessibilityLabel(row.spoken(now, context: context))
        .accessibilityHint("Shows this pane in Rex")
        .accessibilityAddTraits(selected ? .isSelected : [])
        // beside the row's button, not inside it: a button in a button never fires
        .overlay(alignment: .bottomTrailing) {
            if clears, let clear {
                Button { clear(agent) } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 7, weight: .bold))
                        .foregroundStyle(Color.primary)
                        .frame(width: 13, height: 13)
                        .background(Color.white.opacity(0.14), in: Circle())
                        .frame(width: 21, height: 21)   // a target larger than the mark
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.trailing, 4).padding(.bottom, 1)
                .help("Clear this failed mark. Nothing changes in Rex.")
                .accessibilityLabel("Clear the failed mark on \(row.place)")
            }
        }
    }
}

/// Pulse's alert for agents that have waited: everyone who needs you in one card, which stays until it's dismissed
/// or nobody needs you any more.
struct AgentsAlertView: View {
    let rows: [AgentBoard.Row]       // who needs you
    let finished: [AgentBoard.Row]
    let after: String?               // the quiet rule that held it back
    let show: (BreakAgent) -> Void
    let dismiss: () -> Void

    private static let most = 6   // a taller card would run off a small screen

    static func title(_ count: Int) -> String { count == 1 ? "1 agent needs you" : "\(count) agents need you" }

    var body: some View {
        AlertCard(help: "Closes this alert. The agents stay on the rail.", dismiss: dismiss) {
            Image(systemName: "person.2.fill")
                .font(.system(size: 30))
                .foregroundStyle(Color.orange)
                .accessibilityHidden(true)
            Text(Self.title(rows.count))
                .font(.title2.weight(.semibold))
                .multilineTextAlignment(.center)
                .foregroundStyle(Color.primary)
            if let after {
                Text(after).font(.body).foregroundStyle(.pulseSecondary)
            }
            Divider().padding(.vertical, 4)
            TimelineView(.periodic(from: .now, by: 30)) { context in
                AgentRows(rows: Array(rows.prefix(Self.most)), now: context.date, show: show)
            }
            .padding(.horizontal, -8)
            let more = [rows.count > Self.most ? AgentPopup.more(rows.count - Self.most) : "",
                        finished.isEmpty ? "" : "\(finished.count) more finished: \(finished.map(\.place).joined(separator: ", "))"]
                .filter { !$0.isEmpty }.joined(separator: ". ")
            if !more.isEmpty {
                Text(more).font(.caption).foregroundStyle(.pulseSecondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 4)
            }
        }
    }
}

/// Settings → Agents. A binding and a flag, not AppState, so it can be rendered on its own.
struct AgentSettingsSection: View {
    @Binding var settings: AgentSettings
    let rexFound: Bool
    var shortcut: Binding<HotKeyCombo> = .constant(.agentsDefault)
    var shortcutNote: String? = nil   // why the chosen shortcut isn't working
    var cliInstall: PulseCLIInstall = .current()
    @State private var sounds: [String] = []

    private var onRail: Binding<Bool> {
        Binding(get: { settings.onRail(rexFound: rexFound) }, set: { settings.showOnRail = $0 })
    }

    var body: some View {
        UsageCLISettingsSection(installer: cliInstall)
        Section("On the rail") {
            // the caption is outside the switch: a link in a disabled control couldn't be clicked
            LabeledContent {
                Toggle("Show agents on the rail", isOn: onRail)
                    .labelsHidden().toggleStyle(.switch)
                    .accessibilityRepresentation {
                        Toggle("Show agents on the rail", isOn: onRail).toggleStyle(.checkbox)
                    }
                    .disabled(!rexFound)
            } label: {
                Text("Show agents on the rail")
                if rexFound {
                    Text("Shows agents from Rex on this Mac and its connected Macs.")
                } else {
                    Text("Needs Rex, which Pulse didn't find on this Mac. [Get Rex…](https://www.superlogical.com/rex)")
                }
            }
            LabeledContent {
                HotKeyRecorder(combo: shortcut, name: "agents card shortcut", fallback: .agentsDefault, clearable: true)
            } label: {
                Text("Shortcut for the agents card")
                if let shortcutNote {
                    Text(shortcutNote).foregroundStyle(Color.orange)
                } else {
                    Text("Opens or closes the card from any app.")
                }
            }
            .disabled(!settings.onRail(rexFound: rexFound))
            VStack(alignment: .leading, spacing: 6) {
                Text("Pulse reads agent status. Messages stay private and status is kept in memory.")
                    .font(.callout).foregroundStyle(.pulseSecondary)
                SettingsDisclosure(title: "What Pulse reads") {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("While the ring is on, Pulse reads pane labels and status lines through Rex. It never starts a Rex server. Orange means an agent is waiting, red means it failed, and a tick marks a recent finish.")
                        Text("While the card is open, Pulse also checks context usage for idle local agents. It uses the process start time and open files to find the agent’s session, then reads its token counts. This needs no extra permission.")
                        Text("When an agent needs you, a pop-up beside the ring lists it with what it waits on. Codex doesn’t tell Rex, so for a Codex agent on this Mac waiting on a question, Pulse reads the question from the agent’s session file the same way, when it can tell which one. It never reads a Codex approval’s reason or command.")
                        Text("Use ↑ and ↓ to choose an agent, Return to show its pane in Rex, or Esc to close the card. Replies happen in Rex. Pulse sends no notifications and holds its pop-up, sound and alert while Rex is in front.")
                    }
                    .font(.callout).foregroundStyle(.pulseSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        Group {
            Section("Sounds and alerts") {
                LabeledContent {
                    SoundChoice(title: "Sound when an agent needs you",
                                sound: Binding(get: { settings.sound.isEmpty ? nil : settings.sound }, set: { settings.sound = $0 ?? "" }),
                                sounds: sounds)
                } label: {
                    Text("Sound when an agent needs you")
                    Text("None by default: Rex can play its own")
                }
                .onAppear { sounds = BatterySounds.all().map(\.name) }
                LabeledContent {
                    Picker("Minutes", selection: $settings.waitMinutes) {
                        ForEach(AgentSettings.waitChoices + (AgentSettings.waitChoices.contains(settings.waitMinutes) ? [] : [settings.waitMinutes]), id: \.self) {
                            Text("\($0) min").tag($0)
                        }
                    }
                    .labelsHidden().fixedSize()
                    .disabled(!settings.waitAlert)
                    .accessibilityLabel("Minutes an agent waits before the alert")
                    Toggle("Alert after an agent has waited", isOn: $settings.waitAlert)
                        .labelsHidden().toggleStyle(.switch)
                        .accessibilityLabel("Alert after an agent has waited")
                } label: {
                    Text("Alert after an agent has waited")
                    Text("Pulse's own alert in the middle of the screen, once for each wait. It stays until you click Dismiss, or until nobody needs you any more")
                }
            }
            Section("Hold the pop-up, sounds and alerts") {
                Toggle(isOn: $settings.holdWhilePaused) {
                    Text("While breaks are paused")
                    Text("The pause you choose from the cup on the rail")
                }
                .accessibilityLabel("Hold the agents pop-up, sounds and alerts while breaks are paused")
                Toggle(isOn: $settings.holdDuringCalls) {
                    Text("During calls")
                    Text("While an app is using the microphone, and during a Pulse voice call")
                }
                .accessibilityLabel("Hold the agents pop-up, sounds and alerts during calls")
                Toggle("While the screen is locked", isOn: $settings.holdWhileLocked)
                    .accessibilityLabel("Hold the agents pop-up, sounds and alerts while the screen is locked")
                Text("They always wait during a break on screen and while Rex is in front, too. The rail keeps counting. When the hold ends, the pop-up lists the agents still waiting. If the alert is on and a wait has passed its minutes, one alert covers them all; otherwise the sound you chose plays once.")
                    .font(.caption).foregroundStyle(.pulseSecondary)
            }
        }
        .disabled(!rexFound)
    }
}

/// Settings → Agents → Usage command. Works with or without Rex.
struct UsageCLISettingsSection: View {
    let installer: PulseCLIInstall
    @ObservedObject private var results = SettingsResults.shared
    @State private var status: PulseCLIInstall.Status

    private static let exampleReport = UsageReport.exampleReport()
    private static let exampleText = "$ pulse usage\n" + exampleReport.formattedText()
    private static let exampleJSON = (try? exampleReport.formattedJSON()) ?? ""

    init(installer: PulseCLIInstall = .current()) {
        self.installer = installer
        _status = State(initialValue: installer.status())
    }

    private var installDisplay: String { PulseCLIInstall.abbreviateHome(installer.installURL.path) }
    private var installDirDisplay: String { PulseCLIInstall.abbreviateHome(installer.installURL.deletingLastPathComponent().path) }
    private var bundledDisplay: String { PulseCLIInstall.abbreviateHome(installer.bundledURL.path) }

    private var statusSubtitle: String {
        switch status {
        case .installed:
            "Linked at \(installDisplay)"
        case .notInstalled:
            "Not installed. Links pulse into \(installDirDisplay)."
        case .transientLocation:
            PulseCLIInstall.moveToApplicationsMessage
        case .linkedToOtherPulse(let target, let broken):
            if installer.isTransient {
                "\(broken ? "Broken link" : "Linked to another copy") at \(installDisplay). \(PulseCLIInstall.moveToApplicationsMessage)"
            } else if broken {
                "Broken link at \(installDisplay) (points to \(PulseCLIInstall.abbreviateHome(target)))"
            } else {
                "Linked to another copy (\(PulseCLIInstall.abbreviateHome(target)))"
            }
        case .conflict(let detail):
            detail
        case .bundledMissing:
            "Bundled command not found in this build."
        }
    }

    private var isWarning: Bool {
        switch status {
        case .conflict, .transientLocation, .linkedToOtherPulse(_, broken: true): true
        default: false
        }
    }

    var body: some View {
        Section("Usage command") {
            LabeledContent {
                controls
            } label: {
                Text("Command-line tool")
                Text(statusSubtitle)
                    .foregroundStyle(isWarning ? AnyShapeStyle(Color.orange) : AnyShapeStyle(.pulseSecondary))
            }
            .onAppear { status = installer.status() }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                status = installer.status()
            }

            LabeledContent("Location") {
                Text(verbatim: bundledDisplay)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(.pulseSecondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
                    .help(installer.bundledURL.path)
            }

            if let message = results.cliStatus {
                Text(message)
                    .font(.caption)
                    .foregroundStyle(Color.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("Links into \(installDirDisplay), which must be on your shell’s PATH to run `pulse usage`; otherwise run `\(installDisplay) usage`. Add `--json` for scripts and agents. Makes no network calls.")
                    .font(.callout).foregroundStyle(.pulseSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                exampleBox(Self.exampleText, label: "Example pulse usage output", maxHeight: nil)
                if !Self.exampleJSON.isEmpty {
                    SettingsDisclosure(title: "Example --json output") {
                        exampleBox(Self.exampleJSON, label: "Example pulse usage JSON output", maxHeight: 220)
                    }
                }
            }
        }
    }

    @ViewBuilder private var controls: some View {
        switch status {
        case .notInstalled:
            Button("Install") { run { try installer.install() } }
                .accessibilityLabel("Install pulse command in \(installDirDisplay)")
                .help("Creates a symlink at \(installDisplay) pointing to Pulse’s bundled command")
        case .installed:
            Button("Remove") { run { try installer.remove() } }
                .accessibilityLabel("Remove pulse command from \(installDirDisplay)")
                .help("Removes the symlink at \(installDisplay)")
        case .linkedToOtherPulse:
            HStack(spacing: 8) {
                if installer.canInstall {
                    Button("Update Link") { run { try installer.install() } }
                        .accessibilityLabel("Update \(installDisplay) to point to this copy of Pulse")
                        .help("Updates \(installDisplay) to point to this copy of Pulse")
                }
                Button("Remove") { run { try installer.remove() } }
                    .accessibilityLabel("Remove pulse command from \(installDirDisplay)")
                    .help("Removes the symlink at \(installDisplay)")
            }
        case .bundledMissing, .transientLocation:
            Button("Install") {}
                .disabled(true)
                .accessibilityLabel("Install pulse command in \(installDirDisplay)")
        case .conflict:
            EmptyView()
        }
    }

    private func exampleBox(_ text: String, label: String, maxHeight: CGFloat?) -> some View {
        ScrollView(maxHeight == nil ? .horizontal : [.horizontal, .vertical], showsIndicators: maxHeight != nil) {
            Text(verbatim: text)
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(.pulsePrimary)
                .textSelection(.enabled)
                .fixedSize(horizontal: true, vertical: true)
        }
        .frame(maxWidth: .infinity, maxHeight: maxHeight, alignment: .topLeading)
        .padding(10)
        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))
        .accessibilityLabel(label)
    }

    private func run(_ action: () throws -> Void) {
        do {
            try action()
            results.cliStatus = nil
        } catch {
            results.cliStatus = error.localizedDescription
        }
        status = installer.status()
    }
}

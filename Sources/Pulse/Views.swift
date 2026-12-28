import os
import ServiceManagement
import SwiftUI
import UniformTypeIdentifiers
#if canImport(PulseCore)
import PulseCore
#endif

private struct ShowsRemainingKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues {
    /// Rings, bars and percentages show what's left of each limit instead of what's used.
    var showsRemaining: Bool {
        get { self[ShowsRemainingKey.self] }
        set { self[ShowsRemainingKey.self] = newValue }
    }
}

private let brandIcons: [String: NSImage] = {
    var d: [String: NSImage] = [:]
    for id in AccountID.allCases.map(\.rawValue) + ["openai"] {
        // PNG for logos whose SVG needs filters macOS can't draw (Antigravity's blurs)
        if let url = ["svg", "png"].lazy.compactMap({ Bundle.pulseResources.url(forResource: "Resources/\(id)", withExtension: $0) }).first,
           let img = NSImage(contentsOf: url) {
            // template-tint only monochrome icons; full-color icons render as-is
            let src = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            img.isTemplate = src.contains("currentColor")
            img.size = NSSize(width: 128, height: 128)   // rasterize SVG large, scale down crisp
            d[id] = img
        }
    }
    return d
}()

struct BrandIcon: View {
    let account: AccountID
    var size: CGFloat
    var ink: Color? = nil   // for a one-colour logo (Grok's); nil = the primary label colour

    var body: some View {
        let style = ink.map(AnyShapeStyle.init) ?? AnyShapeStyle(.primary)
        if let img = brandIcons[account.rawValue] {
            Image(nsImage: img)
                .renderingMode(img.isTemplate ? .template : .original)
                .interpolation(.high)
                .resizable()
                .scaledToFit()
                .frame(width: size, height: size)
                .foregroundStyle(style)
        } else {
            Image(systemName: account.glyph)
                .font(.system(size: size * 0.8, weight: .bold))
                .foregroundStyle(style)
        }
    }
}

/// Pool names come from the provider. A new pool keeps the account mark until it has known artwork.
private struct PoolIcon: View {
    let account: AccountID
    let pool: String?
    let size: CGFloat
    var ink: Color?

    var header = false

    var isPair: Bool {
        account == .antigravity && ["claude and gpt", "claude & gpt"].contains(pool?.lowercased() ?? "")
    }

    var body: some View {
        if isPair, let openAI = brandIcons["openai"] {
            let claude = BrandIcon(account: .claude, size: header ? size : size * 0.82)
            let gpt = Image(nsImage: openAI).renderingMode(.template).resizable().interpolation(.high)
                .scaledToFit()
                .foregroundStyle(ink ?? .primary)
                .frame(width: header ? size : size * 0.72, height: header ? size : size * 0.72)
            if header {
                HStack(spacing: 3) { claude; gpt }
            } else {
                ZStack {
                    claude.offset(x: -size * 0.23, y: -size * 0.24)
                    gpt.offset(x: size * 0.23, y: size * 0.23)
                }
                // one layer: beside the tinted logo, Groove's lit edge otherwise takes the colour logo for empty and greys it
                .compositingGroup()
            }
        } else {
            BrandIcon(account: account, size: size, ink: ink)
        }
    }
}

extension CodexPetSession {
    /// Yellow connects, blue listens, red pauses the microphone. nil = off (each view picks its neutral).
    var voiceTint: Color? {
        guard voiceState != .off else { return nil }
        if voiceState == .connecting { return .yellow }
        if microphonePaused { return .red }
        return AccountID.codex.accent
    }
}

private struct CodexPet: View, Animatable {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.pulseSkin) private var skin
    @ObservedObject private var session = CodexPetSession.shared
    var size: CGFloat
    var animatableData: CGFloat { get { size } set { size = newValue } }   // track and sprite grow together on hover
    var animateIdle = true   // false in the collapsed rail: an always-on 10 fps idle loop costs CPU all day
    private static let frames: [CodexPetSprite.State: [CGImage]] = Bundle.pulseResources
        .url(forResource: "Resources/codex-pet", withExtension: "webp")
        .map(CodexPetSprite.frames(from:)) ?? [:]

    /// The pet mirrors the session: waiting while Codex needs an answer (even mid-call) or thinks,
    /// running while it speaks, waving while a voice call is live.
    private var state: CodexPetSprite.State {
        if session.waitingOnYou { return .waiting }
        if session.voiceState == .speaking { return .running }
        if session.voiceState != .off { return .waving }
        return session.thinking ? .waiting : .idle
    }

    var body: some View {
        let still = reduceMotion || (state == .idle && !animateIdle)
        ZStack {
            if let groove = skin.groove {
                // the sprite stays outside the ring's drawing, so its 10 fps frames don't redraw the channel
                GrooveRing(groove: groove, size: size, colour: session.voiceTint, outer: session.voiceTint == nil ? nil : 100) { EmptyView() }
            } else if let tint = session.voiceTint {
                Circle().stroke(tint, lineWidth: size * 0.12)
            } else {
                RingTrack(lineWidth: size * 0.12)
            }
            TimelineView(.animation(minimumInterval: 0.1, paused: still)) { context in
                if let frames = Self.frames[state], frames.count == CodexPetSprite.track(state).durations.count {
                    let index = still ? 0 : CodexPetSprite.frame(state, at: context.date.timeIntervalSinceReferenceDate)
                    Image(decorative: frames[index], scale: 1)
                        .resizable()
                        .interpolation(.none)
                        .scaledToFit()
                } else {
                    BrandIcon(account: .codex, size: size * 0.4)
                }
            }
            .frame(width: size * 0.72, height: size * 0.78)
        }
        .frame(width: size, height: size)
        .overlay(alignment: .bottomTrailing) {
            if session.microphonePaused {
                Image(systemName: "mic.slash.fill")
                    .font(.system(size: max(8, size * 0.22), weight: .bold))
                    .foregroundStyle(.white)
                    .frame(width: max(14, size * 0.36), height: max(14, size * 0.36))
                    .background(.red, in: Circle())
                    .accessibilityHidden(true).allowsHitTesting(false)
            }
        }
    }
}


/// A cap behind a ring's logo, in gray so the arcs stay the account's colour: a lighter level rises as it's used, or falls showing what's left.
private struct CapDisc: View {
    let level: Double   // 0 to 1
    let diameter: CGFloat

    var body: some View {
        ZStack {
            Circle().fill(Color.white.opacity(0.14))
            LinearGradient(colors: [.white.opacity(0.42), .white.opacity(0.20)], startPoint: .top, endPoint: .bottom)
                .frame(width: diameter, height: diameter * level)
                .frame(width: diameter, height: diameter, alignment: .bottom)
            RadialGradient(colors: [.white.opacity(0.22), .clear], center: UnitPoint(x: 0.31, y: 0.25), startRadius: 0, endRadius: diameter * 0.21)
            Circle().strokeBorder(Color.white.opacity(0.16), lineWidth: max(0.5, diameter * 0.03))
        }
        .frame(width: diameter, height: diameter)
        .clipShape(Circle())
    }
}

/// A rail item: its ring with the percentage (or the pet's voice button) under it, or to its right on a horizontal rail.
/// 9 pt beside, because a ring's stroke reaches 3 pt past its frame. Closer at a smaller ring `size`.
func ringItemLayout(beside: Bool, size: CGFloat = 52) -> AnyLayout {
    beside ? AnyLayout(HStackLayout(spacing: 9 * size / 52)) : AnyLayout(VStackLayout(spacing: 6 * size / 52))
}

/// A ring's percentage. Beside its ring it keeps room for two digits, so the rings after it don't shift as a value
/// crosses from 9% to 10%.
struct PercentText: View {
    @Environment(\.pulseSkin) private var skin
    let text: String
    let beside: Bool
    var ring: CGFloat = 52   // its ring's size: 15 pt at the grown rail's, 10 pt at the small one's 28, where "100%" still fits

    var body: some View {
        let size = 10 + 5 * (ring - 28) / 24
        ZStack(alignment: .leading) {
            if beside { Text("00%").hiddenKeepingRoom() }
            Text(text)
        }
        .font(.system(size: size, weight: .semibold).monospacedDigit())
        // Never squeezed: the panel takes the rail's laid-out size, so a number that could shrink would shrink to nothing
        // rather than widen the panel.
        .fixedSize()
        .embossed(skin, size: size)
    }
}

/// The agents or Inbox ring when something new needs you (`AppState.arrivals`): it swells and glows in its colour
/// (`Arrivals.swell`) for `Arrivals.length` after `since`, then rests. Redrawn about 30 times a second only while it
/// pulses; still with Reduce Motion, where the ring's colour alone says it.
struct ArrivalPulse: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let since: Date?
    let colour: Color?
    let size: CGFloat
    @State private var running = false

    static func shadowColour(for colour: Color?) -> Color { colour ?? .clear }
    static func isActive(since: Date?, colour: Color?, running: Bool) -> Bool { running && since != nil && colour != nil }

    func body(content: Content) -> some View {
        let active = Self.isActive(since: since, colour: colour, running: running)
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !active)) { context in
            let swell = active ? Arrivals.swell(at: context.date.timeIntervalSince(since ?? context.date)) : 0
            content
                .scaleEffect(1 + 0.08 * swell)
                .shadow(color: Self.shadowColour(for: colour).opacity(0.8 * swell), radius: size * 0.2 * swell)
        }
        .task(id: PulseTask(since: since, hasColour: colour != nil)) {
            let left = since.map { $0.addingTimeInterval(Arrivals.length).timeIntervalSinceNow } ?? 0
            guard colour != nil, left > 0, !reduceMotion else { return running = false }
            running = true
            try? await Task.sleep(for: .seconds(left))
            if !Task.isCancelled { running = false }
        }
    }

    private struct PulseTask: Equatable { let since: Date?; let hasColour: Bool }
}

/// A ring's badge in its frame's corner: the near-limit mark, the paused mic, the agents ring's tick. Flat in flat themes,
/// a raised disc in Groove.
struct RingBadge: View {
    @Environment(\.pulseSkin) private var skin
    let symbol: String
    var fill: Color = .red
    var ink: Color = .white
    let size: CGFloat
    var weight: Font.Weight = .heavy
    var glyphScale: CGFloat = 0.17

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: max(7, size * glyphScale), weight: weight))
            .foregroundStyle(ink)
            .frame(width: max(11, size * 0.28), height: max(11, size * 0.28))
            .modifier(BadgeDisc(groove: skin.groove, fill: fill))
            .accessibilityHidden(true).allowsHitTesting(false)
    }

    private struct BadgeDisc: ViewModifier {
        let groove: PulseSkin.Groove?
        let fill: Color
        func body(content: Content) -> some View {
            if let groove { content.background { GrooveBubble(groove: groove, fill: fill) } } else { content.background(fill, in: Circle()) }
        }
    }
}

struct RingView: View, Animatable {
    // stroke widths, icon and badge all follow the size: animated together, nothing jumps at the end of a hover's growth
    var animatableData: CGFloat { get { size } set { size = newValue } }
    @Environment(\.showsRemaining) private var remaining
    @Environment(\.pulseSkin) private var skin
    let account: AccountID
    var pool = 0   // which of the account's rings: sets the colour
    var poolName: String?
    let percent: Double?
    var secondary: Double? = nil
    var hasDisc = false            // `[UsageWindow].disc`: the disc behind the icon
    var tertiary: Double? = nil    // how full it is; with no number it stays empty
    var size: CGFloat = 52
    var showPercent = true
    var beside = false   // the percentage to the ring's right, not under it
    var nearLimit = false   // any of the account's windows at 98%+, drawn or not
    var stale = false   // the numbers are from an earlier refresh: dimmed, so they never pass for live ones

    var body: some View {
        let layout = ringItemLayout(beside: beside, size: size)
        layout {
            ZStack {
                if let groove = skin.groove {
                    let mark = PoolIcon(account: account, pool: poolName, size: size * (secondary == nil ? 0.4 : 0.38), ink: groove.onFace.color)
                    GrooveRing(groove: groove, size: size, colour: skin.accent(account, pool: pool),
                               outer: percent.map(shown), inner: secondary.map(shown), twoTracks: secondary != nil,
                               disc: hasDisc ? discLevel : nil) {
                        mark
                    }
                } else {
                    if hasDisc {
                        CapDisc(level: discLevel, diameter: size * 0.61)   // inside the inner track
                    }
                    RingTrack(lineWidth: size * 0.12)
                    if let percent {
                        arc(shown(percent), lineWidth: size * 0.12)
                    }
                    if let secondary {
                        arc(shown(secondary), lineWidth: size * 0.07)
                            .padding(size * 0.16)
                    }
                    PoolIcon(account: account, pool: poolName, size: size * 0.4)
                        .shadow(color: hasDisc ? .black.opacity(0.7) : .clear, radius: size * 0.025)   // keeps the logo clear of a full disc
                }
            }
            .frame(width: size, height: size)
            .compositingGroup()   // dims the ring as one piece, so the track doesn't show through its arcs
            .opacity(stale ? skin.stale : 1)
            // Claude's accent is nearly red, so a red arc alone wouldn't read: same badge style as the pet's paused mic
            .overlay(alignment: .bottomTrailing) {
                if nearLimit { RingBadge(symbol: "exclamationmark", size: size) }
            }
            if showPercent {
                PercentText(text: percent.map { "\(remaining ? 100 - Int($0) : Int($0))%" } ?? "—", beside: beside, ring: size)   // 98.4 used is 98%, so 2% left
                    .foregroundStyle(skin.primary)
                    .opacity(stale ? skin.stale : 1)
                    .transition(.railExtra)
            }
        }
    }

    private func shown(_ used: Double) -> Double { remaining ? 100 - used : used }

    /// How full the disc is, 0 to 1. With no number it's empty, whichever way the rings read.
    private var discLevel: Double {
        tertiary.map { max(0, min(shown($0), 100)) / 100 } ?? 0
    }

    /// Always the account's colour: near a limit the badge and Pulse's alert say so, not the arc.
    private func arc(_ fill: Double, lineWidth: CGFloat) -> some View {
        Circle()
            .trim(from: 0, to: max(0, min(fill, 100)) / 100)
            .stroke(skin.accent(account, pool: pool), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
            .rotationEffect(.degrees(-90))
    }
}

/// The battery as the rail's last ring: green, yellow or red by charge, a bolt while plugged in.
struct BatteryRing: View, Animatable {
    var animatableData: CGFloat { get { size } set { size = newValue } }   // as RingView's
    @Environment(\.pulseSkin) private var skin
    let reading: BatteryReading
    let level: BatteryLevel
    var size: CGFloat = 52
    var showPercent = true
    var beside = false   // the percentage to the ring's right, not under it

    var body: some View {
        let layout = ringItemLayout(beside: beside, size: size)
        layout {
            let colour = level == .ok ? skin.battery : level.color
            let symbol = Image(systemName: reading.onAC ? "bolt.fill" : "battery.\(min(100, (reading.percent + 12) / 25 * 25))percent")
                .font(.system(size: size * (reading.onAC ? 0.34 : 0.26), weight: .semibold))
            ZStack {
                if let groove = skin.groove {
                    GrooveRing(groove: groove, size: size, colour: colour, outer: Double(max(reading.percent, 1))) {
                        symbol.foregroundStyle(groove.onFace.color)
                    }
                } else {
                    RingTrack(lineWidth: size * 0.12)
                    Circle()
                        .trim(from: 0, to: CGFloat(max(reading.percent, 1)) / 100)
                        .stroke(colour, style: StrokeStyle(lineWidth: size * 0.12, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                    symbol.foregroundStyle(Color.primary)
                }
            }
            .frame(width: size, height: size)
            if showPercent {
                PercentText(text: "\(reading.percent)%", beside: beside, ring: size)
                    .foregroundStyle(level == .critical ? skin.alert : skin.primary)
                    .transition(.railExtra)
            }
        }
    }
}

/// The battery ring's card: the charge and its state, where the power goes, and the battery's health. The health is read
/// once per opening (it starts System Information's tool); the rest every 5 s while the card is open.
struct BatteryCard: View {
    let reading: BatteryReading
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil
    @State private var details: BatteryDetails?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: reading.onAC ? "bolt.fill" : "battery.75percent").font(.system(size: 15, weight: .semibold))
                Text("Battery").font(.headline)
                Spacer()
            }
            .foregroundStyle(Color.primary)
            // until the first read, only the charge: a default would claim "not charging" for a frame
            Text(details?.status(reading) ?? "\(reading.percent)%").font(.subheadline).foregroundStyle(Color.primary)
            let lines = [details?.power, details?.health, details?.cycleCount,
                         details?.lowPowerMode == true ? "Low Power Mode is on" : nil].compactMap { $0 }
            if !lines.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(lines, id: \.self) { Text($0) }
                }
                .font(.caption).foregroundStyle(.pulseSecondary)
                .fixedSize(horizontal: false, vertical: true)   // wraps rather than cutting off the power line
            }
        }
        .padding(16)
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: tailEdge == .trailing || tailEdge == .leading ? 320 + BubbleShape.tailWidth : 320)
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
        .task {
            details = BatteryDetails.read()   // the IOKit part at once; the health follows System Information
            let json = await BatteryDetails.profilerJSON()
            while !Task.isCancelled {
                var next = BatteryDetails.read()
                if let json { next?.addHealth(profilerJSON: json) }
                if next != details { details = next }
                try? await Task.sleep(for: .seconds(5))
            }
        }
    }
}

private struct UsageRows: View {
    @Environment(\.pulseSkin) private var skin
    let windows: [UsageWindow]
    let tint: Color

    var body: some View {
        ForEach(Array(windows.filter { !$0.isShare }.enumerated()), id: \.element.id) { i, w in
            WindowRow(window: w, tint: tint, dim: i > 0)
        }
        let products = windows.filter(\.isShare).sorted { ($0.percentUsed ?? -1) > ($1.percentUsed ?? -1) }
        if !products.isEmpty {
            let total = windows.first { $0.id == "period_all" }
            VStack(alignment: .leading, spacing: 8) {
                Text("Usage by product").font(.subheadline.weight(.semibold))
                if total?.percentUsed == 0, products.allSatisfy({ $0.percentUsed == 0 }) {
                    Text("No usage this period").font(.caption).foregroundStyle(skin.secondary)
                } else {
                    ForEach(products) { product in
                        WindowRow(window: product, tint: tint, dim: true, creditTotal: total)
                            .accessibilityElement(children: .combine)
                    }
                }
            }
            .foregroundStyle(skin.primary)
        }
    }
}

struct WindowRow: View {
    @Environment(\.showsRemaining) private var remaining
    @Environment(\.pulseSkin) private var skin
    let window: UsageWindow
    var tint: Color = .white
    var dim = false   // a later window of the account: its colour at half strength
    var creditTotal: UsageWindow?

    private var reading: (value: Double, caption: String)? {
        if window.isShare {
            guard let creditTotal, let share = window.shareOfUsage(total: creditTotal.percentUsed) else { return nil }
            return (share.percent, share.label + " " + creditTotal.productShareLabel)
        }
        guard let used = window.percentUsed else { return nil }
        let left = window.showsLeft(remaining)
        return (max(0, min(left ? 100 - used : used, 100)), left ? "\(100 - Int(used))% Left" : "\(Int(used))% Used")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(window.label)
                .font(.subheadline)
                .foregroundStyle(skin.primary)
                .embossed(skin, size: 11)
            if let reading {
                let value = reading.value
                let alert = window.isNearLimit
                let fill = alert ? Color.red : tint.opacity(dim ? 0.5 : 1)
                if let groove = skin.groove {
                    GrooveBar(groove: groove, value: value,
                              colour: alert ? skin.alert : dim ? tint.pulseMix(with: groove.secondBarGround.color, by: 0.5) : tint)
                        .accessibilityRepresentation { ProgressView(value: value, total: 100) }   // as a flat theme's bar reads
                } else {
                    // Drawn, never a native ProgressView: that one is grey in a window that isn't key, and Pulse's panels rarely are.
                    GeometryReader { geometry in
                        Capsule().fill(fill)
                            .frame(width: geometry.size.width * value / 100)
                    }
                    .background(skin.track.color, in: Capsule())
                    .frame(height: 6)
                    .accessibilityRepresentation { ProgressView(value: value, total: 100) }
                }
                HStack {
                    Text(reading.caption).font(.caption)
                        .foregroundStyle(alert ? skin.alert : skin.secondary)
                    Spacer()
                    Text(resetLabel(window.resetsAt)).font(.caption)
                }
                .foregroundStyle(skin.secondary)
                .embossed(skin, size: 10)
                if let forecast = forecastLabel(window.forecast) {
                    Text(forecast).font(.caption).foregroundStyle(skin.secondary).embossed(skin, size: 10)
                }
            } else if window.isShare {
                Text("Unavailable").font(.caption).foregroundStyle(skin.secondary)
            } else if let reset = window.resetsAt, reset <= .now {
                Text("Reset since the last update").font(.caption).foregroundStyle(skin.secondary).embossed(skin, size: 10)
            }
        }
    }
}

/// Rounded card plus a tail (pointing at the rail) as one shape, so the glass renders as a single piece.
struct BubbleShape: Shape {
    static let tailWidth: CGFloat = 13
    var edge: Edge = .trailing
    var at: CGFloat? = nil   // where the tail sits along its edge; nil = the middle
    func path(in rect: CGRect) -> Path {
        let t = Self.tailWidth
        // Kept clear of the 18pt corners by half the tail's 24pt base.
        let along = edge == .top || edge == .bottom ? rect.width : rect.height
        let c = min(max(at ?? along / 2, 30), along - 30)
        let body: CGRect
        switch edge {
        case .trailing: body = CGRect(x: 0, y: 0, width: rect.width - t, height: rect.height)
        case .leading:  body = CGRect(x: t, y: 0, width: rect.width - t, height: rect.height)
        case .top:      body = CGRect(x: 0, y: t, width: rect.width, height: rect.height - t)
        case .bottom:   body = CGRect(x: 0, y: 0, width: rect.width, height: rect.height - t)
        }
        // Extend the tail's slanted sides slightly into `body` so `union` absorbs the base cleanly even where
        // continuous 18 pt corners curve past 18 pt from the edge (~27.5 pt).
        let inset: CGFloat = 4
        let half = 12 * (t + inset) / t
        var p = Path()
        switch edge {
        case .trailing:
            p.move(to: CGPoint(x: body.maxX - inset, y: rect.minY + c - half))
            p.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + c))
            p.addLine(to: CGPoint(x: body.maxX - inset, y: rect.minY + c + half))
        case .leading:
            p.move(to: CGPoint(x: body.minX + inset, y: rect.minY + c - half))
            p.addLine(to: CGPoint(x: 0, y: rect.minY + c))
            p.addLine(to: CGPoint(x: body.minX + inset, y: rect.minY + c + half))
        case .top:
            p.move(to: CGPoint(x: rect.minX + c - half, y: body.minY + inset))
            p.addLine(to: CGPoint(x: rect.minX + c, y: 0))
            p.addLine(to: CGPoint(x: rect.minX + c + half, y: body.minY + inset))
        case .bottom:
            p.move(to: CGPoint(x: rect.minX + c - half, y: body.maxY - inset))
            p.addLine(to: CGPoint(x: rect.minX + c, y: rect.maxY))
            p.addLine(to: CGPoint(x: rect.minX + c + half, y: body.maxY - inset))
        }
        p.closeSubpath()
        return Path(roundedRect: body, cornerRadius: 18).union(p)
    }
}

/// The usage card's and the menu bar popover's way to sign in, for the accounts Pulse can sign in itself.
struct ConnectButton: View {
    let snapshot: AccountSnapshot

    var body: some View {
        if let title = snapshot.connectTitle {
            Button(title) {
                let present = snapshot.id == .claude ? WebLogin.presentClaude : WebLogin.presentGrok
                present { Task { await AppState.shared?.refreshAll() } }
            }
        }
    }
}

struct UsageCard: View {
    @Environment(\.pulseSkin) private var skin
    let snapshot: AccountSnapshot
    let windows: [UsageWindow]   // read by the rail's view, which redraws every refresh: an open card follows a reset passing
    var pool = 0
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                let name = windows.first?.pool
                let mark = PoolIcon(account: snapshot.id, pool: name, size: 17, ink: skin.primary, header: true)
                mark.raised(skin)
                Text(name.map { "\(snapshot.displayName) · \($0.replacingOccurrences(of: " and ", with: " & "))" } ?? "\(snapshot.displayName) Usage").font(.headline).embossed(skin, size: 13)
                Spacer()
                Text(snapshot.planLabel).font(.caption).foregroundStyle(.pulseSecondary).embossed(skin, size: 10)
            }
            .foregroundStyle(.pulsePrimary)
            UsageRows(windows: windows, tint: skin.accent(snapshot.id, pool: pool))
            if let msg = snapshot.displaySnapshot().healthMessage {
                Text(msg).font(.caption).foregroundStyle(.pulseSecondary)
                    .fixedSize(horizontal: false, vertical: true)   // wraps: a failure's reason is the part you need
                    .embossed(skin, size: 10)
            }
            ConnectButton(snapshot: snapshot)
        }
        .padding(16)
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: tailEdge == .trailing || tailEdge == .leading ? 320 + BubbleShape.tailWidth : 320)
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
    }
}

/// The pet's popout: Codex quick chat, live voice, and what the agent is doing, on the same bubble
/// as the usage cards. Everything here is the Codex app-server's own session (see CodexChat.swift).
struct PetCard: View {
    @ObservedObject private var session = CodexPetSession.shared
    @FocusState private var composing: Bool
    @State private var following = true   // the transcript is at its bottom, so new text scrolls it
    @State private var previousScrollOffset: CGFloat?

    /// Codex's replies with their inline Markdown (bold, italics, code, links); lists stay as written, and fenced
    /// code keeps its lines in a monospaced font.
    private static func inlineMarkdown(_ text: String) -> AttributedString {
        CodexPetSession.fenceParts(text).reduce(into: AttributedString()) { out, part in
            if part.code {
                var block = AttributedString(part.text)
                block.font = .system(.callout, design: .monospaced)
                out += block
            } else {
                out += (try? AttributedString(markdown: part.text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
                    ?? AttributedString(part.text)
            }
        }
    }

    private struct Bubble: View, Equatable {
        @Environment(\.colorScheme) private var scheme
        let message: ChatMessage

        static func == (lhs: Self, rhs: Self) -> Bool {
            lhs.message.id == rhs.message.id && lhs.message.role == rhs.message.role
                && lhs.message.text == rhs.message.text && lhs.message.caption == rhs.message.caption
        }

        var body: some View {
            let m = message
            if m.role == .note {   // Pulse's own notice, not a message and not input: a small centered line
                Text(m.text).font(.caption).foregroundStyle(.pulseSecondary).multilineTextAlignment(.center)
                    .textSelection(.enabled).frame(maxWidth: .infinity).padding(.vertical, 2).id(m.id)
            } else {
                HStack {
                    if m.role == .user { Spacer(minLength: 40) }
                    VStack(alignment: .leading, spacing: 2) {
                        // Results of work a call started: never one of the spoken replies.
                        if let caption = m.caption { Text(caption).font(.caption2).foregroundStyle(.pulseSecondary) }
                        Text(m.role == .user ? AttributedString(m.text) : inlineMarkdown(m.text))
                            .font(.callout)
                            .textSelection(.enabled)
                            .padding(.horizontal, 10).padding(.vertical, 6)
                            .background(RoundedRectangle(cornerRadius: 12)
                                .fill(m.role == .user ? AccountID.codex.accent.opacity(0.35)
                                                      : m.caption != nil ? Color.clear
                                                      : Color(white: scheme == .light ? 0.90 : 0.16)))
                            .overlay { if m.caption != nil { RoundedRectangle(cornerRadius: 12).strokeBorder(.pulseSecondary.opacity(0.5)) } }
                    }
                    .accessibilityElement(children: .combine)
                    if m.role != .user { Spacer(minLength: 40) }
                }
                .id(m.id)
            }
        }
    }
    var tailEdge: Edge = .trailing
    var tailAt: CGFloat? = nil
    var showUsage: (() -> Void)?   // nil while Codex usage is switched off

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                BrandIcon(account: .codex, size: 17)
                // Takes only the width left over, so the details truncate instead of squeezing the buttons.
                VStack(alignment: .leading, spacing: 0) {
                    Text("Codex").font(.headline)
                    if !session.workModels.isEmpty {
                        workModelMenu(workDetail ?? "Choose a work model", label: modelLine ?? "Choose a work model")
                    } else if let model = modelLine {
                        Text(model).font(.caption2).foregroundStyle(.pulseSecondary).lineLimit(1)
                    }
                    if let split = splitLine {   // its own line: a menu label never wraps, so it would cut this off
                        Text(split).font(.caption2).foregroundStyle(.pulseSecondary)   // wraps fully: pending notices can be long
                    }
                    if let place = placeDetail {
                        Text(place).font(.caption2).foregroundStyle(.pulseSecondary).lineLimit(1).truncationMode(.middle)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let showUsage {
                    Button("Usage", action: showUsage).buttonStyle(.borderless).font(.caption)
                        .foregroundStyle(.pulseSecondary).fixedSize()
                }
                Button { session.clear() } label: { Image(systemName: "square.and.pencil") }
                    .buttonStyle(.borderless).help("New conversation: starts over and stops running helpers")
                    .accessibilityLabel("New conversation").accessibilityHint("Starts over and stops running helpers")
            }
            .foregroundStyle(Color.primary)

            if !session.activity.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(session.activity) { pill in
                            HStack(spacing: 4) {
                                if !pill.done { ProgressView().controlSize(.mini) }
                                Text(pill.label).lineLimit(1)
                            }
                            .font(.caption2)
                            .padding(.horizontal, 8).padding(.vertical, 3)
                            .background(Capsule().fill(AccountID.codex.accent.opacity(pill.done ? 0.18 : 0.35)))
                        }
                    }
                }
                .foregroundStyle(Color.primary)
            }

            transcript

            if session.helpersWorking > 0 {
                Label(session.helpersWorking == 1 ? "A helper is working" : "\(session.helpersWorking) helpers are working", systemImage: "person.2")
                    .font(.caption).foregroundStyle(.pulseSecondary)
            }

            if session.microphonePaused {
                Label("Microphone paused · voice still on", systemImage: "mic.slash.fill")
                    .font(.caption).foregroundStyle(.pulseSecondary)
            }

            if let status = session.status {
                Text(status).font(.caption)
                    .foregroundStyle(status == CodexPetSession.reconnectNote ? AnyShapeStyle(.pulseSecondary) : AnyShapeStyle(.red.opacity(0.85)))
                    .lineLimit(3).help(status)
                if session.microphoneBlocked {
                    Button("Open Microphone Settings") {
                        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!)
                    }
                    .buttonStyle(.link).font(.caption)
                }
            }

            HStack(spacing: 8) {
                TextField("Ask Codex…", text: $session.draft, axis: .vertical)
                    .textFieldStyle(.roundedBorder)
                    .lineLimit(1...4)
                    .focused($composing)
                    .onSubmit { submit() }
                // Fixed slots: Send never moves and Stop never appears where a click meant for Send lands.
                Button { submit() } label: { Image(systemName: "arrow.up.circle.fill") }
                    .buttonStyle(.borderless).help("Send").accessibilityLabel("Send")
                    .disabled(session.draft.trimmingCharacters(in: .whitespaces).isEmpty || !session.canSend)
                // Stop stays while helpers work, even with the pet free.
                Button { session.interrupt() } label: { Image(systemName: "stop.circle.fill") }
                    .buttonStyle(.borderless).help("Stop work and helpers").accessibilityLabel("Stop work and helpers")
                    .opacity(session.thinking || session.helpersWorking > 0 ? 1 : 0)
                    .disabled(!session.thinking && session.helpersWorking == 0)
                    .accessibilityHidden(!session.thinking && session.helpersWorking == 0)
                voiceButton
            }
            .font(.title3)
            .foregroundStyle(Color.primary)
        }
        .padding(16)
        .padding(Edge.Set(tailEdge), BubbleShape.tailWidth)
        .frame(width: tailEdge == .trailing || tailEdge == .leading ? 340 + BubbleShape.tailWidth : 340)
        .pulseSurface(in: BubbleShape(edge: tailEdge, at: tailAt))
        .task { session.reopen(); session.loadWorkModels(); try? await Task.sleep(for: .milliseconds(200)); composing = true }   // after the panel is key
        .onExitCommand {
            // Escape: end the call and hand the keyboard back to whatever was in front
            session.stopVoice()
            AppState.shared?.collapseOverlay()
        }
    }

    private var transcript: some View {
        ScrollViewReader { proxy in
            transcriptScrollView
                .environment(\.openURL, OpenURLAction { openLink($0) })
                .frame(maxHeight: 260)
                .fixedSize(horizontal: false, vertical: true)   // grows with the transcript, scrolls past 260pt
                .onChange(of: session.messages.last?.text) { _, _ in
                    // Scrolled up to read, the reader stays put; what they send always shows.
                    guard let last = session.messages.last, following || last.role == .user else { return }
                    proxy.scrollTo(last.id, anchor: .bottom)
                }
                .onAppear {   // reopening the card shows where the conversation is, not its oldest message
                    DispatchQueue.main.async { if let last = session.messages.last { proxy.scrollTo(last.id, anchor: .bottom) } }
                }
        }
    }

    @ViewBuilder private var transcriptScrollView: some View {
        if #available(macOS 15, *) {
            ScrollView { transcriptMessages }
                .onScrollGeometryChange(for: ScrollGeometry.self, of: { $0 }) { old, new in
                    following = transcriptFollows(following, oldOffset: old.contentOffset.y, offset: new.contentOffset.y,
                                                  visible: new.containerSize.height, content: new.contentSize.height)
                }
        } else {
            ScrollView {
                transcriptMessages.onGeometryChange(for: TranscriptGeometry?.self) { proxy in
                    proxy.bounds(of: .scrollView).map { TranscriptGeometry(viewport: $0, contentHeight: proxy.size.height) }
                } action: { sample in
                    guard let sample else { return }
                    let offset = sample.viewport.minY
                    following = transcriptFollows(following, oldOffset: previousScrollOffset ?? offset, offset: offset,
                                                  visible: sample.viewport.height, content: sample.contentHeight)
                    previousScrollOffset = offset
                }
            }
        }
    }

    private struct TranscriptGeometry: Equatable {
        let viewport: CGRect
        let contentHeight: CGFloat
    }

    private var transcriptMessages: some View {
        LazyVStack(alignment: .leading, spacing: 8) {
            if session.canLoadEarlier {
                Button("Load earlier messages") { session.loadEarlier() }
                    .buttonStyle(.borderless).font(.caption).foregroundStyle(.pulseSecondary)
            }
            if session.messages.isEmpty {
                Text(session.voiceState == .off ? "Type, or tap the waveform to talk. Same Codex sign-in, same threads."
                     : session.voiceState == .connecting ? "Starting microphone…"
                     : session.microphonePaused ? "Use the microphone button or shortcut to talk." : "Listening…")
                    .font(.caption).foregroundStyle(.pulseSecondary)
            }
            ForEach(session.messages) { m in
                Bubble(message: m)
            }
            if session.waitingOnYou {
                Label("Waiting for your answer in the Codex prompt", systemImage: "hand.raised")
                    .font(.caption).foregroundStyle(.pulseSecondary).id("thinking")
            } else if session.thinking, !(session.messages.last?.live ?? false) {
                HStack(spacing: 6) { ProgressView().controlSize(.small); Text("Thinking…").font(.caption) }
                    .foregroundStyle(.pulseSecondary).id("thinking")
            }
        }
        .foregroundStyle(Color.primary)
    }

    private var voiceButton: some View {
        HStack(spacing: 6) {
            if session.voiceState != .off {
                Button { session.muted.toggle() } label: {
                    Image(systemName: session.muted ? "mic.slash.fill" : "mic.fill")
                }
                .buttonStyle(.borderless).help(session.muted ? "Unmute" : "Mute").accessibilityLabel(session.muted ? "Unmute" : "Mute")
            }
            Button { session.toggleVoice() } label: {
                Image(systemName: session.voiceState == .off ? "waveform.circle" : "waveform.circle.fill")
                    .foregroundStyle(session.voiceTint ?? Color.primary)
                    .symbolEffect(.variableColor.iterative, isActive: session.voiceState == .connecting)
            }
            .buttonStyle(.borderless)
            .help(session.voiceState == .off ? "Start live voice" : "End live voice")
            .accessibilityLabel(session.voiceState == .off ? "Start live voice" : "End live voice")
        }
    }

    /// Model · folder · since when, as Codex reported them for the open conversation.
    /// Model · effort, as Codex reported them (or the saved choice before a conversation).
    private var workDetail: String? {
        let parts = [modelLine, splitLine].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// The model, with its effort when the pet and helpers share it.
    private var modelLine: String? {
        let split = session.nextSplit != nil || session.helperEffort != nil
        let parts = [session.shownModel, split ? nil : session.shownEffort].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// The pet's and helpers' efforts when they differ, and what changes from the next open.
    private var splitLine: String? {
        // Before a conversation opens, the split it will get previews from the pick.
        let next = session.nextSplit
        let talk = next.map { "talks at \($0.talk)" } ?? (session.helperEffort != nil ? session.shownEffort.map { "talks at \($0)" } : nil)
        let parts = [talk, next.map { "helpers at \($0.helpers)" } ?? session.helperEffort.map { "helpers at \($0)" },
                     session.pendingModel.map { "switches to \($0) from the next open" },
                     session.pendingHelperEffort.map { "helpers at \($0) from the next open" }].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// Folder · since when, for the open conversation.
    private var placeDetail: String? {
        let started = session.conversationStarted.map { "since " + $0.formatted(.dateTime.month(.abbreviated).day()) }
        let parts = [session.folder, started].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// The header detail doubles as the work-model menu: the model doing Codex's work and its effort,
    /// never the voice's own realtime model.
    private func workModelMenu(_ detail: String, label: String) -> some View {
        let planned = session.nextSplit != nil ? " (for the next conversation)" : ""
        return Menu {
            Section("Work model · the voice stays the same") {
                ForEach(session.workModels) { work in
                    Menu(work.id == session.shownModel ? "✓ " + work.name : work.name) {
                        ForEach(work.efforts, id: \.self) { level in
                            Button(work.id == session.shownModel && level == session.chosenEffort ? "✓ " + level : level) {
                                session.chooseWork(model: work.id, effort: level)
                            }
                        }
                    }
                }
            }
        } label: {
            HStack(spacing: 3) {
                Text(label).lineLimit(1).truncationMode(.tail)
                Image(systemName: "chevron.down").font(.system(size: 7, weight: .semibold))
            }
            .font(.caption2).foregroundStyle(.pulseSecondary)
        }
        .menuStyle(.button).buttonStyle(.plain)   // a plain label lines up with the lines around it
        .menuIndicator(.hidden)   // the label draws its own arrow
        .fixedSize()
        .disabled(session.choosingWork)
        .help("Work model: \(detail)\(planned). Choose the model and effort Codex works with; the voice doesn't change. With helpers and an effort above medium, the pet talks at medium and helpers work at the effort you pick; a new helper effort, or a model that can't run the helpers' current effort, applies from the next conversation or Pulse restart.")
        .accessibilityLabel("Work model: \(detail)\(planned)")
    }

    /// A link in a reply: web and mail links open; a file opens or is shown in Finder as `linkOpens` decides.
    private func openLink(_ url: URL) -> OpenURLAction.Result {
        guard let target = CodexPetSession.linkTarget(url, folder: session.homeFolder) else { return .discarded }
        guard target.isFileURL else { return .systemAction(target) }
        guard let file = CodexPetSession.linkOpens(target) else { return .discarded }
        if file.open { NSWorkspace.shared.open(file.url) } else { NSWorkspace.shared.activateFileViewerSelecting([file.url]) }
        return .handled
    }

    private func submit() {
        guard !session.draft.trimmingCharacters(in: .whitespaces).isEmpty, session.canSend else { return }
        session.send(session.draft)
        session.draft = ""
    }
}

struct OverlayView: View {
    @ObservedObject var state: AppState
    var onSize: ((CGSize) -> Void)? = nil
    var onDrag: (() -> Void)? = nil
    var onDrop: (() -> Void)? = nil
    var onRailFrame: ((CGRect) -> Void)? = nil
    var onCardFrame: ((CGRect) -> Void)? = nil
    var onPillFrame: ((CGRect) -> Void)? = nil
    var onBreakMenu: ((CGRect, @escaping () -> Void) -> Void)? = nil   // the cup's frame, and how to open Break settings
    var pointerInside: (() -> Bool)? = nil   // whether the pointer is really over the panel
    var morph = MorphPlacement()   // the controller's: set while a hover grows or shrinks the rail
    @ObservedObject private var battery = BatteryMonitor.shared
    @ObservedObject private var breaks = BreakController.shared
    @ObservedObject private var agents = AgentsMonitor.shared
    @ObservedObject private var inbox = InboxMonitor.shared
    @ObservedObject private var themes = ThemeStore.shared
    @Environment(\.colorSchemeContrast) private var contrast   // for the tuck ticks' colours, read here above the presentation
    @Environment(\.openSettings) private var openSettings
    @State private var exitWatch: Task<Void, Never>?
    @State private var awaitingRail = false   // came in beside the agents pop-up: the rail grows once reached
    @State private var sliverRest = SliverRest()   // tucked: a rest on the sliver under way

    /// The pointer is on the rail, or a card is open beside it.
    private var inUse: Bool { state.hoveringOverlay || state.cardVisible || state.petVisible }
    private var expanded: Bool { !state.tuckedAway && (inUse || state.persisted.railView == .expanded) }
    /// The agents ring is on the rail: switched on, and Rex is on this Mac.
    private var showsAgents: Bool { state.persisted.agents.onRail(rexFound: agents.rexFound) }
    /// The Plannotator Inbox ring is on the rail: switched on, and Plannotator is on this Mac.
    private var showsInbox: Bool { state.persisted.showInbox == true && inbox.found }
    /// The agents pop-up beside the ring: someone needs you, and no card is open (one would list the same agents).
    private var popupShown: Bool { showsAgents && !agents.popup.isEmpty && !state.cardVisible && !state.petVisible }
    /// The agents pop-up or a break's countdown is beside the rail: a rail growing as the pointer heads for one would move it.
    private var waitsForRail: Bool { popupShown || breaks.phase.isCountdown }
    /// The cup is on the rail: after the rings, only while grown (pausing breaks is a choice, never something that pops up
    /// on hover), and on a rail of only what needs you while a break counts down.
    private var cupShown: Bool {
        breaks.settings.enabled && !state.tuckedAway && (shownItems(voiceOn: voiceOn).map { $0.contains("breaks") } ?? expanded)
    }
    @State private var itemFrames: [String: CGRect] = [:]   // the pet, each ring and the cup, so a tail points at its own
    /// "battery", "agents" or "inbox": the open card is that ring's. In AppState, where the agents shortcut can open it too.
    private var sideCard: String? {
        get { state.sideCard }
        nonmutating set { state.sideCard = newValue }
    }
    @State private var cardFrame = CGRect.zero
    @State private var compactRailSize: CGSize?
    @State private var railFrame = CGRect.zero
    @State private var railSpan = CGRect.zero   // the rail with Preview's mark: what a card and the countdown are centred on
    @State private var pillFrame = CGRect.zero   // a break's countdown
    @State private var pillMove: CGFloat = 0   // its last move to the cup: one leaving shrinks there, not at the middle

    private func ringKey(_ id: AccountID, pool: Int) -> String { pool == 0 ? id.rawValue : "\(id.rawValue).\(pool)" }

    private func ringPools(_ id: AccountID) -> [(index: Int, windows: [UsageWindow])] {
        (state.displayedSnapshot(for: id)?.shownWindows() ?? []).ringPools { !state.showsPool(id, $0).wrappedValue }
    }

    @State private var voiceOn = false

    /// The rail's items and whether each needs you: an agent waiting or failed, an Inbox thread waiting, a limit near its
    /// end, a low battery, the pet during a call (a live microphone is never hidden), the cup as a break counts down.
    private var railItems: [RailItem] {
        var items: [RailItem] = []
        if showsAgents { items.append(RailItem(id: "agents", needsYou: agents.board.needsYou > 0)) }
        if showsInbox { items.append(RailItem(id: "inbox", needsYou: inbox.board.map { $0.number > 0 })) }
        for id in state.enabledAccounts {
            for pool in ringPools(id) {
                items.append(RailItem(id: ringKey(id, pool: pool.index), needsYou: pool.windows.contains(where: \.isNearLimit)))
            }
        }
        if state.persisted.battery.showInRail, let reading = battery.reading {
            items.append(RailItem(id: "battery", needsYou: !reading.onAC && state.persisted.battery.level(reading.percent) != .ok))
        }
        if state.showsPet { items.append(RailItem(id: "pet", needsYou: voiceOn)) }
        if breaks.settings.enabled { items.append(RailItem(id: "breaks", needsYou: breaks.phase.isCountdown)) }
        return items
    }

    /// What the rail shows; nil when that's everything. An open card's own item is always there for it to point at.
    func shownItems(voiceOn: Bool) -> Set<String>? {
        guard state.persisted.railView == .needsYou else { return nil }
        var shown = state.railItems.isEmpty ? RailItem.shown(railItems, before: []) : state.railItems
        // with the countdown, not just after it (`updateRailItems`): the panel has made room for both by then
        if breaks.phase.isCountdown, !inUse, !awaitingRail { shown.insert("breaks") }
        if state.petVisible || voiceOn { shown.insert("pet") }
        if state.cardVisible { shown.insert(sideCard ?? ringKey(state.selected, pool: state.selectedPool)) }
        return shown
    }

    /// Rings join and leave once the pointer and any card are off the rail: one doing so meanwhile would move the ring
    /// about to be clicked. After this update, so the panel can make room before SwiftUI lays the change out.
    private func updateRailItems() {
        DispatchQueue.main.async {
            guard !inUse, !awaitingRail else { return }
            let now = RailItem.shown(railItems, before: state.railItems)
            if now != state.railItems { state.railItems = now }
        }
    }

    /// The tail's position along the card's edge: at the rail item that opened the card.
    private func tailAt(_ item: String) -> CGFloat? { tailAt(item, on: cardFrame) }

    private func tailAt(_ item: String, on frame: CGRect) -> CGFloat? {
        guard let target = itemFrames[item], frame != .zero else { return nil }
        return ringCentre(target) - (state.dock.isVertical ? frame.minY : frame.minX)
    }

    /// An item is its ring with the percentage under it (vertical rail) or to its right (horizontal): the tail points at the ring.
    private func ringCentre(_ item: CGRect) -> CGFloat {
        (state.dock.isVertical ? item.minY : item.minX) + min(item.width, item.height) / 2
    }

    /// The rail item an open card, or the agents pop-up, belongs to.
    private var openItem: String? {
        state.petVisible ? "pet" : popupShown ? "agents"
            : state.cardVisible ? sideCard ?? ringKey(state.selected, pool: state.selectedPool) : nil
    }

    /// How far along the rail an open card moves so its tail lands on the item that opened it, and a break's countdown so
    /// its tail lands on the cup (`besideRail`). Centred on a long rail, neither could reach the items near its ends.
    private var besideMoves: (card: CGFloat, countdown: CGFloat) {
        let vertical = state.dock.isVertical
        func part(_ item: String?, _ frame: CGRect) -> (length: CGFloat, item: CGFloat?) {
            let target = item.flatMap { frame == .zero || railSpan == .zero ? nil : itemFrames[$0] }
            return (vertical ? frame.height : frame.width,
                    target.map { ringCentre($0) - (vertical ? railSpan.midY : railSpan.midX) })
        }
        return besideRail(vertical ? railSpan.height : railSpan.width, card: openItem.map { part($0, cardFrame) },
                          countdown: breaks.phase.isCountdown ? part(cupShown ? "breaks" : nil, pillFrame) : nil)
    }

    var body: some View {
        // Animated only inside a morph's box: elsewhere the panel resizes at once, and the rail would slide from its old spot.
        DockPlacement(morph: morph) { content }
            .animation(morph.dock == nil ? nil : .smooth(duration: hoverSeconds()), value: state.hoveringOverlay)
            .animation(morph.dock == nil ? nil : .smooth(duration: hoverSeconds()), value: state.persisted.railView)
            .animation(morph.dock == nil ? nil : .smooth(duration: hoverSeconds()), value: state.railItems)
            .animation(morph.dock == nil ? nil : .smooth(duration: hoverSeconds()), value: cupShown)
            .onChange(of: railItems, initial: true) { updateRailItems() }
            .onChange(of: inUse || awaitingRail) { updateRailItems() }   // let go: what came or went meanwhile shows
            .onReceive(CodexPetSession.shared.$voiceState.map { $0 != .off }.removeDuplicates()) { voiceOn = $0 }
    }

    @ViewBuilder private var content: some View {
        let layout = state.dock.isVertical
            ? AnyLayout(HStackLayout(alignment: .center, spacing: 16))
            : AnyLayout(VStackLayout(spacing: 16))
        let tail: Edge = switch state.dock {
        case .left: .leading
        case .top: .top
        case .bottom: .bottom
        case .right: .trailing
        }
        layout {
            // The card sits on the far side of the rail from the docked edge, its tail pointing at the rail. A ForEach keeps
            // the rail one view on every edge, so a drop's animation moves its rings into the new layout.
            ForEach(state.dock == .top || state.dock == .left ? ["rail", "card"] : ["card", "rail"], id: \.self) { part in
                if part == "rail" {
                    railWithMark.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { railSpan = $0 }
                } else {
                    card(tail: tail)
                }
            }
        }
        // A drop animates layout inside its glide's box, a hover inside its morph's box (see body).
        .padding(12)
        .onHover { over in
            // the sliver never expands; with peeking on, a rest on it slides the rail out: the pointer's moves decide (below)
            guard !state.dragging, !state.gliding, !state.tuckedAway else { return }
            exitWatch?.cancel(); exitWatch = nil
            awaitingRail = false
            if over {
                // beside the agents pop-up or a countdown the rail grows only once the pointer is on it (below): on the way
                // there the pointer crosses the panel's margin first, and a rail growing then would move its rows or its ×
                if waitsForRail, !expanded { awaitingRail = true; return }
                state.hoveringOverlay = true
                return
            }
            // a chat stays open until a click outside, and so does the agents card its shortcut opened
            guard !state.petVisible, !state.agentsByKeyboard else { return }
            // Hover also ends without the pointer leaving: when Pulse hands focus back as the pet closes, and while a
            // shorter card shifts the rail inside the not yet resized panel. Then no later exit may come, so the
            // pointer is watched until it really leaves.
            guard pointerInside?() == true else { return state.collapseOverlay() }
            // the agents pop-up shrinking under the pointer is such an exit: the rail still grows once it's reached
            if waitsForRail, !expanded { awaitingRail = true }
            // shortcut: a 250 ms check, only after an exit the pointer didn't make
            exitWatch = Task { @MainActor in
                while !Task.isCancelled, pointerInside?() == true { try? await Task.sleep(for: .milliseconds(250)) }
                guard !Task.isCancelled else { return }
                awaitingRail = false
                if !state.petVisible, !state.agentsByKeyboard { state.collapseOverlay() }
            }
        }
        // where the pointer is decides: on a tucked rail whether it rests on the sliver (`SliverRest`), and beside the
        // agents pop-up when it has reached the rail, or the margin around it, for the rail to grow
        .onContinuousHover(coordinateSpace: .global) { phase in
            guard !state.dragging, !state.gliding else { return }
            var onRail = false
            if case let .active(point) = phase { onRail = railFrame.insetBy(dx: -12, dy: -12).contains(point) }
            if state.tuckedAway {
                guard state.persisted.tuckPeek == true else { return }
                var rest = sliverRest
                let begins = rest.pointer(onSliver: onRail, at: .now)
                if rest != sliverRest { sliverRest = rest }
                if begins, let began = rest.began { exitWatch?.cancel(); exitWatch = restToPeek(since: began) }
                return
            }
            guard awaitingRail, onRail else { return }
            awaitingRail = false
            if !expanded { state.hoveringOverlay = true }
        }
        // peeked out, tucked back, untucked: no rest is under way on the sliver now, whatever the last one left
        .onChange(of: state.tuckedAway) { _, _ in sliverRest = SliverRest() }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { onSize?($0) }
        .pulsePresentation(state)
        .environment(\.showsRemaining, state.showsRemaining)
    }

    /// A rest on the sliver of a tucked rail slides it out, with peeking on: the rest timed from `began`, if the pointer
    /// stayed on the sliver throughout.
    private func restToPeek(since began: Date) -> Task<Void, Never> {
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(SliverRest.seconds))
            // a click restore in the meantime leaves nothing to peek
            if !Task.isCancelled, sliverRest.lasted(since: began), pointerInside?() == true, state.tuckedAway { state.peeking = true }
        }
    }

    /// An open card at its item, then a break's countdown: it grows out of the cup, or the rail's middle with no cup there.
    /// The cup is the rail's last item, so the countdown comes after the card.
    @ViewBuilder
    private func card(tail: Edge) -> some View {
        let vertical = state.dock.isVertical, counting = breaks.phase.isCountdown
        let moves = besideMoves, pill = counting ? moves.countdown : pillMove
        let beside = vertical
            ? AnyLayout(VStackLayout(alignment: tail == .leading ? .leading : .trailing, spacing: 0))
            : AnyLayout(HStackLayout(alignment: tail == .top ? .top : .bottom, spacing: 0))
        beside {
            usageOrPetCard(tail: tail)
                .offset(x: vertical ? 0 : moves.card, y: vertical ? moves.card : 0)
            // In a box of its own, with the gap inside it: a view leaving the stack itself is dragged along as the stack
            // closes up, and an empty box takes no room.
            ZStack {
                BreakPill(controller: breaks, tail: tail, tailAt: cupShown ? tailAt("breaks", on: pillFrame) : nil,
                          onFrame: { pillFrame = $0; pillMove = pill; onPillFrame?($0) })
                    .padding(vertical ? .top : .leading, openItem == nil ? 0 : 10)
            }
            .offset(x: vertical ? 0 : pill, y: vertical ? pill : 0)
        }
        // Animated only inside a morph's box, as the hover is: without one (Reduce Motion, a tucked or peeking rail, mid-glide)
        // the panel resizes at once, and a leaving pill would jump with it, so the countdown comes and goes at once.
        .animation(morph.dock == nil ? nil : .spring(countdownSpring), value: breaks.phase.isCountdown)
    }

    @ViewBuilder
    private func usageOrPetCard(tail: Edge) -> some View {
        if state.petVisible {
            PetCard(tailEdge: tail, tailAt: tailAt("pet"), showUsage: state.persisted.enabled.contains(.codex) ? { toggleCard(.codex) } : nil)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
        } else if state.cardVisible, sideCard == "battery" {
            if let reading = battery.reading {
                BatteryCard(reading: reading, tailEdge: tail, tailAt: tailAt("battery"))
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
            }
        } else if state.cardVisible, sideCard == "agents" {
            if showsAgents {
                AgentsCard(agents: agents.agents, dismissed: agents.dismissed, hold: agents.hold, contexts: agents.contexts,
                           selection: state.agentsByKeyboard ? agents.selection : nil,
                           show: agents.show, clear: agents.clear, refresh: agents.readContexts,
                           tailEdge: tail, tailAt: tailAt("agents"))
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
            }
        } else if state.cardVisible, sideCard == "inbox" {
            if showsInbox {
                InboxCard(board: inbox.board, openThread: inbox.open(thread:), openInbox: inbox.open,
                          tailEdge: tail, tailAt: tailAt("inbox"))
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
            }
        } else if state.cardVisible, state.persisted.enabled.contains(state.selected) {
            let snapshot = state.displayedSnapshot(for: state.selected) ?? .checking(state.selected)
            let pools = snapshot.shownWindows().pools
            let pool = pools.indices.contains(state.selectedPool) ? state.selectedPool : 0
            UsageCard(snapshot: snapshot, windows: pools[pool], pool: pool,
                      tailEdge: tail, tailAt: tailAt(ringKey(state.selected, pool: state.selectedPool)))
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
        } else if popupShown {
            // beside the resting rail, and beside the sliver of a tucked one: it sits on the rail's inner side
            AgentsPopup(rows: agents.popup, lines: agents.popupLines, show: agents.show, close: agents.closePopup,
                        more: { state.toggleSide("agents") }, tailEdge: tail, tailAt: tailAt("agents"))
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cardFrame = $0; onCardFrame?($0) }
        }
    }

    /// The rail, plus a small "Preview" caption outside the rail's own shape in Pulse Preview.
    @ViewBuilder private var railWithMark: some View {
        if PulseStorage.isPreview && !state.tuckedAway {
            let stack = state.dock.isVertical
                ? AnyLayout(VStackLayout(spacing: 5))
                : AnyLayout(HStackLayout(spacing: 6))
            stack {
                rail
                Text("Preview")
                    .font(.system(size: 9, weight: .medium))
                    .foregroundStyle(.white.opacity(0.78))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1.5)
                    .background(Capsule().fill(.black.opacity(0.45)))
                    .allowsHitTesting(false)
                    .accessibilityLabel("Pulse Preview")
            }
        } else {
            rail
        }
    }

    private var rail: some View {
        let vertical = state.dock.isVertical
        let compactRing: CGFloat = 28
        let compactInset: CGFloat = 8
        let numbers = expanded || (state.persisted.railView == .needsYou && !state.tuckedAway)   // a short rail has room for them at rest
        let beside = numbers && !vertical   // a horizontal rail puts each percentage to its ring's right, so it grows only in length
        let layout = vertical
            ? AnyLayout(VStackLayout(spacing: expanded ? 12 : 10))
            : AnyLayout(HStackLayout(spacing: expanded ? 16 : 10))
        let shownItems = shownItems(voiceOn: voiceOn)
        func shows(_ item: String) -> Bool { shownItems?.contains(item) ?? true }
        // always expanded, the wallpaper is read at the rail's own size: it never rests at the small one
        let resting = state.persisted.railView == .expanded ? nil : compactRailSize.flatMap { ($0.height >= $0.width) == vertical ? $0 : nil }
        return layout {
            if state.showsPet, shows("pet") {
                PetRailItem(expanded: expanded, animates: inUse, beside: beside, onFrame: { itemFrames["pet"] = $0 }, toggle: togglePet)
            }
            // under the pet: the agents Rex reports, all day
            if showsAgents, shows("agents") {
                let board = agents.board
                Button { state.toggleSide("agents") } label: {
                    AgentsRing(board: board, size: expanded ? 52 : compactRing, showCount: numbers, beside: beside, held: agents.hold != nil,
                               arrived: state.arrival("agents"))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { itemFrames["agents"] = $0 }
                // on the minimized rail: a tick only while someone needs you, longer for each one, red once one has failed
                .overlay(alignment: tuckBand.alignment) {
                    Capsule().fill(board.tone == .failed ? Color.red : Color.orange)
                        .frame(width: vertical ? 3 : board.tick, height: vertical ? board.tick : 3)
                        .offset(tuckBand.offset)
                        .opacity(state.tuckedAway && board.needsYou > 0 ? 1 : 0)
                        .animation(state.tuckedAway ? .easeOut(duration: 0.16).delay(0.18) : .easeOut(duration: 0.1), value: state.tuckedAway)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                .accessibilityLabel("Agents")
                .accessibilityValue(board.spoken + (agents.hold.map { $0.holdsAll ? "; the pop-up, sounds and alerts are waiting" : "; the sound is waiting" } ?? ""))
                .accessibilityHint("Shows the agents open in Rex")
            }
            // the Plannotator Inbox: the threads waiting on you
            if showsInbox, shows("inbox") {
                let board = inbox.board
                Button { state.toggleSide("inbox") } label: {
                    InboxRing(board: board, size: expanded ? 52 : compactRing, showCount: numbers, beside: beside,
                              arrived: state.arrival("inbox"))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { itemFrames["inbox"] = $0 }
                // on the minimized rail: a tick while a thread waits on you, longer for each one, in the ring's colour
                .overlay(alignment: tuckBand.alignment) {
                    let tick = board?.tick ?? 0
                    Capsule().fill(board?.tone?.colour ?? .gray)
                        .frame(width: vertical ? 3 : tick, height: vertical ? tick : 3)
                        .offset(tuckBand.offset)
                        .opacity(state.tuckedAway && tick > 0 ? 1 : 0)
                        .animation(state.tuckedAway ? .easeOut(duration: 0.16).delay(0.18) : .easeOut(duration: 0.1), value: state.tuckedAway)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                .accessibilityLabel("Plannotator Inbox")
                .accessibilityValue(board?.spoken ?? "Can't read the Inbox")
                .accessibilityHint("Shows the threads waiting on you")
            }
            ForEach(state.enabledAccounts) { id in
                let shown = state.displayedSnapshot(for: id)
                let stale = shown?.health == .stale
                let pools: [(index: Int, windows: [UsageWindow])] = ringPools(id).filter { shows(ringKey(id, pool: $0.index)) }
                ForEach(pools, id: \.index) { pool in
                    let windows = pool.windows
                    Button {
                        toggleCard(id, pool: pool.index)
                    } label: {
                        RingView(account: id,
                                 pool: pool.index, poolName: windows.first?.pool,
                                 percent: windows.outerArc?.percentUsed,
                                 secondary: windows.innerArc?.percentUsed,
                                 hasDisc: windows.disc != nil,
                                 tertiary: windows.disc?.percentUsed,
                                 size: expanded ? 52 : compactRing,
                                 showPercent: numbers,
                                 beside: beside,
                                 nearLimit: windows.contains(where: \.isNearLimit),
                                 stale: stale)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { itemFrames[ringKey(id, pool: pool.index)] = $0 }
                    .overlay(alignment: tuckBand.alignment) {
                        let skin = themes.skin(state.persisted.themeChoice, contrast: contrast)
                        let used = windows.outerArc?.percentUsed ?? 0
                        let shown = max(0, min(state.showsRemaining ? 100 - used : used, 100))
                        let spent = windows.longestLimitSpent
                        Capsule().fill(spent ? Color.red : skin.accent(id, pool: pool.index))
                            .frame(width: state.dock.isVertical ? 3 : 4 + 16 * shown / 100, height: state.dock.isVertical ? 4 + 16 * shown / 100 : 3)
                            // Any other limit near its end keeps the ring's colour, with a red dot like the ring's badge
                            .overlay(alignment: state.dock.isVertical ? .top : .leading) {
                                if !spent, windows.contains(where: \.isNearLimit) {
                                    Circle().fill(Color.red).frame(width: 4, height: 4)
                                        .offset(x: state.dock.isVertical ? 0 : -6, y: state.dock.isVertical ? -6 : 0)
                                }
                            }
                            .offset(tuckBand.offset)
                            .opacity(state.tuckedAway && windows.outerArc?.percentUsed != nil ? (stale ? skin.stale : 1) : 0)
                            // in only as the rail reaches its slot, so the ticks never sit on top of the rings
                            .animation(state.tuckedAway ? .easeOut(duration: 0.16).delay(0.18) : .easeOut(duration: 0.1), value: state.tuckedAway)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                    .help([id.displayName, windows.first?.pool].compactMap { $0 }.joined(separator: " · "))
                    .accessibilityLabel([id.displayName, windows.first?.pool].compactMap { $0 }.joined(separator: ", ") + " usage")
                    .accessibilityValue([windows.spokenValue(remaining: state.showsRemaining), shown?.healthMessage ?? ""]
                        .filter { !$0.isEmpty }.joined(separator: "; "))
                }
            }
            // last: the bottom of a vertical rail, the right end of a horizontal one
            if state.persisted.battery.showInRail, shows("battery"), let reading = battery.reading {
                Button { state.toggleSide("battery") } label: {
                    BatteryRing(reading: reading, level: state.persisted.battery.level(reading.percent),
                                size: expanded ? 52 : compactRing, showPercent: numbers, beside: beside)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { itemFrames["battery"] = $0 }
                .accessibilityLabel("Battery")
                .accessibilityValue(reading.summary)
                .help(reading.summary)
            }
            if cupShown {
                let paused = breaks.pausedUntil.flatMap { $0 > .now ? "Paused until \(pauseEnd($0))" : nil }
                Button {
                    onBreakMenu?(itemFrames["breaks"] ?? .zero) {
                        state.settingsTab = .breaks
                        showSettings(openSettings)
                    }
                } label: {
                    BreakCup(pausedUntil: breaks.pausedUntil)
                        .scaleEffect(expanded ? 1 : 0.7)
                        .frame(width: expanded ? 44 : compactRing, height: expanded ? 44 : compactRing)
                }
                .buttonStyle(.plain)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { itemFrames["breaks"] = $0 }
                .transition(.railExtra)
                .accessibilityLabel("Breaks")
                .accessibilityValue(paused ?? "On")
                .accessibilityHint("Pause or resume breaks")
                .help(state.menuOpen ? "" : paused ?? "Pause breaks")
            }
        }
        .focusEffectDisabled()   // the panel can be key now (pet composer); no focus ring on the rail
        .padding(vertical ? .vertical : .horizontal, expanded ? (vertical ? 16 : 20) : 14)
        .padding(vertical ? .horizontal : .vertical, expanded ? 12 : compactInset)
        .pulseSurface(in: Capsule(), readingSize: resting)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
            // Keep the ink and tracks stable throughout a hover, including its return animation.
            let thickness = vertical ? frame.width : frame.height
            if !expanded, abs(thickness - compactRing - 2 * compactInset) < 0.01 {
                compactRailSize = frame.size
            }
            railFrame = frame
            state.measuredRailSize = frame.size
            onRailFrame?(frame)
        }
        .overlay {
            // Tucked, the sliver and 12 pt beside it are one handle: a click brings the rail back; the drag below pulls it out.
            // kept while it's dragged out by the sliver: removing the view a drag began on would cancel the drag
            if state.tuckedAway || (state.dragging && state.persisted.tucked == true) {
                Color.clear.contentShape(Rectangle())
                    .padding(tuckBand.inner, -12)
                    .onTapGesture { if !state.dragging { state.tuckedBinding.wrappedValue = false } }
                    .accessibilityElement()
                    .accessibilityLabel("Usage rings, minimized")
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Shows the rings again")
                    .help("Click to bring the rings back, or drag them out")
            }
        }
        .simultaneousGesture(DragGesture(minimumDistance: 4, coordinateSpace: .global)
            .onChanged { _ in onDrag?() }
            .onEnded { _ in onDrop?() })
        // it would cover the open card, or the cup's menu
        .help(state.cardVisible || state.petVisible || state.menuOpen ? "" : "Drag to any screen edge, or throw into this one to minimize")
    }

    /// The side of the rail a tuck leaves on screen (away from the edge), and where a ring's tick sits in that 7 pt band:
    /// the band's middle is 3.5 pt in from the rail's side, the ring 8 pt in.
    private var tuckBand: (inner: Edge.Set, alignment: Alignment, offset: CGSize) {
        switch state.dock {
        case .right: (.leading, .leading, CGSize(width: -6, height: 0))
        case .left: (.trailing, .trailing, CGSize(width: 6, height: 0))
        case .top: (.bottom, .bottom, CGSize(width: 0, height: 6))
        case .bottom: (.top, .top, CGSize(width: 0, height: -6))
        }
    }

    private struct PetRailItem: View {
        @ObservedObject private var session = CodexPetSession.shared
        let expanded: Bool
        let animates: Bool   // only while in use: an always-on idle loop costs CPU all day
        var beside = false   // the voice button to the pet's right, as a horizontal rail's percentages are
        let onFrame: (CGRect) -> Void
        let toggle: (Bool) -> Void

        var body: some View {
            let layout = ringItemLayout(beside: beside)
            layout {
                Button { toggle(NSApp.currentEvent?.modifierFlags.contains(.command) == true) } label: {
                    CodexPet(size: expanded ? 52 : 28, animateIdle: expanded && animates)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { onFrame($0) }
                .accessibilityLabel("Codex pet — chat and voice")
                .accessibilityValue(session.voiceState == .off ? "Voice off" : session.voiceState == .connecting ? "Connecting"
                                    : session.microphonePaused ? "Voice on, microphone paused" : "Recording")
                .accessibilityAction(named: "Start or end voice session") { toggle(true) }
                .help("Click to chat. Command-click to start or end voice.")
                if expanded {
                    Button { toggle(true) } label: {
                        Image(systemName: session.voiceState == .off ? "waveform.circle" : "waveform.circle.fill")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(session.voiceTint ?? Color.primary)
                            .symbolEffect(.variableColor.iterative, isActive: session.voiceState == .connecting)
                            .frame(width: beside ? 24 : 52, height: beside ? 52 : nil)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .transition(.railExtra)
                    .accessibilityLabel(session.voiceState == .off ? "Start live voice" : "End live voice")
                    .help(session.voiceState == .off ? "Start live voice" : "End live voice")
                }
            }
        }
    }

    private func togglePet(voice: Bool = false) {
        guard !state.dragging else { return }
        if voice {
            CodexPetSession.shared.toggleVoice()
        } else {
            state.cardVisible = false
            state.petVisible.toggle()
        }
    }

    private func toggleCard(_ id: AccountID, pool: Int = 0) {
        guard !state.dragging else { return }
        state.petVisible = false
        if state.cardVisible, sideCard == nil, state.selected == id, state.selectedPool == pool {
            state.cardVisible = false
        } else {
            sideCard = nil
            state.selected = id
            state.selectedPool = pool
            state.cardVisible = true
        }
    }
}

struct MenuBarPopover: View {
    @ObservedObject var state: AppState
    @Environment(\.pulseSkin) private var skin
    @Environment(\.openSettings) private var openSettings
    @Environment(\.dismiss) private var dismiss
    @State private var canCheckForUpdates = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if PulseStorage.isPreview {
                HStack(spacing: 6) {
                    Text("Preview")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(Color(nsColor: PulseMenuBarIcon.previewAmber)))
                    Text("Sample usage data")
                        .font(.caption)
                        .foregroundStyle(.pulseSecondary)
                }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(state.enabledAccounts) { id in
                        if let snap = state.displayedSnapshot(for: id) {
                            VStack(alignment: .leading, spacing: 6) {
                                HStack(spacing: 6) {
                                    BrandIcon(account: id, size: 13).raised(skin)
                                    Text("\(snap.displayName) Usage").font(.headline).embossed(skin, size: 13)
                                }
                                .foregroundStyle(skin.primary)
                                ForEach(Array(snap.shownWindows().pools.enumerated()), id: \.offset) { pool, windows in
                                    UsageRows(windows: windows, tint: skin.accent(id, pool: pool))
                                }
                                if let msg = snap.healthMessage {
                                    Text(msg).font(.caption).foregroundStyle(.pulseSecondary)
                                        .fixedSize(horizontal: false, vertical: true)   // wraps: a failure's reason is the part you need
                                }
                                if PulseFlavor.current.isRealApp {
                                    ConnectButton(snapshot: snap)
                                }
                            }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            // shortcut: the key window's screen, not always the popover's; read the popover's own if a second display ever clips it
            .frame(maxHeight: (NSScreen.main?.visibleFrame.height ?? 800) - 230)
            .fixedSize(horizontal: false, vertical: true)   // grows with its rows, and scrolls before they push the buttons off the screen
            if state.enabledAccounts.isEmpty {
                Text("All accounts disabled").foregroundStyle(.pulseSecondary)
            }
            Divider()
            if state.persisted.breaks.enabled {
                TimelineView(.periodic(from: .now, by: 20)) { context in
                    if let text = BreakController.shared.nextText(context.date) {
                        Label(text, systemImage: "cup.and.saucer").foregroundStyle(.primary)
                            .fixedSize(horizontal: false, vertical: true)   // wraps rather than cutting off "a break is waiting for …"
                    }
                }
            }
            HStack(spacing: 4) {
                Button {
                    Task { await state.refreshAll(manual: true) }
                } label: {
                    ZStack {
                        Label("Refresh usage", systemImage: "arrow.clockwise")
                            .opacity(state.refreshing ? 0 : 1)
                        if state.refreshing { ProgressView().controlSize(.small).accessibilityHidden(true) }
                    }
                    .frame(width: 28, height: 26)
                }
                .accessibilityLabel(state.refreshing ? "Refreshing usage" : "Refresh usage")
                .help("Refresh usage")
                Spacer()
                Button {
                    showSettings(openSettings)
                    dismiss()
                } label: {
                    Label("Settings…", systemImage: "gearshape").frame(width: 28, height: 26)
                }
                .help("Open Settings")
                Menu {
                    Toggle("Show rings on desktop", isOn: $state.persisted.showOverlay)
                    Toggle("Minimize rings to edge", isOn: state.tuckedBinding)
                        .disabled(!state.persisted.showOverlay)
                    Divider()
                    Button("About \(PulseStorage.appName)") {
                        AboutPulse.show()
                        dismiss()
                    }
                    Button("Check for Updates…") { Updates.shared.checkForUpdates() }
                        .disabled(!canCheckForUpdates)
                    Divider()
                    Button("Quit \(PulseStorage.appName)") { NSApp.terminate(nil) }
                } label: {
                    Label("More", systemImage: "ellipsis.circle").frame(width: 28, height: 26)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("More actions")
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .foregroundStyle(.pulsePrimary)
        }
        .padding(14)
        .frame(width: 300)
        .pulseSurface(in: Rectangle(), bordered: false)   // the native menu window already supplies its rim
        .ignoresSafeArea()   // the window reserves vertical insets even though the popover draws its own surface
        .onReceive(Updates.shared.canCheckForUpdatesPublisher) { canCheckForUpdates = $0 }
        .environment(\.showsRemaining, state.showsRemaining)
    }
}

private let settingsLog = Logger(subsystem: "io.github.tommyent.pulse", category: "settings")

/// The Settings window, as Settings' own view finds it (`SettingsWindowReader`): what `showSettings` brings forward,
/// rather than a window looked up by title or identifier.
@MainActor enum SettingsWindow {
    static weak var current: NSWindow?
}

/// Opens Settings in front. Pulse is an accessory app, and macOS may not let it become active (another app in front, a
/// system dialog up), so the window SwiftUI opens is then raised directly, once its view reports it, for up to a
/// second. Each step is logged: `log show --predicate 'subsystem == "io.github.tommyent.pulse" AND category == "settings"'`.
@MainActor func showSettings(_ openSettings: OpenSettingsAction) {
    NSApp.activate()
    openSettings()
    settingsLog.notice("open: active \(NSApp.isActive), window \(SettingsWindow.current.map { "visible \($0.isVisible) key \($0.isKeyWindow)" } ?? "none")")
    raiseSettings(tries: 20)
}

@MainActor private func raiseSettings(tries: Int) {
    if let window = SettingsWindow.current, window.isVisible {
        window.orderFrontRegardless()
        window.makeKey()
        settingsLog.notice("raised: active \(NSApp.isActive), key \(window.isKeyWindow), after \(20 - tries) tries")
        return
    }
    guard tries > 0 else {
        settingsLog.error("not shown: active \(NSApp.isActive), window \(SettingsWindow.current.map { "visible \($0.isVisible)" } ?? "none")")
        return
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { raiseSettings(tries: tries - 1) }
}

/// Keeps a weak reference to the window that the Settings scene actually opened.
private struct SettingsWindowReader: NSViewRepresentable {
    final class Reader: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let window { SettingsWindow.current = window }
        }
    }
    func makeNSView(context: Context) -> Reader { Reader() }
    func updateNSView(_ view: Reader, context: Context) {}
}

/// What Settings just did that people come back to read (a sound import, a test push): kept here rather than
/// in a pane, since a pane is built afresh each time it's chosen in the sidebar.
@MainActor final class SettingsResults: ObservableObject {
    static let shared = SettingsResults()
    @Published var soundImport = ""
    @Published var testPush = ""
}

/// Copy confirmation used by the agent prompt and the version footer.
struct CopyPromptButton: View {
    static let shown: Duration = .seconds(2)
    /// Dark enough for the button's white label, at about 5:1 (on the system green it would be about 2.2:1).
    static let green = Color(.sRGB, red: 0.10, green: 0.50, blue: 0.20)
    static func label(copied: Bool) -> String { copied ? "✓ Copied" : "Copy Agent Prompt" }

    private let name: String
    private let icon: String?
    private let action: () -> Void
    @State private var copied: Bool
    @State private var copies = 0

    init(copied: Bool = false, name: String = "Copy Agent Prompt", icon: String? = nil, action: @escaping () -> Void) {
        _copied = State(initialValue: copied)
        self.name = name
        self.icon = icon
        self.action = action
    }

    var body: some View {
        let button = Button {
            action()
            copied = true
            copies += 1
            AccessibilityNotification.Announcement("Copied").post()
        } label: {
            ZStack {
                if icon == nil { Text(name).hidden() }
                if copied { Text(Self.label(copied: true)) }
                else if let icon { Image(systemName: icon) }
                else { Text(name) }
            }
        }
        .accessibilityLabel(copied ? "Copied" : name)
        Group {
            if copied {
                button.buttonStyle(Copied())
            } else {
                button
            }
        }
        .task(id: copies) {
            guard copies > 0 else { return }
            do {
                try await Task.sleep(for: Self.shown)
                copied = false
            } catch {}
        }
    }

    /// The copied look, drawn here rather than as a tinted prominent button, which macOS draws grey in a window that
    /// isn't key: the same size as the plain button, filled with `green`, its label white.
    private struct Copied: ButtonStyle {
        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .foregroundStyle(.white)
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
                .background(CopyPromptButton.green.opacity(configuration.isPressed ? 0.8 : 1), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        }
    }
}

struct SettingsView: View {
    @ObservedObject var state: AppState
    @ObservedObject private var agents = AgentsMonitor.shared
    @ObservedObject private var inbox = InboxMonitor.shared
    let preview: Bool
    // owned by macOS, not state.json, so a change in System Settings → Login Items shows here too
    @StateObject private var loginItem: LoginItemController
    @State private var canCheckForUpdates = false

    init(state: AppState, preview: Bool = PulseStorage.isPreview, loginItem: LoginItemController? = nil) {
        self.state = state
        self.preview = preview
        _loginItem = StateObject(wrappedValue: loginItem ?? LoginItemController(flavor: preview ? .preview : .current))
    }

    /// A sidebar of panes with Launch at login under it, the chosen pane beside it. Only the layout is grouped: every
    /// value is saved where it always was.
    var body: some View {
        SettingsLayout(selection: $state.settingsTab, footer: AnyView(LaunchAtLoginRow(controller: loginItem)),
                       versionFooter: AnyView(SettingsVersionFooter(canCheckForUpdates: preview ? false : canCheckForUpdates, preview: preview))) {
            pane(state.settingsTab)
        }
        .background(SettingsWindowReader())
        .navigationTitle(preview ? "Pulse Preview · \(state.settingsTab.title)" : state.settingsTab.title)
        .onReceive(Updates.shared.canCheckForUpdatesPublisher) { canCheckForUpdates = preview ? false : $0 }
        .onAppear {
            loginItem.refresh()
            agents.findRex()   // a Rex installed since launch
            inbox.findInbox()  // and Plannotator
        }
    }
    /// A pane's content, as it was in its tab.
    @ViewBuilder private func pane(_ pane: SettingsPane) -> some View {
        switch pane {
        case .appearance:
            AppearanceSettings(saved: $state.persisted, themes: ThemeStore.shared, railSize: { state.measuredRailSize })
        case .accounts:
            form {
                Section {
                    ForEach(AccountID.allCases) { id in
                        let enabled = state.persisted.enabled.contains(id)
                        let raw = state.snapshots[id]
                        let snap = state.displayedSnapshot(for: id)
                        let control = Self.accountControl(for: id, enabled: enabled, snapshot: raw, preview: preview)
                        VStack(alignment: .leading, spacing: 9) {
                            LabeledContent {
                                switch control {
                                case .label(let text):
                                    Text(text).font(.caption).foregroundStyle(.pulseSecondary)
                                        .help(Self.accountLabelHelp(for: id))
                                case .disconnect:
                                    Button("Disconnect") {
                                        if id == .claude {
                                            Task {
                                                await ClaudeWeb.shared.clearSession()
                                                state.snapshots[id] = nil   // signed out on request: a slow page mustn't keep the old numbers as stale
                                                await state.refreshAll()
                                            }
                                        } else {
                                            Task { await WebLogin.disconnectGrok(); await state.refreshAll() }
                                        }
                                    }
                                case .connect:
                                    Button("Connect…") {
                                        if id == .claude {
                                            WebLogin.presentClaude { Task { await state.refreshAll() } }
                                        } else {
                                            WebLogin.presentGrok { Task { await state.refreshAll() } }
                                        }
                                    }
                                    .help(Self.accountConnectHelp(for: id, enabled: enabled))
                                case .retry:
                                    Button("Retry") { Task { await state.refreshAll() } }
                                case .none:
                                    EmptyView()
                                }
                                Toggle("Enable \(id.displayName)", isOn: state.isEnabled(id)).labelsHidden().toggleStyle(.switch)
                                    .accessibilityRepresentation {
                                        Toggle("Enable \(id.displayName)", isOn: state.isEnabled(id)).toggleStyle(.checkbox)
                                    }
                            } label: {
                                Text(id.displayName)
                                    .foregroundStyle(enabled ? .primary : .secondary)
                                if let subtitle = Self.accountSubtitle(enabled: enabled, control: control, snapshot: snap) {
                                    Text(subtitle)
                                }
                            }
                            if enabled {
                                ForEach((snap?.windows.pools ?? []).dropFirst().compactMap { $0.first?.pool }, id: \.self) { pool in
                                    Toggle("\(pool) ring", isOn: state.showsPool(id, pool)).toggleStyle(.checkbox)
                                        .padding(.leading, 16)
                                        .accessibilityLabel("Show \(id.displayName)'s \(pool) ring")
                                        .help("A second \(id.displayName) ring for the models that share these limits. Its limits stay in the menu bar list and near-limit alerts either way.")
                                }
                            }
                        }
                    }
                }
                Section {
                    Text(preview ? "Preview uses sample usage data. Sign-ins and live accounts are off in Pulse Preview."
                         : "Subscription accounts only. API keys are not supported.")
                        .font(.caption).foregroundStyle(.pulseSecondary)
                }
            }
        case .rings:
            form {
                Section { RingsSettingsSection(saved: $state.persisted) }
            }
        case .battery:
            form {
                Section { BatterySettingsSection(settings: $state.persisted.battery, preview: preview) }
            }
        case .codexPet:
            form {
                Section {
                    Toggle("Show the Codex pet", isOn: preview ? .constant(false) : state.showPetBinding)
                        .accessibilityLabel("Show the Codex pet")
                        .help("Turning this off hides the rail pet, ends a call and frees the shortcut. No new work starts. Codex stops when current work finishes. The usage ring stays independent. Show agents in Breaks controls the break-screen pet.")
                        .disabled(preview)
                        .opacity(preview ? 0.45 : 1)
                    LabeledContent("Shortcut") { HotKeyRecorder(combo: state.voiceHotKeyBinding) }
                        .disabled(preview || !state.showsPet)
                        .opacity(preview || !state.showsPet ? 0.45 : 1)
                    Text(preview ? "The rail pet, live voice and global shortcuts are off in Pulse Preview."
                         : "Tap to start hands-free voice; tap again to pause or resume the microphone. Hold to talk; letting go pauses the microphone while replies keep playing. Double-tap to end the call; Escape also ends it and closes the card.")
                        .font(.caption).foregroundStyle(.pulseSecondary)
                    PetApprovalsResetRow()
                        .disabled(preview)
                        .opacity(preview ? 0.45 : 1)
                }
            }
        case .agents:
            form {
                AgentSettingsSection(settings: $state.persisted.agents, rexFound: preview ? true : agents.rexFound,
                                     shortcut: state.agentsHotKeyBinding, shortcutNote: preview ? nil : agents.shortcutNote,
                                     preview: preview)
                if inbox.found {
                    InboxSettingsSection(on: Binding(get: { state.persisted.showInbox == true }, set: { state.persisted.showInbox = $0 }),
                                         preview: preview)
                }
                if agents.rexFound || inbox.found {
                    PulseRingsSettingsSection(on: Binding(get: { state.persisted.pulseRings != false }, set: { state.persisted.pulseRings = $0 }))
                }
            }
        case .breaks:
            form {
                BreakSettingsSection(settings: $state.persisted.breaks)
            }
        }
    }

    private func form<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        Form { content() }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
    }

    enum AccountControl: Equatable {
        case label(String)
        case connect
        case disconnect
        case retry
        case none
    }

    static func accountControl(for id: AccountID, enabled: Bool, snapshot: AccountSnapshot?, preview: Bool = PulseStorage.isPreview) -> AccountControl {
        if preview { return .label("Sample data") }
        switch id {
        case .claude:
            // a stale row is still signed in the same way: only a refresh failed, and the caption says so
            let signedIn = snapshot?.health == .ok || snapshot?.health == .stale
            if snapshot?.source == .officialProtocol, signedIn { return .label("via Claude Code") }
            if snapshot?.source == .officialUsagePage, signedIn { return .disconnect }
            return .connect
        case .grok:
            if snapshot?.health == .needsAuth || snapshot == nil { return .connect }
            if snapshot?.health != .ok { return enabled ? .retry : .none }
            if snapshot?.source == .officialUsagePage { return .disconnect }
            return .label("via Grok CLI")
        case .codex:
            return .label("via Codex CLI")
        case .antigravity:
            return .label("via Antigravity CLI")
        }
    }

    static func accountSubtitle(enabled: Bool, control: AccountControl, snapshot: AccountSnapshot?) -> String? {
        guard enabled else {
            return control == .connect ? "Off · Readings start when switched on" : "Off"
        }
        guard let snap = snapshot?.displaySnapshot() else { return nil }
        return snap.healthMessage ?? "\(snap.planLabel) · updated \(snap.fetchedAt.formatted(date: .omitted, time: .shortened))"
    }

    private static func accountLabelHelp(for id: AccountID) -> String {
        switch id {
        case .claude: "Reads Claude Code's own sign-in from the Keychain; no separate login needed"
        case .codex: "Codex signs in through its own CLI (codex login)"
        case .antigravity: "Reads agy's own /usage report; sign in by running agy once"
        case .grok: ""
        }
    }

    private static func accountConnectHelp(for id: AccountID, enabled: Bool) -> String {
        if !enabled { return "Sign in now; readings start when \(id.displayName) is switched on" }
        return id == .claude ? "Sign in to claude.ai in a Pulse window; Pulse uses it when Claude Code isn't signed in" : ""
    }

    static func ringsAlwaysOnTopEnabled(showOverlay: Bool) -> Bool { showOverlay }
    static func ringsPeekEnabled(showOverlay: Bool) -> Bool { showOverlay }
    /// Stays usable when desktop rings are off because the menu bar reads it too.
    static func ringsShowRemainingEnabled(showOverlay: Bool) -> Bool { true }
}

/// Settings → Rings. Takes a binding to persisted settings so checks can render and inspect live controls directly.
struct RingsSettingsSection: View {
    @Binding var saved: AppState.Persisted

    private var tuckPeek: Binding<Bool> {
        Binding(get: { saved.tuckPeek == true }, set: { saved.tuckPeek = $0 ? true : nil })
    }
    private var showsRemaining: Binding<Bool> {
        Binding(get: { saved.showRemaining ?? false }, set: { saved.showRemaining = $0 })
    }

    var body: some View {
        Toggle("Show usage rings on desktop", isOn: $saved.showOverlay)
            .accessibilityLabel("Show usage rings on desktop")
        Toggle("Always on top", isOn: $saved.alwaysOnTop)
            .accessibilityLabel("Always on top")
            .disabled(!SettingsView.ringsAlwaysOnTopEnabled(showOverlay: saved.showOverlay))
            .opacity(SettingsView.ringsAlwaysOnTopEnabled(showOverlay: saved.showOverlay) ? 1 : 0.45)
        Picker(selection: $saved.railView) {
            ForEach(RailView.choices, id: \.title) { Text($0.title).tag($0.view) }
        } label: {
            // the label only: the menu beside it dims by itself
            Text("Rail view").opacity(saved.showOverlay ? 1 : 0.45)
            Text("Right-clicking the rail opens the same choices.").opacity(saved.showOverlay ? 1 : 0.45)
        }
        .accessibilityLabel("Rail view")
        .help("Only what needs me keeps the agents ring on the rail and adds each other ring while it needs you.")
        .disabled(!saved.showOverlay)
        Text("Drag or throw the usage rings to any screen edge; top and bottom arrange horizontally. Throw them into their own edge to minimize them to a sliver, and click it to bring them back.")
            .font(.caption).foregroundStyle(.pulseSecondary)
            .opacity(saved.showOverlay ? 1 : 0.45)
        Toggle("Peek when the pointer rests on the minimized rings", isOn: tuckPeek)
            .accessibilityLabel("Peek when the pointer rests on the minimized rings")
            .help("The rings slide out while the pointer stays on the sliver, and back when it leaves. Off, only a click brings them back.")
            .disabled(!SettingsView.ringsPeekEnabled(showOverlay: saved.showOverlay))
            .opacity(SettingsView.ringsPeekEnabled(showOverlay: saved.showOverlay) ? 1 : 0.45)
        Toggle("Show what's left", isOn: showsRemaining)
            .accessibilityLabel("Show what's left")
            .help("Rings, bars and percentages show what's left of each limit instead of what's used, emptying as you use it.")
            .disabled(!SettingsView.ringsShowRemainingEnabled(showOverlay: saved.showOverlay))
    }
}

/// Codex pet → Reset remembered approvals: disabled when empty, confirms before clearing, and reports completion.
@MainActor final class PetApprovalsResetModel: ObservableObject {
    @Published var confirming = false
    @Published private(set) var resultMessage: String?
    let approvals: PetApprovals

    init(approvals: PetApprovals? = nil) {
        self.approvals = approvals ?? .shared
    }

    var canReset: Bool { approvals.rememberedCount > 0 }

    func requestReset() {
        guard canReset else { return }
        resultMessage = nil
        confirming = true
    }

    func cancelReset() {
        confirming = false
    }

    func confirmReset() {
        let count = approvals.rememberedCount
        confirming = false
        guard count > 0 else { return }
        approvals.resetRemembered()
        resultMessage = "Cleared \(count) remembered \(count == 1 ? "approval" : "approvals"). Pulse will ask again next time."
    }

    static func confirmationBody(count: Int) -> String {
        let what = count == 1 ? "1 remembered command or folder approval" : "\(count) remembered command and folder approvals"
        return "This clears \(what). Pulse will ask again next time. Current task grants expire when that task ends."
    }
}

struct PetApprovalsResetRow: View {
    @ObservedObject var approvals: PetApprovals
    @StateObject private var model: PetApprovalsResetModel

    init(approvals: PetApprovals? = nil) {
        let store = approvals ?? .shared
        self.approvals = store
        _model = StateObject(wrappedValue: PetApprovalsResetModel(approvals: store))
    }

    var body: some View {
        LabeledContent {
            Button("Reset remembered approvals…") { model.requestReset() }
                .disabled(!model.canReset)
                .accessibilityLabel("Reset remembered approvals")
                .help("Ask again for future command and folder-access requests. Current task grants expire when that task ends.")
        } label: {
            Text("Remembered approvals")
            if let done = model.resultMessage {
                Text(done)
            } else if approvals.rememberedCount == 0 {
                Text("None saved.")
            } else {
                Text("\(approvals.rememberedCount) saved for future command and folder requests.")
            }
        }
        .onAppear { approvals.refreshRememberedCount() }
        .sheet(isPresented: $model.confirming) {
            ResetApprovalsConfirmation(count: approvals.rememberedCount,
                                       cancel: { model.cancelReset() },
                                       confirm: { model.confirmReset() })
        }
    }
}

struct ResetApprovalsConfirmation: View {
    let count: Int
    let cancel: () -> Void
    let confirm: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Reset remembered approvals?").font(.headline)
            Text(PetApprovalsResetModel.confirmationBody(count: count))
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { cancel(); dismiss() }.keyboardShortcut(.cancelAction)
                Button("Reset Approvals", role: .destructive) { confirm(); dismiss() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityLabel("Confirm reset remembered approvals")
            }
        }
        .padding(20)
        .frame(width: 380)
    }
}

/// Launch at login state with injectable registration so failures are testable without touching this Mac's Login Items.
@MainActor final class LoginItemController: ObservableObject {
    @Published private(set) var status: SMAppService.Status
    @Published private(set) var errorMessage: String?
    let flavor: PulseFlavor
    var isPreview: Bool { flavor.isPreview }
    private let liveAllowed: Bool

    private let readStatus: () -> SMAppService.Status
    private let setRegistered: (Bool) throws -> Void

    init(flavor: PulseFlavor = .current,
         readStatus: (() -> SMAppService.Status)? = nil,
         setRegistered: ((Bool) throws -> Void)? = nil,
         initialError: String? = nil) {
        self.flavor = flavor
        let bothInjected = readStatus != nil && setRegistered != nil
        // Never touch SMAppService.mainApp outside the real app bundle; require BOTH closures injected for fixtures.
        self.liveAllowed = bothInjected ? !flavor.isPreview : (PulseFlavor.current.isRealApp && flavor.isRealApp)
        self.readStatus = readStatus ?? { SMAppService.mainApp.status }
        self.setRegistered = setRegistered ?? { on in
            try on ? SMAppService.mainApp.register() : SMAppService.mainApp.unregister()
        }
        self.status = liveAllowed ? self.readStatus() : .notRegistered
        self.errorMessage = initialError
    }

    func refresh() {
        guard liveAllowed else { status = .notRegistered; errorMessage = nil; return }
        status = readStatus()
        if status == .enabled { errorMessage = nil }
    }

    func setEnabled(_ on: Bool) {
        guard liveAllowed else { status = .notRegistered; return }
        do {
            try setRegistered(on)
            errorMessage = nil
        } catch {
            let reason = error.localizedDescription.trimmingCharacters(in: .whitespacesAndNewlines)
            errorMessage = reason.isEmpty ? "macOS couldn't update Login Items." : reason
        }
        status = readStatus()
    }
}

/// Under the sidebar's list, as the General pane's one setting was.
struct LaunchAtLoginRow: View {
    @ObservedObject var controller: LoginItemController

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Toggle("Launch at login", isOn: Binding(
                get: { !controller.isPreview && controller.status == .enabled },
                set: { controller.setEnabled($0) }))
                .toggleStyle(.checkbox)
                .accessibilityLabel("Launch at login")
                .disabled(controller.isPreview)
                .opacity(controller.isPreview ? 0.45 : 1)
            if controller.isPreview {
                Text("Off in Pulse Preview")
                    .font(.caption2)
                    .foregroundStyle(.pulseSecondary)
            } else if controller.status == .requiresApproval {
                Button("Allow Pulse in Login Items…") { SMAppService.openSystemSettingsLoginItems() }
                    .controlSize(.small)
            }
            if let reason = controller.errorMessage {
                Text(reason)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityLabel("Launch at login error: \(reason)")
            }
        }
        .padding(.horizontal, 10)
    }
}

/// The header is a button so the same action opens the details for pointer, keyboard and VoiceOver.
struct SettingsDisclosure<Details: View>: View {
    let title: String
    @ViewBuilder var details: () -> Details
    @State private var expanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                expanded.toggle()
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(.caption.bold()).frame(width: 12).accessibilityHidden(true)
                    Text(title)
                }
                .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(expanded ? "Expanded" : "Collapsed")
            if expanded { details().padding(.leading, 17) }
        }
    }
}

/// Only the detail pane scrolls. Changing panes preserves the window frame and sidebar.
struct SettingsLayout<Pane: View>: View {
    @Binding var selection: SettingsPane
    var footer = AnyView(EmptyView())   // under the sidebar's list (Launch at login)
    var versionFooter = AnyView(EmptyView())
    @ViewBuilder var pane: Pane

    var body: some View {
        HStack(spacing: 0) {
            SettingsSidebar(selection: $selection, footer: footer, versionFooter: versionFooter)
            Divider()
            pane.frame(minWidth: SettingsPane.paneWidth, maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(minHeight: SettingsPane.minHeight)
    }
}

struct SettingsVersionFooter: View {
    var info = Bundle.main.infoDictionary ?? [:]
    let canCheckForUpdates: Bool
    var preview: Bool = PulseStorage.isPreview

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 7) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(AboutPulse.line(info, includeBuild: false, preview: preview)).font(.caption)
                    if let commit = info["PulseCommit"] as? String {
                        Text(commit).font(.caption2).monospaced()
                    }
                }
                .foregroundStyle(.pulseSecondary)
                .textSelection(.enabled)
                CopyPromptButton(name: "Copy version for a bug report", icon: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(AboutPulse.bugReport(info, preview: preview), forType: .string)
                }
                .buttonStyle(.borderless)
                .controlSize(.small)
                .help("Copy version for a bug report")
            }
            Button("Check for Updates…") { Updates.shared.checkForUpdates(flavor: preview ? .preview : .current) }
                .accessibilityLabel("Check for Updates…")
                .disabled(preview || !canCheckForUpdates)
            if preview {
                Text("Updates off in Preview")
                    .font(.caption2)
                    .foregroundStyle(.pulseSecondary)
            }
        }
        .padding(.horizontal, 14).padding(.bottom, 12)
        .frame(width: SettingsPane.sidebarWidth, alignment: .leading)
    }
}

/// Settings' panes, in the sidebar's order: each one's name (also the window's title) and symbol.
enum SettingsPane: String, CaseIterable, Identifiable {
    case appearance = "Appearance", accounts = "Accounts", rings = "Rings", battery = "Battery", codexPet = "Codex pet", agents = "Agents", breaks = "Breaks"

    var id: Self { self }
    var title: String { rawValue }
    var symbol: String {
        switch self {
        case .appearance: "paintpalette"
        case .accounts: "person.crop.circle"
        case .rings: "circle.circle"
        case .battery: "battery.75percent"
        case .codexPet: "pawprint"
        case .agents: "person.2"
        case .breaks: "cup.and.saucer"
        }
    }

    static let sidebarWidth: CGFloat = 190
    static let paneWidth: CGFloat = 460
    /// The shortest Settings gets: the list, Login Items controls and version footer still fit.
    static let minHeight: CGFloat = 376

    static let initialHeight: CGFloat = 600
}

/// The row follows the window's theme even when Settings loses key status.
struct SettingsSidebar: View {
    @Binding var selection: SettingsPane
    var footer = AnyView(EmptyView())
    var versionFooter = AnyView(EmptyView())

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 10) {
                SettingsChoiceList(items: SettingsPane.allCases, selection: $selection, title: \.title) { pane in
                    Label(pane.title, systemImage: pane.symbol)
                }
                .accessibilityLabel("Settings panes")
                Divider().padding(.horizontal, 10)
                footer
                Spacer(minLength: 0)
            }
            .padding(.vertical, 10)
            versionFooter
        }
        .frame(width: SettingsPane.sidebarWidth)
    }
}

struct SettingsChoiceList<Item: Identifiable, Row: View>: View {
    let items: [Item]
    @Binding var selection: Item.ID
    let title: (Item) -> String
    @ViewBuilder var row: (Item) -> Row
    @FocusState private var focused: Bool
    @State private var keyboardNavigation = false
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(items) { item in
                let chosen = item.id == selection
                Button {
                    keyboardNavigation = NSApp.currentEvent?.type == .keyDown
                    selection = item.id
                    focused = true
                } label: {
                    row(item)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .fontWeight(chosen ? .semibold : .regular)
                        .foregroundStyle(.primary)
                        .background {
                            if chosen {
                                RoundedRectangle(cornerRadius: 6)
                                    .fill(.primary.opacity(contrast == .increased ? 0.22 : 0.14))
                            }
                        }
                        .overlay {
                            if chosen, focused, keyboardNavigation {
                                RoundedRectangle(cornerRadius: 8).strokeBorder(Color(nsColor: .keyboardFocusIndicatorColor), lineWidth: 3)
                                    .padding(-3)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(title(item))
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
        .padding(.horizontal, 10)
        .focusable()
        .focused($focused)
        .focusEffectDisabled()   // the ring above marks it, around the chosen row
        .onChange(of: focused) { _, takesFocus in
            keyboardNavigation = takesFocus && NSApp.currentEvent?.type == .keyDown
        }
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            keyboardNavigation = true
            selection = items.moved(from: selection, by: press.key == .upArrow ? -1 : 1)
            return .handled
        }
        .onAppear { focused = true }
        .accessibilityElement(children: .contain)
    }
}

extension Array where Element: Identifiable {
    func moved(from selection: Element.ID, by offset: Int) -> Element.ID {
        guard let first else { return selection }
        guard let i = firstIndex(where: { $0.id == selection }) else { return first.id }
        return self[Swift.max(0, Swift.min(count - 1, i + offset))].id
    }
}

/// Settings → Battery. A binding, not AppState, so it can be rendered on its own.
struct BatterySettingsSection: View {
    @Binding var settings: BatterySettings
    var preview: Bool = PulseStorage.isPreview
    @ObservedObject private var battery = BatteryMonitor.shared
    @State private var sounds: [String] = []
    @ObservedObject private var results = SettingsResults.shared
    @State private var pushoverReady = false
    var body: some View {
        if battery.reading == nil {
            Text("This Mac has no battery.").foregroundStyle(.pulseSecondary)
        } else {
            rows
        }
    }

    @ViewBuilder private var rows: some View {
        let b = settings
        Toggle("Show the battery in the rail", isOn: $settings.showInRail)
            .accessibilityLabel("Show the battery in the rail")
            .onAppear {
                sounds = BatterySounds.all().map(\.name)
                pushoverReady = preview ? false : Pushover.configured(flavor: preview ? .preview : .current)
            }
        Toggle("Alert when the battery is low", isOn: $settings.alerts)
            .accessibilityLabel("Alert when the battery is low")
        LabeledContent("Yellow and low alert at") {
            Stepper("\(b.lowPercent)%", value: $settings.lowPercent, in: (b.criticalPercent + 5)...90, step: 5)
                .accessibilityLabel("Yellow and low battery alert threshold")
                .accessibilityValue("\(b.lowPercent) percent")
        }
        .disabled(!Self.thresholdsEnabled(alerts: b.alerts))
        LabeledContent("Red and critical alert at") {
            Stepper("\(b.criticalPercent)%", value: $settings.criticalPercent, in: 5...(b.lowPercent - 5), step: 5)
                .accessibilityLabel("Red and critical battery alert threshold")
                .accessibilityValue("\(b.criticalPercent) percent")
        }
        .disabled(!Self.thresholdsEnabled(alerts: b.alerts))
        soundRow("Low sound", sound: $settings.lowSound, loops: $settings.lowLoops)
            .disabled(!Self.alertSoundsEnabled(alerts: b.alerts))
            .opacity(Self.alertSoundsEnabled(alerts: b.alerts) ? 1 : 0.45)
        soundRow("Critical sound", sound: $settings.criticalSound, loops: $settings.criticalLoops)
            .disabled(!Self.alertSoundsEnabled(alerts: b.alerts))
            .opacity(Self.alertSoundsEnabled(alerts: b.alerts) ? 1 : 0.45)
        LabeledContent {
            Button("Import Sounds…") {
                DispatchQueue.main.async {
                    let panel = NSOpenPanel()
                    panel.allowedContentTypes = [.audio]
                    panel.allowsMultipleSelection = true
                    panel.begin { response in
                        guard response == .OK else { return }
                        MainActor.assumeIsolated {
                            let imported = BatterySounds.importFiles(panel.urls)
                            sounds = BatterySounds.all().map(\.name)
                            results.soundImport = imported.message
                        }
                    }
                }
            }
        } label: {
            Text("Your own sounds")
            Text(results.soundImport.isEmpty ? "Any audio file macOS plays. Copied into Pulse's folder." : results.soundImport)
        }
        Toggle(isOn: Binding(get: { !preview && pushoverReady && b.pushover }, set: { if !preview { settings.pushover = $0 } })) {
            Text("Push to your phone when critical")
            Text(preview ? "Off in Pulse Preview (never reads pushover.env)"
                 : (pushoverReady ? "Through Pushover, with the keys in ~/.config/pushover.env"
                    : "Needs Pushover's PUSHOVER_USER and PUSHOVER_TOKEN in ~/.config/pushover.env"))
        }
        .accessibilityLabel("Push to your phone when critical")
        .disabled(preview || !Self.pushoverEnabled(alerts: b.alerts, configured: pushoverReady))
        .opacity((!preview && Self.pushoverEnabled(alerts: b.alerts, configured: pushoverReady)) ? 1 : 0.45)
        if !preview && pushoverReady {
            LabeledContent(results.testPush) {
                Button("Send Test Push") {
                    results.testPush = "Sending…"
                    Task { results.testPush = await BatteryAlerts.push(title: "Pulse test", message: "Battery alerts will reach you here.") ?? "Sent" }
                }
            }
            .disabled(!Self.pushoverEnabled(alerts: b.alerts, configured: pushoverReady))
            .opacity(Self.pushoverEnabled(alerts: b.alerts, configured: pushoverReady) ? 1 : 0.45)
        }
        Text("An alert stays on screen with its sound until you click Dismiss or plug in. It never goes to Notification Center.")
            .font(.caption).foregroundStyle(.pulseSecondary)
        if battery.reading?.simulated == true {
            Text("Simulated battery. `defaults delete io.github.tommyent.pulse simulatedBattery` returns to the real one.")
                .font(.caption).foregroundStyle(.orange)
        }
    }

    private func soundRow(_ title: String, sound: Binding<String?>, loops: Binding<Bool>) -> some View {
        LabeledContent(title) {
            SoundChoice(title: title, sound: sound, sounds: sounds)
            Toggle("Loop", isOn: loops).toggleStyle(.checkbox).disabled(sound.wrappedValue == nil)
                .accessibilityLabel("Loop \(title.lowercased())")
        }
    }

    /// Thresholds stay usable when battery alerts are off because the battery ring's colour uses them.
    static func thresholdsEnabled(alerts: Bool) -> Bool { true }
    static func alertSoundsEnabled(alerts: Bool) -> Bool { alerts }
    static func pushoverEnabled(alerts: Bool, configured: Bool) -> Bool { alerts && configured }
}

/// A sound picker with None and a play button, for Battery's alerts and the breaks.
struct SoundChoice: View {
    let title: String
    @Binding var sound: String?
    let sounds: [String]

    var body: some View {
        Picker(title, selection: $sound) {
            Text("None").tag(String?.none)
            ForEach(sounds, id: \.self) { Text($0).tag(String?.some($0)) }
        }
        .labelsHidden()
        .fixedSize()
        Button { BatterySounds.togglePreview(sound) } label: { Image(systemName: "play.fill") }
            .buttonStyle(.borderless)
            .disabled(sound == nil)
            .help("Play this sound once; click again to stop")
            .accessibilityLabel("Play \(title.lowercased())")
    }
}

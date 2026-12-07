import SwiftUI

enum PulseAppearance: String, Codable {
    case glass, solid
}

extension PulseSkin {
    /// How a flat look's panels are drawn: Glass or Solid.
    var material: PulseAppearance { glass == true ? .glass : .solid }
}

private struct PulseAppearanceKey: EnvironmentKey { static let defaultValue = PulseAppearance.solid }
extension EnvironmentValues {
    var pulseAppearance: PulseAppearance {
        get { self[PulseAppearanceKey.self] }
        set { self[PulseAppearanceKey.self] = newValue }
    }
}

/// Resolve at the text, inside the panel's wallpaper-adjusted environment.
struct PulsePrimary: ShapeStyle {
    func resolve(in environment: EnvironmentValues) -> Color.Resolved { environment.pulseSkin.primary.resolve(in: environment) }
}
extension ShapeStyle where Self == PulsePrimary {
    static var pulsePrimary: PulsePrimary { PulsePrimary() }
}

/// Captions in the theme's own secondary ink: Classic's grey in Classic, as before, and a dark grey on a light theme's
/// slab, where Classic's grey would be near-white on white. The break screen keeps Classic's grey: it's always dark.
struct PulseSecondary: ShapeStyle {
    func resolve(in environment: EnvironmentValues) -> Color.Resolved { environment.pulseSkin.secondary.resolve(in: environment) }
}
extension ShapeStyle where Self == PulseSecondary {
    static var pulseSecondary: PulseSecondary { PulseSecondary() }
}

/// Classic's colours, for the views that don't change with the skin (Groove's secondary ink is the same).
enum PulsePalette {
    static let surface = PulseSkin.classic.surface.color
    static let track = PulseSkin.classic.track.color
    static let secondary = PulseSkin.classic.secondary
}

struct RingTrack: View {
    @Environment(\.pulseSkin) private var skin
    let lineWidth: CGFloat

    var body: some View {
        Circle().stroke(skin.track.color, lineWidth: lineWidth)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

struct PulseSurface<S: Shape>: View {
    @Environment(\.pulseAppearance) private var appearance
    @Environment(\.pulseSkin) private var skin
    let shape: S
    var floats = true   // Groove: the slab throws its own shadow; false where the window already has one

    var body: some View {
        if let groove = skin.groove {
            GrooveSlab(groove: groove, shape: shape, floats: floats)
        } else {
            classic
        }
    }

    @ViewBuilder private var classic: some View {
        switch appearance {
        case .glass:
            // Keep the foreground outside glass's adaptive foreground/vibrancy treatment.
            glass
                // A fixed legibility veil keeps untinted glass dark over bright windows too. A veil, because a tint in
                // the glass only shows while its window is key. Much darker and the rings' tracks disappear into it.
                .overlay { shape.fill(.black.opacity(0.65)) }
                .environment(\.appearsActive, true)
        case .solid:
            shape.fill(skin.surface.color)
        }
    }

    @ViewBuilder private var glass: some View {
        if #available(macOS 26, *) {
            Color.clear.glassEffect(.regular, in: shape)
        } else {
            shape.fill(.thinMaterial)
        }
    }
}

/// A gloss: one tight highlight from the top left that dies out partway down. It goes over the content, because under
/// it the surface would brighten towards the rings' fixed track shade and hide empty rings; over it, both rise together.
private struct PulseLight<S: Shape>: View {
    let shape: S

    var body: some View {
        shape.fill(EllipticalGradient(stops: [.init(color: .white.opacity(0.36), location: 0),
                                              .init(color: .white.opacity(0.08), location: 0.26),
                                              .init(color: .clear, location: 0.6)],
                                      center: UnitPoint(x: 0.16, y: -0.08), startRadiusFraction: 0, endRadiusFraction: 0.85))
    }
}

/// A 1 pt rim: one flat colour when the skin names a border, else lit from the top left.
private struct PulseRim<S: Shape>: View {
    let shape: S
    var color: Color? = nil

    var body: some View {
        // Clip the centered stroke to keep a 1 pt rim inside shapes with tails too.
        if let color {
            shape.stroke(color, style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                .clipShape(shape)
        } else {
            shape.stroke(LinearGradient(colors: [.white.opacity(0.42), PulsePalette.track, Color(white: 0.11)], startPoint: .topLeading, endPoint: .bottomTrailing),
                         style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                .clipShape(shape)
        }
    }
}

private struct PulsePresentation: ViewModifier {
    @ObservedObject var state: AppState
    var hidesWindowShadow = false
    @ObservedObject private var themes = ThemeStore.shared
    func body(content: Content) -> some View {
        let choice = state.persisted.themeChoice
        let scheme = themes.scheme(choice)
        content.preferredColorScheme(scheme)
            .background(PulseWindowBacking(scheme: scheme, hidesShadow: hidesWindowShadow))
            .modifier(PanelLook(theme: themes.current(choice), slot: themes.mode(choice), saved: state.persisted))
    }
}

/// Shared by the live panels and the look being edited in Settings.
struct PanelLook: ViewModifier {
    let theme: PulseTheme
    let slot: ColorScheme
    let saved: AppState.Persisted
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let glass = saved.glass(for: theme, slot: slot)
        var look = theme.file.look
        if contrast == .increased { look = look.increasedContrast() }
        if glass != nil { look.groove = nil }
        return content
            .environment(\.pulseAppearance, look.material)
            .environment(\.pulseSkin, look)
            .environment(\.glassSetting, glass)
            .environment(\.appearsActive, true)
    }
}

/// The overlay's hosting presentation follows the theme too, so default text and AppKit-backed colours agree.
struct ThemeScheme: ViewModifier {
    @ObservedObject private var themes = ThemeStore.shared
    func body(content: Content) -> some View { content.preferredColorScheme(themes.scheme(themes.choice)) }
}

/// Settings' window background: the theme's surface, in the theme's appearance.
struct SettingsBackground: View {
    @ObservedObject var state: AppState
    @ObservedObject private var themes = ThemeStore.shared
    var body: some View {
        let choice = state.persisted.themeChoice, look = themes.skin(choice)
        PulseSurface(shape: Rectangle(), floats: false)
            .environment(\.pulseAppearance, look.material)
            .environment(\.pulseSkin, look)
            .environment(\.appearsActive, true)
            .preferredColorScheme(themes.scheme(choice))
    }
}

private struct SurfaceModifier<S: Shape>: ViewModifier {
    @Environment(\.pulseSkin) private var skin
    @Environment(\.glassSetting) private var glass
    let shape: S
    var followsWallpaperCrop: Bool
    var readingSize: CGSize?
    let bordered: Bool   // false: the window supplies its own rim and shadow (the menu bar popover)

    func body(content: Content) -> some View {
        if let glass {
            content.modifier(LevelPanel(setting: glass, shape: shape, crop: followsWallpaperCrop ? glass.wallpaperCrop : nil, readingSize: readingSize))
        } else {
            painted(content)
        }
    }

    private func painted(_ content: Content) -> some View {
        content
            .background { PulseSurface(shape: shape, floats: bordered) }
            .overlay {
                // Groove's slab carries its own light and edges: no gloss, no outline
                if skin.groove == nil {
                    ZStack {
                        if skin.gloss != false { PulseLight(shape: shape) }
                        if bordered { PulseRim(shape: shape, color: skin.border?.color) }
                    }
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                }
            }
    }
}

// Native scenes otherwise keep an opaque window backing underneath the chosen surface. The backing also gives its
// window the theme's appearance, so AppKit's own colours and controls in Pulse's themed windows follow the theme,
// while the application, and every other window, keeps Pulse's dark.
private struct PulseWindowBacking: NSViewRepresentable {
    let scheme: ColorScheme
    let hidesShadow: Bool

    final class BackingView: NSView {
        var scheme = ColorScheme.dark
        var hidesShadow = false
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            clearBacking()
        }
        func clearBacking() {
            window?.isOpaque = false
            window?.backgroundColor = .clear
            if hidesShadow { window?.hasShadow = false }
            let name: NSAppearance.Name = scheme == .light ? .aqua : .darkAqua
            if window?.appearance?.name != name { window?.appearance = NSAppearance(named: name) }
        }
    }
    func makeNSView(context: Context) -> BackingView {
        let view = BackingView()
        view.scheme = scheme
        view.hidesShadow = hidesShadow
        return view
    }
    func updateNSView(_ view: BackingView, context: Context) {
        view.scheme = scheme
        view.hidesShadow = hidesShadow
        view.clearBacking()
    }
}

extension View {
    func pulseSurface<S: Shape>(in shape: S, bordered: Bool = true, followsWallpaperCrop: Bool = true, readingSize: CGSize? = nil) -> some View {
        modifier(SurfaceModifier(shape: shape, followsWallpaperCrop: followsWallpaperCrop, readingSize: readingSize, bordered: bordered))
    }
    func pulsePresentation(_ state: AppState, hidesWindowShadow: Bool = false) -> some View {
        modifier(PulsePresentation(state: state, hidesWindowShadow: hidesWindowShadow))
    }
}

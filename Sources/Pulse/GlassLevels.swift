import AppKit
import SwiftUI
import UniformTypeIdentifiers
import os
#if canImport(PulseCore)
import PulseCore
#endif

private let log = Logger(subsystem: "io.github.tommyent.pulse", category: "glass")

// At the Default finish each theme draws as its file says. Other finishes put wallpaper under glass and choose ink
// for the picture's brightness. Gloss always draws its own surface.

/// Settings › Appearance › Finish, from clear glass to regular glass with a frosted veil.
enum GlassLevel: String, Codable, CaseIterable {
    case liquid, glass, frosted
    var name: String { rawValue.capitalized }
    @available(macOS 26, *)
    var material: Glass { self == .liquid ? .clear : .regular }
    var frostOpacity: Double { self == .frosted ? 0.14 : 0 }
}

/// What the panels draw at a level: nil, the person's theme as its file says.
struct GlassSetting: Equatable {
    var level: GlassLevel
    var wallpaper: String?   // the mode's: nil, the desktop picture or Pulse's; "pulse"; or a file in `Wallpaper.folder`
    var wallpaperCrop = WallpaperCrop()
    var light: Bool          // which of Pulse's own pictures fits the mode
}

private struct GlassSettingKey: EnvironmentKey { static let defaultValue: GlassSetting? = nil }
extension EnvironmentValues {
    var glassSetting: GlassSetting? {
        get { self[GlassSettingKey.self] }
        set { self[GlassSettingKey.self] = newValue }
    }
}

/// The pictures behind the glass. Pulse's own two ship with it, so there's always one and never a permission prompt:
/// out of the box (and whenever a picked picture can't be read) it's the Mac's desktop picture if that is one of Apple's,
/// else Pulse's. A picked picture is copied into Pulse's folder, so it stays when the original moves or goes.
@MainActor enum Wallpaper {
    static let maxBytes = 32 * 1024 * 1024
    static var folder: URL { ThemeStore.shared.folder.deletingLastPathComponent().appending(path: "Wallpapers") }
    private static let cache: NSCache<NSURL, CGImage> = {
        let images = NSCache<NSURL, CGImage>()
        images.countLimit = 2   // The current light and dark wallpapers.
        return images
    }()

    /// The picture for a setting, and the key it's cached under.
    static func picture(_ s: GlassSetting) -> (image: CGImage, key: String)? {
        picture(s, folder: folder, appSupport: nil)
    }

    static func picture(_ s: GlassSetting, folder: URL, appSupport: URL? = nil) -> (image: CGImage, key: String)? {
        let folderAllowed = PulseFlavor.current.isRealApp || !PulseStorage.isInRealFolder(folder, appSupport: appSupport)
        if folderAllowed, let name = s.wallpaper, name != "pulse", isFileName(name), let p = load(folder.appending(path: name)) { return p }
        if s.wallpaper == nil, let url = NSScreen.main.flatMap({ NSWorkspace.shared.desktopImageURL(for: $0) }), isApples(url),
           let p = load(url) { return p }
        return Bundle.pulseResources.url(forResource: "Resources/wallpapers/default-\(s.light ? "light" : "dark")", withExtension: "jpg").flatMap(load)
    }

    /// Apple's own pictures can be read without asking; one in Downloads, Documents or Desktop would bring up a prompt.
    /// Inferred from where macOS keeps its pictures, not tested against every location.
    static func isApples(_ url: URL) -> Bool { url.path.hasPrefix("/System/") || url.path.hasPrefix("/Library/") }

    static func isFileName(_ name: String) -> Bool { name.count <= 80 && !name.hasPrefix(".") && !name.contains("/") && !name.contains(":") }

    private static func load(_ url: URL) -> (image: CGImage, key: String)? {
        if let image = cache.object(forKey: url as NSURL) { return (image, url.path) }
        guard let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize, size <= maxBytes,
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                                                          kCGImageSourceCreateThumbnailWithTransform: true,
                                                                          kCGImageSourceThumbnailMaxPixelSize: 3200] as CFDictionary)
        else { return nil }
        cache.setObject(image, forKey: url as NSURL)
        return (image, url.path)
    }

    /// Copies a picked picture into Pulse's folder under a new name (so nothing cached shows the old one), removes the
    /// mode's previous copy, and returns the new file's name.
    static func copyIn(_ url: URL, light: Bool, into directory: URL? = nil, appSupport: URL? = nil) throws -> String {
        let directory = directory ?? folder
        guard PulseFlavor.current.isRealApp || !PulseStorage.isInRealFolder(directory, appSupport: appSupport) else {
            throw CocoaError(.fileWriteNoPermission, userInfo: [NSLocalizedDescriptionKey: "Wallpapers folder can't be modified outside Pulse."])
        }
        let size = (try url.resourceValues(forKeys: [.fileSizeKey])).fileSize ?? 0
        guard size <= maxBytes, let source = CGImageSourceCreateWithURL(url as CFURL, nil), CGImageSourceGetCount(source) > 0 else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [NSLocalizedDescriptionKey: "That isn't a picture Pulse can read (or it's over 32 MB)."])
        }
        let fm = FileManager.default, prefix = light ? "light-" : "dark-"
        try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        let name = prefix + UUID().uuidString.prefix(8).lowercased() + "." + url.pathExtension.lowercased().prefix(5)
        try fm.copyItem(at: url, to: directory.appending(path: name))
        for old in (try? fm.contentsOfDirectory(atPath: directory.path)) ?? [] where old.hasPrefix(prefix) && old != name {
            try? fm.removeItem(at: directory.appending(path: old))   // Pulse's own earlier copy
        }
        return name
    }
}

/// The visible source rectangle for aspect-fill. Focus is normalized from the top left of the image.
struct WallpaperCrop: Equatable {
    static let middle = CGPoint(x: 0.5, y: 0.5)

    static let zoomRange: ClosedRange<CGFloat> = 1...4
    var focus: CGPoint
    let zoom: CGFloat
    var rotated: Bool

    init(focus: CGPoint = middle, zoom: CGFloat = 1, rotated: Bool = false) {
        self.rotated = rotated
        self.focus = focus
        self.zoom = min(max(zoom, Self.zoomRange.lowerBound), Self.zoomRange.upperBound)
    }

    func sizeBeforeRotation(_ panel: CGSize) -> CGSize {
        rotated ? CGSize(width: panel.height, height: panel.width) : panel
    }

    func rect(image: CGSize, panel: CGSize) -> CGRect {
        let panel = sizeBeforeRotation(panel)
        guard image.width > 0, image.height > 0, panel.width > 0, panel.height > 0 else { return .zero }
        let aspect = panel.width / panel.height
        let width = min(image.width, image.height * aspect) / zoom
        let height = min(image.height, image.width / aspect) / zoom
        return CGRect(x: min(max(0, image.width * focus.x - width / 2), image.width - width),
                      y: min(max(0, image.height * focus.y - height / 2), image.height - height),
                      width: width, height: height)
    }
}

/// How the words read on the part of a picture a panel shows: light words if the picture is dark there, else dark ones,
/// and a black (or white) wash over the picture only if they'd still fall short of 4.5:1.
struct WallpaperReading: Equatable {
    var light: Bool
    var wash: Double      // the wash's opacity, 0 = none
    var contrast: Double  // the words against the picture's brightest tenth (darkest, for dark words), wash included

    static let target = 4.5
    static let darkInk: SkinColor = "#15171C"

    /// Sample the original picture's visible crop about every six points in the panel.
    static func read(_ image: CGImage, size: CGSize, crop: WallpaperCrop = WallpaperCrop()) -> WallpaperReading? {
        guard size.width >= 1, size.height >= 1 else { return nil }
        let visible = crop.rect(image: CGSize(width: image.width, height: image.height), panel: size)
        let sampleSize = crop.sizeBeforeRotation(size)
        let cols = max(2, Int(sampleSize.width / 6)), rows = max(2, Int(sampleSize.height / 6))
        guard let part = image.cropping(to: visible.integral),
              let ctx = CGContext(data: nil, width: cols, height: rows, bitsPerComponent: 8, bytesPerRow: cols * 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return nil }
        ctx.interpolationQuality = .high
        ctx.draw(part, in: CGRect(x: 0, y: 0, width: cols, height: rows))
        guard let data = ctx.data else { return nil }
        let px = data.bindMemory(to: UInt8.self, capacity: cols * rows * 4)
        var lums = (0 ..< cols * rows).map { i in
            0.2126 * lin(Double(px[i * 4]) / 255) + 0.7152 * lin(Double(px[i * 4 + 1]) / 255) + 0.0722 * lin(Double(px[i * 4 + 2]) / 255)
        }
        lums.sort()
        return choose(dark: lums[lums.count / 10], bright: lums[lums.count * 9 / 10])
    }

    /// The words and wash for a picture whose darkest and brightest tenths have these luminances.
    static func choose(dark: Double, bright: Double) -> WallpaperReading {
        let inkL = darkInk.luminance
        func ratio(_ light: Bool, _ wash: Double) -> Double {
            light ? 1.05 / (lin(srgb(bright) * (1 - wash)) + 0.05) : (lin(srgb(dark) * (1 - wash) + wash) + 0.05) / (inkL + 0.05)
        }
        let light = ratio(true, 0) >= ratio(false, 0)
        var wash = 0.0
        while ratio(light, wash) < target, wash < 0.6 { wash += 0.02 }
        return WallpaperReading(light: light, wash: wash, contrast: ratio(light, wash))
    }

    private static func lin(_ c: Double) -> Double { c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
    private static func srgb(_ l: Double) -> Double { l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1 / 2.4) - 0.055 }
}

@MainActor enum WallpaperReader {
    private static var cache: [String: (crop: WallpaperCrop, reading: WallpaperReading)] = [:]
    static func read(_ picture: (image: CGImage, key: String), size: CGSize, crop: WallpaperCrop = WallpaperCrop()) -> WallpaperReading? {
        let key = "\(picture.key)|\(Int(size.width))x\(Int(size.height))"
        if let hit = cache[key], hit.crop == crop { return hit.reading }
        let r = WallpaperReading.read(picture.image, size: size, crop: crop)
        if let r {
            cache[key] = (crop, r)
            log.info("reading \((picture.key as NSString).lastPathComponent, privacy: .public) \(Int(size.width))x\(Int(size.height)): \(r.light ? "light" : "dark", privacy: .public) words, wash \(r.wash, format: .fixed(precision: 2)), \(r.contrast, format: .fixed(precision: 1)):1")
        }
        return r
    }
}

extension PulseSkin {
    /// The theme's colours with the words and ring tracks a wallpaper reading asks for.
    func reading(_ r: WallpaperReading) -> PulseSkin {
        var s = self
        let ink: SkinColor = r.light ? "#FFFFFF" : WallpaperReading.darkInk
        s.ink = Ink(primary: ink, secondary: ink, alert: r.light ? "#FFB4AB" : "#B3261E")
        s.track = r.light ? "srgb:1,1,1,0.28" : "srgb:0,0,0,0.16"
        return s
    }
}

/// The wallpaper under a level's glass, filling `shape`, with the reading's wash over the picture.
struct WallpaperLayer<S: Shape>: View {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    let level: GlassLevel
    let picture: CGImage?
    let reading: WallpaperReading?
    let shape: S
    var crop = WallpaperCrop()
    var usesWallpaperFinish = false

    var body: some View {
        let wash = usesWallpaperFinish ? 0 : reading?.wash ?? 0
        finish
            // Keep the frost above the material so it doesn't depend on a key window's glass tint.
            .overlay { shape.fill(.white.opacity(level.frostOpacity)) }
            .overlay { shape.fill((reading?.light == false ? Color.white : .black).opacity(wash)) }
            .environment(\.appearsActive, true)
    }

    @ViewBuilder private var finish: some View {
        if #available(macOS 26, *) {
            Color.clear
                .overlay {
                    if picture != nil, !reduceTransparency {
                        // The window server switches the glass backdrop when the panel loses focus.
                        // Put the wallpaper inside the glass too, with fixed native diffusion for regular glass.
                        wallpaper
                            .overlay {
                                if level != .liquid {
                                    shape.fill(Material.thin.materialActiveAppearance(.active))
                                        .environment(\.colorScheme, reading?.light == false ? .light : .dark)
                                }
                            }
                            .opacity(0.92)
                    }
                }
                .glassEffect(level.material, in: shape)
                .background { wallpaper }
        } else {
            ZStack {
                if !reduceTransparency { wallpaper }
                if level != .liquid || picture == nil || reduceTransparency { shape.fill(.thinMaterial) }
            }
        }
    }

    @ViewBuilder private var wallpaper: some View {
        if let picture {
            GeometryReader { proxy in
                let source = CGSize(width: picture.width, height: picture.height)
                let visible = crop.rect(image: source, panel: proxy.size)
                if visible.width > 0 {
                    let unturned = crop.sizeBeforeRotation(proxy.size)
                    let scale = unturned.width / visible.width
                    Image(decorative: picture, scale: 1).resizable().interpolation(.high)
                        .frame(width: source.width * scale, height: source.height * scale)
                        .offset(x: -visible.minX * scale, y: -visible.minY * scale)
                        .frame(width: unturned.width, height: unturned.height, alignment: .topLeading)
                        .rotationEffect(.degrees(crop.rotated ? -90 : 0))
                        .position(x: proxy.size.width / 2, y: proxy.size.height / 2)
                }
            }
            .clipShape(shape)
        }
    }
}

/// A panel at a level: its content on the wallpaper, in the words its own part of the picture asks for.
struct LevelPanel<S: Shape>: ViewModifier {
    @Environment(\.pulseSkin) private var skin
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    let setting: GlassSetting
    let shape: S
    var crop: WallpaperCrop?
    var readingSize: CGSize?
    @State private var size = CGSize.zero

    func body(content: Content) -> some View {
        let picture = Wallpaper.picture(setting)
        let framing = crop ?? WallpaperCrop()
        let usesWallpaperFinish = crop != nil && !reduceTransparency && picture != nil
        let sample = usesWallpaperFinish ? readingSize ?? size : size
        let reading = picture.flatMap {
            WallpaperReader.read($0, size: sample, crop: framing)
        }
        content
            .environment(\.pulseSkin, reading.map(skin.reading) ?? skin)
            .environment(\.colorScheme, reading?.light == false ? .light : .dark)
            .backgroundPreferenceValue(Text.LayoutKey.self) { labels in
                if usesWallpaperFinish, let reading, !labels.isEmpty {
                    WallpaperLabelContrast(labels: labels, lightInk: reading.light)
                }
            }
            .background {
                // The native glass layer can intercept clicks meant for the controls above it.
                WallpaperLayer(level: setting.level, picture: picture?.image, reading: reading,
                               shape: shape, crop: framing, usesWallpaperFinish: usesWallpaperFinish)
                    .allowsHitTesting(false)
            }
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
    }
}

extension View {
    /// Hidden but keeping its room, and left out of the labels `WallpaperLabelContrast` backs: a hidden text still
    /// reports its layout, so its backing showed as a ghost of the text ("00%" behind the agents ring's count).
    func hiddenKeepingRoom() -> some View {
        hidden().transformPreference(Text.LayoutKey.self) { $0 = [] }
    }
}

/// Keep only the pixels immediately behind the letters within a readable brightness range.
struct WallpaperLabelContrast: View {
    let labels: [Text.LayoutKey.AnchoredLayout]
    let lightInk: Bool

    var body: some View {
        GeometryReader { geometry in
            Canvas { context, _ in
                // Grow the glyph mask just beyond the ink, then soften its edge at Retina scale.
                let backing = Color(white: lightInk ? 0.33 : 0.62)
                context.addFilter(.alphaThreshold(min: 0.08, color: backing))
                context.addFilter(.blur(radius: 1.1))
                context.drawLayer { mask in
                    for label in labels {
                        let origin = geometry[label.origin]
                        var glyphs = mask
                        glyphs.translateBy(x: origin.x, y: origin.y)
                        for line in label.layout { glyphs.draw(line) }
                    }
                }
            }
            .blur(radius: 0.45)
            .blendMode(lightInk ? .darken : .lighten)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

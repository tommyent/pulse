// Theme files: built into SettingsStateChecks (it builds every source but PulseApp.swift) and run from its main.
import Combine
import SwiftUI

enum ThemeChecks {
    /// The break screen's words are white (BreakViews), so every built-in's break lies on a dark ground (pulse-7c5):
    /// Glass's dark veil, or a surface or slab no lighter than the 0.18 luminance where white text drops below 4.5:1.
    @MainActor static func checkBreakGround() {
        let light = PulseThemeFile.builtIn.filter { theme in
            let g = theme.file.look.breakGround
            return g.glass != true && (g.groove?.slab ?? g.surface).luminance > 0.18
        }.map(\.id)
        assert(light.isEmpty, "these themes' break screens are light under white words: \(light)")

        // The countdown and ideas sit in the middle, even with a bright custom break colour.
        for scene in BreakCollection.v2.backdrops {
            let view = BreakBackdropView(backdrop: scene, colors: BreakColor.pair("#FFFFFF"), scale: 0.25,
                                         glass: false, paused: true, remaining: { _ in (45, 60) })
            for (w, h) in [(360, 225), (480, 200), (270, 480)] {
                let image = ImageRenderer(content: view.frame(width: CGFloat(w), height: CGFloat(h))).cgImage!
                let pixels = NSBitmapImageRep(cgImage: image)
                for y in stride(from: h / 6, through: 5 * h / 6, by: 4) {
                    for x in stride(from: w / 4, through: 3 * w / 4, by: 4) {
                        let color = Color(pixels.colorAt(x: x, y: y)!).resolve(in: EnvironmentValues())
                        let luma = 0.2126 * color.linearRed + 0.7152 * color.linearGreen + 0.0722 * color.linearBlue
                        assert(luma < 0.18, "Bright patch under break text on \(scene) at \(x), \(y) in \(w)×\(h)")
                    }
                }
            }
        }
    }

    @MainActor static func run() {
        checkBreakGround()
        checkSharedFiles()
        checkBuiltIns()
        checkRefusals()
        checkFormat()
        checkContrastFloor()
        checkGuide()
        checkFolder()
        checkOwnership()
        checkBounded()
        checkImportExport()
        checkDiagnosticOwnership()
        checkSlotLive()
        checkCapAndWatch()
        checkModesAndSlots()
        checkMigration()
        checkClassicInBothModes()
        checkAgentPrompt()
        checkBarColours()
        checkHiddenLabels()
        checkFlatGlossAndEdge()
        checkBubbleTailOutline()
        print("Theme checks passed: built-ins round-trip, every refusal on the list, the format and portability, low contrast warned along whole gradients and on the counter, never refused, the guide's examples and keys, last good, .error files, live reload, built-in names, only Pulse's files touched, bounded reads off the main thread, import and export, a theme's appearance changed live with the app staying dark, the cap and the cache, the watch's teardown, modes and slots, migration, Glass and Gloss identical in both modes, the agent prompt, every theme's bars in the provider's colour and red when nearly spent at every finish, no backing behind a hidden label, Flat gloss and edge, bubble tail outline")
    }

    /// Settings' Copy Agent Prompt: the guide's whole path in quotes (spaces and all), the name when there is one.
    @MainActor static func checkAgentPrompt() {
        let folder = URL(filePath: "/tmp/Application Support/Pulse/Themes", directoryHint: .isDirectory)
        let guide = "Read \"/tmp/Application Support/Pulse/Themes/AGENTS.md\" and make a Pulse theme"
        assert(ThemeStore.agentPrompt(folder: folder, name: "  Ember Two ") == guide + " called Ember Two; save it as JSON in that folder.")
        assert(ThemeStore.agentPrompt(folder: folder, name: " \n") == guide + "; save it as JSON in that folder.", "no name: the agent picks one")
        checkCopyPromptButton()
    }

    /// The button after a copy: green, "✓ Copied" for about 2 s, the same width as before (nothing beside it moves), and
    /// its label readable on the green. Drawn in a window that's never shown, where controls render.
    @MainActor static func checkCopyPromptButton() {
        _ = NSApplication.shared
        assert(CopyPromptButton.shown == .seconds(2))
        assert(CopyPromptButton.label(copied: true) == "✓ Copied" && CopyPromptButton.label(copied: false) == "Copy Agent Prompt")
        func draw(copied: Bool) -> (width: CGFloat, greenPixels: Int) {
            let host = NSHostingView(rootView: CopyPromptButton(copied: copied) {}.padding(8).background(Color(white: 0.12)))
            host.frame = NSRect(origin: .zero, size: host.fittingSize)
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: .darkAqua)
            window.contentView = host
            for _ in 0 ..< 6 { RunLoop.main.run(until: Date().addingTimeInterval(0.03)); host.layoutSubtreeIfNeeded() }
            let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
            host.cacheDisplay(in: host.bounds, to: rep)
            var green = 0
            for x in 0 ..< rep.pixelsWide { for y in 0 ..< rep.pixelsHigh {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                if c.greenComponent > 0.3, c.greenComponent > c.redComponent * 1.6, c.greenComponent > c.blueComponent * 1.4 { green += 1 }
            } }
            window.close()
            return (host.fittingSize.width, green)
        }
        let before = draw(copied: false), after = draw(copied: true)
        assert(before.greenPixels == 0 && after.greenPixels > 200, "green only once copied: \(before.greenPixels) then \(after.greenPixels)")
        assert(abs(before.width - after.width) < 0.5, "the button keeps its width: \(before.width) then \(after.width)")
        func luminance(_ c: Color.Resolved) -> Double { 0.2126 * Double(c.linearRed) + 0.7152 * Double(c.linearGreen) + 0.0722 * Double(c.linearBlue) }
        let green = luminance(CopyPromptButton.green.resolve(in: EnvironmentValues()))
        assert(1.05 / (green + 0.05) >= 4.5, "white on the copied green reads: \(1.05 / (green + 0.05)):1")
    }

    // MARK: what the panels draw

    /// A view as Pulse's panels draw it: in a window that's never shown, so never key, where AppKit's controls render
    /// (and a native ProgressView is grey). One pixel per point whatever the screen: a Retina picture's shadows and
    /// blurs take four times as long to draw.
    @MainActor static func drawn<V: View>(_ view: V, scheme: ColorScheme) -> NSBitmapImageRep {
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: scheme == .light ? .aqua : .darkAqua)
        window.contentView = host
        for _ in 0 ..< 2 { RunLoop.main.run(until: Date().addingTimeInterval(0.01)); host.layoutSubtreeIfNeeded() }
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(host.bounds.width), pixelsHigh: Int(host.bounds.height),
                                   bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                   colorSpaceName: .calibratedRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        host.cacheDisplay(in: host.bounds, to: rep)
        window.close()
        return rep
    }

    /// Every built-in and collection theme, in each mode it fits, at Default, Liquid, Glass and Frosted: each
    /// provider's usage bar is drawn in that provider's colour, and a nearly spent one in red (pulse-a4i: flat themes'
    /// were grey in the rail's card). The real cards, drawn empty and used: the bar is what the fuller card adds.
    /// The colour expected comes from the theme's own fields, never through the lookup the card draws with.
    @MainActor static func checkBarColours() {
        _ = NSApplication.shared
        let repo = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        var themes = PulseThemeFile.builtIn.map { PulseTheme(id: $0.id, file: $0.file, builtIn: true) }
        for url in try! FileManager.default.contentsOfDirectory(at: repo.appending(path: "themes"), includingPropertiesForKeys: nil)
        where url.pathExtension == "json" {
            let id = url.deletingPathExtension().lastPathComponent
            guard !themes.contains(where: { $0.id == id }) else { continue }
            guard case .success(let file) = ThemeStore.decode(try! Data(contentsOf: url)) else { fatalError("themes/\(id).json is refused") }
            themes.append(PulseTheme(id: id, file: file))
        }
        assert(themes.count > PulseThemeFile.builtIn.count, "the collection's themes as well as the built-in ones: \(themes.count)")
        // accent nil: a nearly spent window, red whoever's it is
        let bars: [(id: AccountID, pool: Int, used: Double, accent: KeyPath<PulseSkin.Accents, SkinColor>?)] = [
            (.claude, 0, 80, \.claude), (.codex, 0, 80, \.codex), (.grok, 0, 80, \.grok),
            (.antigravity, 0, 80, \.antigravity), (.antigravity, 1, 80, \.antigravity2), (.claude, 0, 98, nil)]
        let width = 320, band = 150   // a card's width and the band it's drawn in: a point belongs to one card
        // Two columns of the same cards, empty on the left and used on the right.
        func cards(_ theme: PulseTheme, _ slot: ColorScheme, _ saved: AppState.Persisted) -> NSBitmapImageRep {
            drawn(HStack(spacing: 0) {
                ForEach([false, true], id: \.self) { used in
                    VStack(spacing: 0) {
                        ForEach(Array(bars.enumerated()), id: \.offset) { _, bar in
                            let windows = [UsageWindow(id: "weekly_all", label: "Weekly", percentUsed: used ? bar.used : 0, resetsAt: nil)]
                            UsageCard(snapshot: AccountSnapshot(id: bar.id, displayName: "Sample", planLabel: "", health: .ok,
                                                                windows: windows, fetchedAt: .now, source: .mock),
                                      windows: windows, pool: bar.pool, tailEdge: .top)
                                .frame(width: CGFloat(width), height: CGFloat(band))
                        }
                    }
                }
            }
            .environment(\.showsRemaining, false)
            .modifier(PanelLook(theme: theme, slot: slot, saved: saved))
            .environment(\.colorScheme, theme.file.scheme), scheme: theme.file.scheme)
        }
        var drawnLooks = 0, wrong: [String] = []
        for theme in themes { for slot in [ColorScheme.dark, .light] where theme.file.appearance.fits(slot) {
            for finish in [nil] + GlassLevel.allCases.map(Optional.some) {
                var saved = AppState.Persisted()
                saved.glassLevel = finish
                saved.wallpaperDark = "pulse"; saved.wallpaperLight = "pulse"   // Pulse's own pictures: the same on every Mac
                let rep = cards(theme, slot, saved), data = rep.bitmapData!
                assert(rep.bitsPerPixel == 32 && !rep.bitmapFormat.contains(.alphaFirst) && rep.pixelsWide == 2 * width
                       && rep.pixelsHigh == band * bars.count, "the picture is the two columns, red first")
                let look = theme.file.look
                let shaded = look.groove != nil && saved.glass(for: theme, slot: slot) == nil   // Groove's own bar: a finish draws the flat one
                func rgb(_ colour: Color, _ scheme: ColorScheme = .dark) -> [Int] {
                    var c = NSColor.black
                    NSAppearance(named: scheme == .light ? .aqua : .darkAqua)!.performAsCurrentDrawingAppearance {
                        c = NSColor(colour).usingColorSpace(rep.colorSpace)!
                    }
                    return [c.redComponent, c.greenComponent, c.blueComponent].map { Int((min(max($0, 0), 1) * 255).rounded()) }
                }
                for (i, bar) in bars.enumerated() {
                    // red: Groove's bar takes the theme's own alert ink when it has one (the system's red is too bright on
                    // a pale slot); any other bar the system's red, a little different in light and dark
                    let want = bar.accent.map { [rgb(look.accents[keyPath: $0].color)] }
                        ?? (shaded ? look.ink.alert.map { [rgb($0.color)] } : nil) ?? [rgb(.red, .light), rgb(.red, .dark)]
                    // The bar's rows: where the fuller card differs in one run along much of its width (its caption differs
                    // too, a word wide, and so does a card's edge).
                    var rows: [(y: Int, xs: Range<Int>)] = []
                    for y in i * band ..< (i + 1) * band {
                        var run = 0 ..< 0, from = 0
                        for x in 0 ... width {
                            let empty = y * rep.bytesPerRow + x * 4, full = empty + width * 4
                            if x < width, (0 ..< 3).contains(where: { abs(Int(data[full + $0]) - Int(data[empty + $0])) > 8 }) { continue }
                            if x - from > run.count { run = from ..< x }
                            from = x + 1
                        }
                        if run.count >= width / 4 { rows.append((y, run)) }
                    }
                    // Inside it: not the first and last row or a row's ends, where the edge is blended with what's around
                    // it. A row is in a colour when nearly all of it is within 8 of 255 on every channel: tight enough to
                    // tell a theme's colours apart (Glacier's Codex and second Antigravity greens are about 18 apart).
                    let inside = rows.dropFirst().dropLast()
                    func rowsIn(_ colour: [Int]) -> Int {
                        inside.filter { row in
                            let xs = row.xs.lowerBound + 4 ..< row.xs.upperBound - 4
                            let near = xs.filter { x in
                                let at = row.y * rep.bytesPerRow + (width + x) * 4
                                return (0 ..< 3).allSatisfy { abs(Int(data[at + $0]) - colour[$0]) <= 8 }
                            }.count
                            return near * 20 >= xs.count * 19
                        }.count
                    }
                    // A flat bar is its colour all through. Groove's is shaded from its edges, so only its middle rows are
                    // the colour itself: one is enough. A grey bar has none.
                    let most = want.map(rowsIn).max()!
                    if inside.count < 2 || most < (shaded ? 1 : inside.count) {
                        wrong.append("\(theme.id), \(slot == .light ? "light" : "dark"), \(finish?.name ?? "Default"): \(bar.id.rawValue)'s bar"
                                     + " (pool \(bar.pool), \(Int(bar.used))% used): \(most) of its \(inside.count) inside rows are \(want)")
                    }
                }
                drawnLooks += 1
            }
        } }
        assert(drawnLooks >= 100, "every theme in the modes it fits at four finishes: \(drawnLooks)")
        assert(wrong.isEmpty, "bars not in their provider's colour:\n" + wrong.joined(separator: "\n"))
    }

    /// A label that's hidden to keep its room (the "00%" beside a ring) has no backing at a wallpaper finish: behind
    /// a one-digit count it showed as a ghost of the placeholder (pulse-13k).
    @MainActor static func checkHiddenLabels() {
        _ = NSApplication.shared
        var saved = AppState.Persisted()
        saved.glassLevel = .liquid
        saved.wallpaperDark = "pulse"
        let theme = PulseTheme(id: "classic-glass", file: PulseThemeFile.builtIn.first { $0.id == "classic-glass" }!.file, builtIn: true)
        func rail<V: View>(_ label: V) -> NSBitmapImageRep {
            drawn(label.padding(20).pulseSurface(in: Capsule())
                .modifier(PanelLook(theme: theme, slot: .dark, saved: saved))
                .environment(\.colorScheme, .dark), scheme: .dark)
        }
        // "7" leaves the right of the placeholder's room empty: there the panel is the one with no label at all
        let seven = rail(PercentText(text: "7", beside: true))
        let bare = rail(PercentText(text: "7", beside: true).hidden().transformPreference(Text.LayoutKey.self) { $0 = [] })
        assert(seven.pixelsWide == bare.pixelsWide && seven.pixelsHigh == bare.pixelsHigh && seven.bitsPerPixel == 32)
        var changed = 0
        for y in 0 ..< seven.pixelsHigh { for x in seven.pixelsWide * 11 / 20 ..< seven.pixelsWide {
            let at = y * seven.bytesPerRow + x * 4
            if (0 ..< 3).contains(where: { abs(Int(seven.bitmapData![at + $0]) - Int(bare.bitmapData![at + $0])) > 8 }) { changed += 1 }
        } }
        assert(changed == 0, "nothing is drawn where the hidden \"00%\" keeps room beside a one-digit count: \(changed) pixels")
    }

    /// Flat draws no gloss and one uniform #3C3C3C edge all the way round the rail, the card and the panel;
    /// Glass and Gloss keep both the top-left gloss highlight and the lit rim.
    @MainActor static func checkFlatGlossAndEdge() {
        let pad: CGFloat = 8
        func render<S: Shape>(_ shape: S, width: CGFloat, height: CGFloat, skin: PulseSkin, bordered: Bool = true, scale: CGFloat = 2) -> (bytes: [UInt8], w: Int, h: Int) {
            let view = Color.clear.frame(width: width, height: height)
                .pulseSurface(in: shape, bordered: bordered)
                .padding(pad).background(Color.black)
                .environment(\.colorScheme, .dark)
                .environment(\.pulseSkin, skin)
                .environment(\.pulseAppearance, skin.material)
            let renderer = ImageRenderer(content: view)
            renderer.scale = scale
            let image = renderer.cgImage!
            let flags = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: flags)!
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            let bytes = Array(UnsafeBufferPointer(start: ctx.data!.assumingMemoryBound(to: UInt8.self), count: image.width * image.height * 4))
            return (bytes, image.width, image.height)
        }
        func rgb(_ img: (bytes: [UInt8], w: Int, h: Int), x: CGFloat, y: CGFloat) -> [Int] {
            let px = min(max(Int((x * 2).rounded()), 0), img.w - 1)
            let py = min(max(Int((y * 2).rounded()), 0), img.h - 1)
            let at = (py * img.w + px) * 4
            return [Int(img.bytes[at]), Int(img.bytes[at + 1]), Int(img.bytes[at + 2])]
        }
        /// Peak brightness along the 1 pt rim walking inward from a boundary point `(bx, by)` along `(nx, ny)`.
        func rimPeak(_ img: (bytes: [UInt8], w: Int, h: Int), bx: CGFloat, by: CGFloat, nx: CGFloat, ny: CGFloat) -> [Int] {
            var best = [0, 0, 0]
            for step in 0 ... 10 {
                let d = CGFloat(step) * 0.25
                let cx = pad + bx + d * nx, cy = pad + by + d * ny
                for ox in [-0.5, 0.0, 0.5] { for oy in [-0.5, 0.0, 0.5] {
                    let c = rgb(img, x: cx + ox, y: cy + oy)
                    if c[0] + c[1] + c[2] > best[0] + best[1] + best[2] { best = c }
                } }
            }
            return best
        }

        // 1. Gloss vs no gloss, and lit rim vs flat rim, on a RoundedRectangle panel (200 x 120)
        let pw: CGFloat = 200, ph: CGFloat = 120, panel = RoundedRectangle(cornerRadius: 26)
        let flatPanel = render(panel, width: pw, height: ph, skin: .flat)
        let glossPanel = render(panel, width: pw, height: ph, skin: .classic)
        let glassPanel = render(panel, width: pw, height: ph, skin: .classicGlass)
        let tl = CGPoint(x: pad + pw * 0.16, y: pad + 8), br = CGPoint(x: pad + pw - 18, y: pad + ph - 18)
        // Flat interior: no gloss highlight (uniform #202020 = 32)
        let flatTL = rgb(flatPanel, x: tl.x, y: tl.y), flatBR = rgb(flatPanel, x: br.x, y: br.y)
        assert(flatTL == [32, 32, 32] && flatBR == [32, 32, 32], "Flat has no gloss on the panel: TL=\(flatTL) BR=\(flatBR)")
        // Gloss and Glass interiors: top-left gloss lifts TL well above BR
        let glossTL = rgb(glossPanel, x: tl.x, y: tl.y), glossBR = rgb(glossPanel, x: br.x, y: br.y)
        assert(glossTL[0] - glossBR[0] > 25, "Gloss keeps top-left gloss: TL=\(glossTL) BR=\(glossBR)")
        let glassTL = rgb(glassPanel, x: tl.x, y: tl.y), glassBR = rgb(glassPanel, x: br.x, y: br.y)
        assert(glassTL[0] - glassBR[0] > 25, "Glass keeps top-left gloss: TL=\(glassTL) BR=\(glassBR)")
        // Gloss and Glass rims: lit from top-left (bright top-left, dark bottom-right)
        let glossRimTL = rimPeak(glossPanel, bx: 40, by: 0, nx: 0, ny: 1)
        let glossRimBR = rimPeak(glossPanel, bx: pw - 40, by: ph, nx: 0, ny: -1)
        assert(glossRimTL[0] - glossRimBR[0] > 40, "Gloss keeps lit rim: TL=\(glossRimTL) BR=\(glossRimBR)")
        let glassRimTL = rimPeak(glassPanel, bx: 40, by: 0, nx: 0, ny: 1)
        let glassRimBR = rimPeak(glassPanel, bx: pw - 40, by: ph, nx: 0, ny: -1)
        assert(glassRimTL[0] - glassRimBR[0] > 40, "Glass keeps lit rim: TL=\(glassRimTL) BR=\(glassRimBR)")

        // 2. Flat's #3C3C3C (60) edge is uniform all the way round the panel, the rail and the card
        let diag: CGFloat = 1 / sqrt(2)
        func checkEdges(_ img: (bytes: [UInt8], w: Int, h: Int), _ label: String,
                        straight: [(String, CGFloat, CGFloat, CGFloat, CGFloat)],
                        angled: [(String, CGFloat, CGFloat, CGFloat, CGFloat)]) {
            for (where_, bx, by, nx, ny) in straight {
                let c = rimPeak(img, bx: bx, by: by, nx: nx, ny: ny)
                assert(c.allSatisfy { abs($0 - 60) <= 2 }, "Flat \(label) edge at \(where_) must be #3C3C3C (60): \(c)")
            }
            let angledPeaks = angled.map { ($0.0, rimPeak(img, bx: $0.1, by: $0.2, nx: $0.3, ny: $0.4)) }
            for (where_, c) in angledPeaks {
                assert(c.allSatisfy { abs($0 - 60) <= 2 }, "Flat \(label) angled edge at \(where_) must be #3C3C3C (60): \(c)")
            }
        }
        let cornerIn: CGFloat = 26 * (1 - diag)
        checkEdges(flatPanel, "panel",
                   straight: [("top", pw / 2, 0, 0, 1), ("bottom", pw / 2, ph, 0, -1),
                              ("left", 0, ph / 2, 1, 0), ("right", pw, ph / 2, -1, 0)],
                   angled: [("top-left", cornerIn, cornerIn, diag, diag),
                            ("top-right", pw - cornerIn, cornerIn, -diag, diag),
                            ("bottom-left", cornerIn, ph - cornerIn, diag, -diag),
                            ("bottom-right", pw - cornerIn, ph - cornerIn, -diag, -diag)])
        // Flat's edge is 1 pt wide: 1 device pixel at 1x and 2 device pixels at 2x across a straight section.
        let flatPanel1x = render(panel, width: pw, height: ph, skin: .flat, scale: 1)
        for (scale, img) in [(1, flatPanel1x), (2, flatPanel)] {
            let midX = Int((pad + pw / 2) * CGFloat(scale))
            let topPixels = (0 ..< Int((pad + 10) * CGFloat(scale))).filter { py in
                let at = (py * img.w + midX) * 4
                return Int(img.bytes[at]) >= 46
            }
            assert(topPixels.count == scale, "Flat edge across top straight section at \(scale)x must be \(scale) device pixel(s), got \(topPixels.count): \(topPixels)")
        }

        // Rail (Capsule, 76 x 200)
        let rw: CGFloat = 76, rh: CGFloat = 200, rad = rw / 2
        let flatRail = render(Capsule(), width: rw, height: rh, skin: .flat)
        let railIn = rad * (1 - diag)
        checkEdges(flatRail, "rail",
                   straight: [("top", rw / 2, 0, 0, 1), ("bottom", rw / 2, rh, 0, -1),
                              ("left", 0, rh / 2, 1, 0), ("right", rw, rh / 2, -1, 0)],
                   angled: [("top-left", railIn, railIn, diag, diag),
                            ("top-right", rw - railIn, railIn, -diag, diag),
                            ("bottom-left", railIn, rh - railIn, diag, -diag),
                            ("bottom-right", rw - railIn, rh - railIn, -diag, -diag)])
        let railTL = rgb(flatRail, x: pad + rw / 2, y: pad + 14), railBR = rgb(flatRail, x: pad + rw / 2, y: pad + rh - 14)
        assert(railTL == [32, 32, 32] && railBR == [32, 32, 32], "Flat rail has no gloss: TL=\(railTL) BR=\(railBR)")

        // Card (BubbleShape, 333 x 120, leading tail at middle)
        let cw: CGFloat = 333, ch: CGFloat = 120, t = BubbleShape.tailWidth
        let flatCard = render(BubbleShape(edge: .leading, at: nil), width: cw, height: ch, skin: .flat)
        checkEdges(flatCard, "card",
                   straight: [("top-left", t + 40, 0, 0, 1), ("top-right", cw - 40, 0, 0, 1),
                              ("bottom-left", t + 40, ch, 0, -1), ("bottom-right", cw - 40, ch, 0, -1),
                              ("right", cw, ch / 2, -1, 0), ("left-above-tail", t, 32, 1, 0), ("left-below-tail", t, ch - 32, 1, 0)],
                   angled: [("tail-upper", t / 2, ch / 2 - 6, 12 / hypot(13, 12), 13 / hypot(13, 12)),
                            ("tail-lower", t / 2, ch / 2 + 6, 12 / hypot(13, 12), -13 / hypot(13, 12))])
        let cardTL = rgb(flatCard, x: pad + t + 18, y: pad + 18), cardBR = rgb(flatCard, x: pad + cw - 18, y: pad + ch - 18)
        assert(cardTL == [32, 32, 32] && cardBR == [32, 32, 32], "Flat card has no gloss: TL=\(cardTL) BR=\(cardBR)")

        // Unbordered menu bar panel: Flat drops gloss too (and respects bordered: false)
        let flatMenu = render(Rectangle(), width: 180, height: 120, skin: .flat, bordered: false)
        let glossMenu = render(Rectangle(), width: 180, height: 120, skin: .classic, bordered: false)
        assert(rgb(flatMenu, x: pad + 28, y: pad + 8) == [32, 32, 32]
               && rgb(flatMenu, x: pad + 162, y: pad + 102) == [32, 32, 32], "Flat menu panel has no gloss")
        assert(rgb(glossMenu, x: pad + 28, y: pad + 8)[0] - rgb(glossMenu, x: pad + 162, y: pad + 102)[0] > 25,
               "Gloss menu panel keeps its gloss")
    }

    /// BubbleShape's stroked outline has no segment crossing the tail's base at tailAt 30, middle, or far clamp
    /// on any edge (pulse-l4t: continuous 18 pt corners curve to ~27.5 pt, leaving a stray line inside the tail mouth).
    @MainActor static func checkBubbleTailOutline() {
        let rect = CGRect(x: 0, y: 0, width: 333, height: 112), t = BubbleShape.tailWidth
        for edge in [Edge.leading, .trailing, .top, .bottom] {
            let along = edge == .top || edge == .bottom ? rect.width : rect.height
            let positions: [(String, CGFloat?)] = [("30", 30), ("middle", nil), ("far", along - 30)]
            for (label, at) in positions {
                let c = min(max(at ?? along / 2, 30), along - 30)
                let path = BubbleShape(edge: edge, at: at).path(in: rect)
                var moves = 0
                path.forEach { if case .move = $0 { moves += 1 } }
                assert(moves == 1, "\(edge) at \(label): expected 1 closed subpath, got \(moves)")
                let stroke = path.strokedPath(StrokeStyle(lineWidth: 2, lineJoin: .round))
                for d in stride(from: -10.0, through: 10.0, by: 1.0) {
                    let pt: CGPoint = switch edge {
                    case .leading:  CGPoint(x: t, y: c + d)
                    case .trailing: CGPoint(x: rect.width - t, y: c + d)
                    case .top:      CGPoint(x: c + d, y: t)
                    case .bottom:   CGPoint(x: c + d, y: rect.height - t)
                    }
                    assert(!stroke.contains(pt), "BubbleShape(\(edge), at: \(label)) has stray outline inside tail base at \(pt)")
                }
            }
        }
        // Also verify rendered pixels of the preview card's tail mouth at tailAt 30 (Flat and Gloss)
        let pad: CGFloat = 8
        for (name, skin) in [("Flat", PulseSkin.flat), ("Gloss", PulseSkin.classic)] {
            let view = Color.clear.frame(width: rect.width, height: rect.height)
                .pulseSurface(in: BubbleShape(edge: .leading, at: 30))
                .padding(pad).background(Color.black)
                .environment(\.colorScheme, .dark).environment(\.pulseSkin, skin).environment(\.pulseAppearance, .solid)
            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            let image = renderer.cgImage!
            let flags = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: flags)!
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            let px = ctx.data!.assumingMemoryBound(to: UInt8.self)
            func lum(_ x: CGFloat, _ y: CGFloat) -> Int {
                let i = (Int((y * 2).rounded()) * image.width + Int((x * 2).rounded())) * 4
                return Int(px[i]) + Int(px[i + 1]) + Int(px[i + 2])
            }
            for y in stride(from: 20.0, through: 40.0, by: 1.0) {
                let mouth = lum(pad + t, pad + y), beside = lum(pad + t + 4, pad + y)
                assert(abs(mouth - beside) <= 24, "\(name) preview card has stray stroke inside tail mouth at y=\(y): mouth=\(mouth) beside=\(beside)")
            }
        }
    }

    // MARK: helpers

    /// A built-in's JSON with one value replaced (nil: the key removed). `path` is dot-separated; numbers index lists.
    static func edited(_ file: PulseThemeFile, _ path: String, _ value: Any?) -> Data { edited(ThemeStore.file(file), path, value) }
    static func edited(_ file: Data, _ path: String, _ value: Any?) -> Data {
        func put(_ object: Any, _ keys: ArraySlice<Substring>, _ value: Any?) -> Any {
            guard let key = keys.first else { return value ?? NSNull() }
            if var list = object as? [Any], let i = Int(key) { list[i] = put(list[i], keys.dropFirst(), value); return list }
            var dict = object as! [String: Any]
            if keys.count == 1, value == nil { dict[String(key)] = nil } else { dict[String(key)] = put(dict[String(key)] as Any, keys.dropFirst(), value) }
            return dict
        }
        let object = try! JSONSerialization.jsonObject(with: file)
        return try! JSONSerialization.data(withJSONObject: put(object, path.split(separator: ".")[...], value))
    }

    /// Why a theme file is refused; fails the check if it's accepted.
    static func refusal(_ data: Data, _ what: String) -> String {
        guard case .failure(let problem) = ThemeStore.decode(data) else { fatalError("accepted: \(what)") }
        return problem.text
    }

    static func expectRefused(_ file: PulseThemeFile, _ path: String, _ value: Any?, mentioning words: [String]) {
        let text = refusal(edited(file, path, value), "\(path) = \(String(describing: value))")
        for w in words { assert(text.contains(w), "refusing \(path) = \(String(describing: value)) should mention \(w): \(text)") }
    }

    /// Contrast failures measured on a theme that loads; fails the check if it's refused or passes every ratio.
    static func warning(_ data: Data, _ what: String) -> String {
        guard case .success(let file) = ThemeStore.decode(data) else { fatalError("refused, not measured: \(what): \(refusal(data, what))") }
        let lines = file.warnings()
        guard !lines.isEmpty else { fatalError("no contrast failure: \(what)") }
        return lines.joined(separator: "\n")
    }

    static func expectWarned(_ file: PulseThemeFile, _ path: String, _ value: Any?, mentioning words: [String]) {
        let text = warning(edited(file, path, value), "\(path) = \(String(describing: value))")
        for w in words { assert(text.contains(w), "the warning for \(path) = \(String(describing: value)) should mention \(w): \(text)") }
    }

    /// Until the store's background job `number` is done and its results are published.
    @MainActor static func settle(_ store: ThemeStore, _ number: Int) {
        assert(waitUntil { store.finished >= number }, "theme job \(number) finished")
    }

    static func waitUntil(_ seconds: Double = 5, _ done: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while !done(), Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
        return done()
    }

    /// The guide's worked examples, in order: Ember (dark), Ember Glass (any), Paper (light).
    static let guideExamples: [Data] = {
        var out: [Data] = [], text = ThemeGuide.text[...]
        while let start = text.range(of: "```json\n") {
            let rest = text[start.upperBound...], end = rest.range(of: "\n```")!
            out.append(Data(rest[..<end.lowerBound].utf8))
            text = rest[end.upperBound...]
        }
        return out
    }()
    static var guideExample: Data { guideExamples[0] }

    static func folder(_ name: String) -> URL {
        let url = FileManager.default.temporaryDirectory.appending(path: "pulse-theme-\(name)-\(UUID().uuidString)").resolvingSymlinksInPath()
        try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    /// A choice with one theme in both slots, Auto.
    static func both(_ id: String, classic: String = "classic-solid") -> ThemeChoice { ThemeChoice(mode: .auto, light: id, dark: id, classic: classic) }

    // MARK: the format

    /// The theme files Pulse for Windows is held to as well (its tests read the same list and the same answers): each
    /// file in Checks/ThemeFiles/cases.json gets the answer in answers.json, and Pulse's own themes the guide and its
    /// light example, which Windows builds in from windows/core/src/themes/own, are written as here. After a deliberate change,
    /// `--theme-files-record` writes the answers and those files again.
    static func checkSharedFiles(record: Bool = false) {
        let repo = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let shared = repo.appending(path: "Checks/ThemeFiles"), own = repo.appending(path: "windows/core/src/themes/own")
        let files = PulseThemeFile.pulseOwn + [("paper", ThemeGuide.paper)]
        for (name, data) in files.map({ ("\($0.0).json", ThemeStore.file($0.1)) }) + [("guide.md", Data(ThemeGuide.text.utf8))] {
            let url = own.appending(path: name)
            if record { try! data.write(to: url) }
            assert((try? Data(contentsOf: url)) == data, "windows/core/src/themes/own/\(name) isn't what Pulse writes: run with --theme-files-record")
        }
        let cases = try! JSONSerialization.jsonObject(with: Data(contentsOf: shared.appending(path: "cases.json"))) as! [[String: Any]]
        var answers: [String: Any] = [:]
        for one in cases {
            var data = Data((one["text"] as? String ?? "").utf8)
            if let deep = one["deep"] as? Int { data = Data((String(repeating: "[", count: deep) + String(repeating: "]", count: deep)).utf8) }
            if let hex = one["hex"] as? String { data = Data(hex.split(separator: " ").map { UInt8($0, radix: 16)! }) }
            if let base = one["base"] as? String {
                var file = ThemeStore.file(files.first { $0.0 == base }!.1)
                for path in one["remove"] as? [String] ?? [] { file = edited(file, path, nil) }
                for (path, value) in (one["set"] as? [String: Any] ?? [:]).sorted(by: { $0.key < $1.key }) { file = edited(file, path, value) }
                data = file
            }
            switch ThemeStore.decode(data) {
            case .failure(let problem): answers[one["name"] as! String] = ["refused": problem.text]
            case .success(let file):
                let hash = ThemeStore.file(file).reduce(0xcbf2_9ce4_8422_2325 as UInt64) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 }   // FNV-1a
                answers[one["name"] as! String] = ["written": String(hash, radix: 16), "scheme": file.scheme == .light ? "light" : "dark"]
            }
        }
        assert(answers.count == cases.count, "every case has a name of its own")
        let url = shared.appending(path: "answers.json")
        let text = try! JSONSerialization.data(withJSONObject: answers, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        if record { try! text.write(to: url) }
        let kept = try! JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: NSDictionary]
        for (name, answer) in answers { assert(kept[name] == answer as? NSDictionary, "\(name): \(answer), not \(String(describing: kept[name]))") }
        assert(kept.count == answers.count, "answers.json has an answer for a case that's gone")
        print("Shared theme files passed: \(cases.count) files")
    }

    static func checkBuiltIns() {
        assert(PulseThemeFile.builtIn.map(\.id) == ["classic-glass", "classic-solid", "flat", "groove", "groove-white", "groove-black",
                                                    "glacier", "orchard", "matcha-washi", "linen", "abyss", "forest-canopy",
                                                    "velvet", "synthwave-chrome", "espresso-brass", "newsprint"])
        // the picks are the collection's files, byte for byte: the app's copy, the repository's themes/, and what Pulse writes
        let repo = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        for (id, file) in PulseThemeFile.picks {
            let bundled = try! Data(contentsOf: repo.appending(path: "Sources/Pulse/Resources/themes/\(id).json"))
            assert(bundled == ThemeStore.file(file), "\(id): the app's copy is written as Pulse writes theme files")
            assert(try! Data(contentsOf: repo.appending(path: "themes/\(id).json")) == bundled, "\(id): the same file as themes/\(id).json")
        }
        for (id, file) in PulseThemeFile.builtIn {
            guard case .success(let read) = ThemeStore.decode(ThemeStore.file(file)) else {
                fatalError("\(id) is refused by its own checks: \(refusal(ThemeStore.file(file), id))")
            }
            assert(read == file, "\(id) round-trips through its own JSON")
        }
        let text = String(decoding: ThemeStore.file(.groove), as: UTF8.self)
        assert(text.contains(##""wall" : [4.4, 4.4, 3.2, "#000000", 0.8]"##), "a shadow is written on one line")
        assert(text.contains(#""format" : 1"#) && text.contains(#""name" : "Groove""#) && text.contains(#""appearance" : "dark""#), text.prefix(300).description)
        assert(!text.contains(#""light""#) && !text.contains(#""dark" : {"#), "one look per file, no halves")
        assert(String(decoding: ThemeStore.file(.classicGlass), as: UTF8.self).contains(#""glass" : true"#), "Glass is Gloss with the glass flag")
        assert(PulseThemeFile.classicGlass.name == "Glass" && PulseThemeFile.classicSolid.name == "Gloss" && PulseThemeFile.flat.name == "Flat")
        let glass = PulseThemeFile.classicGlass.look, solid = PulseThemeFile.classicSolid.look
        assert(glass.material == .glass && solid.material == .solid && { var g = glass; g.glass = nil; return g }() == solid, "Glass and Gloss differ in the flag only")
        assert(PulseThemeFile.classicGlass.scheme == .dark && PulseThemeFile.classicSolid.scheme == .dark, "Glass and Gloss draw dark, as always")
        assert(PulseThemeFile.grooveWhite.scheme == .light && PulseThemeFile.grooveBlack.scheme == .light && PulseThemeFile.groove.scheme == .dark)
        assert(PulseThemeFile.flat.scheme == .dark && PulseThemeFile.flat.appearance == .any && PulseThemeFile.flat.look == .flat)
        assert(PulseSkin.flat.surface == "#202020" && PulseSkin.flat.track == "#454545"
               && PulseSkin.flat.ink.primary == "#FFFFFF" && PulseSkin.flat.ink.secondary == "#CCCCCC"
               && PulseSkin.flat.stale == 0.5 && PulseSkin.flat.accents == PulseSkin.classic.accents)
        assert(PulseSkin.flat.gloss == false && PulseSkin.flat.border == "#3C3C3C")
    }

    static func checkRefusals() {
        // Sol's list: what the decoder used to accept
        expectRefused(.groove, "groove.barSlot", -10, mentioning: ["groove.barSlot", "outside"])
        expectRefused(.groove, "groove.outer.channel", -16, mentioning: ["groove.outer.channel"])
        expectRefused(.groove, "groove.wall", [4.4, 4.4, -3.2, "#000000", 0.8], mentioning: ["groove.wall blur"])
        expectRefused(.groove, "groove.wall", [4.4, 4.4, 3.2, "#000000", 1.5], mentioning: ["groove.wall opacity"])
        expectRefused(.groove, "groove.grain", 2, mentioning: ["groove.grain"])
        expectRefused(.groove, "stale", -0.1, mentioning: ["stale"])
        expectRefused(.groove, "groove.outer.radius", 70, mentioning: ["groove.outer"])
        expectRefused(.groove, "groove.wall", [4.4, 4.4, 3.2, "#000000", 0.8, 1], mentioning: ["groove.wall", "exactly"])
        expectRefused(.groove, "groove.floor", "#+12345", mentioning: ["groove.floor", "not a colour"])
        expectRefused(.groove, "groove.wall", [4.4, 4.4, 3.2, "#+12345", 0.8], mentioning: ["groove.wall", "not a colour"])
        expectRefused(.groove, "accents.codex", "#4E6FC", mentioning: ["accents.codex"])
        // the rest of the geometry, each its own refusal
        expectRefused(.groove, "groove.inner.radius", 40, mentioning: ["groove.inner", "into the outer channel"])
        expectRefused(.groove, "groove.outer.tube", 17, mentioning: ["groove.outer.tube", "wider than its channel"])
        expectRefused(.groove, "groove.hubSingle", 45, mentioning: ["groove.hubSingle", "covers"])
        expectRefused(.groove, "groove.hubDouble", 28, mentioning: ["groove.hubDouble", "covers"])
        expectRefused(.groove, "groove.barFill", 12, mentioning: ["groove.barFill", "wider"])
        expectRefused(.groove, "groove.barRadius", 6, mentioning: ["groove.barRadius", "half"])
        expectRefused(.groove, "groove.drop.0", [12, 16, 18, "#000000", 0.5], mentioning: ["groove.drop[0]", "12"])
        expectRefused(.grooveBlack, "groove.porthole.radius", 40, mentioning: ["groove.porthole.radius", "smaller"])
        expectRefused(.groove, "groove.type.0", [-2, -0.035, 0, "#FFFFFF", 0.85], mentioning: ["groove.type[0] x"])
        expectRefused(.groove, "groove.raise", Array(repeating: [1, 1, 1, "#FFFFFF", 0.1], count: 5), mentioning: ["at most 4"])
        // the format itself
        expectRefused(.groove, "groove.slabtop", "#000000", mentioning: ["groove.slabtop", "not a key"])
        // a root key with dots in it isn't the nested key it spells (Sol's review of 4f91bdb)
        var dotted = try! JSONSerialization.jsonObject(with: ThemeStore.file(.classicSolid)) as! [String: Any]
        dotted["ink.primary"] = "an unknown root key that flattens to a known path"
        assert(refusal(try! JSONSerialization.data(withJSONObject: dotted), "a dotted root key").contains("\"ink.primary\": not a key"))
        expectRefused(.groove, "groove.floor", nil, mentioning: ["groove.floor", "missing"])
        expectRefused(.groove, "stale", "half", mentioning: ["stale", "a number"])
        expectRefused(.groove, "name", "  ", mentioning: ["name"])
        assert(refusal(Data("{\"name\": \"x\",".utf8), "broken JSON").contains("not JSON"))
        var big = Data(ThemeStore.file(.groove))
        big.append(Data(repeating: 0x20, count: ThemeStore.maxFileBytes))
        assert(refusal(big, "a big file").contains("64 KB"))
        // what stays allowed: the wall left out or null
        for wall in [nil, NSNull()] as [Any?] {
            if case .failure(let p) = ThemeStore.decode(edited(.groove, "groove.wall", wall)) { fatalError("no wall is allowed: \(p.text)") }
        }
    }

    /// A version line, the appearance slot, optional author and description, and nothing that points outside the file.
    static func checkFormat() {
        // a newer format: only the plain message, whatever else the file holds
        let newer = String(decoding: edited(.groove, "format", 2), as: UTF8.self).replacingOccurrences(of: "\"name\"", with: "\"futureKey\":{\"x\":1},\"name\"")
        let newerText = refusal(Data(newer.utf8), "format 2")
        assert(newerText.contains("made for a newer Pulse") && newerText.contains("format 1") && !newerText.contains("futureKey"), newerText)
        expectRefused(.groove, "format", nil, mentioning: ["format: missing"])
        expectRefused(.groove, "format", 0, mentioning: ["format"])
        expectRefused(.groove, "format", 1.5, mentioning: ["whole number"])
        expectRefused(.groove, "format", "1", mentioning: ["whole number"])
        // appearance
        expectRefused(.groove, "appearance", nil, mentioning: ["appearance", "missing"])
        expectRefused(.groove, "appearance", "both", mentioning: ["appearance"])
        expectRefused(.classicSolid, "appearance", "light", mentioning: ["appearance", "dark only"])
        expectRefused(.classicSolid, "surface", "#F4F4F4", mentioning: ["appearance", "dark only"])   // "any" reads as light: a flat light theme
        expectRefused(.groove, "glass", true, mentioning: ["glass", "flat theme only"])
        expectRefused(.groove, "gloss", false, mentioning: ["gloss", "flat theme only"])
        expectRefused(.groove, "border", "#3C3C3C", mentioning: ["border", "flat theme only"])
        var legacy = PulseThemeFile.classicSolid
        legacy.appearance = .light
        legacy.look.surface = "#F4F4F4"
        var legacyJSON = try! JSONSerialization.jsonObject(with: edited(legacy, "liquid", true)) as! [String: Any]
        legacyJSON["halo"] = [[0, 0, 3, "#000000", 0.6]]
        legacyJSON["liquidMaterial"] = "ultraThin"
        legacyJSON["wash"] = "#8FA0FF29"
        legacyJSON["backdrop"] = "desktop"
        assert(ThemeStore.decode(try! JSONSerialization.data(withJSONObject: legacyJSON)) == .success(legacy),
               "a flat light theme that used the retired glass keys still loads with its own colours")
        assert(ThemeStore.decode(edited(.classicSolid, "liquid", false)) == .success(.classicSolid))
        legacyJSON["liqiud"] = true
        assert(refusal(try! JSONSerialization.data(withJSONObject: legacyJSON), "a misspelled legacy key").contains("liqiud: not a key"))
        // author and description: optional, kept, bounded
        var credited = PulseThemeFile.groove
        credited.author = "Someone"
        credited.description = "Two lines,\nas a description may have."
        guard case .success(let read) = ThemeStore.decode(ThemeStore.file(credited)) else { fatalError("author and description are allowed") }
        assert(read.author == "Someone" && read.description == credited.description)
        expectRefused(.groove, "author", String(repeating: "a", count: 81), mentioning: ["author: 1 to 80"])
        expectRefused(.groove, "author", "line\nbreak", mentioning: ["author: no control characters"])
        expectRefused(.groove, "description", String(repeating: "a", count: 301), mentioning: ["description: 1 to 300"])
        // nothing outside the file: no key can name an image, another theme, a path or a URL
        for key in ["image", "extends", "include", "url", "path", "font"] {
            expectRefused(.groove, key, "elsewhere.json", mentioning: ["\(key): not a key"])
        }
        expectRefused(.groove, "groove.texture", "file:///tmp/a.png", mentioning: ["groove.texture: not a key"])
        let everyString = ThemeStore.knownKeys.map { $0.joined(separator: ".") }
        assert(!everyString.contains { ["image", "url", "path", "file", "extends", "include"].contains($0.split(separator: ".").last.map(String.init) ?? "") },
               "the format has no key that refers outside the file")
    }

    /// Contrast-floor measuring (held against Pulse's built-in themes and guide examples; never refuses a theme).
    static func checkContrastFloor() {
        for (id, file) in PulseThemeFile.builtIn { assert(file.warnings().isEmpty, "\(id) reads well: \(file.warnings())") }
        // text hard to read on the slab, each kind on its own
        expectWarned(.groove, "ink.secondary", "#45484F", mentioning: ["ink.secondary", "text needs 4.5:1"])
        expectWarned(.groove, "ink.primary", "#202226", mentioning: ["ink.primary", "1.00:1"])
        expectWarned(.grooveWhite, "ink.alert", "#FF6B61", mentioning: ["ink.alert", "text needs 4.5:1"])
        expectWarned(.groove, "stale", 0.3, mentioning: ["stale", "text needs 4.5:1"])
        // dark Groove's amber on White's floor: the reason Groove White deepens its colours
        expectWarned(.grooveWhite, "accents.grok", "#DBB572", mentioning: ["accents.grok", "groove.floor", "needs 2.75:1"])
        expectWarned(.groove, "accents.codex", "#2A3A66", mentioning: ["accents.codex", "groove.barFloor"])
        expectWarned(.groove, "groove.onFace", "#2B2D32", mentioning: ["groove.onFace", "a mark on the hub"])
        expectWarned(.groove, "ink.secondary", "#E6E6E640", mentioning: ["translucent"])
        // Sol's two 1:1 cases on 4f91bdb: text on both ends of the slab's gradient, and the agents' "+3" on its disc
        var ends = PulseThemeFile.groove
        let ink = ends.look.ink.primary!
        ends.look.groove!.slabTop = ink
        ends.look.groove!.slabBottom = ink
        let endsText = warning(ThemeStore.file(ends), "ink on both gradient ends")
        assert(endsText.contains("groove.slabTop") && endsText.contains("1.00:1"), endsText)
        var counter = PulseThemeFile.groove
        counter.look.groove!.bubble = "#000000"
        counter.look.groove!.bubbleInk = "#000000"
        let counterText = warning(ThemeStore.file(counter), "the counter on its disc")
        assert(counterText.contains("groove.bubbleInk #000000 on groove.bubble #000000: 1.00:1"), counterText)
        // the hub's gradient, and the counter's defaults on a face they can't be read on
        expectWarned(.groove, "groove.faceTop", "#F5F5F7", mentioning: ["groove.onFace", "groove.faceTop"])
        expectWarned(.groove, "groove.face", "#DEDEDE", mentioning: ["groove.bubbleInk (left out: light grey)"])
        // Fable's #BF2318 alert reads 4.24:1 on White's darker slab end; White's is deepened to pass
        expectWarned(.grooveWhite, "ink.alert", "#BF2318", mentioning: ["ink.alert", "groove.slabBottom"])
        // a flat theme is held to its surface
        expectWarned(.classicSolid, "accents.codex", "#202060", mentioning: ["accents.codex", "surface"])
        // Ring floor is 2.75:1 (2.76 passes, 2.74 warns); text stays at 4.5:1 (4.4 warns) and hub marks stay at 3:1.
        let passRing: SkinColor = "srgb:0.337,0.337,0.337"
        let warnRing: SkinColor = "srgb:0.336,0.336,0.336"
        let warnText: SkinColor = "srgb:0.459,0.459,0.459"
        let solidGround = PulseThemeFile.classicSolid.look.surface
        assert((2.755 ... 2.765).contains(passRing.contrast(with: solidGround)), "fixture is ~2.76:1")
        assert((2.735 ... 2.745).contains(warnRing.contrast(with: solidGround)), "fixture is ~2.74:1")
        assert((4.38 ... 4.42).contains(warnText.contrast(with: solidGround)), "fixture is ~4.40:1")
        guard case .success(let ringPass) = ThemeStore.decode(edited(.classicSolid, "accents.codex", passRing.hex)) else {
            fatalError("2.76:1 ring colour should decode")
        }
        assert(ringPass.warnings().isEmpty, "2.76:1 ring colour passes: \(ringPass.warnings())")
        expectWarned(.classicSolid, "accents.codex", warnRing.hex, mentioning: ["accents.codex", "needs 2.75:1"])
        expectWarned(.classicSolid, "ink.secondary", warnText.hex, mentioning: ["ink.secondary", "text needs 4.5:1"])
        var hubFloor = PulseThemeFile.groove
        hubFloor.look.groove!.faceTop = "#202226"
        hubFloor.look.groove!.face = "#202226"
        hubFloor.look.groove!.faceBottom = "#202226"
        hubFloor.look.groove!.onFace = "srgb:0.412,0.412,0.412"
        assert((2.88 ... 2.92).contains(hubFloor.look.groove!.onFace.contrast(with: "#202226")), "fixture is ~2.90:1")
        assert(warning(ThemeStore.file(hubFloor), "hub mark at 2.90:1").contains("a mark on the hub needs 3:1"))
        // Groove's barFloor holds the same 2.75:1 floor on its own (groove.floor stays well above 3:1).
        let barPassColor: SkinColor = "srgb:0.393,0.393,0.393"
        let barWarnColor: SkinColor = "srgb:0.391,0.391,0.391"
        let barGround: SkinColor = "#202020"
        assert((2.755 ... 2.77).contains(barPassColor.contrast(with: barGround)), "Groove bar pass fixture is ~2.76:1: \(barPassColor.contrast(with: barGround))")
        assert((2.73 ... 2.748).contains(barWarnColor.contrast(with: barGround)), "Groove bar warn fixture is ~2.74:1: \(barWarnColor.contrast(with: barGround))")
        assert(barWarnColor.contrast(with: "#000000") > 3.4, "Groove ring floor stays well above 3:1")
        var barPass = PulseThemeFile.groove
        barPass.look.groove!.floor = "#000000"
        barPass.look.groove!.barFloor = barGround
        barPass.look.accents.codex = barPassColor
        assert(barPass.warnings().isEmpty, "2.76:1 Groove bar colour passes: \(barPass.warnings())")
        var barWarn = barPass
        barWarn.look.accents.codex = barWarnColor
        let barWarnText = warning(ThemeStore.file(barWarn), "2.74:1 Groove bar colour")
        assert(barWarnText.contains("accents.codex") && barWarnText.contains("groove.barFloor") && barWarnText.contains("needs 2.75:1") && !barWarnText.contains("groove.floor"), barWarnText)
        // Sol's re-review of ad17df2: grey text on a black-to-white slab passes at every stop (4.56:1 on black, 4.61:1
        // on white) and reads at 1:1 where the gradient crosses its own grey
        var grey = PulseThemeFile.groove
        grey.look.groove!.slabTop = "#000000"
        grey.look.groove!.slab = "#000000"
        grey.look.groove!.slabBottom = "#FFFFFF"
        grey.look.ink = PulseSkin.Ink(primary: "#757575", secondary: "#757575", alert: "#757575")
        grey.look.stale = 1
        assert(grey.look.ink.primary!.contrast(with: "#000000") >= 4.5 && grey.look.ink.primary!.contrast(with: "#FFFFFF") >= 4.5, "every stop passes")
        let greyText = warning(ThemeStore.file(grey), "grey text across a black-to-white slab")
        assert(greyText.contains("ink.primary #757575 on the gradient from groove.slab to groove.slabBottom") && greyText.contains("1.0"), greyText)
        // stops in different spaces are converted before they're mixed (Sol's round 3 review: an sRGB slab ending in a
        // Display P3 red hid a warning, the red read as if its components were sRGB). White on p3:0.92,0,0 is 4.37:1;
        // read as sRGB it would be 4.63:1.
        var mixedSpaces = PulseThemeFile.groove
        mixedSpaces.look.groove!.slabBottom = "p3:0.92,0,0"
        mixedSpaces.look.ink.primary = "#FFFFFF"
        let white: SkinColor = "#FFFFFF"
        assert(white.contrast(with: "p3:0.92,0,0") < 4.5 && white.contrast(with: "srgb:0.92,0,0") > 4.5)
        let mixedText = warning(ThemeStore.file(mixedSpaces), "white on a slab ending in a P3 red")
        assert(mixedText.contains("ink.primary #FFFFFF on the gradient from groove.slab to groove.slabBottom"), mixedText)
        // the hub's radial gradient the same way
        var hub = PulseThemeFile.groove
        hub.look.groove!.faceTop = "#FFFFFF"
        hub.look.groove!.face = "#000000"
        hub.look.groove!.faceBottom = "#000000"
        hub.look.groove!.onFace = "#7C7C7C"
        assert(hub.look.groove!.onFace.contrast(with: "#000000") >= 3 && hub.look.groove!.onFace.contrast(with: "#FFFFFF") >= 3)
        assert(warning(ThemeStore.file(hub), "a mark across the hub's gradient").contains("groove.onFace #7C7C7C on the gradient from groove.faceTop to groove.face"))
    }

    static func checkGuide() {
        assert(guideExamples.count == 3, "three worked examples")
        let expected: [(String, ThemeSlot)] = [("Ember", .dark), ("Ember Glass", .any), ("Paper", .light)]
        for (data, (name, slot)) in zip(guideExamples, expected) {
            guard case .success(let file) = ThemeStore.decode(data) else { fatalError("the guide's \(name) is refused: \(refusal(data, name))") }
            assert(file.name == name && file.appearance == slot && file.warnings().isEmpty, "\(name) is the guide's \(slot) example, and reads well")
        }
        assert(ThemeStore.decode(guideExamples[2]) == .success(ThemeGuide.paper), "the light example is Paper, as written")
        for key in ThemeStore.knownKeys {
            assert(ThemeGuide.text.contains(key.last!), "the guide describes \(key)")
        }
        for id in PulseThemeFile.builtIn.map(\.id) { assert(ThemeGuide.text.contains("`\(id).json`"), "the guide names \(id).json") }
        assert(ThemeGuide.text.contains("A ring's or a bar's colour, 2.75:1"), "the guide states the 2.75:1 ring and bar contrast floor")
        assert(ThemeGuide.text.contains("`gloss` and `border` need a Pulse newer than 0.6.0"), "the guide notes that gloss and border need a Pulse newer than 0.6.0")
    }

    // MARK: the folder

    @MainActor static func checkFolder() {
        let folder = folder("check")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = ThemeStore(folder: folder)
        let fm = FileManager.default
        func listed(_ id: String) -> PulseTheme? { store.themes.first { $0.id == id } }
        settle(store, store.writeExamples())
        for (id, file) in PulseThemeFile.builtIn {
            assert(try! Data(contentsOf: folder.appending(path: "\(id).json")) == ThemeStore.file(file), "\(id) written as an example")
        }
        assert(fm.fileExists(atPath: folder.appending(path: "AGENTS.md").path), "the guide is written into the folder")
        settle(store, store.reload())
        let builtIns = PulseThemeFile.builtIn.map(\.id)
        assert(store.themes.map(\.id) == builtIns && store.problems.isEmpty, "the examples are the built-ins: \(store.problems)")

        let ember = folder.appending(path: "ember.json"), error = folder.appending(path: "ember.error")
        assert(store.watch())
        defer { store.stopWatching() }
        // live reload: a new file, then an edit, picked up without a call
        try! guideExample.write(to: ember)
        assert(waitUntil { listed("ember") != nil }, "a new theme file is listed by itself")
        assert(store.themes.map(\.id) == builtIns + ["ember"])
        let renamed = String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "\"Ember\"", with: "\"Ember Two\"")
        try! Data(renamed.utf8).write(to: ember)
        assert(waitUntil { listed("ember")?.file.name == "Ember Two" }, "an edit is picked up by itself")
        // a bad edit: the last good version stays, the reason goes beside the file, Settings has it
        try! Data(renamed.replacingOccurrences(of: "#FF7A45", with: "#FF7A4").utf8).write(to: ember)
        assert(waitUntil { store.problems["ember"] != nil }, "a bad edit is noticed")
        assert(listed("ember")?.file.name == "Ember Two", "the last good version stays in use")
        assert(store.skin(both("ember")).accents.claude == "#FF7A45", "the bad value never draws")
        let reason = try! String(contentsOf: error, encoding: .utf8)
        assert(reason.contains("accents.claude") && reason.contains("last good version"), "the .error names the key: \(reason)")
        // fixed: the error file goes
        try! guideExample.write(to: ember)
        assert(waitUntil { !fm.fileExists(atPath: error.path) && store.problems["ember"] == nil }, "a fixed file's .error is removed")
        assert(listed("ember")?.file.name == "Ember")
        // a theme that was never good: the person's fallback (Glass or Gloss) draws, and the error says so
        let broken = folder.appending(path: "broken.json")
        try! Data("{\"format\": 1, \"name\": \"Broken\"}".utf8).write(to: broken)
        assert(waitUntil { store.problems["broken"] != nil })
        assert(listed("broken") == nil && store.current(both("broken", classic: "classic-glass")).id == "classic-glass")
        assert(try! String(contentsOf: folder.appending(path: "broken.error"), encoding: .utf8).contains("draws Glass or Gloss"))
        try! fm.removeItem(at: broken)
        assert(waitUntil { !fm.fileExists(atPath: folder.appending(path: "broken.error").path) }, "a removed file's .error is removed")

        // low-contrast theme: loads and draws with no .error (Pulse does not refuse or warn in Settings)
        let dim = folder.appending(path: "dim.json")
        try! Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "#E8DDD8", with: "#3A302C").utf8).write(to: dim)
        assert(waitUntil { listed("dim") != nil }, "a hard-to-read theme loads without refusal")
        assert(listed("dim")!.file.warnings().contains { $0.contains("ink.secondary #3A302C on surface") } && store.problems["dim"] == nil)
        assert(store.current(both("dim")).id == "dim" && !fm.fileExists(atPath: folder.appending(path: "dim.error").path))
        // a broken edit keeps drawing the last good version
        try! Data("{\"format\": 1".utf8).write(to: dim)
        assert(waitUntil { store.problems["dim"] != nil }, "the broken edit is noticed")
        assert(listed("dim") != nil, "the last good version stays listed")
        try! fm.removeItem(at: dim)
        assert(waitUntil { listed("dim") == nil && store.problems["dim"] == nil }, "removed theme leaves the list")
        // a built-in's name: the built-in draws, the edit is reported, and the next launch's examples keep the edit aside
        try! edited(.groove, "name", "My Groove").write(to: folder.appending(path: "groove.json"))
        settle(store, store.reload())
        assert(listed("groove")?.file == .groove && store.problems["groove"]?.contains("Pulse's own") == true)
        settle(store, store.writeExamples())
        assert(try! Data(contentsOf: folder.appending(path: "groove.json")) == ThemeStore.file(.groove))
        assert(try! fm.contentsOfDirectory(atPath: folder.path).contains { $0.hasPrefix("groove.json.replaced-") }, "the edited copy is kept")
        settle(store, store.reload())
        assert(store.problems["groove"] == nil)

        // at most 50 theme files are read
        for i in 0 ..< ThemeStore.maxThemes { try! guideExample.write(to: folder.appending(path: String(format: "many-%02d.json", i))) }
        settle(store, store.reload())
        assert(store.themes.count == builtIns.count + ThemeStore.maxThemes, "\(store.themes.count) themes listed")
        assert(store.notice?.contains("at most \(ThemeStore.maxThemes)") == true && !store.problems.keys.contains { $0.hasPrefix("many-") },
               "the 51st file is in one notice, not a problem of its own: \(String(describing: store.notice))")
    }

    /// Pulse removes and replaces only what it wrote (Sol's review of 4f91bdb: an unrelated `.error` file, a `.error`
    /// folder, and an edited built-in whose backup name was taken were all lost).
    @MainActor static func checkOwnership() {
        let fm = FileManager.default
        let folder = folder("owned")
        defer { try? fm.removeItem(at: folder) }
        let store = ThemeStore(folder: folder)
        settle(store, store.writeExamples())
        // someone else's .error file and a .error folder: kept through reloads, fixed or not
        let unrelated = folder.appending(path: "unrelated.error"), notes = folder.appending(path: "notes.error")
        try! Data("disposable file".utf8).write(to: unrelated)
        try! fm.createDirectory(at: notes, withIntermediateDirectories: false)
        try! Data("disposable note".utf8).write(to: notes.appending(path: "note.txt"))
        // a .error file Pulse didn't write, beside a broken theme: left as it is, the problem still in Settings
        let theirs = folder.appending(path: "mine.error")
        try! Data("my own notes about mine.json".utf8).write(to: theirs)
        try! Data("{}".utf8).write(to: folder.appending(path: "mine.json"))
        settle(store, store.reload())
        settle(store, store.reload())
        assert(try! Data(contentsOf: unrelated) == Data("disposable file".utf8), "an unrelated .error file is kept")
        assert(try! Data(contentsOf: notes.appending(path: "note.txt")) == Data("disposable note".utf8), "a .error folder is kept")
        assert(try! Data(contentsOf: theirs) == Data("my own notes about mine.json".utf8), "a .error Pulse didn't write isn't overwritten")
        assert(store.problems["mine"] != nil, "the problem is still shown")
        try! fm.removeItem(at: folder.appending(path: "mine.json"))
        settle(store, store.reload())
        assert(fm.fileExists(atPath: theirs.path), "nor removed once its theme is gone")

        // an edited built-in whose backup names are all taken: the edit stays, and the reason is shown
        let groove = folder.appending(path: "groove.json"), edit = Data("the user's original edit".utf8)
        try! edit.write(to: groove)
        let now = Date()
        for offset in -2 ... 10 {
            let stamp = now.addingTimeInterval(Double(offset)).formatted(.iso8601.year().month().day().time(includingFractionalSeconds: false))
                .replacingOccurrences(of: ":", with: "")
            try! Data("an older backup".utf8).write(to: folder.appending(path: "groove.json.replaced-\(stamp)"))
        }
        settle(store, store.writeExamples())
        assert(try! Data(contentsOf: groove) == edit, "the edit isn't overwritten when it can't be moved aside")
        settle(store, store.reload())
        assert(store.problems["groove"]?.contains("couldn't move your edit aside") == true, "and Settings says why: \(store.problems)")
        assert(store.themes.first { $0.id == "groove" }?.file == .groove, "the built-in still draws")
        // a folder or a link under a built-in's or the guide's name: left alone
        try! fm.removeItem(at: groove)
        try! fm.createDirectory(at: groove, withIntermediateDirectories: false)
        let guide = folder.appending(path: "AGENTS.md"), elsewhere = folder.appending(path: "elsewhere.md")
        try! fm.removeItem(at: guide)
        try! Data("not Pulse's".utf8).write(to: elsewhere)
        try! fm.createSymbolicLink(at: guide, withDestinationURL: elsewhere)
        settle(store, store.writeExamples())
        var isDir: ObjCBool = false
        assert(fm.fileExists(atPath: groove.path, isDirectory: &isDir) && isDir.boolValue, "a folder named groove.json is left alone")
        assert(try! fm.destinationOfSymbolicLink(atPath: guide.path) == elsewhere.path && (try! Data(contentsOf: elsewhere)) == Data("not Pulse's".utf8),
               "a linked AGENTS.md isn't replaced or written through")
    }

    /// Reads are bounded and off the main actor (Sol's review of 4f91bdb: a link to an 8 MiB file was read whole, a pipe
    /// held up the main thread, and every file past 50 got its own `.error`).
    @MainActor static func checkBounded() {
        let fm = FileManager.default
        let folder = folder("bounded"), outside = self.folder("outside")
        defer { try? fm.removeItem(at: folder); try? fm.removeItem(at: outside) }
        let store = ThemeStore(folder: folder)
        // an 8 MiB file, and links to it and to a good theme: refused without reading through the link
        var big = guideExample
        big.append(Data(repeating: 0x20, count: 8 << 20))
        try! big.write(to: outside.appending(path: "big.json"))
        try! guideExample.write(to: outside.appending(path: "good.json"))
        try! big.write(to: folder.appending(path: "big.json"))
        try! fm.createSymbolicLink(at: folder.appending(path: "linked-big.json"), withDestinationURL: outside.appending(path: "big.json"))
        try! fm.createSymbolicLink(at: folder.appending(path: "linked-good.json"), withDestinationURL: outside.appending(path: "good.json"))
        // pipes under a theme's, a built-in's and a .error's name, whose writer comes only after 750 ms
        try! Data("{}".utf8).write(to: folder.appending(path: "invalid.json"))
        for name in ["a-pipe.json", "groove.json", "invalid.error"] {
            let path = folder.appending(path: name).path
            assert(mkfifo(path, 0o600) == 0)
            DispatchQueue.global().asyncAfter(deadline: .now() + .milliseconds(750)) {
                let fd = open(path, O_WRONLY | O_NONBLOCK)
                if fd >= 0 { close(fd) }
            }
        }
        // 60 good theme files: with the 5 above, 50 are read in order of name, and the rest get no .error of their own
        for i in 0 ..< 60 { try! guideExample.write(to: folder.appending(path: String(format: "many-%02d.json", i))) }
        let start = Date()
        store.reload()
        assert(Date().timeIntervalSince(start) < 0.25, "reload() leaves the folder to a background queue: \(Date().timeIntervalSince(start)) s on the main thread")
        assert(waitUntil { store.problems["linked-good"] != nil && store.problems["a-pipe"] != nil && store.problems["big"] != nil },
               "the pass finishes: \(store.problems.keys.sorted())")
        assert(Date().timeIntervalSince(start) < 0.7, "no pipe is waited on: \(Date().timeIntervalSince(start)) s")
        assert(store.problems["big"]!.contains("over 64 KB"))
        assert(store.problems["linked-big"]!.contains("a link") && store.problems["linked-good"]!.contains("a link"), "links are refused as links")
        assert(store.problems["a-pipe"]!.contains("not a regular file"))
        assert(store.problems["groove"] != nil && store.themes.first { $0.id == "groove" }?.file == .groove, "a pipe named groove.json leaves the built-in drawing")
        let errors = try! fm.contentsOfDirectory(atPath: folder.path).filter { $0.hasSuffix(".error") }
        assert(!errors.contains { $0.hasPrefix("many-") }, "no .error for a file past the cap: \(errors.sorted())")
        assert(errors.count <= 11, "at most 10 .error files written, beside the pipe: \(errors.sorted())")
    }

    /// Sol's re-review of ad17df2: a `.error` is Pulse's by its mark, not by what it says, so a person's note that reads
    /// like Pulse's stays; a diagnostic is never bigger than Pulse can recognise and clear; hidden entries count
    /// toward the 500 a pass looks at.
    @MainActor static func checkDiagnosticOwnership() {
        let fm = FileManager.default
        let folder = folder("diagnostics")
        defer { try? fm.removeItem(at: folder) }
        let cache = ThemeFolder.Cache()
        // a note in Pulse's own words, beside no theme and beside a good one: kept
        let note = folder.appending(path: "note.error"), alike = folder.appending(path: "alike.error")
        try! Data("note.json can't be used, so I wrote this down to remember".utf8).write(to: note)
        try! Data("alike.json can't be used, so Pulse draws Glass or Gloss instead.".utf8).write(to: alike)
        try! guideExample.write(to: folder.appending(path: "alike.json"))
        _ = ThemeFolder.scan(folder, cache: cache)
        assert(fm.fileExists(atPath: note.path) && fm.fileExists(atPath: alike.path), "notes in Pulse's words are kept")
        // Pulse's own diagnostic: marked, at most 8 KB even for a huge key, and cleared once the file is fixed
        let long = folder.appending(path: "long.json")
        var object = try! JSONSerialization.jsonObject(with: guideExample) as! [String: Any]
        object[String(repeating: "k", count: 19_000)] = 1
        try! JSONSerialization.data(withJSONObject: object).write(to: long)
        let longError = folder.appending(path: "long.error")
        _ = ThemeFolder.scan(folder, cache: cache)
        let size = (try! fm.attributesOfItem(atPath: longError.path)[.size] as! NSNumber).intValue
        assert(size <= ThemeFolder.maxDiagnosticBytes && ThemeFolder.isOurError(longError), "a diagnostic is \(size) bytes and marked")
        try! guideExample.write(to: long)
        _ = ThemeFolder.scan(folder, cache: cache)
        assert(!fm.fileExists(atPath: longError.path), "and it's cleared once the file is fixed")
        // a note that took the place of Pulse's diagnostic, in its words: not Pulse's, so neither cleared nor rewritten
        try! Data("{}".utf8).write(to: long)
        _ = ThemeFolder.scan(folder, cache: cache)
        try! fm.removeItem(at: longError)
        try! Data("long.json can't be used, my own copy".utf8).write(to: longError)
        _ = ThemeFolder.scan(folder, cache: cache)
        try! guideExample.write(to: long)
        _ = ThemeFolder.scan(folder, cache: cache)
        assert(try! String(contentsOf: longError, encoding: .utf8) == "long.json can't be used, my own copy", "a replaced diagnostic is the person's")
        // hidden entries count toward the 500
        let hidden = self.folder("hidden")
        defer { try? fm.removeItem(at: hidden) }
        for i in 0 ..< 520 { try! Data().write(to: hidden.appending(path: ".h\(i)")) }
        try! guideExample.write(to: hidden.appending(path: "ember.json"))
        let listing = ThemeFolder.names(hidden)
        assert(listing.more, "a folder of 520 hidden entries is past the 500 a pass looks at")
        assert(ThemeFolder.scan(hidden, cache: ThemeFolder.Cache()).notice?.contains("more than \(ThemeFolder.maxEntries) entries") == true)
    }

    /// Import… and a dropped file: the same checks as the folder's own files, copied in byte for byte under a free
    /// name; identical bytes reuse the existing import; batch imports report every file in either order; Trash refuses
    /// built-ins, removes imported files, and keeps saved choices resolvable.
    @MainActor static func checkImportExport() {
        let fm = FileManager.default
        let folder = folder("import"), elsewhere = self.folder("elsewhere"), fakeTrash = self.folder("trash")
        defer { try? fm.removeItem(at: folder); try? fm.removeItem(at: elsewhere); try? fm.removeItem(at: fakeTrash) }
        let store = ThemeStore(folder: folder)
        settle(store, store.writeExamples())
        var outcomes: [ThemeImportItem] = []
        func take(_ urls: [URL]) -> [ThemeImportItem] {
            var got: [ThemeImportItem] = []
            settle(store, store.importThemes(urls) { got = $0 })
            outcomes += got
            return got
        }
        func takeOne(_ url: URL) -> ThemeImportItem { take([url])[0] }

        // a good file from elsewhere, named oddly: copied byte for byte, listed
        let source = elsewhere.appending(path: "My Ember!.json")
        try! guideExample.write(to: source)
        let firstImport = takeOne(source)
        assert(try! Data(contentsOf: folder.appending(path: "my-ember.json")) == guideExample, "copied byte for byte under a tidy name")
        assert(firstImport.outcome == .added(id: "my-ember", name: "Ember", appearance: .dark), "\(firstImport)")
        assert(store.themes.contains { $0.id == "my-ember" && $0.file.name == "Ember" })

        // identical bytes imported a second time: leaves one file and returns the existing theme
        let repeatImport = takeOne(source)
        assert(repeatImport.outcome == .existing(id: "my-ember", name: "Ember", appearance: .dark),
               "identical bytes return the existing theme: \(repeatImport)")
        assert(!fm.fileExists(atPath: folder.appending(path: "my-ember-2.json").path), "identical bytes make no second copy")

        // different bytes with the same filename: both stay, told apart by filename
        let variant = elsewhere.appending(path: "My Ember!.json")
        let variantData = Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "#1A1412", with: "#181210").utf8)
        try! variantData.write(to: variant)
        let variantImport = takeOne(variant)
        assert(variantImport.outcome == .added(id: "my-ember-2", name: "Ember", appearance: .dark), "\(variantImport)")
        assert(fm.fileExists(atPath: folder.appending(path: "my-ember-2.json").path), "different bytes with same name get a second file")
        // duplicate names show filename and distinct accessibility labels
        let darkChoices = store.choices(for: .dark)
        let ember1 = darkChoices.first { $0.id == "my-ember" }!
        let ember2 = darkChoices.first { $0.id == "my-ember-2" }!
        assert(ThemeBrowser.showsFilename(for: ember1, in: darkChoices) && ThemeBrowser.showsFilename(for: ember2, in: darkChoices),
               "duplicate names show their filenames")
        let ax1 = ThemeBrowser.rowAccessibilityLabel(for: ember1, in: darkChoices, current: "classic-solid")
        let ax2 = ThemeBrowser.rowAccessibilityLabel(for: ember2, in: darkChoices, current: "classic-solid")
        assert(ax1 != ax2 && ax1.contains("my-ember.json") && ax2.contains("my-ember-2.json"), "duplicate rows have distinct AX titles: \(ax1) vs \(ax2)")

        // low-contrast file imports cleanly with no refusal
        let dim = elsewhere.appending(path: "dim.json")
        try! edited(.groove, "ink.secondary", "#45484F").write(to: dim)
        let dimImport = takeOne(dim)
        if case .added(let id, let name, _) = dimImport.outcome {
            assert(id == "dim" && name == "Groove", "dim imports cleanly: \(dimImport)")
        } else { fatalError("expected dim to import cleanly: \(dimImport)") }
        // a built-in's filename with custom bytes: free name, never replaces the built-in
        let named = elsewhere.appending(path: "groove.json")
        let customGroove = Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "\"Ember\"", with: "\"Custom Groove\"").utf8)
        try! customGroove.write(to: named)
        let namedImport = takeOne(named)
        assert(namedImport.themeID == "groove-2", "built-in filename gets -2: \(namedImport)")
        assert(try! Data(contentsOf: folder.appending(path: "groove.json")) == ThemeStore.file(.groove), "a built-in's file is never replaced")
        assert(fm.fileExists(atPath: folder.appending(path: "groove-2.json").path))

        // batch of a broken file and a good one: reports both in either order
        let bad = elsewhere.appending(path: "bad.json"), newer = elsewhere.appending(path: "newer.json")
        try! edited(.groove, "accents.codex", "#4E6FC").write(to: bad)
        try! edited(.groove, "format", 7).write(to: newer)
        let good1 = elsewhere.appending(path: "batch-one.json"), good2 = elsewhere.appending(path: "batch-two.json")
        try! Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "\"Ember\"", with: "\"Batch One\"").utf8).write(to: good1)
        try! Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "\"Ember\"", with: "\"Batch Two\"").utf8).write(to: good2)
        let badFirst = ThemeImportBatch(items: take([bad, good1]))
        assert(badFirst.items.count == 2 && badFirst.added.count == 1 && badFirst.failed.count == 1, "bad-then-good reports both: \(badFirst)")
        assert(badFirst.batchHeadline == "1 theme added · 1 file couldn't be imported", "headline: \(String(describing: badFirst.batchHeadline))")
        assert(badFirst.preferredThemeID(for: .dark) == "batch-one", "selects the added theme: \(String(describing: badFirst.preferredThemeID(for: .dark)))")
        let goodFirst = ThemeImportBatch(items: take([good2, bad]))
        assert(goodFirst.items.count == 2 && goodFirst.added.count == 1 && goodFirst.failed.count == 1, "good-then-bad reports both: \(goodFirst)")
        assert(goodFirst.batchHeadline == "1 theme added · 1 file couldn't be imported", "headline: \(String(describing: goodFirst.batchHeadline))")
        assert(goodFirst.preferredThemeID(for: .dark) == "batch-two", "selects the added theme: \(String(describing: goodFirst.preferredThemeID(for: .dark)))")

        // refused: a bad value, a newer format, a link, an oversized file; nothing is copied
        let before = Set(try! fm.contentsOfDirectory(atPath: folder.path))
        let link = elsewhere.appending(path: "link.json"), huge = elsewhere.appending(path: "huge.json")
        try! fm.createSymbolicLink(at: link, withDestinationURL: source)
        var big = guideExample
        big.append(Data(repeating: 0x20, count: ThemeStore.maxFileBytes))
        try! big.write(to: huge)
        let refusals = take([bad, newer, link, huge])
        assert(Set(try! fm.contentsOfDirectory(atPath: folder.path)) == before, "nothing refused is copied")
        assert(refusals.allSatisfy { $0.failureReason != nil }, "\(refusals)")
        let reasons = refusals.compactMap(\.failureReason)
        assert(reasons.contains { $0.contains("accents.codex") } && reasons.contains { $0.contains("made for a newer Pulse") }
               && reasons.contains { $0.contains("a link") } && reasons.contains { $0.contains("64 KB") }, "\(reasons)")

        // Move to Trash: refuses built-ins, moves imported file into injected trash, and keeps active choice resolvable
        let moveToScratchTrash: @Sendable (URL) throws -> Void = { url in
            try FileManager.default.moveItem(at: url, to: fakeTrash.appending(path: url.lastPathComponent))
        }
        var builtInResult: Result<Void, ThemeStore.Problem>?
        settle(store, store.trashTheme(id: "flat", trash: moveToScratchTrash) { builtInResult = $0 })
        if case .failure = builtInResult {} else { fatalError("Move to Trash must refuse a built-in: \(String(describing: builtInResult))") }
        assert(fm.fileExists(atPath: folder.appending(path: "flat.json").path), "built-in file stays untouched")
        assert(!fm.fileExists(atPath: fakeTrash.appending(path: "flat.json").path), "built-in never trashed")

        // Fix F: remove one imported theme chosen for BOTH Light and Dark looks through ThemeBrowser.performRemove.
        let bothLooksURL = elsewhere.appending(path: "both-looks.json")
        var bothLooksFile = PulseThemeFile.flat
        bothLooksFile.name = "Both Looks"
        bothLooksFile.look.gloss = nil
        try! ThemeStore.file(bothLooksFile).write(to: bothLooksURL)
        _ = takeOne(bothLooksURL)
        let bothLooksTheme = store.themes.first { $0.id == "both-looks" }!
        var activeChoice = ThemeChoice(mode: .auto, light: "both-looks", dark: "both-looks", classic: "classic-solid")
        let replacement = store.replacementAfterRemoving("both-looks", in: activeChoice)
        assert(replacement.id == "classic-solid" && replacement.file.name == "Gloss", "replacement is the fallback theme: \(replacement.id)")
        // Fix G: a refused Move to Trash (e.g. locked file) must leave both saved looks untouched.
        struct LockedFileError: LocalizedError {
            var errorDescription: String? { "The file is locked." }
        }
        let choiceBinding = Binding(get: { activeChoice }, set: { activeChoice = $0 })
        var refusedResult: Result<Void, ThemeStore.Problem>?
        settle(store, ThemeBrowser.performRemove(bothLooksTheme, replacement: replacement, in: store,
                                                 choice: choiceBinding,
                                                 trash: ThemeTrash { _ in throw LockedFileError() }) { refusedResult = $0 })
        if case .failure(let problem) = refusedResult {
            assert(problem.text == "The file is locked.", "surfaces refusal reason: \(problem.text)")
        } else {
            fatalError("expected Move to Trash refusal to fail: \(String(describing: refusedResult))")
        }
        assert(activeChoice.light == "both-looks" && activeChoice.dark == "both-looks",
               "refused Move to Trash must leave both Light and Dark slots unchanged: \(activeChoice)")
        assert(fm.fileExists(atPath: folder.appending(path: "both-looks.json").path) && store.themes.contains { $0.id == "both-looks" },
               "refused theme file stays on disk and listed")
        var removeResult: Result<Void, ThemeStore.Problem>?
        settle(store, ThemeBrowser.performRemove(bothLooksTheme, replacement: replacement, in: store,
                                                 choice: choiceBinding, trash: ThemeTrash(move: moveToScratchTrash)) { removeResult = $0 })
        if case .success = removeResult {} else { fatalError("Move to Trash removes imported theme: \(String(describing: removeResult))") }
        assert(!fm.fileExists(atPath: folder.appending(path: "both-looks.json").path), "removed from Themes folder")
        assert(fm.fileExists(atPath: fakeTrash.appending(path: "both-looks.json").path), "moved to injected Trash folder")
        assert(!store.themes.contains { $0.id == "both-looks" }, "unlisted after removal")
        assert(activeChoice.light == "classic-solid" && activeChoice.dark == "classic-solid",
               "removing theme in both looks replaces both Light and Dark slots: \(activeChoice)")
        assert(store.theme(for: .light, in: activeChoice).id == "classic-solid" && store.theme(for: .dark, in: activeChoice).id == "classic-solid",
               "saved choices still resolve to Gloss in both looks")
        // even without updating the choice, a removed id still resolves cleanly via fallback
        let dangling = ThemeChoice(mode: .dark, light: "both-looks", dark: "both-looks", classic: "classic-solid")
        assert(store.theme(for: .dark, in: dangling).id == "classic-solid" && store.theme(for: .light, in: dangling).id == "classic-solid",
               "dangling id resolves to fallback in both looks")
        let browserState = AppState.Persisted()
        let normalBrowser = NSHostingController(rootView: ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store))
        let normalSize = normalBrowser.sizeThatFits(in: CGSize(width: 618, height: 0))
        assert(normalSize.width <= 651 && normalSize.height <= SettingsPane.minHeight, "ThemeBrowser fits min Settings window: \(normalSize)")
        let batchBrowser = NSHostingController(rootView: ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store, initialImport: badFirst, initialSelection: "dim"))
        let batchSize = batchBrowser.sizeThatFits(in: CGSize(width: 618, height: 0))
        assert(batchSize.width <= 651 && batchSize.height <= SettingsPane.minHeight, "ThemeBrowser with batch fits min Settings window: \(batchSize)")

        // exported metadata comes back exactly (Sol's round 3 review: brackets inside strings were reformatted, and a
        // 299-character description grew past 300 and was refused): export, import, export again, byte for byte
        var meta = PulseThemeFile.groove
        meta.author = "Ana [ studio ] {north}, \"quoted\""
        meta.description = String(String(repeating: "A palette [warm,dusk,amber] for {evenings}, \"late\". ", count: 8).prefix(299))
        assert(meta.description!.count == 299)
        let once = ThemeStore.file(meta), metaFile = elsewhere.appending(path: "meta.json")
        try! once.write(to: metaFile)
        guard case .success(let back) = ThemeStore.decode(once) else { fatalError("an exported theme with bracketed metadata imports: \(refusal(once, "meta"))") }
        assert(back.author == meta.author && back.description == meta.description && back == meta, "metadata survives export: \(String(describing: back.author))")
        _ = takeOne(metaFile)
        let copied = try! Data(contentsOf: folder.appending(path: "meta.json"))
        assert(copied == once && ThemeStore.file(back) == once, "export, import and export again are byte-equal")
        // exported: one file holding the whole theme; on another Mac (another folder) it imports as the same theme
        let exported = elsewhere.appending(path: "exported.json")
        try! ThemeStore.file(.grooveWhite).write(to: exported)
        let other = self.folder("other-mac")
        defer { try? fm.removeItem(at: other) }
        let otherImport = ThemeFolder.importTheme(exported, into: other)
        guard case .added(let addedID, let addedName, _) = otherImport.outcome else { fatalError("an exported theme imports: \(otherImport)") }
        guard case .success(let file) = ThemeFolder.load(other.appending(path: "\(addedID).json")) else { fatalError("and loads") }
        assert(file == .grooveWhite && addedName == "Groove White", "the exported file is the whole theme")

        // Fix A1: a 51st file saved past the 50-theme cap is never reported as added or already imported.
        let cappedDir = self.folder("capped")
        defer { try? fm.removeItem(at: cappedDir) }
        let cappedStore = ThemeStore(folder: cappedDir)
        settle(cappedStore, cappedStore.writeExamples())
        for i in 0 ..< 50 {
            try! guideExample.write(to: cappedDir.appending(path: String(format: "aa-%02d.json", i)))
        }
        settle(cappedStore, cappedStore.reload())
        let extraFile = elsewhere.appending(path: "zz-extra.json")
        try! Data(String(decoding: guideExample, as: UTF8.self).replacingOccurrences(of: "\"Ember\"", with: "\"ZZ Extra\"").utf8).write(to: extraFile)
        var capFirst: [ThemeImportItem] = []
        settle(cappedStore, cappedStore.importThemes([extraFile]) { capFirst = $0 })
        assert(fm.fileExists(atPath: cappedDir.appending(path: "zz-extra.json").path), "51st file is saved on disk")
        assert(!cappedStore.themes.contains { $0.id == "zz-extra" }, "51st file is not in published list")
        assert(capFirst.count == 1 && capFirst[0].outcome == .savedNotListed(id: "zz-extra", name: "ZZ Extra", alreadyInFolder: false, maxThemes: 50),
               "51st file must not report as added: \(capFirst)")
        let capBatch = ThemeImportBatch(items: capFirst)
        assert(capBatch.added.isEmpty && capBatch.existing.isEmpty && capBatch.savedNotListed.count == 1 && capBatch.preferredThemeID(for: .dark) == nil,
               "51st batch agrees with list: \(capBatch)")
        assert(cappedStore.notice?.contains("50") == true, "folder limit notice is set")
        var capSecond: [ThemeImportItem] = []
        settle(cappedStore, cappedStore.importThemes([extraFile]) { capSecond = $0 })
        assert(capSecond.count == 1 && capSecond[0].outcome == .savedNotListed(id: "zz-extra", name: "ZZ Extra", alreadyInFolder: true, maxThemes: 50),
               "re-importing unlisted 51st file must not report as already imported: \(capSecond)")
        assert(ThemeBrowser.itemLine(capFirst[0]).contains("not listed") && ThemeBrowser.itemLine(capFirst[0]).contains("50"),
               ThemeBrowser.itemLine(capFirst[0]))

        // Fix A2/A3/A4: a broken file sitting directly in the Themes folder is surfaced with a plain sentence + field.
        let brokenDir = self.folder("broken-direct")
        defer { try? fm.removeItem(at: brokenDir) }
        let brokenStore = ThemeStore(folder: brokenDir)
        try! Data(#"{"format": 1, "name": "Typo"}"#.utf8).write(to: brokenDir.appending(path: "agent-typo.json"))
        settle(brokenStore, brokenStore.reload())
        assert(brokenStore.problems["agent-typo"] != nil, "direct broken file recorded in problems")
        assert(ThemeBrowser.folderIssuesHeadline(problemCount: brokenStore.problems.count, notice: brokenStore.notice) == "1 file in the Themes folder can't be used")
        assert(ThemeBrowser.folderIssuesHeadline(problemCount: 0, notice: cappedStore.notice) == "Some files in the Themes folder weren't loaded")
        let describedMissing = ThemeRejectionSummary.describe(brokenStore.problems["agent-typo"]!)
        assert(describedMissing.summary == "This file is missing a required theme setting." && describedMissing.detail == "appearance: missing",
               "plain sentence before exact field: \(describedMissing)")

        // Fix A5: dropped web links and non-.json files are refused with plain sentences before reaching the loader.
        let webLink = URL(string: "https://example.com/theme")!
        let notJSON = elsewhere.appending(path: "photo.png")
        var dropped: [ThemeImportItem] = []
        settle(brokenStore, brokenStore.importDropped([webLink, notJSON]) { dropped = $0 })
        assert(dropped.count == 2, "both bad drops reported: \(dropped)")
        assert(dropped[0].outcome == .failed(reason: "Drop a theme .json file from your Mac — web links can't be imported."), "\(dropped[0])")
        assert(dropped[1].outcome == .failed(reason: "Pulse themes must be .json files."), "\(dropped[1])")

        // Fix B: importing a light-only theme while in Dark keeps a marked row under Imported across clicks,
        // explains before and after Use, and Use writes only the Light slot without changing Mode.
        let lightOnlyURL = elsewhere.appending(path: "only-light.json")
        var lightOnlyFile = PulseThemeFile.grooveWhite
        lightOnlyFile.name = "Only Light"
        try! ThemeStore.file(lightOnlyFile).write(to: lightOnlyURL)
        let lightImport = take([lightOnlyURL])
        let lightBatch = ThemeImportBatch(items: lightImport)
        assert(lightBatch.preferredThemeID(for: .dark) == "only-light", "other-look import is selected: \(lightBatch)")
        let visibleInDark = ThemeBrowser.visibleImported(from: store.themes, slot: .dark, sessionOtherLookIDs: ["only-light"])
        assert(visibleInDark.contains { $0.id == "only-light" }, "other-look theme has a row under Imported while list is open")
        let lightTheme = visibleInDark.first { $0.id == "only-light" }!
        let otherAX = ThemeBrowser.rowAccessibilityLabel(for: lightTheme, in: visibleInDark, current: "", slot: .dark)
        assert(otherAX == "Only Light, imported, for Light look", "other-look row marked in AX: \(otherAX)")
        // Clicking away to Gloss and back still finds Only Light in the Imported group.
        let visibleAfterClickAway = ThemeBrowser.visibleImported(from: store.themes, slot: .dark, sessionOtherLookIDs: ["only-light"])
        assert(visibleAfterClickAway.contains { $0.id == "only-light" }, "other-look row stays in Imported after clicking another row")
        let beforeUseText = ThemeBrowser.otherLookExplanation(theme: lightTheme, mode: .dark, isSaved: false)
        assert(beforeUseText == "Only Light is for Light look only. Click Use for Light Look to save it for when you switch Mode to Light or Auto (your Mode won't change).", beforeUseText)
        var darkModeChoice = ThemeChoice(mode: .dark, light: "groove-white", dark: "classic-solid", classic: "classic-solid")
        ThemeBrowser.applyTheme(lightTheme, to: .light, in: &darkModeChoice)
        assert(darkModeChoice.light == "only-light" && darkModeChoice.dark == "classic-solid" && darkModeChoice.mode == .dark,
               "Use writes only the Light slot and never changes Mode: \(darkModeChoice)")
        let afterUseText = ThemeBrowser.otherLookExplanation(theme: lightTheme, mode: .dark, isSaved: true)
        assert(afterUseText == "Saved for Light look. It will show when you switch Mode to Light or Auto.", afterUseText)

        // Fix C1/C2/C3: rendered ThemeBrowser checks at 651x376 (min), 651x600 (default), and 1710x1041 (large).
        func hostBrowser(_ view: ThemeBrowser, height: CGFloat) -> (host: NSHostingView<ThemeBrowser>, window: NSWindow) {
            let host = NSHostingView(rootView: view)
            host.frame = NSRect(x: 0, y: 0, width: 618, height: height)
            let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            win.isReleasedWhenClosed = false
            win.contentView = host
            for _ in 0 ..< 10 {
                RunLoop.main.run(until: Date().addingTimeInterval(0.02))
                host.layoutSubtreeIfNeeded()
            }
            return (host, win)
        }
        // C1 (updated with Fix H): at 651x376 and 651x600 with a long-name mixed batch, every button including Choose Another… is whole inside bounds and sits outside/above the feedback area.
        let longBatch = ThemeImportBatch(items: [
            ThemeImportItem(fileName: "very-long-broken-theme-filename-that-fails-validation-check.json",
                            outcome: .failed(reason: "- appearance: missing")),
            ThemeImportItem(fileName: "dim.json", outcome: .existing(id: "dim", name: "Groove", appearance: .dark)),
        ])
        for avail in [CGFloat(376), CGFloat(600)] {
            var metrics = ThemeListLayoutMetrics()
            let h = ThemeBrowser.sheetHeight(for: avail)
            assert(h <= avail, "sheetHeight(\(avail)) must fit window: \(h)")
            let (_, win) = hostBrowser(
                ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store,
                             initialImport: longBatch, initialSelection: "dim",
                             availableHeight: avail, onListMeasure: { metrics = $0 }),
                height: h)
            defer { win.close() }
            for needed in ["btn-import", "btn-more", "btn-choose-another", "btn-done", "btn-use"] {
                assert(metrics.buttonInsideBrowser(needed),
                       "button '\(needed)' must be whole inside browser at \(avail): frame=\(String(describing: metrics.buttonFrames[needed])) browser=\(metrics.browserSize)")
            }
            if let chooseFrame = metrics.buttonFrames["btn-choose-another"], let feedbackRect = metrics.feedbackScrollFrame {
                assert(chooseFrame.maxY <= feedbackRect.minY + 1,
                       "Choose Another… must sit above the scrollable feedback area: choose=\(chooseFrame) feedback=\(feedbackRect)")
            }
        }
        // Fix H: a theme flagged by contrast measuring ("dim") shows NO warning mark and NO warning text in Settings
        // (checked on the rendered ThemeBrowser: row pixels on plain dark background, natural height, and AX label).
        let dimTheme = store.themes.first { $0.id == "dim" }!
        assert(!dimTheme.file.warnings().isEmpty && store.problems["dim"] == nil, "dim fixture is flagged by measuring alone")
        let dimAX = ThemeBrowser.rowAccessibilityLabel(for: dimTheme, in: store.choices(for: .dark), current: "classic-solid")
        assert(!dimAX.lowercased().contains("warning") && !dimAX.lowercased().contains("contrast") && !dimAX.contains("⚠"),
               "flagged theme AX label carries no legibility warning: \(dimAX)")
        let dimBrowserSize = NSHostingController(rootView: ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store, initialSelection: "dim"))
            .sizeThatFits(in: CGSize(width: 618, height: 0))
        assert(abs(dimBrowserSize.height - normalSize.height) < 1,
               "flagged theme adds no warning sentence/disclosure below preview: dim=\(dimBrowserSize) normal=\(normalSize)")
        // Select "my-ember" (neighbor of "dim" under Imported) so "dim" renders unselected on plain dark background.
        let (dimHost, dimWin) = hostBrowser(
            ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store,
                         initialSelection: "my-ember", availableHeight: 376),
            height: ThemeBrowser.sheetHeight(for: 376))
        dimWin.appearance = NSAppearance(named: .darkAqua)
        for _ in 0 ..< 6 { RunLoop.main.run(until: Date().addingTimeInterval(0.02)); dimHost.layoutSubtreeIfNeeded() }
        defer { dimWin.close() }
        let dimRep = dimHost.bitmapImageRepForCachingDisplay(in: dimHost.bounds)!
        dimHost.cacheDisplay(in: dimHost.bounds, to: dimRep)
        let dimScale = CGFloat(dimRep.pixelsHigh) / dimHost.bounds.height
        var warmAmberPixels = 0
        for y in Int(45 * dimScale) ..< Int(270 * dimScale) {
            for x in Int(140 * dimScale) ..< Int(190 * dimScale) {
                guard let c = dimRep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                if c.redComponent > 0.45, c.greenComponent > 0.25, c.redComponent - c.blueComponent > 0.25 {
                    warmAmberPixels += 1
                }
            }
        }
        assert(warmAmberPixels == 0, "rendered list for flagged theme must draw no amber warning mark: \(warmAmberPixels) pixels")
        // C2 & C3: list grows with window height; opening on in-use Gloss or on a new import keeps row + group heading in view.
        var listHeights: [CGFloat: CGFloat] = [:]
        for avail in [CGFloat(376), CGFloat(600), CGFloat(1041)] {
            var metrics = ThemeListLayoutMetrics()
            let h = ThemeBrowser.sheetHeight(for: avail)
            let (_, win) = hostBrowser(
                ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store,
                             availableHeight: avail, onListMeasure: { metrics = $0 }),
                height: h)
            defer { win.close() }
            listHeights[avail] = metrics.viewport.height
            if avail == 376 || avail == 600 {
                assert(metrics.isVisible("classic-solid"),
                       "in-use Gloss row must be inside visible list at \(avail): viewport=\(metrics.viewport) frame=\(String(describing: metrics.frames["classic-solid"]))")
                assert(metrics.isVisible("group-builtin"),
                       "Built-in heading must be inside visible list at \(avail): viewport=\(metrics.viewport) frame=\(String(describing: metrics.frames["group-builtin"]))")
            }
        }
        assert(listHeights[600]! > listHeights[376]! + 80, "list must grow at default 600 pt height: \(listHeights)")
        assert(listHeights[1041]! > listHeights[600]! + 60, "list must grow at large 1041 pt height: \(listHeights)")
        // Opening after an import keeps the imported row and Imported heading in view at 651x376 and 651x600.
        for avail in [CGFloat(376), CGFloat(600)] {
            var metrics = ThemeListLayoutMetrics()
            let h = ThemeBrowser.sheetHeight(for: avail)
            let (_, win) = hostBrowser(
                ThemeBrowser(slot: .dark, saved: .constant(browserState), themes: store,
                             initialSelection: "batch-one", availableHeight: avail,
                             onListMeasure: { metrics = $0 }),
                height: h)
            defer { win.close() }
            assert(metrics.isVisible("batch-one"),
                   "imported row must be inside visible list at \(avail): viewport=\(metrics.viewport) frame=\(String(describing: metrics.frames["batch-one"]))")
            assert(metrics.isVisible("group-imported"),
                   "Imported heading must be inside visible list at \(avail): viewport=\(metrics.viewport) frame=\(String(describing: metrics.frames["group-imported"]))")
        }
        // Fix I2: itemLine never repeats a file name when fileName == "<id>.json", and still names both when renamed.
        let sameExisting = ThemeImportItem(fileName: "dim-slate.json",
                                           outcome: .existing(id: "dim-slate", name: "Dim Slate", appearance: .dark))
        assert(ThemeBrowser.itemLine(sameExisting) == "dim-slate.json: already imported (Dim Slate)",
               "same filename said once: \(ThemeBrowser.itemLine(sameExisting))")
        let renamedExisting = ThemeImportItem(fileName: "copy.json",
                                              outcome: .existing(id: "dim-slate", name: "Dim Slate", appearance: .dark))
        assert(ThemeBrowser.itemLine(renamedExisting) == "copy.json: already imported as Dim Slate (dim-slate.json)",
               "distinct filenames both shown: \(ThemeBrowser.itemLine(renamedExisting))")
        let sameAdded = ThemeImportItem(fileName: "ember.json",
                                        outcome: .added(id: "ember", name: "Ember", appearance: .dark))
        assert(ThemeBrowser.itemLine(sameAdded) == "ember.json: added (Ember)",
               "added same filename said once: \(ThemeBrowser.itemLine(sameAdded))")

        // Fix I3: "Use for Dark/Light Look" is disabled when the selected theme is already in use for that look,
        // enabled for any other theme, and goes disabled right after Use on an opposite-look import.
        let glossTheme = store.themes.first { $0.id == "classic-solid" }!
        let flatTheme = store.themes.first { $0.id == "flat" }!
        var useChoice = ThemeChoice(mode: .dark, light: "groove-white", dark: "classic-solid", classic: "classic-solid")
        assert(!ThemeBrowser.canUse(candidate: glossTheme, targetSlot: .dark, in: store, choice: useChoice),
               "Use must be disabled when Gloss is already in use for Dark")
        assert(ThemeBrowser.canUse(candidate: flatTheme, targetSlot: .dark, in: store, choice: useChoice),
               "Use must be enabled when Flat is not in use for Dark")
        assert(ThemeBrowser.canUse(candidate: lightTheme, targetSlot: .light, in: store, choice: useChoice),
               "Use for Light Look must be enabled before saving opposite-look import")
        ThemeBrowser.applyTheme(lightTheme, to: .light, in: &useChoice)
        assert(!ThemeBrowser.canUse(candidate: lightTheme, targetSlot: .light, in: store, choice: useChoice),
               "Use for Light Look must go disabled after saving opposite-look import")
        // Rendered check: on a hosted dark ThemeBrowser, the disabled Use button for in-use Gloss dims its label
        // clearly below the enabled Use button for Flat.
        func useButtonPeakBrightness(selection: String) -> CGFloat {
            var metrics = ThemeListLayoutMetrics()
            var p = AppState.Persisted()
            p.themeChoice = ThemeChoice(mode: .dark, light: "groove-white", dark: "classic-solid", classic: "classic-solid")
            let h = ThemeBrowser.sheetHeight(for: 376)
            let view = ThemeBrowser(slot: .dark, saved: .constant(p), themes: store,
                                    initialSelection: selection, availableHeight: 376,
                                    onListMeasure: { metrics = $0 })
                .environment(\.colorScheme, .dark)
                .background(Color.black)
            let host = NSHostingView(rootView: view)
            host.frame = NSRect(x: 0, y: 0, width: 618, height: h)
            let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            win.isReleasedWhenClosed = false
            win.appearance = NSAppearance(named: .darkAqua)
            win.contentView = host
            for _ in 0 ..< 10 { RunLoop.main.run(until: Date().addingTimeInterval(0.02)); host.layoutSubtreeIfNeeded() }
            defer { win.close() }
            guard let rect = metrics.buttonFrames["btn-use"] else { fatalError("btn-use frame missing") }
            let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
            host.cacheDisplay(in: host.bounds, to: rep)
            let s = CGFloat(rep.pixelsHigh) / host.bounds.height
            let x0 = max(0, Int((rect.minX + 6) * s)), x1 = min(rep.pixelsWide, Int((rect.maxX - 6) * s))
            let y0 = max(0, Int((rect.minY + 4) * s)), y1 = min(rep.pixelsHigh, Int((rect.maxY - 4) * s))
            var peak: CGFloat = 0
            for y in y0 ..< y1 {
                for x in x0 ..< x1 {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    peak = max(peak, max(c.redComponent, max(c.greenComponent, c.blueComponent)))
                }
            }
            return peak
        }
        let disabledPeak = useButtonPeakBrightness(selection: "classic-solid")
        let enabledPeak = useButtonPeakBrightness(selection: "flat")
        assert(disabledPeak < 0.65 && enabledPeak > 0.85,
               "Use button must render visibly dimmed when in use and full strength otherwise: disabled=\(disabledPeak) enabled=\(enabledPeak)")
    }

    /// A theme's appearance changed while it's in use: the drawn theme comes from the new list each time, and the
    /// application's own appearance stays dark throughout (Sol's review of 4f91bdb: the sink read the list from before
    /// the reload, and cleared `NSApp.appearance` for every window).
    @MainActor static func checkSlotLive() {
        _ = NSApplication.shared
        NSApp.appearance = NSAppearance(named: .darkAqua)   // as PulseApp sets it at launch
        let fm = FileManager.default
        let folder = folder("live")
        defer { try? fm.removeItem(at: folder) }
        let store = ThemeStore(folder: folder), file = folder.appending(path: "selected.json")
        store.setSystem(.light)
        store.follow(Just(both("selected")))
        var steps: [(light: Bool, drawn: String, scheme: ColorScheme, app: NSAppearance.Name?)] = []
        for theme in [PulseThemeFile.groove, .grooveWhite, .groove] {
            try! ThemeStore.file(theme).write(to: file)
            settle(store, store.reload())
            assert(waitUntil { store.themes.first { $0.id == "selected" }?.file.appearance == theme.appearance }, "the reload is published")
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            steps.append((theme.appearance == .light, store.current(store.choice).id, store.scheme(store.choice), NSApp.appearance?.name))
        }
        for step in steps {
            // light mode: the file draws while it's a light theme; while it's dark, the light slot falls back to Gloss
            assert(step.drawn == (step.light ? "selected" : "classic-solid") && step.scheme == (step.light ? .light : .dark),
                   "the slot is resolved from the new list: \(steps)")
            assert(step.app == .darkAqua, "the application stays dark; only Pulse's themed windows follow the theme: \(steps)")
        }
    }

    /// A good theme pushed past the cap draws Glass or Gloss and the notice says so, with no `.error` of its own; the cache
    /// holds only files read in the pass. The watch starts, stops, and outlives its store without reaching it.
    @MainActor static func checkCapAndWatch() {
        let fm = FileManager.default
        let folder = folder("cap")
        defer { try? fm.removeItem(at: folder) }
        let cache = ThemeFolder.Cache()
        try! ThemeStore.file(.groove).write(to: folder.appending(path: "zzz.json"))
        assert(ThemeFolder.scan(folder, cache: cache).found.map(\.id) == ["zzz"])
        for i in 0 ..< ThemeStore.maxThemes { try! ThemeStore.file(.classicSolid).write(to: folder.appending(path: String(format: "a-%03d.json", i))) }
        let scan = ThemeFolder.scan(folder, cache: cache)
        assert(!scan.found.contains { $0.id == "zzz" } && scan.issues["zzz"] == nil, "a file past the cap isn't drawn from the cache")
        assert(scan.notice?.contains("zzz.json") == true && scan.notice?.contains("draws Glass or Gloss") == true, String(describing: scan.notice))
        assert(cache.lastGood.count == ThemeStore.maxThemes && cache.lastGood["zzz"] == nil, "the cache holds what was read: \(cache.lastGood.count)")
        assert(!fm.fileExists(atPath: folder.appending(path: "zzz.error").path))

        // the watch: started, then stopped; and a watched store let go of while the folder keeps changing
        let store = ThemeStore(folder: folder)
        assert(store.watch(), "the FSEvents stream starts")
        store.stopWatching()
        do {
            let gone = ThemeStore(folder: folder)
            assert(gone.watch())
        }
        for i in 0 ..< 5 { try! ThemeStore.file(.classicSolid).write(to: folder.appending(path: "late-\(i).json")) }
        RunLoop.main.run(until: Date().addingTimeInterval(1.5))   // events for a released store: nothing to call, no crash
    }

    // MARK: Settings › Appearance

    /// The two menus, the three modes, a mismatched slot, and Increase Contrast.
    @MainActor static func checkModesAndSlots() {
        let folder = folder("modes")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = ThemeStore(folder: folder)
        // a light theme and a dark one of the person's own, beside the built-ins
        try! ThemeStore.file(ThemeGuide.paper).write(to: folder.appending(path: "paper.json"))
        try! guideExamples[1].write(to: folder.appending(path: "ember-glass.json"))
        settle(store, store.reload())
        assert(store.choices(for: .light).map(\.id) == ["classic-glass", "classic-solid", "flat", "groove-white", "groove-black",
                                                          "glacier", "orchard", "matcha-washi", "linen", "ember-glass", "paper"],
               "the light menu: \(store.choices(for: .light).map(\.id))")
        assert(store.choices(for: .dark).map(\.id) == ["classic-glass", "classic-solid", "flat", "groove", "abyss", "forest-canopy", "velvet",
                                                         "synthwave-chrome", "espresso-brass", "newsprint", "ember-glass"],
               "the dark menu: \(store.choices(for: .dark).map(\.id))")

        // Auto follows the system, live; Light and Dark keep to theirs
        var choice = ThemeChoice(mode: .auto, light: "groove-white", dark: "groove", classic: "classic-glass")
        store.setSystem(.light)
        assert(store.current(choice).id == "groove-white" && store.scheme(choice) == .light && store.skin(choice) == .grooveWhite)
        store.setSystem(.dark)
        assert(store.current(choice).id == "groove" && store.scheme(choice) == .dark && store.skin(choice) == .groove, "Auto follows a live change")
        choice.mode = .light
        assert(store.current(choice).id == "groove-white", "Light is pinned while the system is dark")
        store.setSystem(.light)
        choice.mode = .dark
        assert(store.current(choice).id == "groove" && store.scheme(choice) == .dark, "Dark is pinned while the system is light")
        // "any" draws the same in both; Gloss stays dark in Light
        let gloss = ThemeChoice(mode: .light, light: "classic-solid", dark: "classic-solid", classic: "classic-solid")
        assert(store.scheme(gloss) == .dark && store.skin(gloss) == .classic, "Gloss in Light mode draws dark, as always")
        assert(store.skin(both("ember-glass")).glass == true && store.scheme(both("ember-glass")) == .dark)

        // a mismatched or unknown slot: the person's fallback (Glass or Gloss) draws there, and the menu shows it
        let mismatched = ThemeChoice(mode: .dark, light: "groove", dark: "groove-white", classic: "classic-glass")
        assert(store.theme(for: .dark, in: mismatched).id == "classic-glass" && store.theme(for: .light, in: mismatched).id == "classic-glass",
               "a light theme in the dark slot, and a dark one in the light slot, fall back to Glass or Gloss")
        assert(store.theme(for: .light, in: ThemeChoice(mode: .light, light: "gone", dark: "groove", classic: "classic-solid")).id == "classic-solid")

        // Increase Contrast
        let white = store.skin(ThemeChoice(mode: .light, light: "groove-white", dark: "groove"), contrast: .increased)
        assert(white.ink.primary == "#000000" && white.groove?.onFace == "#000000" && white.accents == PulseSkin.grooveWhite.accents,
               "Increase Contrast on White: black ink, the deepened colours kept")
        let black = store.skin(ThemeChoice(mode: .light, light: "groove-black", dark: "groove"), contrast: .increased)
        assert(black.ink.primary == "#000000" && black.groove?.onFace == "#FFFFFF" && black.accents == PulseSkin.classic.accents,
               "Increase Contrast on Black: black ink on the slab, white marks on the dark hub, full colours on the black floor")
    }

    /// state.json from before Settings › Appearance, and after.
    @MainActor static func checkMigration() {
        func persisted(_ json: String) -> AppState.Persisted { try! JSONDecoder().decode(AppState.Persisted.self, from: Data(json.utf8)) }
        let base = #""enabled":[],"order":[],"alwaysOnTop":true,"showOverlay":true"#
        // Glass and Gloss: that theme in both slots, Auto; nothing visibly changes
        assert(persisted("{\(base),\"appearance\":\"glass\"}").themeChoice == ThemeChoice(mode: .auto, light: "classic-glass", dark: "classic-glass", classic: "classic-glass"))
        assert(persisted("{\(base),\"appearance\":\"solid\"}").themeChoice == ThemeChoice(mode: .auto, light: "classic-solid", dark: "classic-solid", classic: "classic-solid"))
        assert(persisted("{\(base),\"glassTint\":false}").themeChoice.light == "classic-glass", "the older Tint setting still picks Glass")
        // Groove (the owner's Air): Auto, Groove White in light, Groove in dark
        assert(persisted("{\(base),\"appearance\":\"solid\",\"skin\":\"groove\"}").themeChoice == ThemeChoice(mode: .auto, light: "groove-white", dark: "groove", classic: "classic-solid"))
        assert(persisted("{\(base),\"skin\":\"groove-black\"}").themeChoice.light == "groove-black")
        // an unknown skin: that install's fallback (Glass or Gloss)
        assert(persisted("{\(base),\"appearance\":\"glass\",\"skin\":\"sunset\"}").themeChoice == ThemeChoice(mode: .auto, light: "classic-glass", dark: "classic-glass", classic: "classic-glass"))
        // a choice survives a save and a load; choosing writes all three and the fallback
        var p = persisted("{\(base),\"skin\":\"groove\"}")
        p.themeChoice = ThemeChoice(mode: .dark, light: "paper", dark: "classic-glass", classic: "classic-glass")
        let again = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(p))
        assert(again.mode == .dark && again.lightTheme == "paper" && again.darkTheme == "classic-glass" && again.appearance == .glass)
        assert(again.themeChoice == p.themeChoice)
        // a mode this version doesn't know costs only the mode
        assert(persisted("{\(base),\"mode\":\"dusk\",\"lightTheme\":\"paper\"}").themeChoice.mode == .auto)
        // saved state files carrying the stable ids classic-solid / classic-glass still resolve to Gloss / Glass
        let savedIDs = persisted("{\(base),\"lightTheme\":\"classic-glass\",\"darkTheme\":\"classic-solid\"}")
        let resolvedLight = ThemeStore.shared.theme(for: .light, in: savedIDs.themeChoice)
        let resolvedDark = ThemeStore.shared.theme(for: .dark, in: savedIDs.themeChoice)
        assert(resolvedLight.id == "classic-glass" && resolvedLight.file.name == "Glass",
               "classic-glass resolves to Glass: \(resolvedLight.id) / \(resolvedLight.file.name)")
        assert(resolvedDark.id == "classic-solid" && resolvedDark.file.name == "Gloss",
               "classic-solid resolves to Gloss: \(resolvedDark.id) / \(resolvedDark.file.name)")
    }

    /// Glass and Gloss draw byte for byte the same through Settings › Appearance in either mode, as with the
    /// values they always had (ClassicRenderChecks.sh compares those with f7e5f5c).
    @MainActor static func checkClassicInBothModes() {
        let store = ThemeStore(folder: folder("classic"))
        func render(_ scheme: ColorScheme, _ skin: PulseSkin, _ material: PulseAppearance) -> Data {
            let view = VStack(spacing: 12) {
                RingView(account: .claude, percent: 81, secondary: 40, size: 52)
                RingView(account: .codex, percent: 0, size: 52)
                BatteryRing(reading: BatteryReading(percent: 60, onAC: false, minutesLeft: nil), level: .ok, size: 52)
            }
            .padding(16).pulseSurface(in: Capsule()).padding(8).background(Color.white)
            .environment(\.colorScheme, scheme).environment(\.pulseSkin, skin).environment(\.pulseAppearance, material)
            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            let image = renderer.cgImage!
            // raw RGBA in sRGB, as ClassicRender writes it
            let flags = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: flags)!
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            return Data(bytes: ctx.data!, count: image.width * image.height * 4)
        }
        // Gloss: the pixels. Glass: Liquid Glass doesn't draw the same twice under ImageRenderer (measured: two renders of
        // one view differ), so its inputs: dark, Glass, and Gloss's look (the flag aside, which no view reads).
        // The first two renders in a process differ from every later one (measured: a cache warming); after those, a
        // render repeats byte for byte, so the comparison starts there.
        for _ in 0 ..< 3 { _ = render(.dark, .classic, .solid) }
        let before = render(.dark, .classic, .solid)
        for mode in AppearanceMode.allCases {
            for system in [ColorScheme.light, .dark] {
                store.setSystem(system)
                for id in ThemeStore.classicIDs {
                    let choice = ThemeChoice(mode: mode, light: id, dark: id, classic: id)
                    var look = store.skin(choice)
                    let material = look.material
                    look.glass = nil
                    assert(store.scheme(choice) == .dark && look == .classic && material == (id == "classic-glass" ? .glass : .solid),
                           "\(id) in \(mode) with the system \(system) gets Glass/Gloss inputs")
                    if id == "classic-solid" {
                        assert(render(store.scheme(choice), store.skin(choice), material) == before, "\(id) in \(mode) with the system \(system) draws as Gloss always did")
                    }
                }
            }
        }
    }
}

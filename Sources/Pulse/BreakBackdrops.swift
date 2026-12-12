import AppKit
import SwiftUI

struct BreakBackdropView: View {
    let backdrop: BreakBackdrop
    let colors: (glow: UInt32, bar: UInt32)
    let scale: CGFloat
    let glass: Bool
    let paused: Bool
    let remaining: (Date) -> (left: TimeInterval, total: TimeInterval)
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let ink = BreakBackdropInk(glow: colors.glow, bar: colors.bar)
        ZStack {
            BreakBackdropPlate(backdrop: backdrop, ink: ink, glass: glass).equatable()
            switch backdrop {
            case .dusk:
                if reduceMotion { dusk(progress: 0.75, elapsed: 0, total: 1, ink: ink) }
                else { timed(1) { dusk(progress: $0, elapsed: $1, total: $2, ink: ink) } }
            case .eclipse:
                timed(reduceMotion ? 1 : 0.5) { progress, elapsed, _ in
                    eclipse(progress: progress, elapsed: reduceMotion ? 4 : elapsed, ink: ink)
                }
            case .afterTheFerry:
                GeometryReader { screen in
                    let size = screen.size
                    Group {
                        if reduceMotion { reflection(elapsed: 0, ink: ink) }
                        else { timed(0.5) { _, elapsed, _ in reflection(elapsed: elapsed, ink: ink) } }
                    }
                    .frame(width: size.width * 0.22, height: size.height * 0.25)
                    .position(x: size.width * (1157.0 / 1440), y: size.height * (545.0 / 900 + 0.125))
                }
            default:
                EmptyView()
            }
        }
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    @ViewBuilder private func timed<Content: View>(_ interval: TimeInterval,
                                                  @ViewBuilder draw: @escaping (Double, Double, Double) -> Content) -> some View {
        if paused {
            let r = remaining(.now)
            draw(r.left / r.total, max(0, r.total - r.left), r.total)
        } else {
            TimelineView(.periodic(from: .now, by: interval)) { tick in
                let r = remaining(tick.date)
                draw(r.left / r.total, max(0, r.total - r.left), r.total)
            }
        }
    }

    private func dusk(progress: Double, elapsed: Double, total: Double, ink: BreakBackdropInk) -> some View {
        Canvas { context, size in
            var g = context
            g.scaleBy(x: size.width / 1440, y: size.height / 900)
            let horizon: CGFloat = 828
            let warm = ink.shifted(hue: 35, lift: 0.14, cap: 0.66)
            let glow = ink.shifted(hue: 0, lift: 0, cap: 0.54)
            let drift = 26 * sin(2 * .pi * elapsed / total)
            let light = 0.3 + 0.7 * progress
            g.halo(at: CGPoint(x: 720, y: horizon), x: 1050, y: 120 + 330 * progress,
                   colors: [glow.opacity(0.78 * light), glow.opacity(0.34 * light), .clear])
            g.halo(at: CGPoint(x: 720, y: horizon), x: 560, y: 60 + 150 * progress,
                   colors: [warm.opacity(0.92 * light), warm.opacity(0.68 * light), .clear])
            g.halo(at: CGPoint(x: 432 + drift, y: horizon - 46), x: 700, y: 26,
                   colors: [warm.opacity(0.19), .clear])
            g.halo(at: CGPoint(x: 1008 - 0.7 * drift, y: horizon - 112), x: 820, y: 34,
                   colors: [glow.opacity(0.18), .clear])
            let floor = CGRect(x: 0, y: horizon, width: 1440, height: 72)
            g.fill(Path(floor), with: .linearGradient(Gradient(colors: [ink.shade(0.24), Color(rgb: 0x040405)]),
                                                      startPoint: CGPoint(x: 0, y: horizon), endPoint: CGPoint(x: 0, y: 891)))
            g.halo(at: CGPoint(x: 720, y: horizon), x: 760, y: 54,
                   colors: [warm.opacity(0.12 + 0.50 * progress), .clear], clip: floor)
            let line = Path(CGRect(x: 0, y: horizon, width: 1440, height: 1.4))
            g.fill(line, with: .linearGradient(Gradient(colors: [.clear, ink.light.opacity(0.35 + 0.65 * progress), .clear]),
                                               startPoint: CGPoint(x: 25, y: horizon), endPoint: CGPoint(x: 1415, y: horizon)))
        }
    }

    private func eclipse(progress: Double, elapsed: Double, ink: BreakBackdropInk) -> some View {
        Canvas { g, size in
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let radius = 405 * scale
            let disc = Path(ellipseIn: CGRect(x: center.x - radius, y: center.y - radius, width: 2 * radius, height: 2 * radius))
            let tick = elapsed.truncatingRemainder(dividingBy: 10)
            let rise = tick < 4 ? tick / 4 : (10 - tick) / 6
            let breath = rise * rise * (3 - 2 * rise)
            let angle = min(1, max(0, progress)) * 2 * Double.pi
            let arc = Path { $0.addArc(center: center, radius: radius, startAngle: .degrees(-90),
                                      endAngle: .radians(angle - .pi / 2), clockwise: false) }
            if angle > 0 {
                let corona = Path { path in
                    path.move(to: center)
                    let steps = max(2, Int(ceil(angle * 20)))
                    for index in 0...steps {
                        let a = angle * Double(index) / Double(steps)
                        let stream = 1 + 0.34 * sin(3 * a + 1.2) + 0.24 * sin(7 * a + 4.1) + 0.15 * sin(13 * a + 0.7)
                        let extensionAtAngle = (120 + 36 * breath) * stream * scale
                        path.addLine(to: polar(a, radius + extensionAtAngle, center))
                    }
                    path.closeSubpath()
                }
                var halo = g
                halo.addFilter(.blur(radius: 17 * scale))
                halo.fill(corona, with: .radialGradient(Gradient(colors: [ink.glow.opacity(0.85), ink.glow.opacity(0.47), .clear]),
                                                       center: center, startRadius: radius, endRadius: radius + 172 * scale))
                var rim = g
                rim.addFilter(.blur(radius: 9 * scale))
                rim.stroke(arc, with: .color(ink.light), style: StrokeStyle(lineWidth: 17 * scale, lineCap: .round))
            }
            g.fill(disc, with: .radialGradient(Gradient(colors: [Color(rgb: 0x030304), ink.shade(0.08, on: 0x030304)]),
                                              center: center, startRadius: radius - 38 * scale, endRadius: radius))
            g.stroke(disc, with: .color(ink.light.opacity(0.24)), lineWidth: 1.5 * scale)
            if angle > 0 {
                g.stroke(arc, with: .color(ink.light), style: StrokeStyle(lineWidth: 2.5 * scale, lineCap: .round))
                let end = polar(angle, radius, center), dot = 4 * scale
                g.fill(Path(ellipseIn: CGRect(x: end.x - dot, y: end.y - dot, width: 2 * dot, height: 2 * dot)), with: .color(.white))
            }
        }
    }

    private func reflection(elapsed: Double, ink: BreakBackdropInk) -> some View {
        Canvas { g, size in
            let z = size.width / 317, phase = (elapsed / 16) * 2 * Double.pi
            for fleck in Self.reflectionFlecks {
                let wave = sin(phase + fleck.phase)
                let y = fleck.depth, x = (0.5 + fleck.x * (0.10 + 0.30 * y)) * size.width
                let mark = CGRect(x: x + wave * (1 + y * 2) * z, y: (0.01 + y * 0.96) * size.height,
                                  width: fleck.width * (0.78 + 0.22 * wave) * z, height: (0.9 + 0.8 * y) * z)
                g.fill(Path(mark), with: .color(ink.light.opacity((1 - y * 0.78) * (0.16 + 0.21 * (1 + wave)))))
            }
        }
    }

    private static let reflectionFlecks = {
        var seed = BackdropRandom(seed: 497)
        return (0..<200).map { _ in
            let depth = seed.unit()
            return (depth: depth, x: seed.unit() + seed.unit() + seed.unit() - 1.5,
                    width: 1 + seed.unit() * (3 + 10 * depth), phase: seed.unit() * 2 * .pi + depth * 6)
        }
    }()
}

/// All of the stationery, shoreline and sky can stay on their own layer while the clock redraws.
private struct BreakBackdropPlate: View, Equatable {
    let backdrop: BreakBackdrop
    let ink: BreakBackdropInk
    let glass: Bool

    var body: some View {
        Canvas { context, size in
            var g = context
            let sx = size.width / 1440, sy = size.height / 900
            guard sx > 0, sy > 0 else { return }
            // Let landscapes fill the screen, but keep individual objects in proportion.
            let fit = CGSize(width: min(1, sy / sx), height: min(1, sx / sy))
            g.scaleBy(x: sx, y: sy)
            let screen = Path(CGRect(x: 0, y: 0, width: 1440, height: 900))
            g.fill(screen, with: .linearGradient(base, startPoint: .zero,
                                                 endPoint: CGPoint(x: backdrop == .dusk || backdrop == .afterTheFerry ? 0 : 1440, y: 900)))
            switch backdrop {
            case .afterTheFerry:
                ferry(g)
                let radius = 45 * min(sx, sy)
                let moon = CGRect(x: 1157 * sx - radius, y: 408 * sy - radius, width: 2 * radius, height: 2 * radius)
                context.fill(Path(ellipseIn: moon), with: .color(ink.shade(0.44, on: 0xE8DCD3)))
            case .ribbonCable: ribbon(g)
            case .listeningRoom: weave(g)
            case .threeFolds, .nightHerbarium:
                var corner = context
                let scale = min(size.width / 1440, size.height / 900)
                corner.scaleBy(x: scale, y: scale)
                if backdrop == .threeFolds { folds(corner, width: size.width / scale, height: size.height / scale) }
                else { herbarium(corner, width: size.width / scale, height: size.height / scale) }
            case .aurora: aurora(g)
            case .tidalPools: tidalPools(g, fit: fit)
            case .paperPeaks: paperPeaks(g, fit: fit)
            case .planetarium: planetarium(g, fit: fit)
            case .lanterns: lanterns(g, fit: fit)
            case .kelpForest: kelpForest(g, fit: fit)
            case .stainedGlass: stainedGlass(g, fit: fit)
            case .dusk, .eclipse: break
            }
        }
        .overlay {
            if backdrop != .eclipse {
                Rectangle().fill(ImagePaint(image: Grain.image, scale: 0.5))
                    .opacity(backdrop == .threeFolds || backdrop == .nightHerbarium ? 0.08 : 0.05)
            }
        }
    }

    private var base: Gradient {
        let stops: [(Double, Color)] = switch backdrop {
        case .dusk: [(0, Color(rgb: 0x040406)), (0.46, ink.shifted(hue: -30, lift: 0, cap: 0.46).opacity(0.13)),
                     (0.92, ink.shade(0.23, on: 0x08070C))]
        case .eclipse: [(0, ink.shade(0.07)), (1, ink.shade(0.12))]
        case .ribbonCable: [(0, ink.shade(0.12)), (0.48, Color(rgb: 0x101016)), (1, ink.shade(0.09))]
        case .afterTheFerry: [(0, ink.shade(0.10)), (0.32, ink.shade(0.21)), (0.60, ink.shade(0.46)), (1, ink.shade(0.22))]
        case .threeFolds: [(0, ink.shade(0.13, on: 0x19171C)), (0.60, Color(rgb: 0x1B191E)), (1, ink.shade(0.09, on: 0x161517))]
        case .listeningRoom: [(0, Color(rgb: 0x17171C)), (1, Color(rgb: 0x17171C))]
        case .nightHerbarium: [(0, ink.shade(0.25, on: 0x0E1014)), (0.38, ink.shade(0.14)),
                               (0.72, ink.shade(0.13)), (1, ink.shade(0.26))]
        case .aurora: [(0, ink.shade(0.21, on: 0x09152C)), (0.5, Color(rgb: 0x060F23)), (1, Color(rgb: 0x10344A))]
        case .tidalPools: [(0, Color(rgb: 0x144B55)), (0.5, ink.shade(0.08, on: 0x041722)), (1, Color(rgb: 0x095059))]
        case .paperPeaks: [(0, Color(rgb: 0x693F51)), (0.48, ink.shade(0.12, on: 0x24192B)), (1, Color(rgb: 0x432A41))]
        case .planetarium: [(0, ink.shade(0.23, on: 0x0A1033)), (0.46, Color(rgb: 0x09091D)), (1, Color(rgb: 0x27173D))]
        case .lanterns: [(0, Color(rgb: 0x41152B)), (0.48, ink.shade(0.07, on: 0x180E1C)), (1, Color(rgb: 0x300E21))]
        case .kelpForest: [(0, Color(rgb: 0x0C525B)), (0.51, ink.shade(0.06, on: 0x031B23)), (1, Color(rgb: 0x032029))]
        case .stainedGlass: [(0, Color(rgb: 0x25173D)), (0.5, ink.shade(0.09, on: 0x0B0D1C)), (1, Color(rgb: 0x11284A))]
        }
        return Gradient(stops: stops.map { .init(color: $0.1.opacity(glass ? 0.76 : 1), location: $0.0) })
    }

    private func ferry(_ g: GraphicsContext) {
        let waterLevel = 545.0
        let water = Path(CGRect(x: 0, y: waterLevel, width: 1440, height: 355))
        g.fill(water, with: .linearGradient(Gradient(colors: [ink.shade(0.25), ink.shade(0.14), ink.shade(0.05)]),
                                            startPoint: CGPoint(x: 0, y: waterLevel), endPoint: CGPoint(x: 0, y: 900)))
        func ridge(from x0: Double, to x1: Double, heights: [Double], tone: Double) {
            let points: [(Double, Double)] = heights.enumerated().map { i, y in
                (x0 + (x1 - x0) * Double(i) / Double(heights.count - 1), waterLevel + y)
            }
            g.fill(polygon(points + [(x1, waterLevel + 1), (x0, waterLevel + 1)]), with: .color(ink.shade(tone)))
        }
        ridge(from: -50, to: 485, heights: [-42, -39, -46, -47, -52, -48, -46, -37, -35, -30, -29, -18, -15, -13, -9, -10, -5, -5, -3, 0], tone: 0.17)
        ridge(from: 960, to: 1480, heights: [0, -2, -3, -7, -6, -9, -13, -11, -19, -20, -26, -22, -30, -31, -38, -39, -42, -50, -48], tone: 0.19)
        var random = BackdropRandom(seed: 337)
        var ripples = Path()
        for _ in 0..<2600 {
            let d = pow(random.unit(), 1.5)
            ripples.addRect(CGRect(x: 1440 * random.unit(), y: waterLevel + 355 * d,
                                   width: 1 + random.unit() * (5 + 42 * d), height: 0.45 + random.unit() * 0.8))
        }
        g.fill(ripples, with: .color(ink.light.opacity(0.095)))
        g.fill(polygon([(-20, 568), (35, 575), (91, 591), (153, 606), (215, 618), (278, 626), (394, 638),
                        (346, 645), (289, 645), (235, 653), (164, 657), (97, 672), (-20, 690)]),
               with: .color(ink.shade(0.085)))
    }

    private func ribbon(_ g: GraphicsContext) {
        let route: [[CGPoint]] = [
            [(-110, 90), (155, 21), (385, 174), (326, 329)],
            [(326, 329), (274, 486), (54, 551), (-14, 680)],
            [(-14, 680), (-98, 836), (167, 921), (518, 973)],
            [(518, 973), (863, 1021), (1182, 1132), (1336, 843)],
            [(1336, 843), (1415, 691), (1256, 597), (1308, 482)],
            [(1308, 482), (1344, 402), (1439, 372), (1532, 385)],
        ].map { $0.map { CGPoint(x: $0.0, y: $0.1) } }
        func section(_ t: Double) -> (CGPoint, CGPoint) {
            let i = min(route.count - 1, Int(t)), u = t - Double(i), v = 1 - u
            let c = route[i]
            func bezier(_ a: Double, _ b: Double, _ c: Double, _ d: Double) -> (Double, Double) {
                (v * v * v * a + 3 * v * v * u * b + 3 * v * u * u * c + u * u * u * d,
                 v * v * (b - a) + 2 * v * u * (c - b) + u * u * (d - c))
            }
            let (x, dx) = bezier(c[0].x, c[1].x, c[2].x, c[3].x)
            let (y, dy) = bezier(c[0].y, c[1].y, c[2].y, c[3].y)
            let width = (63 + 13 * cos(t * 1.7)) * cos(t * 1.72 - 0.18) / hypot(dx, dy)
            return (CGPoint(x: x + dy * width, y: y - dx * width), CGPoint(x: x - dy * width, y: y + dx * width))
        }
        for i in 0..<600 {
            let t = Double(i) / 100, (a, b) = section(t), (d, c) = section(min(6, t + 0.017))
            let glint = 0.48 + 0.44 * cos(t * 2.8 - 0.85)
            let stops = (0...12).map { j -> Color in
                let u = Double(j) / 6 - 1
                let stripe = exp(-pow((u - 0.48 * cos(t * 2.3)) / 0.16, 2))
                let lum = 0.14 + 0.48 * glint + 0.15 * u + 0.11 * sin(5 * u + t) + 0.33 * stripe
                let foil = BreakBackdropInk.mix(0x101018, ink.glowRGB, min(1, max(0, lum)))
                return Color(rgb: BreakBackdropInk.mix(foil, 0xD7D8E5, max(0, lum - 0.46) * 0.87))
            }
            g.fill(polygon([(a.x, a.y), (b.x, b.y), (c.x, c.y), (d.x, d.y)]),
                   with: .linearGradient(Gradient(colors: stops), startPoint: a, endPoint: b))
        }
    }

    private func folds(_ g: GraphicsContext, width: Double, height: Double) {
        func facet(_ context: GraphicsContext, _ vertices: [(Double, Double)], from a: (Double, Double), to b: (Double, Double),
                   _ light: Color, _ dark: Color) {
            context.fill(polygon(vertices), with: .linearGradient(Gradient(colors: [light, dark]),
                         startPoint: CGPoint(x: a.0, y: a.1), endPoint: CGPoint(x: b.0, y: b.1)))
        }
        var top = g
        top.translateBy(x: width - 1440, y: 0)
        let fan: [(Double, Double)] = [(748, -20), (990, -20), (1194, -20), (1384, -20), (1460, 120), (1460, 314), (1460, 539), (1460, 717)]
        let tones = [0.48, 0.28, 0.55, 0.32, 0.49, 0.22, 0.38]
        for (i, tone) in tones.enumerated() {
            let a = fan[i], b = fan[i + 1]
            facet(top, [(1110, 257), a, b], from: a, to: b, ink.shade(tone, on: 0x221E22), ink.shade(tone * 0.32, on: 0x232025))
        }
        var bottom = g
        bottom.translateBy(x: 0, y: height - 900)
        var shadow = bottom
        shadow.addFilter(.shadow(color: .black.opacity(0.6), radius: 9, y: 7))
        shadow.fill(polygon([(-25, 375), (296, 625), (441, 937), (-25, 937)]), with: .color(ink.shade(0.24)))
        let v = (243.0, 699.0)
        facet(bottom, [(-20, 375), (296, 625), v, (-20, 787)], from: (-20, 457), to: (263, 694),
              ink.shade(0.48, on: 0x262225), ink.shade(0.22, on: 0x262225))
        facet(bottom, [(296, 625), (441, 936), v], from: (399, 885), to: (256, 685), ink.shade(0.45), ink.shade(0.16))
        facet(bottom, [(-20, 787), v, (441, 936), (-20, 936)], from: (13, 901), to: v,
              ink.shade(0.10, on: 0x201E20), ink.shade(0.37, on: 0x262225))
    }

    private func weave(_ g: GraphicsContext) {
        func band(_ x: Double, _ y: Double, radius: Double, start: Double, end: Double,
                  clip: CGRect, inner: Double, tone: Double) {
            var tile = g
            tile.clip(to: Path(clip))
            let threads = Path { path in
                for r in stride(from: inner, through: radius, by: 8.5) {
                    path.move(to: CGPoint(x: x + r * cos(start), y: y + r * sin(start)))
                    path.addArc(center: CGPoint(x: x, y: y), radius: r, startAngle: .radians(start),
                                endAngle: .radians(end), clockwise: false)
                }
            }
            tile.stroke(threads, with: .color(ink.shade(tone, on: 0x302D33)), lineWidth: 4.1)
        }
        band(-18, 350, radius: 355, start: -.pi / 2, end: .pi / 2, clip: CGRect(x: 0, y: 0, width: 310, height: 350), inner: 10, tone: 0.54)
        band(309, 350, radius: 329, start: 0, end: .pi, clip: CGRect(x: 0, y: 350, width: 309, height: 342), inner: 14, tone: 0.35)
        band(-18, 692, radius: 332, start: -.pi / 2, end: .pi / 2, clip: CGRect(x: 0, y: 692, width: 309, height: 208), inner: 14, tone: 0.27)
        band(1471, 568, radius: 340, start: .pi / 2, end: 1.5 * .pi, clip: CGRect(x: 1142, y: 239, width: 298, height: 329), inner: 8, tone: 0.52)
        band(1142, 568, radius: 335, start: 0, end: .pi, clip: CGRect(x: 1142, y: 568, width: 298, height: 332), inner: 10, tone: 0.35)
        var warp = Path(), weft = Path()
        for x in stride(from: 0.0, to: 1440, by: 3.1) { warp.addRect(CGRect(x: x, y: 0, width: 0.76, height: 900)) }
        for y in stride(from: 0.0, to: 900, by: 2.4) { weft.addRect(CGRect(x: 0, y: y, width: 1440, height: 0.9)) }
        g.fill(warp, with: .color(.white.opacity(0.045)))
        g.fill(weft, with: .color(.black.opacity(0.34)))
    }

    private func herbarium(_ g: GraphicsContext, width: Double, height: Double) {
        var random = BackdropRandom(seed: 63)
        func frond(_ x: Double, _ y: Double, length: Double, spread: Double, angle: Double,
                   bend: Double, strength: Double, count: Int) {
            var local = g
            local.translateBy(x: x, y: y)
            local.rotate(by: .radians(angle))
            let stem = Path {
                $0.move(to: .zero)
                $0.addQuadCurve(to: CGPoint(x: bend, y: -length), control: CGPoint(x: 0, y: -length * 0.53))
            }
            local.stroke(stem, with: .color(ink.printInk(strength * 0.91)), lineWidth: length / 320)
            var ribs = Path(), leaves = Path()
            for i in 0..<count {
                for side in [-1.0, 1.0] {
                    let t = 0.09 + 0.88 * (Double(i) + (side > 0 ? 0.28 : 0)) / Double(count)
                    let x = bend * t * t, y = -length * t
                    let w = spread * pow(sin(.pi * t), 0.8) * (1 - 0.37 * t) * (0.91 + random.unit() * 0.16)
                    let dy = w * (0.28 + t * 0.42)
                    func point(_ u: Double, _ v: Double) -> CGPoint { CGPoint(x: x + u * side, y: y + v) }
                    ribs.move(to: point(0, 0))
                    ribs.addQuadCurve(to: point(w, -dy), control: point(w * 0.58, -dy * 0.28))
                    let n = max(3, Int(w / 6))
                    for j in 0..<n {
                        for direction in [-1.0, 1.0] {
                            let u = (Double(j) + (direction > 0 ? 0.38 : 0.12)) / Double(n)
                            let l = (3 + w * 0.132) * pow(sin(.pi * (0.13 + 0.85 * u)), 0.62) * (0.90 + random.unit() * 0.22)
                            let px = u * w, py = -dy * (u * 0.58 + 0.42 * u * u)
                            let ex = px + l * (0.69 + 0.45 * u), ey = py + direction * l * (1 - u * 0.45) - l * 0.19
                            let thick = l * (0.19 + 0.04 * random.unit())
                            let mx = (px + ex) / 2, my = (py + ey) / 2
                            leaves.move(to: point(px, py))
                            leaves.addQuadCurve(to: point(ex, ey), control: point(mx + thick, my + thick))
                            leaves.addQuadCurve(to: point(px, py), control: point(mx - thick, my - thick))
                            leaves.closeSubpath()
                        }
                    }
                }
            }
            local.stroke(ribs, with: .color(ink.printInk(strength * 0.91)), lineWidth: 1)
            local.fill(leaves, with: .color(ink.printInk(strength * 0.80)))
        }
        let bottom = height - 900, right = width - 1440
        frond(-90, bottom + 818, length: 644, spread: 127, angle: 0.02, bend: 110, strength: 0.20, count: 21)
        frond(-68, bottom + 906, length: 691, spread: 116, angle: 0.25, bend: 128, strength: 0.48, count: 24)
        frond(-65, bottom + 884, length: 535, spread: 91, angle: 0.78, bend: 77, strength: 0.32, count: 19)
        frond(right + 1500, -62, length: 561, spread: 108, angle: 3.72, bend: -35, strength: 0.34, count: 20)
        frond(right + 1396, -66, length: 501, spread: 128, angle: 3.29, bend: 49, strength: 0.46, count: 21)
        frond(right + 1533, 117, length: 510, spread: 81, angle: 4.16, bend: -30, strength: 0.20, count: 20)
    }
}

// MARK: - V2

private extension BreakBackdropPlate {
    func stars(_ g: GraphicsContext, count: Int) {
        var random = BackdropRandom(seed: 213)
        for brightness in [0.18, 0.38, 0.75] {
            var dust = Path()
            for _ in 0..<count {
                let x = random.unit() * 1440, y = random.unit() * 900
                if x > 325 && x < 1115 && y > 100 && y < 805 { continue }
                let r = 0.25 + random.unit() * brightness
                dust.addEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
            }
            g.fill(dust, with: .color(.white.opacity(brightness)))
        }
    }

    func aurora(_ g: GraphicsContext) {
        let mint = Color(rgb: 0x79FFD7), blue = Color(rgb: 0x5285FF)
        g.halo(at: CGPoint(x: 200, y: 236), x: 510, y: 430, colors: [mint.opacity(0.27), .clear])
        g.halo(at: CGPoint(x: 1330, y: 275), x: 480, y: 500, colors: [ink.light.opacity(0.34), .clear])
        stars(g, count: 350)
        var random = BackdropRandom(seed: 438)
        // Fold the hem back on itself. Each shaft fades into the sky above its own point on the hem.
        for side in [1.0, -1.0] {
            var sky = g
            if side < 0 { sky.translateBy(x: 1440, y: 0); sky.scaleBy(x: -1, y: 1) }
            let bright = side > 0 ? mint : Color(rgb: 0x91DFFF)
            let tint = side > 0 ? blue : Color(rgb: 0xC17AFF)
            func hem(_ t: Double) -> (Double, Double) {
                let x = -130 + t * 840 + 93 * sin(11 * t + side)
                let y = (1 - t) * (350 + 68 * cos(12 * t) + 38 * side) + 48
                return (x, y)
            }
            for i in 0..<320 {
                let t = Double(i) / 320
                let (x, y) = hem(t), (u, v) = hem(t + 1.0 / 320)
                let h = 225 + 80 * sin(t * 23) + 50 * random.unit()
                let fade = min(1, max(0, (385 - x) / 180))
                let k = fade * (0.46 + 0.48 * random.unit())
                let shaft = polygon([(x, y + 22), (u + 1, v + 22), (u + 46, v - h), (x + 45, y - h)])
                sky.wash(shaft, [.clear, bright.opacity(0.76 * k), bright.opacity(0.28 * k),
                                 tint.opacity(0.43 * k), .clear], from: (x, y + 22), to: (x, y - h))
            }
        }
        g.halo(at: CGPoint(x: 640, y: 876), x: 1100, y: 260, colors: [blue.opacity(0.36), .clear])
        for layer in 0...2 {
            var ridge = Path()
            ridge.move(to: CGPoint(x: 0, y: 900))
            for x in stride(from: 0.0, through: 1440, by: 6) {
                let edge = pow(abs(x / 720 - 1), 3)
                let y = 820 + Double(layer) * 32 - edge * (151 + 40 * cos(x / 88 + Double(layer)))
                let top = y + 12 * sin(x / 49 + Double(layer)) + 9 * random.unit()
                ridge.addLine(to: CGPoint(x: x, y: top))
                if layer == 2 {
                    let h = (12 + 88 * edge) * random.unit()
                    ridge.addLine(to: CGPoint(x: x + 3, y: top - h))
                    ridge.addLine(to: CGPoint(x: x + 6, y: top))
                }
            }
            ridge.addLine(to: CGPoint(x: 1440, y: 900))
            g.fill(ridge, with: .color(ink.shade(0.18 - 0.09 * Double(layer), on: 0x030912)))
        }
    }

    func tidalPools(_ g: GraphicsContext, fit: CGSize) {
        let foam = Color(rgb: 0xA1FFE4), turquoise = Color(rgb: 0x1BB8AF)
        var random = BackdropRandom(seed: 762)
        func pool(_ x: Double, _ y: Double, _ rx: Double, _ ry: Double, phase: Double) {
            func point(_ angle: Double, _ scale: Double) -> CGPoint {
                let swell = 1 + 0.11 * cos(3 * angle + phase)
                let r = scale * (swell + 0.055 * sin(7 * angle) + 0.026 * sin(13 * angle + phase))
                return CGPoint(x: x + rx * r * cos(angle), y: y + ry * r * sin(angle))
            }
            let stone = ink.shade(0.19, on: 0x27313E)
            let strata = [stone, Color(rgb: 0x101924), turquoise, Color(rgb: 0x127782), Color(rgb: 0x083340)]
            for (i, scale) in [1.18, 1.07, 1.0, 0.96, 0.81, 0.69, 0.58, 0.51, 0.35].enumerated() {
                var rim = Path()
                rim.addLines((0...180).map { point(Double($0) * .pi / 90, scale) })
                rim.closeSubpath()
                if i < strata.count {
                    g.wash(rim, [strata[i], ink.shade(0.08, on: 0x04151F)], from: (x, y - ry), to: (x, y + ry))
                }
                g.stroke(rim, with: .color(foam.opacity(i == 2 ? 0.77 : 0.19)), lineWidth: i == 2 ? 2 : 0.8)
            }
            var spray = Path()
            for _ in 0..<240 {
                let p = point(random.unit() * 2 * .pi, 1 - pow(random.unit(), 3) * 0.16)
                let d = random.unit() * 3.6
                spray.addEllipse(in: CGRect(x: p.x, y: p.y, width: d, height: d))
            }
            g.fill(spray, with: .color(foam.opacity(0.61)))
        }
        pool(64, 49, 331, 150, phase: 2)
        pool(1419, 639, 225, 300, phase: 5)
        pool(122, 708, 165, 248, phase: 4)
        pool(1309, 96, 165, 180, phase: 1)
        pool(-35, 359, 157, 121, phase: 3)
        pool(1115, 918, 171, 105, phase: 0)

        func starfish(_ x: Double, _ y: Double, _ scale: Double) {
            var local = g.placed(x, y, fit: fit, scale: scale)
            local.rotate(by: .radians(scale))
            let coral = Color(rgb: 0xFF906D)
            var star = Path(), beads = Path()
            for i in 0..<5 {
                let a = Double(i) * .pi * 0.4
                let start = polar(a - .pi / 5, 33, .zero), tip = polar(a + 0.12, 85 + random.unit() * 18, .zero)
                if i == 0 { star.move(to: start) }
                star.addQuadCurve(to: tip, control: polar(a - 0.10, 99, .zero))
                star.addQuadCurve(to: polar(a + .pi / 5, 33, .zero), control: polar(a + 0.29, 87, .zero))
                for j in 1...9 {
                    let p = polar(a + 0.012 * Double(j), 9 * Double(j), .zero)
                    let r = 3 - 0.22 * Double(j)
                    beads.addEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r))
                }
            }
            star.closeSubpath()
            local.stroke(star, with: .color(.black.opacity(0.3)), lineWidth: 8)
            local.wash(star, [Color(rgb: 0xFFD392), coral, Color(rgb: 0xA93651)], from: (-40, -70), to: (55, 79))
            local.fill(beads, with: .color(.white.opacity(0.69)))
        }
        starfish(147, 635, 0.95)
        starfish(1302, 164, 0.65)
        starfish(1356, 726, 0.44)
    }

    func paperPeaks(_ g: GraphicsContext, fit: CGSize) {
        let apricot = Color(rgb: 0xFFC087), rust = Color(rgb: 0xC85D59)
        let sun = g.placed(211, 257, fit: fit)
        sun.halo(at: .zero, x: 355, y: 355, colors: [rust.opacity(0.79), rust.opacity(0.32), .clear])
        let disc = Path(ellipseIn: CGRect(x: -113, y: -113, width: 226, height: 226))
        sun.wash(disc, [Color(rgb: 0xFFF0BA), apricot, rust], from: (0, -113), to: (0, 97))
        let clouds: [(Double, Double, Double)] = [(-188, 4, 165), (18, 31, 171), (-145, 56, 226)]
        for (x, y, width) in clouds {
            sun.fill(polygon([(x, y), (x + width * 0.6, y - 8), (x + width, y), (x + 32, y + 3)]),
                     with: .color(Color(rgb: 0xAB5053).opacity(0.59)))
        }
        let bird = polygon([(-21, -7), (-6, -5), (0, 0), (7, -8), (22, -12), (8, -5), (0, 5), (-8, -2)])
        let flock: [(Double, Double, Double)] = [(43, -48, 1), (18, -63, 0.66), (72, -67, 0.48)]
        for (x, y, s) in flock {
            sun.placed(x, y, scale: s).fill(bird, with: .color(ink.shade(0.13)))
        }

        let plum = ink.shade(0.19, on: 0x281729), shadow = Color(rgb: 0x130F20)
        func peak(_ x: Double, _ y: Double, _ span: Double, _ lean: Double, _ light: Color, _ dark: Color) {
            var paper = g
            paper.translateBy(x: x, y: y)
            paper.scaleBy(x: span, y: 901 - y)
            paper.wash(polygon([(0, 0), (-1, 1), (1, 1)]), [dark, shadow], from: (0, 0), to: (0, 1))
            paper.wash(polygon([(0, 0), (-1, 1), (lean, 1)]), [light, dark, shadow], from: (0, 0), to: (0, 0.96))
            paper.fill(polygon([(0, 0), (lean, 1), (0.64, 1)]), with: .color(.black.opacity(0.21)))
            paper.fill(polygon([(0, 0), (-0.24, 0.24), (-0.08, 0.12), (-0.09, 0.22),
                                (0.02, 0.13), (0.07, 0.18), (0.06, 0.10), (0.2, 0.2)]),
                       with: .color(apricot.opacity(0.43)))
        }
        peak(1170, 440, 384, 0.14, rust, plum)
        peak(277, 485, 356, -0.15, rust, plum)
        peak(1330, 234, 365, -0.14, apricot, plum)
        peak(73, 306, 532, 0.22, rust, plum)
        peak(1404, 418, 374, 0.17, rust, shadow)
        peak(245, 616, 316, -0.18, plum, shadow)
        peak(-27, 521, 401, 0.21, plum, shadow)
        peak(1201, 677, 315, 0.22, plum, shadow)
        g.halo(at: CGPoint(x: 720, y: 655), x: 650, y: 520, colors: [shadow, shadow.opacity(0.69), .clear])
        g.fill(polygon([(0, 777), (284, 818), (494, 872), (803, 858), (1120, 841),
                        (1440, 716), (1440, 900), (0, 900)]), with: .color(shadow))
    }

    func planetarium(_ g: GraphicsContext, fit: CGSize) {
        let gold = Color(rgb: 0xFFDFA0), violet = Color(rgb: 0xA18AFF)
        g.halo(at: CGPoint(x: 88, y: 647), x: 475, y: 576, colors: [ink.glow.opacity(0.51), .clear])
        stars(g, count: 620)
        func constellation(_ points: [CGPoint]) {
            var line = Path()
            line.addLines(points)
            g.stroke(line, with: .color(gold.opacity(0.39)), lineWidth: 1)
            for p in points {
                let star = g.placed(p.x, p.y, fit: fit)
                star.halo(at: .zero, x: 17, y: 17, colors: [gold.opacity(0.59), .clear])
                star.fill(polygon([(0, -9), (1.6, -1.6), (7, 0), (1.6, 1.6), (0, 9), (-1.6, 1.6),
                                   (-7, 0), (-1.6, -1.6)]), with: .color(gold))
            }
        }
        constellation([CGPoint(x: 65, y: 153), CGPoint(x: 158, y: 116), CGPoint(x: 173, y: 206),
                       CGPoint(x: 259, y: 171), CGPoint(x: 284, y: 248)])
        constellation([CGPoint(x: 1150, y: 681), CGPoint(x: 1208, y: 607), CGPoint(x: 1314, y: 572),
                       CGPoint(x: 1284, y: 692), CGPoint(x: 1208, y: 607)])
        let dial = g.placed(119, 654, fit: fit)
        for r in [104.0, 182, 190, 211, 270] {
            dial.stroke(Path(ellipseIn: CGRect(x: -r, y: -r, width: 2 * r, height: 2 * r)),
                        with: .color(gold.opacity(r == 270 ? 0.17 : 0.42)), lineWidth: 1)
        }
        var ticks = Path()
        for i in 0..<120 {
            let a = Double(i) * .pi / 60
            ticks.move(to: polar(a, i % 5 == 0 ? 190 : 203, .zero))
            ticks.addLine(to: polar(a, 211, .zero))
        }
        dial.stroke(ticks, with: .color(gold.opacity(0.69)), lineWidth: 1.3)
        dial.halo(at: .zero, x: 126, y: 126, colors: [gold.opacity(0.57), .clear])
        dial.fill(Path(ellipseIn: CGRect(x: -58, y: -58, width: 116, height: 116)), with: .color(gold))
        dial.fill(Path(ellipseIn: CGRect(x: -37, y: -69, width: 116, height: 116)), with: .color(Color(rgb: 0x201B42)))
        let satellites: [(Double, Double)] = [(104, 0.4), (182, 1.8), (270, 0.62)]
        for (r, angle) in satellites {
            let p = polar(angle, r, .zero)
            dial.fill(Path(ellipseIn: CGRect(x: p.x - 6, y: p.y - 6, width: 12, height: 12)), with: .color(ink.light))
        }

        var planet = g.placed(1275, 257, fit: fit, scale: 0.87)
        planet.rotate(by: .degrees(-27))
        planet.halo(at: .zero, x: 306, y: 306, colors: [violet.opacity(0.65), .clear])
        func rings(_ half: CGRect) {
            var layer = planet
            layer.clip(to: Path(half))
            let bands: [(Double, Double)] = [(151, 2), (167, 19), (182, 4), (194, 11), (210, 1.6), (229, 1)]
            for (r, w) in bands {
                let ring = Path(ellipseIn: CGRect(x: -r, y: -r * 0.24, width: 2 * r, height: r * 0.48))
                layer.stroke(ring, with: .color(gold.opacity(r == 167 ? 0.45 : 0.79)), lineWidth: w)
            }
        }
        rings(CGRect(x: -240, y: -70, width: 480, height: 70))
        let orb = Path(ellipseIn: CGRect(x: -116, y: -116, width: 232, height: 232))
        planet.wash(orb, [gold, Color(rgb: 0xED997D), violet, ink.glow], from: (0, -116), to: (0, 116))
        var clouds = planet
        clouds.clip(to: orb)
        var random = BackdropRandom(seed: 902)
        for _ in 0..<35 {
            let y = random.unit() * 232 - 116
            let band = Path { path in
                path.move(to: CGPoint(x: -120, y: y))
                path.addQuadCurve(to: CGPoint(x: 120, y: y), control: CGPoint(x: 0, y: y + 50))
            }
            clouds.stroke(band, with: .color(gold.opacity(0.21)), lineWidth: 1 + random.unit() * 6)
        }
        planet.fill(orb, with: .radialGradient(Gradient(colors: [.clear, .clear, Color(rgb: 0x120E33).opacity(0.97)]),
                                               center: CGPoint(x: -79, y: -52), startRadius: 0, endRadius: 188))
        rings(CGRect(x: -240, y: 0, width: 480, height: 70))
    }

    func lanterns(_ g: GraphicsContext, fit: CGSize) {
        let gold = Color(rgb: 0xFFCB77), red = Color(rgb: 0xE73A29), lacquer = Color(rgb: 0x460E26)
        var random = BackdropRandom(seed: 527)
        for _ in 0..<95 {
            let inset = random.unit() * 349, y = random.unit() * 920
            let x = random.unit() < 0.5 ? inset : 1440 - inset
            let r = 1 + pow(random.unit(), 5) * 20
            let spark = g.placed(x, y, fit: fit)
            spark.halo(at: .zero, x: r * 3, y: r * 3, colors: [red.opacity(0.39), .clear])
            spark.fill(Path(ellipseIn: CGRect(x: -r, y: -r, width: 2 * r, height: 2 * r)),
                       with: .color(gold.opacity(r > 4 ? 0.12 : 0.64)))
        }
        func lantern(_ x: Double, _ y: Double, _ scale: Double, _ angle: Double) {
            let thread = Path(CGRect(x: x - scale, y: 0, width: 2 * scale, height: y))
            g.fill(thread, with: .color(gold.opacity(0.53)))
            var lamp = g.placed(x, y, fit: fit, scale: scale)
            lamp.halo(at: .zero, x: 215, y: 262, colors: [red.opacity(0.93), red.opacity(0.25), .clear])
            lamp.rotate(by: .degrees(angle))
            let silk = Path(ellipseIn: CGRect(x: -83, y: -98, width: 166, height: 196))
            lamp.fill(silk, with: .radialGradient(Gradient(colors: [Color(rgb: 0xFFF5B8), gold, red, lacquer]),
                                                  center: CGPoint(x: -6, y: 17), startRadius: 0, endRadius: 111))
            var ribs = lamp
            ribs.clip(to: silk)
            for i in -6...6 {
                let y = Double(i) * 14
                let rib = Path { path in
                    path.move(to: CGPoint(x: -85, y: y))
                    path.addQuadCurve(to: CGPoint(x: 85, y: y), control: CGPoint(x: 0, y: y * 1.17 + 6))
                }
                ribs.stroke(rib, with: .color(lacquer.opacity(0.43)), lineWidth: 2)
            }
            for side in [-1.0, 1.0] {
                let cap = Path(roundedRect: CGRect(x: -43, y: 91 * side - 8, width: 86, height: 16), cornerRadius: 4)
                lamp.wash(cap, [lacquer, Color(rgb: 0x933127), lacquer], from: (-42, 0), to: (42, 0))
                lamp.stroke(cap, with: .color(gold.opacity(0.87)), lineWidth: 1.7)
            }
            lamp.fill(Path(CGRect(x: -1, y: 99, width: 2, height: 31)), with: .color(gold))
            lamp.fill(polygon([(0, 104), (10, 115), (0, 126), (-10, 115)]), with: .color(gold))
            for i in -5...5 {
                let x = Double(i)
                let fringe = Path { path in
                    path.move(to: CGPoint(x: x, y: 130))
                    path.addQuadCurve(to: CGPoint(x: x * 2.8 + 10, y: 201 + random.unit() * 8),
                                      control: CGPoint(x: 2 * x - 6, y: 177))
                }
                lamp.stroke(fringe, with: .color(i % 3 == 0 ? gold : red), lineWidth: 2)
            }
        }
        lantern(300, 155, 0.43, 4)
        lantern(1147, 248, 0.46, -3)
        lantern(232, 502, 0.88, 5)
        lantern(83, 224, 1.32, -4)
        lantern(1405, 133, 0.93, -6)
        lantern(1269, 422, 1.42, 4)
    }

    func kelpForest(_ g: GraphicsContext, fit: CGSize) {
        let light = Color(rgb: 0x93FFE6), jade = Color(rgb: 0x188678)
        g.halo(at: CGPoint(x: 1180, y: -50), x: 713, y: 565, colors: [jade.opacity(0.88), .clear])
        var random = BackdropRandom(seed: 88)
        for _ in 0..<20 {
            let x = 918 + 580 * random.unit(), w = 3 + 51 * random.unit()
            let shaft = polygon([(x, 0), (x + w, 0), (x - 250 + w * 2, 660), (x - 250, 660)])
            g.wash(shaft, [light.opacity(random.unit() * 0.15), .clear], from: (x, 0), to: (x - 250, 540))
        }
        for _ in 0..<120 {
            let x = random.unit() * 1440, y = pow(random.unit(), 2) * 65
            g.halo(at: CGPoint(x: x, y: y), x: 12 + random.unit() * 89, y: 1 + random.unit() * 4,
                   colors: [light.opacity(0.28), .clear])
        }
        func stalk(_ x: Double, _ height: Double, _ reach: Double, _ color: Color, _ tip: Color) {
            let phase = random.unit() * 6
            func stem(_ t: Double) -> CGPoint {
                CGPoint(x: x + reach * t + 32 * sin(10 * t + phase), y: 921 - height * t)
            }
            var spine = Path()
            spine.addLines((0...80).map { stem(Double($0) / 80) })
            g.stroke(spine, with: .color(color), lineWidth: 5)
            let n = Int(height / 36)
            for i in 0..<n {
                let t = Double(i) / Double(n), root = stem(t)
                let side = i % 2 == 0 ? 1.0 : -1.0
                var leaf = g
                leaf.translateBy(x: root.x, y: root.y)
                leaf.scaleBy(x: side * (0.56 + 0.56 * random.unit()), y: 0.62 + 0.55 * random.unit())
                let blade = Path { path in
                    path.move(to: .zero)
                    path.addCurve(to: CGPoint(x: 84, y: -130), control1: CGPoint(x: 57, y: -27),
                                  control2: CGPoint(x: 24, y: -97))
                    path.addCurve(to: .zero, control1: CGPoint(x: 57, y: -87), control2: CGPoint(x: 98, y: -48))
                }
                leaf.wash(blade, [color, tip], from: (0, 0), to: (84, -130))
                leaf.fill(Path(ellipseIn: CGRect(x: -1, y: -16, width: 10, height: 17)), with: .color(tip))
            }
        }
        let deep = Color(rgb: 0x03242B), near = Color(rgb: 0x041619)
        stalk(1274, 670, 7, deep, jade.opacity(0.63))
        stalk(154, 792, -48, deep, jade.opacity(0.52))
        stalk(1415, 891, -86, deep, Color(rgb: 0x72BF8A))
        stalk(56, 685, 141, deep, Color(rgb: 0x66B68D))
        stalk(6, 944, 41, near, deep)
        stalk(216, 310, -49, near, jade)
        stalk(1217, 351, 13, near, jade)
        stalk(1398, 620, 16, near, deep)

        for _ in 0..<65 {
            let x = 26 + 261 * random.unit(), y = 900 * random.unit()
            let bubble = g.placed(random.unit() > 0.5 ? x : 1440 - x, y, fit: fit)
            let r = 1 + 6 * pow(random.unit(), 4)
            bubble.stroke(Path(ellipseIn: CGRect(x: -r, y: -r, width: 2 * r, height: 2 * r)),
                          with: .color(light.opacity(0.45)), lineWidth: 0.85)
            bubble.fill(Path(ellipseIn: CGRect(x: -r * 0.61, y: -r * 0.65, width: r * 0.52, height: r * 0.43)),
                        with: .color(.white.opacity(0.74)))
        }
        let school: [(Double, Double, Double)] = [(1029, 97, 0.65), (1111, 127, 1), (1135, 81, 0.71), (1197, 156, 0.52),
                                                  (1247, 109, 0.57), (1187, 207, 0.79), (1258, 193, 0.44)]
        for (x, y, s) in school {
            var fish = g.placed(x, y, fit: fit, scale: s)
            fish.rotate(by: .degrees(13))
            let body = Path { path in
                path.move(to: CGPoint(x: -36, y: 0))
                path.addQuadCurve(to: CGPoint(x: 22, y: 0), control: CGPoint(x: -12, y: -27))
                path.addQuadCurve(to: CGPoint(x: -36, y: 0), control: CGPoint(x: -10, y: 28))
            }
            fish.fill(polygon([(16, 0), (40, -14), (34, 0), (40, 14)]), with: .color(deep))
            fish.wash(body, [deep, jade, light], from: (0, -7), to: (0, 14))
            fish.fill(Path(ellipseIn: CGRect(x: -25, y: -4, width: 4, height: 4)), with: .color(light))
        }
    }

    func stainedGlass(_ g: GraphicsContext, fit: CGSize) {
        let lead = Color(rgb: 0x090D1B), brass = Color(rgb: 0xE9B870)
        let panes = [Color(rgb: 0x137D98), Color(rgb: 0x5151BA), Color(rgb: 0xAD3B70), ink.shade(0.61, on: 0x71239B)]
        let highlights = [Color(rgb: 0x79FFE4), Color(rgb: 0x96B7FF), Color(rgb: 0xFFAD67), ink.light]
        func rose(_ x: Double, _ y: Double, _ scale: Double, _ offset: Int) {
            var glass = g.placed(x, y, fit: fit, scale: scale)
            glass.halo(at: .zero, x: 505, y: 505, colors: [panes[offset], .clear])
            for r in [350.0, 334, 312] {
                let rim = Path(ellipseIn: CGRect(x: -r, y: -r, width: 2 * r, height: 2 * r))
                glass.fill(rim, with: .color(r == 334 ? panes[offset] : lead))
                glass.stroke(rim, with: .color(brass.opacity(0.78)), lineWidth: 2)
            }
            let petal = Path { path in
                path.move(to: CGPoint(x: 0, y: -84))
                path.addCurve(to: CGPoint(x: 0, y: -292), control1: CGPoint(x: -12, y: -154),
                              control2: CGPoint(x: -82, y: -222))
                path.addCurve(to: CGPoint(x: 0, y: -84), control1: CGPoint(x: 82, y: -222),
                              control2: CGPoint(x: 12, y: -154))
            }
            let shard = polygon([(0, -73), (-18, -111), (0, -223), (18, -111)])
            let wedge = polygon([(0, 0), (-61, -305), (61, -305)])
            for i in 0..<16 {
                let k = (i + offset) % 4, j = (k + 1) % 4
                glass.wash(wedge, [lead, panes[j], lead], from: (0, -305), to: (0, -60))
                glass.stroke(wedge, with: .color(lead), lineWidth: 5)
                glass.wash(petal, [highlights[k], panes[k], lead], from: (-34, -288), to: (40, -139))
                glass.stroke(petal, with: .color(lead), lineWidth: 8)
                glass.stroke(petal, with: .color(brass.opacity(0.77)), lineWidth: 1.3)
                glass.wash(shard, [brass, panes[k]], from: (0, -80), to: (0, -227))
                glass.stroke(shard, with: .color(lead), lineWidth: 4)
                glass.rotate(by: .degrees(22.5))
            }
            let jewel = Path(ellipseIn: CGRect(x: -13, y: -292, width: 26, height: 26))
            glass.rotate(by: .degrees(11.25))
            for i in 0..<16 {
                let j = (i + offset + 1) % 4
                glass.wash(jewel, [highlights[j], panes[j]], from: (-8, -290), to: (8, -268))
                glass.stroke(jewel, with: .color(brass), lineWidth: 2)
                glass.rotate(by: .degrees(22.5))
            }
            for r in [71.0, 56, 39] {
                let center = Path(ellipseIn: CGRect(x: -r, y: -r, width: 2 * r, height: 2 * r))
                glass.wash(center, [highlights[offset], panes[offset], lead], from: (-r, -r), to: (r, r))
                glass.stroke(center, with: .color(lead), lineWidth: 7)
                glass.stroke(center, with: .color(brass), lineWidth: 1.6)
            }
        }
        rose(-23, 849, 0.65, 1)
        rose(1463, 51, 0.65, 2)
        rose(-12, 281, 1, 0)
        rose(1452, 619, 1, 3)
    }
}

private struct BreakBackdropInk: Equatable {
    let glowRGB, bar: UInt32

    init(glow: UInt32, bar: UInt32) {
        let r = Double(glow >> 16), g = Double((glow >> 8) & 255), b = Double(glow & 255)
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b
        glowRGB = luma > 112 ? Self.mix(0, glow, 112 / luma) : glow
        self.bar = bar
    }

    var glow: Color { Color(rgb: glowRGB) }
    var light: Color { Color(rgb: bar) }
    func shade(_ t: Double, on ground: UInt32 = 0x0B0C12) -> Color { Color(rgb: Self.mix(ground, glowRGB, t)) }
    func printInk(_ t: Double) -> Color { Color(rgb: Self.mix(0x121318, bar, t)) }

    func shifted(hue: Double, lift: Double, cap: Double) -> Color {
        let r = Double(glowRGB >> 16) / 255, g = Double((glowRGB >> 8) & 255) / 255, b = Double(glowRGB & 255) / 255
        let c = NSColor(srgbRed: r, green: g, blue: b, alpha: 1)
        let h = (c.hueComponent + hue / 360 + 1).truncatingRemainder(dividingBy: 1)
        return Color(hue: h, saturation: c.saturationComponent, brightness: min(cap, c.brightnessComponent + lift))
    }

    static func mix(_ a: UInt32, _ b: UInt32, _ t: Double) -> UInt32 {
        func channel(_ shift: Int) -> UInt32 {
            let x = Double((a >> shift) & 255), y = Double((b >> shift) & 255)
            return UInt32((x + (y - x) * t).rounded()) << shift
        }
        return channel(16) | channel(8) | channel(0)
    }
}

private struct BackdropRandom {
    var seed: UInt32
    mutating func unit() -> Double {
        seed = 1664525 &* seed &+ 1013904223
        return Double(seed) / 4294967296
    }
}

private func polygon(_ points: [(Double, Double)]) -> Path {
    Path { path in
        path.addLines(points.map { CGPoint(x: $0.0, y: $0.1) })
        path.closeSubpath()
    }
}

private func polar(_ angle: Double, _ radius: Double, _ center: CGPoint) -> CGPoint {
    CGPoint(x: center.x + radius * sin(angle), y: center.y - radius * cos(angle))
}

private extension GraphicsContext {
    func placed(_ x: Double, _ y: Double, fit: CGSize = CGSize(width: 1, height: 1), scale: Double = 1) -> GraphicsContext {
        var local = self
        local.translateBy(x: x, y: y)
        local.scaleBy(x: fit.width * scale, y: fit.height * scale)
        return local
    }

    func wash(_ shape: Path, _ colors: [Color], from a: (Double, Double), to b: (Double, Double)) {
        fill(shape, with: .linearGradient(Gradient(colors: colors), startPoint: CGPoint(x: a.0, y: a.1),
                                         endPoint: CGPoint(x: b.0, y: b.1)))
    }

    func halo(at center: CGPoint, x: Double, y: Double, colors: [Color], clip: CGRect? = nil) {
        var g = self
        if let clip { g.clip(to: Path(clip)) }
        g.translateBy(x: center.x, y: center.y)
        g.scaleBy(x: x, y: y)
        g.fill(Path(ellipseIn: CGRect(x: -1, y: -1, width: 2, height: 2)),
               with: .radialGradient(Gradient(colors: colors), center: .zero, startRadius: 0, endRadius: 1))
    }
}

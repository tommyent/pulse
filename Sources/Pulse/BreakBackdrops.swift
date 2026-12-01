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
            default: break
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
    func halo(at center: CGPoint, x: Double, y: Double, colors: [Color], clip: CGRect? = nil) {
        var g = self
        if let clip { g.clip(to: Path(clip)) }
        g.translateBy(x: center.x, y: center.y)
        g.scaleBy(x: x, y: y)
        g.fill(Path(ellipseIn: CGRect(x: -1, y: -1, width: 2, height: 2)),
               with: .radialGradient(Gradient(colors: colors), center: .zero, startRadius: 0, endRadius: 1))
    }
}

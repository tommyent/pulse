#!/usr/bin/env swift
import AppKit

guard CommandLine.arguments.count == 3 else {
    fputs("Usage: preview-icon.swift <src.icns> <dst.icns>\n", stderr)
    exit(2)
}

let srcURL = URL(fileURLWithPath: CommandLine.arguments[1])
let dstURL = URL(fileURLWithPath: CommandLine.arguments[2])
guard let base = NSImage(contentsOf: srcURL) else {
    fputs("error: could not load icon at \(srcURL.path)\n", stderr)
    exit(1)
}

let fm = FileManager.default
let tmp = fm.temporaryDirectory.appending(path: "pulse-preview-icon-\(UUID().uuidString)")
let iconset = tmp.appending(path: "AppIcon.iconset")
try fm.createDirectory(at: iconset, withIntermediateDirectories: true)
defer { try? fm.removeItem(at: tmp) }

let amber = NSColor(srgbRed: 0.90, green: 0.49, blue: 0.0, alpha: 0.96)
let specs: [(String, Int)] = [
    ("icon_16x16.png", 16), ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32), ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128), ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256), ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512), ("icon_512x512@2x.png", 1024),
]

for (name, px) in specs {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
    )!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let size = CGFloat(px)
    let rect = NSRect(x: 0, y: 0, width: size, height: size)
    base.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1)

    // Amber-orange Preview ribbon across the lower band, matching Chrome Beta/Canary icon badges.
    let ribbonH = size * 0.24
    let insetX = size * 0.11
    let ribbonY = size * 0.13
    let ribbon = NSRect(x: insetX, y: ribbonY, width: size - 2 * insetX, height: ribbonH)
    let path = NSBezierPath(roundedRect: ribbon, xRadius: ribbonH * 0.28, yRadius: ribbonH * 0.28)
    amber.setFill()
    path.fill()
    NSColor.black.withAlphaComponent(0.28).setStroke()
    path.lineWidth = max(1, size * 0.012)
    path.stroke()

    let label = NSString(string: px >= 64 ? "PREVIEW" : "P")
    let fontSize = px >= 64 ? ribbonH * 0.62 : ribbonH * 0.78
    let attrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: fontSize, weight: .heavy),
        .foregroundColor: NSColor.white,
    ]
    let textSize = label.size(withAttributes: attrs)
    label.draw(at: NSPoint(x: ribbon.midX - textSize.width / 2,
                           y: ribbon.midY - textSize.height / 2 + size * 0.005),
               withAttributes: attrs)
    NSGraphicsContext.restoreGraphicsState()

    guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
    try png.write(to: iconset.appending(path: name))
}

let proc = Process()
proc.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
proc.arguments = ["-c", "icns", iconset.path, "-o", dstURL.path]
try proc.run()
proc.waitUntilExit()
guard proc.terminationStatus == 0 else {
    fputs("error: iconutil failed with status \(proc.terminationStatus)\n", stderr)
    exit(1)
}

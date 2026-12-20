import AppKit

// The QtClean mark: a waterline with the layers under it. The sidebar draws the same figure
// (`Mark` in mac/App/Waterline.swift); the colours are those of mac/Shared/Theme.swift.
func tint(_ hex: UInt32, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
}
let abyss: UInt32 = 0x0E1530, trench: UInt32 = 0x16213F, tide: UInt32 = 0x2E62D9
let current: UInt32 = 0x4CC2FF, sand: UInt32 = 0xE0B36A, shell: UInt32 = 0xF7DFA8

/// The surface of the water across the tile, from its left edge to its right.
func surface(at level: CGFloat, lift: CGFloat, shift: CGFloat, in tile: NSRect) -> [NSPoint] {
    stride(from: CGFloat(0), through: 1.0001, by: 0.025).map { step in
        NSPoint(x: tile.minX + tile.width * step,
                y: tile.minY + tile.height * (level + lift * sin(step * 2 * .pi + shift)))
    }
}
func body(under crest: [NSPoint], in tile: NSRect) -> NSBezierPath {
    let path = NSBezierPath()
    path.move(to: NSPoint(x: tile.minX, y: tile.minY))
    crest.forEach(path.line(to:))
    path.line(to: NSPoint(x: tile.maxX, y: tile.minY))
    path.close()
    return path
}

let path = URL(fileURLWithPath: CommandLine.arguments[1])
try FileManager.default.createDirectory(at: path, withIntermediateDirectories: true)
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = points * scale
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                   bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                   bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        let transform = NSAffineTransform()
        transform.scale(by: CGFloat(pixels) / 128)
        transform.concat()
        let tile = NSRect(x: 8, y: 8, width: 112, height: 112)
        let shape = NSBezierPath(roundedRect: tile, xRadius: 25, yRadius: 25)
        shape.addClip()
        // The air above the water: night.
        NSGradient(starting: tint(trench), ending: tint(abyss))!.draw(in: tile, angle: 90)
        // A far swell behind the near one gives the water depth. Small sizes keep one.
        if pixels >= 64 {
            tint(tide, 0.45).setFill()
            body(under: surface(at: 0.64, lift: 0.05, shift: 2.6, in: tile), in: tile).fill()
        }
        let crest = surface(at: 0.60, lift: 0.075, shift: 0.6, in: tile)
        let water = body(under: crest, in: tile)
        NSGraphicsContext.saveGraphicsState()
        water.addClip()
        NSGradient(starting: tint(0x1B3A8C), ending: tint(tide))!.draw(in: tile, angle: 90)
        // The sediment on the bottom and its bright top layer: what can go right now.
        tint(sand).setFill()
        NSRect(x: tile.minX, y: tile.minY, width: tile.width, height: tile.height * 0.20).fill()
        tint(shell).setFill()
        NSRect(x: tile.minX, y: tile.minY + tile.height * 0.20, width: tile.width, height: tile.height * 0.06).fill()
        NSGraphicsContext.restoreGraphicsState()
        // The waterline itself.
        let line = NSBezierPath()
        line.move(to: crest[0])
        crest.dropFirst().forEach(line.line(to:))
        line.lineWidth = 7
        line.lineCapStyle = .round
        line.lineJoinStyle = .round
        tint(current).setStroke()
        line.stroke()
        // A thin light edge instead of a shadow.
        let edge = NSBezierPath(roundedRect: tile.insetBy(dx: 0.75, dy: 0.75), xRadius: 24.25, yRadius: 24.25)
        edge.lineWidth = 1.5
        NSColor.white.withAlphaComponent(0.14).setStroke()
        edge.stroke()
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(points)x\(points)" + (scale == 2 ? "@2x" : "") + ".png"
        try rep.representation(using: .png, properties: [:])!.write(to: path.appendingPathComponent(name))
    }
}

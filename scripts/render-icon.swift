// Renders an SVG into the sizes of a macOS iconset: render-icon.swift <icon.svg> <dir.iconset>
import AppKit

let arguments = CommandLine.arguments
guard arguments.count == 3, let image = NSImage(contentsOfFile: arguments[1]) else {
    fatalError("usage: render-icon.swift <icon.svg> <dir.iconset>")
}

for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = points * scale
        let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.imageInterpolation = .high
        image.draw(in: NSRect(x: 0, y: 0, width: pixels, height: pixels))
        let suffix = scale == 1 ? "" : "@2x"
        let path = "\(arguments[2])/icon_\(points)x\(points)\(suffix).png"
        try bitmap.representation(using: .png, properties: [:])!
            .write(to: URL(fileURLWithPath: path))
    }
}

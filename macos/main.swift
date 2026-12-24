import AppKit

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let arguments = CommandLine.arguments
let model = Model(arguments: arguments)

// --render <png> [--expand <provider>] draws the panel on a plain gradient, without glass, for a quick look.
if let index = arguments.firstIndex(of: "--render"), arguments.count > index + 1 {
    let view = PanelView(model: model, showMenu: {})
    if let expand = arguments.firstIndex(of: "--expand"), arguments.count > expand + 1 {
        view.open(arguments[expand + 1])
    }
    view.settle()
    view.setFrameSize(NSSize(width: Metrics.width, height: model.panelHeight(expanded: view.expanded)))
    let size = view.bounds.size
    guard let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(size.width) * 2, pixelsHigh: Int(size.height) * 2,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
    ) else { exit(1) }
    bitmap.size = size
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    NSGradient(
        starting: NSColor(srgbRed: 0.2, green: 0.4, blue: 0.85, alpha: 1),
        ending: NSColor(srgbRed: 0.75, green: 0.45, blue: 0.5, alpha: 1)
    )!.draw(in: view.bounds, angle: -45)
    view.cacheDisplay(in: view.bounds, to: bitmap)
    try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: arguments[index + 1]))
    exit(0)
}

let delegate = AppDelegate(model: model)
app.delegate = delegate
app.run()

import AppKit
import SwiftUI

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let arguments = CommandLine.arguments

// --render <png> [--demo] [--expand <provider>] draws the panel without glass, for a quick look.
if let index = arguments.firstIndex(of: "--render"), arguments.count > index + 1 {
    let model = Model(demo: arguments.contains("--demo"))
    let state = PanelState()
    if let expand = arguments.firstIndex(of: "--expand"), arguments.count > expand + 1 {
        state.open(arguments[expand + 1])
    }
    app.appearance = NSAppearance(named: .darkAqua)
    let panel = QuotaPanel(model: model, state: state, resize: {}, showMenu: {})
        .background(
            Color(red: 0.42, green: 0.44, blue: 0.68),
            in: RoundedRectangle(cornerRadius: Metrics.radius, style: .continuous)
        )
    let host = NSHostingView(rootView: panel)
    host.frame = NSRect(x: 0, y: 0, width: Metrics.width, height: model.panelHeight(expanded: state.expanded))
    host.layoutSubtreeIfNeeded()
    guard let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { exit(1) }
    host.cacheDisplay(in: host.bounds, to: bitmap)
    try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: arguments[index + 1]))
    exit(0)
}

let delegate = AppDelegate()
app.delegate = delegate
app.run()

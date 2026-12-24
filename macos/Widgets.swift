import AppKit

/// The system's widgets on the desktop, so our card can line up with them.
enum Widgets {
    /// The space the system leaves between two widgets.
    static let gap = 16.0

    /// Each has a window of its own, a little larger than what shows of it.
    private static let inset = 8.0

    /// Their frames on screen. Reading them needs no permission.
    static func frames() -> [NSRect] {
        guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]],
              let top = NSScreen.screens.first?.frame.maxY else { return [] }
        return list.compactMap { window in
            guard let owner = window[kCGWindowOwnerPID] as? pid_t, let layer = window[kCGWindowLayer] as? Int, layer < 0,
                  NSRunningApplication(processIdentifier: owner)?.bundleIdentifier == "com.apple.notificationcenterui",
                  let bounds = window[kCGWindowBounds] as? NSDictionary, let rect = CGRect(dictionaryRepresentation: bounds),
                  (100...800).contains(rect.width), (100...800).contains(rect.height) else { return nil }
            return NSRect(x: rect.minX, y: top - rect.maxY, width: rect.width, height: rect.height).insetBy(dx: inset, dy: inset)
        }
    }

    /// The top left corner of a place for a new card: under the leftmost widgets, else at the top left of the screen.
    static func freePlace(for size: NSSize) -> NSPoint {
        guard let screen = NSScreen.main?.visibleFrame else { return .zero }
        let widgets = frames().filter(screen.intersects)
        guard let left = widgets.map(\.minX).min() else { return NSPoint(x: screen.minX + gap, y: screen.maxY - gap) }
        var card = NSRect(x: left, y: 0, width: size.width, height: size.height)
        // Go down past everything in the way, then start again further right.
        while card.maxX <= screen.maxX {
            card.origin.y = screen.maxY - gap - size.height
            while let hit = widgets.first(where: { $0.insetBy(dx: 1 - gap, dy: 1 - gap).intersects(card) }) {
                card.origin.y = hit.minY - gap - size.height
            }
            if card.minY >= screen.minY { return NSPoint(x: card.minX, y: card.maxY) }
            card.origin.x += size.width + gap
        }
        return NSPoint(x: screen.minX + gap, y: screen.maxY - gap)
    }
}

/// Moves the card with the pointer and catches it where it lines up with a widget.
final class Carry {
    private let window: NSWindow, start: NSPoint, card: NSRect, grip: NSPoint, widgets: [NSRect]
    private static let reach = 8.0
    private(set) var hasMoved = false
    private var sense: ShakeSense
    private var last = NSPoint(x: CGFloat.infinity, y: 0)
    var onShake: () -> Void = {}

    init(_ window: NSWindow) {
        self.window = window
        start = GlassPanel.corner(of: window)
        card = (window as? GlassPanel)?.visibleFrame ?? window.frame
        grip = NSEvent.mouseLocation
        sense = ShakeSense(NSEvent.mouseLocation.x)
        widgets = Widgets.frames()
    }

    func follow(_ event: NSEvent) {
        let mouse = NSEvent.mouseLocation, gap = Widgets.gap
        guard hasMoved || hypot(mouse.x - grip.x, mouse.y - grip.y) >= 3 else { return }
        hasMoved = true
        // The event knows where the hand was, even if it comes late.
        if sense.moved(to: event.cgEvent.map { Double($0.location.x) } ?? mouse.x, at: event.timestamp) { onShake() }
        var place = card.offsetBy(dx: mouse.x - grip.x, dy: mouse.y - grip.y)
        let near = widgets.filter { $0.insetBy(dx: -gap * 2, dy: -gap * 2).intersects(place) }
        func nearest(_ offsets: [Double]) -> Double { offsets.min { abs($0) < abs($1) }.map { abs($0) <= Self.reach ? $0 : 0 } ?? 0 }
        var across: [Double] = [], along: [Double] = []
        for widget in near {
            across.append(widget.minX - place.minX)
            across.append(widget.maxX - place.maxX)
            across.append(widget.maxX + gap - place.minX)
            across.append(widget.minX - gap - place.maxX)
            along.append(widget.maxY - place.maxY)
            along.append(widget.minY - place.minY)
            along.append(widget.minY - gap - place.maxY)
            along.append(widget.maxY + gap - place.minY)
        }
        if let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) })?.visibleFrame.insetBy(dx: gap, dy: gap) {
            across += [screen.minX - place.minX, screen.maxX - place.maxX]
            along += [screen.minY - place.minY, screen.maxY - place.maxY]
        }
        place.origin.x += nearest(across)
        place.origin.y += nearest(along)
        guard place.origin != last else { return }
        last = place.origin
        (window as? GlassPanel)?.place(at: NSPoint(x: place.minX, y: place.maxY))
    }

    func goBack() { (window as? GlassPanel)?.place(at: start) }
}

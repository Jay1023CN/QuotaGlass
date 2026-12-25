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

/// Where the card goes when it is let go. Measured on the system's own widgets in macOS 26: next to one of them it takes the
/// place beside it, further away it only lines up with their edges, and anywhere else it stays where it was put.
struct Landing: Equatable {
    /// An edge the card shares with something else, as long as the thing it belongs to.
    struct Guide: Equatable {
        let edge: NSRectEdge
        let of: NSRect
    }

    var card: NSRect
    /// The place is beside a widget, and gets an outline.
    var isSlot = false
    var guides: [Guide] = []

    private static let slotReach = 82.0, edgeReach = 16.0

    init(_ card: NSRect, among widgets: [NSRect], in room: NSRect) {
        self.card = card
        if let slot = Self.slot(for: card, among: widgets, in: room, reach: Self.slotReach) {
            self.card = slot
            isSlot = true
            return
        }
        let edges = room.insetBy(dx: Widgets.gap, dy: Widgets.gap)
        /// The smallest move that brings one of the card's edges in line with one of the others.
        func line(_ low: KeyPath<NSRect, Double>, _ high: KeyPath<NSRect, Double>, _ first: NSRectEdge, _ last: NSRectEdge) -> (move: Double, guides: [Guide])? {
            // No part of it goes under the menu bar or the Dock, or off the screen.
            let below = edges[keyPath: low] - card[keyPath: low], above = edges[keyPath: high] - card[keyPath: high]
            if below > Widgets.gap { return (below, []) }
            if above < -Widgets.gap { return (above, []) }
            var found: [(move: Double, guides: [Guide])] = []
            for widget in widgets {
                found.append((widget[keyPath: low] - card[keyPath: low], [Guide(edge: first, of: widget)]))
                found.append((widget[keyPath: high] - card[keyPath: high], [Guide(edge: last, of: widget)]))
            }
            // A widget comes before the edge of the screen, because it has something to show.
            found += [(below, []), (above, [])]
            return found.filter { abs($0.move) <= Self.edgeReach }.min { abs($0.move) < abs($1.move) }
        }
        var place = card
        let across = line(\.left, \.right, .minX, .maxX), along = line(\.bottom, \.top, .minY, .maxY)
        place.origin.x += across?.move ?? 0
        place.origin.y += along?.move ?? 0
        // Not on top of a widget for the sake of a straight line.
        guard !widgets.contains(where: { $0.intersects(place) }) || widgets.contains(where: { $0.intersects(card) }) else { return }
        self.card = place
        for guide in (across?.guides ?? []) + (along?.guides ?? []) { guides += [guide, Guide(edge: guide.edge, of: place)] }
    }

    /// The nearest free place beside a widget, on the grid that starts at that widget.
    static func slot(for card: NSRect, among widgets: [NSRect], in room: NSRect, reach: Double) -> NSRect? {
        let gap = Widgets.gap, cell = Arrangement.height + gap
        /// The value nearest to `now` that is a whole number of cells away from `start`.
        func onGrid(_ now: Double, from start: Double) -> Double { start + ((now - start) / cell).rounded() * cell }
        var slots: [NSRect] = []
        for widget in widgets {
            // By either edge; the two differ for a card that has another size.
            let ys = [onGrid(card.minY, from: widget.minY), onGrid(card.maxY, from: widget.maxY) - card.height]
            let xs = [onGrid(card.minX, from: widget.minX), onGrid(card.maxX, from: widget.maxX) - card.width]
            let beside = [widget.maxX + gap, widget.minX - gap - card.width].flatMap { x in ys.map { NSPoint(x: x, y: $0) } }
            let stacked = [widget.maxY + gap, widget.minY - gap - card.height].flatMap { y in xs.map { NSPoint(x: $0, y: y) } }
            slots += (beside + stacked).map { NSRect(origin: $0, size: card.size) }.filter(widget.insetBy(dx: -gap - 1, dy: -gap - 1).intersects)
        }
        func distance(_ slot: NSRect) -> Double { hypot(slot.minX - card.minX, slot.minY - card.minY) }
        return slots.filter { slot in
            distance(slot) <= reach && room.insetBy(dx: -1, dy: -1).contains(slot)
                && !widgets.contains { $0.insetBy(dx: 1 - gap, dy: 1 - gap).intersects(slot) }
        }.min { distance($0) < distance($1) }
    }
}

private extension NSRect {
    var left: Double { minX }
    var right: Double { maxX }
    var bottom: Double { minY }
    var top: Double { maxY }
}

/// Shows where the card will land: an outline beside a widget, or thin lines along the edges that meet.
private final class LandingMark {
    private let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    private let line = 3.0, offset = 3.5, ink = NSColor.white.withAlphaComponent(0.42).cgColor
    private var landing: Landing?

    init(under card: NSWindow) {
        panel.makeClear()
        panel.ignoresMouseEvents = true
        panel.collectionBehavior = card.collectionBehavior
        panel.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
        panel.contentView?.wantsLayer = true
        panel.alphaValue = 0
    }

    func show(_ landing: Landing?, radius: Double) {
        let landing = landing.flatMap { $0.isSlot || !$0.guides.isEmpty ? $0 : nil }
        guard landing != self.landing else { return }
        self.landing = landing
        guard let landing else { return fade(to: 0) }
        // The lines reach a little further than what they belong to and fade there.
        let strips = landing.guides.map { guide -> NSRect in
            let of = guide.of, half = line / 2, reach = 18.0
            switch guide.edge {
            case .minX: return NSRect(x: of.minX - offset - half, y: of.minY - reach, width: line, height: of.height + reach * 2)
            case .maxX: return NSRect(x: of.maxX + offset - half, y: of.minY - reach, width: line, height: of.height + reach * 2)
            case .minY: return NSRect(x: of.minX - reach, y: of.minY - offset - half, width: of.width + reach * 2, height: line)
            default: return NSRect(x: of.minX - reach, y: of.maxY + offset - half, width: of.width + reach * 2, height: line)
            }
        }
        let outline = landing.card.insetBy(dx: -offset - line / 2, dy: -offset - line / 2)
        let frame = (landing.isSlot ? [outline] : strips).reduce(NSRect.null) { $0.union($1) }
        panel.setFrame(frame, display: false)
        let layers: [CALayer] = landing.isSlot ? [{
            let ring = CALayer()
            ring.frame = NSRect(origin: .zero, size: frame.size)
            ring.cornerRadius = radius + offset + line / 2
            ring.cornerCurve = .continuous
            ring.borderWidth = line
            ring.borderColor = ink
            return ring
        }()] : strips.map { strip in
            let mark = CAGradientLayer(), fade = 36 / max(strip.width, strip.height)
            mark.frame = strip.offsetBy(dx: -frame.minX, dy: -frame.minY)
            mark.colors = [ink.copy(alpha: 0)!, ink, ink, ink.copy(alpha: 0)!]
            mark.locations = [0, NSNumber(value: fade), NSNumber(value: 1 - fade), 1]
            (mark.startPoint, mark.endPoint) = strip.width > strip.height
                ? (CGPoint(x: 0, y: 0.5), CGPoint(x: 1, y: 0.5)) : (CGPoint(x: 0.5, y: 0), CGPoint(x: 0.5, y: 1))
            return mark
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        panel.contentView?.layer?.sublayers = layers
        CATransaction.commit()
        panel.orderFrontRegardless()
        fade(to: 1)
    }

    private func fade(to alpha: Double) {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.12
            panel.animator().alphaValue = alpha
        }
    }

    func close() {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.12
            panel.animator().alphaValue = 0
        } completionHandler: { [panel] in panel.orderOut(nil) }
    }
}

/// Moves the card with the pointer, over everything else, and shows where it will land.
final class Carry {
    private let panel: GlassPanel, start: NSPoint, grip: NSPoint, widgets: [NSRect]
    private var landing: Landing?, mark: LandingMark?
    private(set) var hasMoved = false
    private var sense: ShakeSense
    var onShake: () -> Void = {}

    init?(_ window: NSWindow?) {
        guard let panel = window as? GlassPanel else { return nil }
        self.panel = panel
        panel.stopSliding()
        start = GlassPanel.corner(of: panel)
        grip = NSEvent.mouseLocation
        sense = ShakeSense(NSEvent.mouseLocation.x)
        widgets = Widgets.frames()
    }

    func follow(_ event: NSEvent) {
        let mouse = NSEvent.mouseLocation
        guard hasMoved || hypot(mouse.x - grip.x, mouse.y - grip.y) >= 3 else { return }
        if !hasMoved {
            hasMoved = true
            panel.level = NSWindow.Level(rawValue: 22)
            mark = LandingMark(under: panel)
        }
        // The event knows where the hand was, even if it comes late.
        if sense.moved(to: event.cgEvent.map { Double($0.location.x) } ?? mouse.x, at: event.timestamp) { onShake() }
        let corner = NSPoint(x: start.x + mouse.x - grip.x, y: start.y + mouse.y - grip.y)
        panel.place(at: corner)
        // Command leaves the card exactly where it is put, as with the system's widgets.
        let screen = NSScreen.screens.first { $0.frame.contains(mouse) }
        landing = event.modifierFlags.contains(.command) ? nil : screen.map { screen in
            let size = panel.view.closedSize
            return Landing(
                NSRect(x: corner.x, y: corner.y - size.height, width: size.width, height: size.height),
                among: widgets.filter(screen.frame.intersects), in: screen.visibleFrame
            )
        }
        mark?.show(landing, radius: Metrics.radius * panel.view.zoom)
    }

    func drop(then done: @escaping () -> Void) {
        mark?.close()
        UserDefaults.standard.set(landing == nil, forKey: "cardIsLoose")
        let corner = landing.map { NSPoint(x: $0.card.minX, y: $0.card.maxY) } ?? GlassPanel.corner(of: panel)
        panel.slide(to: corner, then: done)
    }

    func goBack(then done: @escaping () -> Void) {
        mark?.close()
        panel.slide(to: start, then: done)
    }
}

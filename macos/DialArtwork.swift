import AppKit

struct Tint {
    let from: (Double, Double, Double)
    let to: (Double, Double, Double)

    func color(_ t: Double) -> NSColor {
        NSColor(
            srgbRed: from.0 + (to.0 - from.0) * t, green: from.1 + (to.1 - from.1) * t,
            blue: from.2 + (to.2 - from.2) * t, alpha: 1
        )
    }

    /// The inner ring is the lighter color throughout, so the two never read as one.
    var inner: Tint {
        let light = (to.0 * 0.88 + 0.12, to.1 * 0.88 + 0.12, to.2 * 0.88 + 0.12)
        return Tint(from: light, to: light)
    }

    static let red = Tint(from: (1, 0.15, 0.22), to: (1, 0.5, 0.48))

    /// Each provider runs from its deep color to a lighter one at the leading mark.
    static func of(_ id: String) -> Tint {
        switch id {
        case "codex": return Tint(from: (0.18, 0.55, 1), to: (0.56, 0.89, 1))
        case "claude": return Tint(from: (1, 0.35, 0.18), to: (1, 0.75, 0.54))
        default: return Tint(from: (0.54, 0.30, 1), to: (0.88, 0.72, 1))
        }
    }
}

/// Logos in white with their shadow already in them, so a moving ring does not blur one every frame.
private let marks: [String: NSImage] = Dictionary(uniqueKeysWithValues: ["codex", "claude", "antigravity"].compactMap { id in
    guard let url = Bundle.main.url(forResource: id, withExtension: "svg"), let image = NSImage(contentsOf: url) else { return nil }
    let white = NSImage(size: image.size, flipped: false) { rect in
        image.draw(in: rect)
        NSColor.white.set()
        rect.fill(using: .sourceAtop)
        return true
    }
    return (id, NSImage(size: NSSize(width: 36, height: 36), flipped: false) { rect in
        withShadow { white.draw(in: rect.insetBy(dx: 4.5, dy: 4.5)) }
        // Once more, or thin strokes turn gray at this size.
        white.draw(in: rect.insetBy(dx: 4.5, dy: 4.5))
        return true
    })
})

func recacheDialMarks() { marks.values.forEach { $0.recache() } }

/// `size` is the logo itself, without the margin for its shadow.
func drawLogo(_ id: String, center: NSPoint, size: Double, opacity: Double = 1) {
    let side = size * 36 / 27
    marks[id]?.draw(
        in: NSRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side),
        from: .zero, operation: .sourceOver, fraction: opacity, respectFlipped: true, hints: nil
    )
}

/// White text and marks carry their own soft shadow, so the glass behind needs no extra tint.
func withShadow(_ draw: () -> Void) {
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = NSColor.black.withAlphaComponent(0.34)
    shadow.shadowBlurRadius = 4
    shadow.shadowOffset = NSSize(width: 0, height: -1)
    shadow.set()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

/// A figure with a smaller percent sign, centered as one. Its outlines come from one font size and are scaled from there:
/// a dial on the move asks for a new size every frame, and the system would keep a font for each of them.
func figure(_ value: String, center: NSPoint, size: Double, opacity: Double) {
    let full = 32.0, font = NSFont.monospacedDigitSystemFont(ofSize: full, weight: .bold)
    let line = NSMutableAttributedString(string: value, attributes: [.font: font])
    if value.hasSuffix("%") {
        let small = NSFont.systemFont(ofSize: full * 0.5, weight: .bold)
        line.addAttribute(.font, value: small, range: NSRange(location: line.length - 1, length: 1))
    }
    let bounds = line.size()
    withShadow {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.translateBy(x: center.x, y: center.y)
        context.scaleBy(x: size / full, y: -size / full)
        context.translateBy(x: -bounds.width / 2, y: bounds.height / 2 - font.ascender)
        for run in CTLineGetGlyphRuns(CTLineCreateWithAttributedString(line)) as! [CTRun] {
            let count = CTRunGetGlyphCount(run), all = CFRange(location: 0, length: count)
            var glyphs = [CGGlyph](repeating: 0, count: count), places = [CGPoint](repeating: .zero, count: count)
            CTRunGetGlyphs(run, all, &glyphs)
            CTRunGetPositions(run, all, &places)
            let face = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName] as! CTFont
            for (glyph, place) in zip(glyphs, places) {
                var move = CGAffineTransform(translationX: place.x, y: place.y)
                if let outline = CTFontCreatePathForGlyph(face, glyph, &move) { context.addPath(outline) }
            }
            NSColor.white.withAlphaComponent(CTFontGetSize(face) < full ? 0.8 * opacity : opacity).setFill()
            context.fillPath()
        }
    }
}

/// `lit` may end between two marks: the leading one then fades in, which keeps a moving ring smooth.
func drawRing(_ ring: Ring, center: NSPoint, lit: Double, opening: Double, tint: Tint, isLow: Bool, look: Festival, glow: Glow) {
    let count = 72, unlit = NSBezierPath(), clear = 0.3
    // What is used up stays in the provider's light color, or the ring turns gray on a gray background.
    let pale = tint.inner.color(0).blended(withFraction: 0.35, of: .white) ?? .white
    unlit.lineWidth = 1.5
    unlit.lineCapStyle = .round
    for index in 0..<count {
        let share = min(1, max(0, lit - Double(index)))
        let lead = lit > 0 ? max(0, 1 - abs(Double(index) - (lit - 1))) : 0
        let mark = look.mark(index, on: ring, opening: opening, lead: lead, phase: glow.partyPhase, strength: glow.party)
        guard mark.opacity > 0.01 else { continue }
        let start = NSPoint(x: center.x + mark.inner.x, y: center.y + mark.inner.y)
        let end = NSPoint(x: center.x + mark.outer.x, y: center.y + mark.outer.y)
        let light = glow.searchLight(index)
        if share == 0, light == 0, mark.opacity == 1 {
            unlit.move(to: start)
            unlit.line(to: end)
            continue
        }
        var color = pale
        var opacity = clear + (1 - clear) * share
        if share > 0 {
            color = isLow ? tint.color(0) : look.color(index).map(NSColor.init(hex:)) ?? tint.color(min(1, Double(index) / max(1, lit - 1)) * 0.75)
            let party = look.glow(index, phase: glow.partyPhase, strength: glow.party)
            let bright = max(party, light, isLow ? glow.warning : 0, glow.flash) * 0.7
            if bright > 0 { color = color.blended(withFraction: bright, of: .white) ?? color }
        } else {
            opacity += 0.5 * light
        }
        let path = NSBezierPath()
        path.move(to: start)
        path.line(to: end)
        path.lineWidth = 1.5 + 0.55 * share
        path.lineCapStyle = .round
        color.withAlphaComponent(opacity * mark.opacity).setStroke()
        path.stroke()
    }
    pale.withAlphaComponent(clear).setStroke()
    unlit.stroke()
}

/// What makes the glass look lit rather than gray: each provider's light behind its dial, a deep blue where none of them
/// reaches, a sheen from above, and a rim that catches it. The dial whose detail is open spreads its light over the card.
final class LightView: NSView {
    private var lights: [String: CAGradientLayer] = [:]
    private let depth = CAGradientLayer(), sheen = CAGradientLayer(), rim = CAGradientLayer(), edge = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        guard let layer else { return }
        layer.masksToBounds = true
        layer.cornerCurve = .continuous
        func fill(_ gradient: CAGradientLayer, _ colors: [(NSColor, Double)], at places: [NSNumber]) {
            gradient.colors = colors.map { $0.0.withAlphaComponent($0.1).cgColor }
            gradient.locations = places
            // From the top left corner down.
            gradient.startPoint = CGPoint(x: 0.3, y: 1)
            gradient.endPoint = CGPoint(x: 0.7, y: 0)
        }
        fill(depth, [(NSColor(hex: 0x3A57E8), 0.16), (NSColor(hex: 0x2A2FA8), 0.3)], at: [0, 1])
        fill(sheen, [(.white, 0.16), (.white, 0.04), (.white, 0)], at: [0, 0.3, 0.55])
        fill(rim, [(.white, 0.6), (.white, 0.16), (.white, 0.1), (.white, 0.3)], at: [0, 0.35, 0.7, 1])
        edge.cornerCurve = .continuous
        edge.borderColor = NSColor.black.cgColor
        rim.mask = edge
        for (order, part) in [depth, sheen, rim].enumerated() {
            part.zPosition = Double(order == 0 ? -1 : order)
            layer.addSublayer(part)
        }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// `spread` is how far the detail of `open` has come out.
    func show(
        _ dials: [(spot: Spot, provider: String, strength: Double)], open: String?, spread: Double, size: NSSize, zoom: Double
    ) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let card = CGRect(x: 0, y: 0, width: size.width * zoom, height: size.height * zoom)
        for part in [depth, sheen, rim, edge] where part.frame != card { part.frame = card }
        layer?.cornerRadius = Metrics.radius * zoom
        edge.cornerRadius = Metrics.radius * zoom
        edge.borderWidth = 1
        for (id, light) in lights where !dials.contains(where: { $0.provider == id }) {
            light.removeFromSuperlayer()
            lights[id] = nil
        }
        for dial in dials {
            let light = lights[dial.provider] ?? add(dial.provider), wide = dial.provider == open ? spread : 0
            let reach = 80 + 75 * dial.spot.scale, across = reach + (size.width * 0.75 - reach) * wide
            let down = reach + (size.height * 0.95 - reach) * wide
            let x = dial.spot.x + (size.width / 2 - dial.spot.x) * wide * 0.35, y = dial.spot.y + (size.height * 0.55 - dial.spot.y) * wide
            light.bounds = CGRect(x: 0, y: 0, width: across * 2 * zoom, height: down * 2 * zoom)
            light.position = CGPoint(x: x * zoom, y: (size.height - y) * zoom)
            light.opacity = Float(dial.strength * (dial.provider == open ? 1 : 1 - 0.5 * spread))
        }
        CATransaction.commit()
    }

    private func add(_ provider: String) -> CAGradientLayer {
        let light = CAGradientLayer(), color = Tint.of(provider).color(0)
        light.type = .radial
        light.colors = [0.46, 0.3, 0.1, 0].map { color.withAlphaComponent($0).cgColor }
        light.locations = [0, 0.4, 0.75, 1]
        light.startPoint = CGPoint(x: 0.5, y: 0.5)
        light.endPoint = CGPoint(x: 1, y: 1)
        layer?.addSublayer(light)
        lights[provider] = light
        return light
    }
}

extension NSColor {
    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

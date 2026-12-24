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

/// A figure with a smaller percent sign, centered as one.
func figure(_ value: String, center: NSPoint, size: Double, opacity: Double) {
    let isPercent = value.hasSuffix("%")
    let line = NSMutableAttributedString(string: value, attributes: [
        .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: .semibold),
        .foregroundColor: NSColor.white.withAlphaComponent(opacity),
    ])
    if isPercent {
        line.addAttributes([
            .font: NSFont.systemFont(ofSize: size * 0.52, weight: .semibold),
            .foregroundColor: NSColor.white.withAlphaComponent(0.8 * opacity),
        ], range: NSRange(location: line.length - 1, length: 1))
    }
    let bounds = line.size()
    withShadow { line.draw(at: NSPoint(x: center.x - bounds.width / 2, y: center.y - bounds.height / 2)) }
}

/// `lit` may end between two marks: the leading one then fades in, which keeps a moving ring smooth.
func drawRing(_ ring: Ring, center: NSPoint, lit: Double, opening: Double, tint: Tint, isLow: Bool, look: Festival, glow: Glow) {
    let count = 72, unlit = NSBezierPath(), clear = 0.34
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
        var color = NSColor.white
        var opacity = clear + (1 - clear) * share
        if share > 0 {
            color = isLow ? tint.color(0) : look.color(index).map(NSColor.init(hex:)) ?? tint.color(min(1, Double(index) / max(1, lit - 1)) * 0.75)
            let party = look.glow(index, phase: glow.partyPhase, strength: glow.party)
            let bright = max(party, light, isLow ? glow.warning : 0, glow.flash) * 0.7
            if bright > 0 { color = color.blended(withFraction: bright, of: .white) ?? color }
            if party < 0 { opacity *= 1 + party * 0.75 }
        } else {
            opacity += 0.5 * light
        }
        let path = NSBezierPath()
        path.move(to: start)
        path.line(to: end)
        path.lineWidth = 1.5 + 0.4 * share
        path.lineCapStyle = .round
        color.withAlphaComponent(opacity * mark.opacity).setStroke()
        path.stroke()
    }
    NSColor.white.withAlphaComponent(clear).setStroke()
    unlit.stroke()
}

extension NSColor {
    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

func dialArtwork(_ dial: Dial, look: Festival, gauge: Bool = false) -> NSImage {
    NSImage(size: NSSize(width: 112, height: gauge ? 82 : 112), flipped: true) { rect in
        let center = CGPoint(x: rect.midX, y: gauge ? 57 : rect.midY)
        for (index, hand) in dial.hands.enumerated() {
            let outer = index == dial.hands.count - 1
            let remaining = hand.remaining ?? 0
            let lit = remaining > 0 ? min(72, max(1, Int((remaining * 0.72).rounded()))) : 0
            let low = remaining <= 10
            let tint = Tint.of(dial.provider)
            drawRing(outer ? .outer : .inner, center: center, lit: Double(lit), opening: gauge ? 1 : 0,
                     tint: low ? .red : outer ? tint : tint.inner, isLow: low, look: look, glow: Glow())
        }
        drawLogo(dial.provider, center: CGPoint(x: center.x, y: center.y - 13), size: 13)
        figure(dial.tightest.value, center: CGPoint(x: center.x, y: center.y + 7), size: 26, opacity: 1)
        return true
    }
}

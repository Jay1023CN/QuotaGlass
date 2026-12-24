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

/// `size` is the logo itself, without the margin for its shadow.
private func drawLogo(_ id: String, center: NSPoint, size: Double, opacity: Double = 1) {
    let side = size * 36 / 27
    marks[id]?.draw(
        in: NSRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side),
        from: .zero, operation: .sourceOver, fraction: opacity, respectFlipped: true, hints: nil
    )
}

/// White text and marks carry their own soft shadow, so the glass behind needs no extra tint.
private func withShadow(_ draw: () -> Void) {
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
private func figure(_ value: String, center: NSPoint, size: Double, opacity: Double) {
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

private extension NSColor {
    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

/// The panel's 72 marks at rest. The widget redraws only when WidgetKit supplies a new entry.
private func drawRing(_ ring: Ring, center: CGPoint, lit: Int, tint: Tint, low: Bool, look: Festival) {
    let unlit = NSBezierPath()
    unlit.lineWidth = 1.5
    unlit.lineCapStyle = .round
    for index in 0..<72 {
        guard let mark = look.mark(index, on: ring, lead: index == lit - 1 ? 1 : 0) else { continue }
        let start = CGPoint(x: center.x + mark.inner.x, y: center.y + mark.inner.y)
        let end = CGPoint(x: center.x + mark.outer.x, y: center.y + mark.outer.y)
        let active = index < lit
        let path = active ? NSBezierPath() : unlit
        path.move(to: start)
        path.line(to: end)
        if active {
            path.lineWidth = 1.9
            path.lineCapStyle = .round
            let color = low ? tint.color(0) : look.color(index).map(NSColor.init(hex:))
                ?? tint.color(Double(index) / Double(max(1, lit - 1)) * 0.75)
            color.setStroke()
            path.stroke()
        }
    }
    NSColor.white.withAlphaComponent(0.34).setStroke()
    unlit.stroke()
}

func dialArtwork(_ dial: Dial, look: Festival) -> NSImage {
    NSImage(size: NSSize(width: 112, height: 112), flipped: true) { rect in
        let center = CGPoint(x: rect.midX, y: rect.midY)
        for (index, hand) in dial.hands.enumerated() {
            let outer = index == dial.hands.count - 1
            let remaining = hand.remaining ?? 0
            let lit = remaining > 0 ? min(72, max(1, Int((remaining * 0.72).rounded()))) : 0
            let low = remaining <= 10
            let tint = Tint.of(dial.provider)
            drawRing(outer ? .outer : .inner, center: center, lit: lit,
                     tint: low ? .red : outer ? tint : tint.inner, low: low, look: look)
        }
        drawLogo(dial.provider, center: CGPoint(x: center.x, y: center.y - 13), size: 13)
        figure(dial.tightest.value, center: CGPoint(x: center.x, y: center.y + 7), size: 24, opacity: 1)
        return true
    }
}

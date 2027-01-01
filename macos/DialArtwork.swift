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

    /// What a provider throws on the glass: deeper than its marks, or they would sink into their own light.
    static func light(_ id: String) -> NSColor {
        switch id {
        case "codex": return NSColor(srgbRed: 0.18, green: 0.55, blue: 1, alpha: 1)
        case "claude": return NSColor(srgbRed: 1, green: 0.35, blue: 0.18, alpha: 1)
        case "gemini": return NSColor(srgbRed: 0.06, green: 0.55, blue: 0.61, alpha: 1)
        default: return NSColor(srgbRed: 0.54, green: 0.30, blue: 1, alpha: 1)
        }
    }

    static let red = Tint(from: (1, 0.15, 0.22), to: (1, 0.5, 0.48))

    /// Each provider runs from its deep color to a lighter one at the leading mark.
    static func of(_ id: String) -> Tint {
        switch id {
        case "codex": return Tint(from: (0.42, 0.76, 1), to: (0.68, 0.96, 1))
        case "claude": return Tint(from: (1, 0.45, 0.24), to: (1, 0.79, 0.56))
        case "gemini": return Tint(from: (0.22, 0.70, 0.76), to: (0.55, 0.92, 0.95))
        default: return Tint(from: (0.70, 0.50, 1), to: (0.93, 0.80, 1))
        }
    }
}

/// Logos in white with their shadow already in them, so a moving ring does not blur one every frame.
private let marks: [String: NSImage] = Dictionary(uniqueKeysWithValues: ["codex", "claude", "antigravity", "gemini"].compactMap { id in
    guard let url = Bundle.main.url(forResource: id, withExtension: "svg"), let image = NSImage(contentsOf: url) else { return nil }
    let white = NSImage(size: image.size, flipped: false) { rect in
        image.draw(in: rect)
        NSColor.paper.set()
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
    shadow.shadowColor = NSColor.ink.withAlphaComponent(0.39)
    shadow.shadowBlurRadius = 3
    shadow.shadowOffset = NSSize(width: 0, height: -1)
    shadow.set()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

/// A figure with a smaller percent sign, centered as one. Its outlines come from one font size and are scaled from there:
/// a dial on the move asks for a new size every frame, and the system would keep a font for each of them.
func figure(_ value: String, center: NSPoint, size: Double, color: NSColor = .paper, opacity: Double) {
    let full = 32.0, font = Lettering.font(full, .bold, isEven: false)
    let line = NSMutableAttributedString(string: value, attributes: [.font: font])
    if value.hasSuffix("%") {
        let small = Lettering.font(full * 0.5, .semibold)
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
            color.withAlphaComponent(CTFontGetSize(face) < full ? 0.8 * opacity : opacity).setFill()
            context.fillPath()
        }
    }
}

/// `lit` may end between two marks: the leading one then fades in, which keeps a moving ring smooth.
func drawRing(_ ring: Ring, center: NSPoint, lit: Double, opening: Double, tint: Tint, isLow: Bool, look: Festival, glow: Glow) {
    let count = 72, unlit = NSBezierPath(), clear = 0.25, isOuter = ring.radius == Ring.outer.radius
    // What is used up stays in the provider's light color, or the ring turns gray on a gray background.
    let pale = tint.inner.color(0).paler(0.35)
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
            color = tint.color(isLow ? 0 : min(1, Double(index) / max(1, lit - 1)) * 0.75)
            let party = look.glow(index, phase: glow.partyPhase, strength: glow.party)
            let bright = max(party, light, isLow ? glow.warning : 0, glow.flash) * 0.7
            if bright > 0 { color = color.paler(bright) }
        } else {
            opacity += 0.5 * light
        }
        let path = NSBezierPath()
        path.move(to: start)
        path.line(to: end)
        path.lineCapStyle = .round
        if share > 0, isOuter {
            // A close glow. The inner ring's marks stand too near each other for one.
            path.lineWidth = 5.2
            color.withAlphaComponent(0.16 * share * mark.opacity).setStroke()
            path.stroke()
        }
        path.lineWidth = 1.5 + (isOuter ? 0.9 : 0.7) * share
        color.withAlphaComponent(opacity * mark.opacity).setStroke()
        path.stroke()
    }
    pale.withAlphaComponent(clear).setStroke()
    unlit.stroke()
}

/// A slim two-tone needle follows the very same ring/gauge geometry as
/// the quota ticks. Pick the nearest visible tick if marks merge in a gauge.
func drawPlanMarker(_ ring: Ring, reserve: Double, pressure: Bool, opening: Double, look: Festival, phase: Double) {
    let target = min(71,max(0,Int((reserve*0.72).rounded())))
    for step in 0..<72 {
      for index in [target-step,target+step] where (0..<72).contains(index) {
        let mark=look.mark(index,on:ring,opening:opening,lead:0,phase:phase,strength:0)
        guard mark.opacity>0.6 else { continue }
        let dx=mark.outer.x-mark.inner.x, dy=mark.outer.y-mark.inner.y
        let length=hypot(dx,dy)
        guard length>0 else { continue }
        let path=NSBezierPath()
        // Clearly longer than the marks, set apart by a soft shade instead of an outline.
        path.move(to: NSPoint(x:mark.outer.x-dx/length*8.5,y:mark.outer.y-dy/length*8.5))
        path.line(to: NSPoint(x:mark.outer.x+dx/length*3.5,y:mark.outer.y+dy/length*3.5))
        path.lineCapStyle = .round
        for (width, shade) in [(4.4, 0.30), (3.2, 0.35)] { path.lineWidth=width; NSColor.ink.withAlphaComponent(shade).setStroke(); path.stroke() }
        path.lineWidth=1.9;(pressure ? NSColor(hex:0xFF514A) : .paper).setStroke();path.stroke()
        return
      }
    }
}

/// What a festival adds around the outer ring. `age` is the time since it began to dress up: the light goes round and
/// leaves things hanging behind it. All of it keeps its place when the ring unrolls into a gauge.
func drawFestival(_ look: Festival, opening: Double, age: Double) {
    let radius = Ring.outer.radius
    func place(_ turn: Double, _ reach: Double) -> NSPoint { NSPoint(x: reach * sin(turn), y: -reach * cos(turn)) }
    if look.hasSnow {
        // One drift on the upper half, deepest at the top, with a soft uneven edge.
        let grown = min(1, max(0, (age - 0.3) / 1.5)), end = 1.12, steps = 80
        let turns = (0...steps).map { (Double($0) / Double(steps) * 2 - 1) * end }
        let drift = NSBezierPath()
        drift.move(to: place(-end, radius - 0.6))
        for turn in turns {
            let swell = 1 + 0.1 * sin(turn * 7 + 1) + 0.08 * sin(turn * 15)
            drift.line(to: place(turn, radius - 0.6 + 5.4 * pow(max(0, cos(turn / end * .pi / 2)), 0.85) * swell * grown))
        }
        for turn in turns.reversed() {
            let drip = max(0, sin(turn * 23)) * 1.6 * max(0, cos(turn / end * .pi / 2))
            drift.line(to: place(turn, radius - 0.6 - drip * grown))
        }
        drift.close()
        drift.lineJoinStyle = .round
        drift.lineWidth = 1.2
        // Cool in the shade underneath, white where the light falls.
        let whole = min(1, grown * 3)
        NSColor(hex: 0xBFD4F6).withAlphaComponent(whole).set()
        drift.fill()
        drift.stroke()
        NSGraphicsContext.saveGraphicsState()
        drift.addClip()
        drift.transform(using: AffineTransform(translationByX: 0, byY: -1.3))
        NSColor.paper.withAlphaComponent(whole).set()
        drift.fill()
        drift.stroke()
        NSGraphicsContext.restoreGraphicsState()
    }
    // What is drawn has its own colors.
    func color(_ step: Int) -> NSColor { look.palette.isEmpty ? .paper : NSColor(hex: look.palette[step % look.palette.count]) }
    if let charm = look.hangs {
        for step in 0..<8 where step > 0 || look.crown == nil {
            let share = Double(step) / 8, size = min(1, max(0, (age * 40 - share * 72) / 8))
            // The open bottom of a gauge has nothing to hang on.
            let opacity = abs(step - 4) < 2 ? 1 - min(1, opening * 3) : 1
            guard size > 0, opacity > 0 else { continue }
            drawCharm(
                charm, at: place(share * 2 * .pi, radius + (look.hasSnow && abs(step - 4) == 3 ? 7.5 : 5.5)), size: 2.9 * size, turn: 0,
                color: color(step), opacity: opacity, seed: step
            )
        }
    }
    let shown = min(1, max(0, (age - 0.2) * 3))
    guard let crown = look.crown, shown > 0 else { return }
    color(0).setFill()
    switch crown {
    case .star:
        star(at: place(0, radius + (look.hasSnow ? 8.5 : 6)), points: 5, outer: 6.6 * shown, inner: 2.9 * shown).fill()
    case .ears:
        for side in [-1.0, 1] {
            // They stand up straight, like a cat's.
            let ear = NSBezierPath(), inside = place(side * 0.32, radius + 0.5), outside = place(side * 0.92, radius + 0.5)
            let tip = NSPoint(x: side * 36, y: inside.y - 15 * shown)
            ear.move(to: inside)
            ear.curve(to: tip, controlPoint1: NSPoint(x: side * 23, y: inside.y - 3 * shown), controlPoint2: NSPoint(x: side * 31, y: tip.y + 5))
            ear.curve(to: outside, controlPoint1: NSPoint(x: side * 40, y: tip.y + 7), controlPoint2: NSPoint(x: side * 42.5, y: outside.y - 9))
            ear.appendArc(
                withCenter: .zero, radius: radius + 0.5, startAngle: side * 0.92 * 180 / .pi - 90, endAngle: side * 0.32 * 180 / .pi - 90,
                clockwise: side > 0
            )
            ear.close()
            color(0).setFill()
            ear.fill()
            // The inside of the ear, lighter and a little lower.
            let middle = NSPoint(x: side * 32.5, y: inside.y - 1)
            var smaller = AffineTransform(translationByX: middle.x, byY: middle.y)
            smaller.scale(0.5)
            smaller.translate(x: -middle.x, y: -middle.y)
            ear.transform(using: smaller)
            NSColor(hex: 0xFFD3A1).withAlphaComponent(0.9).setFill()
            ear.fill()
        }
    case .drawn(let day):
        guard let crown = Drawing.of(day).first else { return }
        crown.draw(at: place(0, radius), scale: shown, turn: 0, opacity: 1)
    case .moon:
        let radius = 5.8 * shown, moon = NSBezierPath(), center = place(.pi / 4, Ring.outer.radius + 6.5)
        moon.appendArc(withCenter: .zero, radius: radius, startAngle: 50, endAngle: 310, clockwise: false)
        moon.appendArc(
            withCenter: NSPoint(x: radius * 0.8, y: 0), radius: radius * 0.78, startAngle: 259, endAngle: 101, clockwise: true
        )
        moon.close()
        var tilt = AffineTransform(translationByX: center.x, byY: center.y)
        tilt.rotate(byDegrees: -28)
        moon.transform(using: tilt)
        moon.fill()
    }
}

private func star(at center: NSPoint, points: Int, outer: Double, inner: Double, turn: Double = 0) -> NSBezierPath {
    let path = NSBezierPath()
    for corner in 0..<points * 2 {
        let angle = turn + Double(corner) * .pi / Double(points), reach = corner % 2 == 0 ? outer : inner
        let point = NSPoint(x: center.x + reach * sin(angle), y: center.y - reach * cos(angle))
        if corner == 0 { path.move(to: point) } else { path.line(to: point) }
    }
    path.close()
    path.lineJoinStyle = .round
    return path
}

/// One of the drawings in `drawingText`: filled shapes and lines, one over the other, in points with y pointing down.
struct Drawing {
    private struct Layer { let color: NSColor, path: NSBezierPath }
    private var layers: [Layer] = []

    /// What stands on the ring that day, and then what hangs around it. See `docs/art`.
    static func of(_ day: String) -> [Drawing] { all[day] ?? [] }

    private static let all: [String: [Drawing]] = {
        var days: [String: [Drawing]] = [:], day = ""
        for line in drawingText.split(separator: "\n") {
            if line.hasPrefix("@") {
                day = String(line.dropFirst())
                days[day] = []
            } else if line == "-" {
                days[day]?.append(Drawing())
            } else if let layer = layer(line), let last = days[day]?.indices.last {
                days[day]?[last].layers.append(layer)
            }
        }
        return days
    }()

    private static func layer(_ line: Substring) -> Layer? {
        let words = line.split(separator: " ")
        guard words.count > 3, let hex = Int(words[0], radix: 16), let width = Double(words[1]) else { return nil }
        let path = NSBezierPath()
        var next = 2
        func point() -> NSPoint {
            defer { next += 2 }
            guard next + 1 < words.count, let x = Double(words[next]), let y = Double(words[next + 1]) else { return .zero }
            return NSPoint(x: x, y: y)
        }
        while next < words.count {
            next += 1
            switch words[next - 1] {
            case "M": path.move(to: point())
            case "L": path.line(to: point())
            case "C":
                let first = point(), second = point()
                path.curve(to: point(), controlPoint1: first, controlPoint2: second)
            case "O":
                let center = point(), reach = point()
                path.appendOval(in: NSRect(x: center.x - reach.x, y: center.y - reach.y, width: reach.x * 2, height: reach.y * 2))
            default: path.close()
            }
        }
        path.lineWidth = width
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        return Layer(color: NSColor(hex: hex), path: path)
    }

    func draw(at place: NSPoint, scale: Double, turn: Double, opacity: Double) {
        guard scale > 0, let context = NSGraphicsContext.current?.cgContext else { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.translateBy(x: place.x, y: place.y)
        context.rotate(by: turn)
        context.scaleBy(x: scale, y: scale)
        for layer in layers {
            let color = layer.color.withAlphaComponent(opacity)
            if layer.path.lineWidth > 0 {
                color.setStroke()
                layer.path.stroke()
            } else {
                color.setFill()
                layer.path.fill()
            }
        }
    }
}

/// `size` is about half its height, with y pointing down.
func drawCharm(_ charm: Festival.Charm, at center: NSPoint, size: Double, turn: Double, color: NSColor, opacity: Double, seed: Int) {
    color.withAlphaComponent(opacity).setFill()
    func oval(_ width: Double, _ height: Double) -> NSBezierPath {
        NSBezierPath(ovalIn: NSRect(x: center.x - width, y: center.y - height, width: width * 2, height: height * 2))
    }
    switch charm {
    case .snow:
        oval(size, size).fill()
    case .bulb:
        color.withAlphaComponent(opacity * 0.28).setFill()
        oval(size * 1.75, size * 1.75).fill()
        color.withAlphaComponent(opacity).setFill()
        oval(size, size).fill()
        NSColor.paper.withAlphaComponent(opacity * 0.75).setFill()
        NSBezierPath(ovalIn: NSRect(x: center.x - size * 0.55, y: center.y - size * 0.6, width: size * 0.65, height: size * 0.65)).fill()
    case .glint:
        star(at: center, points: 4, outer: size * 1.8, inner: size * 0.5, turn: turn).fill()
    case .heart:
        let path = NSBezierPath(), x = center.x, y = center.y, s = size * 1.25
        path.move(to: NSPoint(x: x, y: y + s))
        path.curve(to: NSPoint(x: x, y: y - s * 0.45), controlPoint1: NSPoint(x: x - s * 1.7, y: y - s * 0.1), controlPoint2: NSPoint(x: x - s * 0.8, y: y - s * 1.35))
        path.curve(to: NSPoint(x: x, y: y + s), controlPoint1: NSPoint(x: x + s * 0.8, y: y - s * 1.35), controlPoint2: NSPoint(x: x + s * 1.7, y: y - s * 0.1))
        path.fill()
    case .drawn(let day):
        let charms = Drawing.of(day).dropFirst()
        guard !charms.isEmpty else { return }
        charms[1 + seed % charms.count].draw(at: center, scale: size / 2.9, turn: turn, opacity: opacity)
    case .coin:
        // Turning over, it shows its edge.
        oval(size * 1.3 * max(0.18, abs(cos(turn))), size * 1.3).fill()
    case .mark:
        let path = NSBezierPath(), dx = sin(turn) * size * 1.6, dy = -cos(turn) * size * 1.6
        path.move(to: NSPoint(x: center.x - dx, y: center.y - dy))
        path.line(to: NSPoint(x: center.x + dx, y: center.y + dy))
        path.lineWidth = size * 0.9
        path.lineCapStyle = .round
        color.withAlphaComponent(opacity).setStroke()
        path.stroke()
    case .glyphs(let text):
        let letter = String(Array(text)[seed % text.count]) as NSString
        let look: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: size * 4.2, weight: .bold), .foregroundColor: color.withAlphaComponent(opacity),
        ]
        let bounds = letter.size(withAttributes: look)
        letter.draw(at: NSPoint(x: center.x - bounds.width / 2, y: center.y - bounds.height / 2), withAttributes: look)
    }
}

/// What makes the glass look lit rather than gray: each provider's light behind its dial, a deep blue where none of them
/// reaches, a sheen from above, and a rim that catches it. The whole card lies in one provider's light, the same open and
/// closed.
final class LightView: NSView {
    private var lights: [String: CAGradientLayer] = [:]
    private let depth = CAGradientLayer(), sheen = CAGradientLayer(), rim = CAGradientLayer(), edge = CALayer()
    private let pool = CAGradientLayer()
    private var poolColor = ""
    private var hasShown = false
    var backdrop = Backdrop.purple {
        didSet { if backdrop != oldValue { dress() } }
    }
    /// How much blue lies in the glass. Frosted glass brings its own dark and needs none; clear glass does.
    enum Water { case none, shallow, full }
    var water = Water.none {
        didSet { if water != oldValue { dress() } }
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        guard let layer else { return }
        layer.masksToBounds = true
        layer.cornerCurve = .continuous
        edge.cornerCurve = .continuous
        edge.borderColor = NSColor.ink.cgColor
        rim.mask = edge
        Self.shine(pool, .paper, strength: 0)
        for (part, order) in [(depth, -2.0), (pool, -1), (sheen, 1), (rim, 2)] {
            part.zPosition = order
            layer.addSublayer(part)
        }
        dress()
    }

    /// Apply the exact original static property assignment first; only attach
    /// a presentation animation if this card is already visible.
    private func transition(_ layer: CALayer, key: String, apply: () -> Void) {
        let before = layer.presentation()?.value(forKeyPath: key) ?? layer.value(forKeyPath: key)
        layer.removeAnimation(forKey: "theme." + key)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        apply()
        CATransaction.commit()
        guard hasShown, window?.isVisible == true, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let before else { return }
        let motion = CABasicAnimation(keyPath: key)
        motion.fromValue = before
        motion.toValue = layer.value(forKeyPath: key)
        motion.duration = 0.28
        motion.timingFunction = CAMediaTimingFunction(name: .easeOut)
        layer.add(motion, forKey: "theme." + key)
    }

    private func dress() {
        func fill(_ gradient: CAGradientLayer, _ colors: [(NSColor, Double)], at places: [NSNumber]) {
            let next = colors.map { $0.0.withAlphaComponent($0.1).cgColor }
            if gradient.colors as? [CGColor] != next {
                transition(gradient, key: "colors") { gradient.colors = next }
            }
            if gradient.locations != places {
                transition(gradient, key: "locations") { gradient.locations = places }
            }
            // From the top left corner down.
            gradient.startPoint = CGPoint(x: 0.3, y: 1)
            gradient.endPoint = CGPoint(x: 0.7, y: 0)
        }
        fill(sheen, [(.paper, 0.1), (.paper, 0.03), (.paper, 0)], at: [0, 0.3, 0.55])
        if backdrop != .deep {
            switch water {
            case .none: fill(depth, [(NSColor(hex: 0x3A57E8), 0.16), (NSColor(hex: 0x2A2FA8), 0.3)], at: [0, 1])
            case .shallow: fill(depth, [(NSColor(hex: 0x2A2FA8), 0.38), (NSColor(hex: 0x1A1A78), 0.54)], at: [0, 1])
            case .full: fill(depth, [(NSColor(hex: 0x2A2FA8), 0.58), (NSColor(hex: 0x1A1A78), 0.74)], at: [0, 1])
            }
            fill(rim, [(.paper, 0.6), (.paper, 0.16), (.paper, 0.1), (.paper, 0.3)], at: [0, 0.35, 0.7, 1])
        } else {
            switch water {
            case .none: fill(depth, [(NSColor(hex: 0x3450D8), 0.4), (NSColor(hex: 0x1B1F70), 0.6)], at: [0, 1])
            case .shallow: fill(depth, [(NSColor(hex: 0x335EE6), 0.56), (NSColor(hex: 0x2C38B4), 0.68)], at: [0, 1])
            case .full: fill(depth, [(NSColor(hex: 0x335EE6), 0.76), (NSColor(hex: 0x2C38B4), 0.84)], at: [0, 1])
            }
            fill(rim, [(.paper, 0.7), (.paper, 0.1), (.paper, 0.04), (.paper, 0.36)], at: [0, 0.3, 0.75, 1])
        }
        for (id, light) in lights {
            transition(light, key: "colors") { Self.shine(light, Tint.light(id), strength: strength) }
        }
    }

    private var strength: Double { backdrop != .deep ? 0.46 : water == .none ? 0.52 : 0.45 }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Purple turns blue at the far end of the card and blue turns purple. Every other light steps back, or it breaks the
    /// color in two.
    private static let partners = ["antigravity": "codex", "codex": "antigravity"]

    /// `lit` colors the whole card; the deep backdrop has none.
    func show(
        _ dials: [(spot: Spot, provider: String, strength: Double)], lit: String?, size: NSSize, zoom: Double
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
            let light = lights[dial.provider] ?? add(dial.provider), reach = (lit != nil ? 80 + 75 * dial.spot.scale : 64 + 66 * dial.spot.scale) * zoom
            light.bounds = CGRect(x: 0, y: 0, width: reach * 2, height: reach * 2)
            light.position = CGPoint(x: dial.spot.x * zoom, y: (size.height - dial.spot.y) * zoom)
            light.opacity = Float(dial.strength * (lit == nil || lit == dial.provider ? 1 : Self.partners[lit!] == dial.provider ? 0.9 : 0.7))
        }
        let poolOpacity: Float = lit == nil ? 0 : 0.73
        let depthOpacity: Float = lit == nil || water != .none ? 1 : 0.3
        if pool.opacity != poolOpacity { transition(pool, key: "opacity") { pool.opacity = poolOpacity } }
        if depth.opacity != depthOpacity { transition(depth, key: "opacity") { depth.opacity = depthOpacity } }
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            for part in [depth, rim, pool] + Array(lights.values) {
                for key in part.animationKeys() ?? [] where key.hasPrefix("theme.") { part.removeAnimation(forKey: key) }
            }
        }
        if let lit {
            let changed = poolColor != lit
            if changed {
                transition(pool, key: "colors") { Self.shine(pool, Tint.light(lit), strength: 0.85) }
                poolColor = lit
            }
            // Wide, brightest under its dial, or on the right without one, and high enough to reach behind the dials of a
            // closed card too.
            let x = dials.first { $0.provider == lit }?.spot.x ?? size.width * 0.83
            pool.bounds = CGRect(x: 0, y: 0, width: size.width * 1.9 * zoom, height: (size.height * 2 + 140) * zoom)
            let target = CGPoint(x: (x * 0.5 + size.width * 0.25) * zoom, y: size.height * 0.037 * zoom)
            if changed, pool.position != .zero {
                transition(pool, key: "position") { pool.position = target }
            } else { pool.position = target }
        }
        CATransaction.commit()
        hasShown = true
    }

    private static func shine(_ light: CAGradientLayer, _ color: NSColor, strength: Double) {
        light.type = .radial
        light.colors = [1, 0.65, 0.22, 0].map { color.withAlphaComponent($0 * strength).cgColor }
        light.locations = [0, 0.4, 0.75, 1]
        light.startPoint = CGPoint(x: 0.5, y: 0.5)
        light.endPoint = CGPoint(x: 1, y: 1)
    }

    private func add(_ provider: String) -> CAGradientLayer {
        let light = CAGradientLayer()
        Self.shine(light, Tint.light(provider), strength: strength)
        layer?.addSublayer(light)
        lights[provider] = light
        return light
    }
}

extension NSColor {
    /// Numbers of a quota that is nearly gone.
    /// White and black in the same color space as everything else here. The system's own are in a gray one, and it keeps
    /// tables for each pair it converts between.
    static let paper = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 1), ink = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)

    /// Mixed with white. `blended` would answer in another color space.
    func paler(_ share: Double) -> NSColor {
        func mix(_ part: Double) -> Double { part + (1 - part) * share }
        return NSColor(srgbRed: mix(redComponent), green: mix(greenComponent), blue: mix(blueComponent), alpha: alphaComponent)
    }

    static let lowText = NSColor(srgbRed: 1, green: 0.74, blue: 0.7, alpha: 1)

    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

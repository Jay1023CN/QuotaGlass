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
        let small = Lettering.font(full * 0.55, .semibold)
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
    let count = 72, unlit = NSBezierPath(), clear = 0.3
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
        path.lineWidth = 1.5 + 0.55 * share
        path.lineCapStyle = .round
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
        // Extend inward over the outer-ring tick; keep the original outer reach.
        path.move(to: NSPoint(x:mark.outer.x-dx/length*8.0,y:mark.outer.y-dy/length*8.0))
        path.line(to: NSPoint(x:mark.outer.x+dx/length*5.0,y:mark.outer.y+dy/length*5.0))
        path.lineCapStyle = .round
        path.lineWidth=3.2; NSColor.ink.withAlphaComponent(0.85).setStroke();path.stroke()
        path.lineWidth=1.7;(pressure ? NSColor(hex:0xFF514A) : .paper).setStroke();path.stroke()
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
    if let charm = look.hangs, !look.palette.isEmpty {
        for step in 0..<8 where step > 0 || look.crown == nil {
            let share = Double(step) / 8, size = min(1, max(0, (age * 40 - share * 72) / 8))
            // The open bottom of a gauge has nothing to hang on.
            let opacity = abs(step - 4) < 2 ? 1 - min(1, opening * 3) : 1
            guard size > 0, opacity > 0 else { continue }
            drawCharm(
                charm, at: place(share * 2 * .pi, radius + (look.hasSnow && abs(step - 4) == 3 ? 7.5 : 5.5)), size: 2.9 * size, turn: 0,
                color: NSColor(hex: look.palette[step % look.palette.count]), opacity: opacity, seed: step
            )
        }
    }
    let shown = min(1, max(0, (age - 0.2) * 3))
    guard let crown = look.crown, shown > 0, let first = look.palette.first else { return }
    NSColor(hex: first).setFill()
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
            NSColor(hex: first).setFill()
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
    case .rabbit:
        for side in [-1.0, 1] {
            // Long and narrow, leaning a little apart.
            func ear(_ width: Double, _ from: Double, _ to: Double) -> NSBezierPath {
                func at(_ across: Double, _ up: Double) -> NSPoint { NSPoint(x: side * 9 + side * up * 0.3 + across, y: -radius - up) }
                let path = NSBezierPath()
                path.move(to: at(-width * 0.6, from))
                path.curve(to: at(0, to), controlPoint1: at(-width * 1.5, to * 0.55), controlPoint2: at(-width * 0.9, to))
                path.curve(to: at(width * 0.6, from), controlPoint1: at(width * 0.9, to), controlPoint2: at(width * 1.5, to * 0.55))
                path.close()
                return path
            }
            NSColor.paper.setFill()
            ear(4.2, 0, 16 * shown).fill()
            NSColor(hex: first).setFill()
            ear(2.1, 2 * shown, 13 * shown).fill()
        }
    case .bloom:
        // The largest carnation, on two leaves.
        let y = -radius - 7
        NSColor(hex: 0x6FD39A).setFill()
        for side in [-1.0, 1] {
            let leaf = NSBezierPath()
            leaf.move(to: NSPoint(x: side * 2, y: y + 4.5))
            leaf.curve(to: NSPoint(x: side * 13 * shown, y: y + 2.5), controlPoint1: NSPoint(x: side * 5, y: y - 1), controlPoint2: NSPoint(x: side * 10, y: y - 1))
            leaf.curve(to: NSPoint(x: side * 2, y: y + 4.5), controlPoint1: NSPoint(x: side * 11, y: y + 6.5), controlPoint2: NSPoint(x: side * 6, y: y + 7.5))
            leaf.fill()
        }
        drawCharm(.flower, at: NSPoint(x: 0, y: y), size: 4.4 * shown, turn: 0, color: NSColor(hex: first), opacity: 1, seed: 0)
    case .hat:
        // A top hat, a little askew.
        func tip(_ x: Double, _ y: Double) -> NSPoint {
            let x = x * shown, y = y * shown, lean = 0.16
            return NSPoint(x: x * cos(lean) - y * sin(lean) + 1.5, y: x * sin(lean) + y * cos(lean) - radius - 2)
        }
        let hat = NSBezierPath(), band = NSBezierPath(), brim = NSBezierPath()
        hat.move(to: tip(-6.2, 0))
        hat.line(to: tip(-7, -12))
        hat.curve(to: tip(7, -12), controlPoint1: tip(-3.5, -13.4), controlPoint2: tip(3.5, -13.4))
        hat.line(to: tip(6.2, 0))
        NSColor(hex: 0x5670D6).setFill()
        hat.fill()
        band.move(to: tip(-6.4, -1))
        for corner in [tip(-6.6, -4.2), tip(6.6, -4.2), tip(6.4, -1)] { band.line(to: corner) }
        NSColor(hex: look.palette[1 % look.palette.count]).setFill()
        band.fill()
        brim.move(to: tip(-11, -1.4))
        brim.curve(to: tip(11, -1.4), controlPoint1: tip(-6, 0.4), controlPoint2: tip(6, 0.4))
        brim.curve(to: tip(-11, -1.4), controlPoint1: tip(9, 2.6), controlPoint2: tip(-9, 2.6))
        NSColor(hex: 0x8FA6FF).setFill()
        brim.fill()
    case .leaves:
        // Three leaves that fell together.
        for (x, y, size, turn, hue) in [(-7.0, 4.6, 3.3, -0.75, 0xFFC23D), (7, 4.6, 3.3, 0.75, 0xE8503A), (0, 7.2, 4.4, 0, 0xFF8A3D)] {
            drawCharm(.leaf, at: NSPoint(x: x, y: -radius - y), size: size * shown, turn: turn, color: NSColor(hex: hue), opacity: 1, seed: 0)
        }
    case .bowl:
        // A bowl of sweet rice balls, steaming.
        let foot = -radius - 0.5
        for (x, hue) in [(-4.4, 0xFFFFFF), (4.4, 0xFFF1DC), (0, 0xFFB9C9)] {
            NSColor(hex: hue).setFill()
            NSBezierPath(ovalIn: NSRect(x: x - 2.9 * shown, y: foot - 10.3 * shown, width: 5.8 * shown, height: 5.4 * shown)).fill()
        }
        let bowl = NSBezierPath()
        bowl.move(to: NSPoint(x: -9 * shown, y: foot - 7 * shown))
        bowl.curve(to: NSPoint(x: 9 * shown, y: foot - 7 * shown), controlPoint1: NSPoint(x: -8 * shown, y: foot + 0.6), controlPoint2: NSPoint(x: 8 * shown, y: foot + 0.6))
        NSColor(hex: 0xE4574C).setFill()
        bowl.fill()
        NSColor(hex: 0xFFD98A).setFill()
        NSBezierPath(rect: NSRect(x: -9.4 * shown, y: foot - 7.6 * shown, width: 18.8 * shown, height: 1.5 * shown)).fill()
        NSColor.paper.withAlphaComponent(0.6 * shown).setStroke()
        for x in [-3.6, 0, 3.6] {
            let wisp = NSBezierPath()
            wisp.move(to: NSPoint(x: x, y: foot - 11.2))
            wisp.curve(to: NSPoint(x: x, y: foot - 15.6), controlPoint1: NSPoint(x: x + 1.8, y: foot - 12.6), controlPoint2: NSPoint(x: x - 1.8, y: foot - 14))
            wisp.lineWidth = 0.8
            wisp.lineCapStyle = .round
            wisp.stroke()
        }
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

/// `size` is about half its height, with y pointing down.
func drawCharm(_ charm: Festival.Charm, at center: NSPoint, size: Double, turn: Double, color: NSColor, opacity: Double, seed: Int) {
    color.withAlphaComponent(opacity).setFill()
    func oval(_ width: Double, _ height: Double) -> NSBezierPath {
        NSBezierPath(ovalIn: NSRect(x: center.x - width, y: center.y - height, width: width * 2, height: height * 2))
    }
    /// A point as far from the center as so many sizes.
    func at(_ x: Double, _ y: Double) -> NSPoint { NSPoint(x: center.x + x * size, y: center.y + y * size) }
    func turned(_ x: Double, _ y: Double) -> NSPoint { at(x * cos(turn) - y * sin(turn), x * sin(turn) + y * cos(turn)) }
    func spot(_ x: Double, _ y: Double, _ width: Double, _ height: Double) -> NSBezierPath {
        let middle = at(x, y)
        return NSBezierPath(ovalIn: NSRect(x: middle.x - width * size, y: middle.y - height * size, width: width * size * 2, height: height * size * 2))
    }
    func shape(_ corners: [NSPoint]) -> NSBezierPath {
        let path = NSBezierPath()
        for (index, corner) in corners.enumerated() {
            if index == 0 { path.move(to: corner) } else { path.line(to: corner) }
        }
        path.close()
        return path
    }
    func line(from: NSPoint, to: NSPoint, width: Double, _ color: NSColor) {
        let path = NSBezierPath()
        path.move(to: from)
        path.line(to: to)
        path.lineWidth = width * size
        path.lineCapStyle = .round
        color.setStroke()
        path.stroke()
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
    case .lantern:
        oval(size * 1.5, size * 1.25).fill()
        NSColor(hex: 0xFFE08A).withAlphaComponent(opacity).setFill()
        for y in [-size * 1.5, size * 1.1] {
            NSBezierPath(rect: NSRect(x: center.x - size * 0.6, y: center.y + y, width: size * 1.2, height: size * 0.4)).fill()
        }
        NSBezierPath(rect: NSRect(x: center.x - size * 0.12, y: center.y + size * 1.5, width: size * 0.24, height: size * 0.9)).fill()
    case .glint:
        star(at: center, points: 4, outer: size * 1.8, inner: size * 0.5, turn: turn).fill()
    case .heart:
        let path = NSBezierPath(), x = center.x, y = center.y, s = size * 1.25
        path.move(to: NSPoint(x: x, y: y + s))
        path.curve(to: NSPoint(x: x, y: y - s * 0.45), controlPoint1: NSPoint(x: x - s * 1.7, y: y - s * 0.1), controlPoint2: NSPoint(x: x - s * 0.8, y: y - s * 1.35))
        path.curve(to: NSPoint(x: x, y: y + s), controlPoint1: NSPoint(x: x + s * 0.8, y: y - s * 1.35), controlPoint2: NSPoint(x: x + s * 1.7, y: y - s * 0.1))
        path.fill()
    case .flower:
        // A carnation: three ruffled layers, the inner ones paler.
        for (reach, ruffles, paint, share) in [(1.6, 9.0, color, 1.0), (1.05, 7, NSColor.paper, 0.32), (0.55, 5, NSColor.paper, 0.45)] {
            paint.withAlphaComponent(opacity * share).setFill()
            shape((0..<126).map { step in
                let angle = Double(step) / 126 * 2 * .pi, far = reach * (0.86 + 0.2 * abs(cos(angle * ruffles / 2)))
                return at(far * sin(angle + turn), -far * cos(angle + turn))
            }).fill()
        }
    case .tie where seed % 2 == 0:
        // Bow ties, and long ones between them.
        for side in [-1.0, 1] {
            let path = NSBezierPath()
            path.move(to: at(0, -0.25))
            path.curve(to: at(side * 1.8, -1), controlPoint1: at(side * 0.8, -0.6), controlPoint2: at(side * 1.3, -1.2))
            path.line(to: at(side * 1.8, 1))
            path.curve(to: at(0, 0.25), controlPoint1: at(side * 1.3, 1.2), controlPoint2: at(side * 0.8, 0.6))
            path.close()
            color.withAlphaComponent(opacity).setFill()
            path.fill()
            line(from: at(side * 0.6, 0), to: at(side * 1.3, 0), width: 0.16, NSColor(hex: 0x141A38).withAlphaComponent(opacity * 0.35))
        }
        NSColor.paper.withAlphaComponent(opacity).setFill()
        oval(size * 0.45, size * 0.55).fill()
    case .tie:
        shape([at(-0.6, -1.7), at(0.6, -1.7), at(0.4, -0.95), at(-0.4, -0.95)]).fill()
        shape([at(-0.38, -0.8), at(0.38, -0.8), at(0.85, 1.15), at(0, 1.9), at(-0.85, 1.15)]).fill()
        for down in [-0.05, 0.65] {
            line(from: at(-0.4, down + 0.3), to: at(0.4, down), width: 0.24, NSColor.paper.withAlphaComponent(opacity * 0.8))
        }
    case .leaf where seed % 2 == 0:
        // Maple leaves, and acorns between them. Half of one from its tip to its stem; the other half mirrors it.
        let half: [(Double, Double)] = [
            (0, -1.7), (0.35, -0.95), (0.8, -1.15), (0.7, -0.35), (1.6, -0.55), (1.3, 0.05), (1.5, 0.35), (0.6, 0.75), (0.12, 0.8), (0.12, 1.7),
        ]
        let whole: [(Double, Double)] = half + half.reversed().map { (-$0.0, $0.1) }
        shape(whole.map { turned($0.0, $0.1) }).fill()
        for (x, y) in [(0.0, -1.1), (0.95, -0.3), (-0.95, -0.3)] {
            line(from: turned(0, 0.7), to: turned(x, y), width: 0.13, NSColor.paper.withAlphaComponent(opacity * 0.5))
        }
    case .leaf:
        let nut = NSBezierPath(), cap = NSBezierPath(), brown = NSColor(hex: 0xA8653A).withAlphaComponent(opacity)
        nut.move(to: turned(-0.85, -0.2))
        nut.curve(to: turned(0, 1.6), controlPoint1: turned(-0.85, 0.9), controlPoint2: turned(-0.3, 1.2))
        nut.curve(to: turned(0.85, -0.2), controlPoint1: turned(0.3, 1.2), controlPoint2: turned(0.85, 0.9))
        nut.close()
        nut.fill()
        line(from: turned(0, -0.9), to: turned(0.15, -1.6), width: 0.3, brown)
        cap.move(to: turned(-1.1, -0.1))
        cap.curve(to: turned(1.1, -0.1), controlPoint1: turned(-1, -1.3), controlPoint2: turned(1, -1.3))
        cap.close()
        brown.setFill()
        cap.fill()
    case .dumpling where seed % 2 == 0:
        // Dumplings from the north, and sweet rice balls from the south between them.
        let path = NSBezierPath()
        path.move(to: at(-1.9, 0.7))
        path.curve(to: at(1.9, 0.7), controlPoint1: at(-1.5, -1.6), controlPoint2: at(1.5, -1.6))
        path.curve(to: at(-1.9, 0.7), controlPoint1: at(1, 1.3), controlPoint2: at(-1, 1.3))
        path.close()
        NSColor(hex: 0xFFF0D6).withAlphaComponent(opacity).setFill()
        path.fill()
        for fold in [-1.0, 0, 1] {
            line(from: at(fold * 0.7, -0.65 + 0.2 * fold * fold), to: at(fold * 0.55, 0), width: 0.22, NSColor(hex: 0xB9813F).withAlphaComponent(opacity))
        }
    case .dumpling:
        oval(size * 1.2, size * 1.15).fill()
        NSColor(hex: 0xE88FA6).withAlphaComponent(opacity * 0.18).setFill()
        spot(0.2, 0.3, 0.85, 0.75).fill()
        NSColor.paper.withAlphaComponent(opacity * 0.9).setFill()
        spot(-0.4, -0.45, 0.32, 0.24).fill()
    case .egg:
        // Narrower at the top.
        shape((0..<40).map { step in
            let angle = Double(step) / 40 * 2 * .pi
            return at(1.2 * cos(angle) * (1 + 0.16 * sin(angle)), 1.6 * sin(angle))
        }).fill()
        // Each painted its own way: bands, dots, or a zigzag.
        let white = NSColor.paper.withAlphaComponent(opacity * 0.9)
        white.setFill()
        switch seed % 3 {
        case 0:
            for (up, wide) in [(-0.45, 0.72), (0.45, 0.95)] { line(from: at(-wide, up), to: at(wide, up), width: 0.26, white) }
        case 1:
            for (x, y) in [(0.0, -0.85), (-0.5, -0.1), (0.5, -0.1), (0.0, 0.65)] { spot(x, y, 0.24, 0.24).fill() }
        default:
            func zig(_ i: Int) -> NSPoint { at(-0.9 + 0.45 * Double(i), i % 2 == 0 ? 0.3 : -0.3) }
            for i in 0..<4 { line(from: zig(i), to: zig(i + 1), width: 0.24, white) }
        }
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
    var backdrop = Backdrop.purple {
        didSet { if backdrop != oldValue { dress() } }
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

    private func dress() {
        func fill(_ gradient: CAGradientLayer, _ colors: [(NSColor, Double)], at places: [NSNumber]) {
            gradient.colors = colors.map { $0.0.withAlphaComponent($0.1).cgColor }
            gradient.locations = places
            // From the top left corner down.
            gradient.startPoint = CGPoint(x: 0.3, y: 1)
            gradient.endPoint = CGPoint(x: 0.7, y: 0)
        }
        fill(sheen, [(.paper, 0.1), (.paper, 0.03), (.paper, 0)], at: [0, 0.3, 0.55])
        if backdrop != .deep {
            fill(depth, [(NSColor(hex: 0x3A57E8), 0.16), (NSColor(hex: 0x2A2FA8), 0.3)], at: [0, 1])
            fill(rim, [(.paper, 0.6), (.paper, 0.16), (.paper, 0.1), (.paper, 0.3)], at: [0, 0.35, 0.7, 1])
        } else {
            fill(depth, [(NSColor(hex: 0x263A8D), 0.79), (NSColor(hex: 0x111E4D), 0.85)], at: [0, 1])
            fill(rim, [(.paper, 0.7), (.paper, 0.1), (.paper, 0.04), (.paper, 0.36)], at: [0, 0.3, 0.75, 1])
        }
        for (id, light) in lights { Self.shine(light, Tint.of(id).color(0), strength: strength) }
    }

    private var strength: Double { backdrop == .deep ? 0.52 : 0.46 }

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
            light.opacity = Float(dial.strength * (lit == nil || lit == dial.provider ? 1 : Self.partners[lit!] == dial.provider ? 0.9 : 0.45))
        }
        pool.opacity = lit == nil ? 0 : 0.73
        depth.opacity = lit == nil ? 1 : 0.3
        if let lit {
            if poolColor != lit {
                // From one provider to the next, the light goes over instead of jumping.
                if !poolColor.isEmpty, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                    for key in ["colors", "position"] {
                        let move = CABasicAnimation(keyPath: key)
                        move.fromValue = pool.presentation()?.value(forKeyPath: key) ?? pool.value(forKeyPath: key)
                        move.duration = 0.4
                        move.timingFunction = CAMediaTimingFunction(name: .easeOut)
                        pool.add(move, forKey: key)
                    }
                }
                poolColor = lit
                Self.shine(pool, Tint.of(lit).color(0), strength: 0.85)
            }
            // Wide, brightest under its dial, or on the right without one, and high enough to reach behind the dials of a
            // closed card too.
            let x = dials.first { $0.provider == lit }?.spot.x ?? size.width * 0.83
            pool.bounds = CGRect(x: 0, y: 0, width: size.width * 1.9 * zoom, height: (size.height * 2 + 140) * zoom)
            pool.position = CGPoint(x: (x * 0.5 + size.width * 0.25) * zoom, y: size.height * 0.037 * zoom)
        }
        CATransaction.commit()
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
        Self.shine(light, Tint.of(provider).color(0), strength: strength)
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

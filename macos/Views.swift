import AppKit

// Everything is drawn by hand in AppKit. SwiftUI alone would cost more memory than the rest of the app.

private struct Tint {
    let from: (Double, Double, Double)
    let to: (Double, Double, Double)

    func color(_ t: Double) -> NSColor {
        NSColor(
            srgbRed: from.0 + (to.0 - from.0) * t, green: from.1 + (to.1 - from.1) * t,
            blue: from.2 + (to.2 - from.2) * t, alpha: 1
        )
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

private enum Side { case left, center, right }

/// Draws one line, vertically centered in `rect`, and returns its width.
@discardableResult
private func text(
    _ string: String, in rect: NSRect, size: Double, weight: NSFont.Weight = .medium, side: Side = .left,
    opacity: Double = 1
) -> Double {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    style.alignment = side == .left ? .left : side == .right ? .right : .center
    let line = NSAttributedString(string: string, attributes: [
        .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight),
        .foregroundColor: NSColor.white.withAlphaComponent(opacity), .paragraphStyle: style,
    ])
    let bounds = line.size()
    withShadow {
        line.draw(in: NSRect(x: rect.minX, y: rect.midY - bounds.height / 2, width: rect.width, height: bounds.height))
    }
    return bounds.width
}

/// A name on the left and its value on the right; a long name gives way.
private func pair(_ name: String, _ value: String, in rect: NSRect, weight: NSFont.Weight = .medium) {
    let used = value.isEmpty ? 0 : text(value, in: rect, size: 11.5, side: .right) + 8
    text(name, in: NSRect(x: rect.minX, y: rect.minY, width: rect.width - used, height: rect.height), size: 11.5, weight: weight)
}

/// A figure with a smaller percent sign, centered as one.
private func figure(_ value: String, in rect: NSRect) {
    let isPercent = value.hasSuffix("%")
    let line = NSMutableAttributedString(string: value, attributes: [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 25, weight: .semibold), .foregroundColor: NSColor.white,
    ])
    if isPercent {
        line.addAttributes([
            .font: NSFont.systemFont(ofSize: 14, weight: .semibold),
            .foregroundColor: NSColor.white.withAlphaComponent(0.8),
        ], range: NSRange(location: line.length - 1, length: 1))
    }
    let size = line.size()
    withShadow { line.draw(at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2)) }
}

/// `lit` may end between two marks: the leading one then fades in, which keeps a moving ring smooth.
private func drawDial(center: NSPoint, lit: Double, tint: Tint, isLow: Bool, look: Festival, glow: Glow) {
    let count = 72, unlit = NSBezierPath(), clear = 0.34
    unlit.lineWidth = 1.5
    unlit.lineCapStyle = .round
    for index in 0..<count {
        let share = min(1, max(0, lit - Double(index)))
        let lead = lit > 0 ? max(0, 1 - abs(Double(index) - (lit - 1))) : 0
        let mark = look.mark(index, lead: lead, phase: glow.partyPhase, strength: glow.party)
        let start = NSPoint(x: center.x + mark.inner.x, y: center.y + mark.inner.y)
        let end = NSPoint(x: center.x + mark.outer.x, y: center.y + mark.outer.y)
        let light = glow.searchLight(index)
        if share == 0, light == 0 {
            unlit.move(to: start)
            unlit.line(to: end)
            continue
        }
        var color = NSColor.white
        var opacity = clear + (1 - clear) * share
        if share > 0 {
            color = isLow ? tint.color(0) : look.color(index).map(NSColor.init(hex:)) ?? tint.color(min(1, Double(index) / max(1, lit - 1)))
            let party = look.glow(index, phase: glow.partyPhase, strength: glow.party)
            let bright = max(party, light, isLow ? glow.warning : 0) * 0.7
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
        color.withAlphaComponent(opacity).setStroke()
        path.stroke()
    }
    NSColor.white.withAlphaComponent(clear).setStroke()
    unlit.stroke()
}

private extension NSColor {
    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

/// The rings, and one provider's detail under them. The window's height decides how much detail shows.
final class PanelView: NSView {
    private let model: Model
    private let showMenu: () -> Void
    var onResize: (() -> Void)?
    private(set) var expanded: String?
    /// Stays set while the detail closes, so it does not go blank on the way out.
    private var shown: String?
    private var hovered: String?
    private var readings: [Reading] = []
    private var isClock = false
    private var festival: Festival?
    /// Every moving value, by what it moves: a ring's level, a provider's presence, the pointer's lift.
    private var springs: [String: Spring] = [:]
    private var glow = Glow()
    private var opened = 0.0, warned = 0.0, lastFrame = 0.0
    /// A ring that has something to tell comes before a festival.
    private var hasNews = false
    private var low: Set<String> = []
    /// Exists only while something moves; otherwise the view wakes twice a minute to keep its times right.
    private var frames: CADisplayLink?
    private var idle: Timer?

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        self.showMenu = showMenu
        super.init(frame: NSRect(x: 0, y: 0, width: Metrics.width([]), height: Metrics.rings))
        layerContentsRedrawPolicy = .duringViewResize
        reload()
    }

    required init?(coder: NSCoder) { fatalError("not used") }
    deinit { idle?.invalidate() }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        idle?.invalidate()
        guard window != nil else {
            rest()
            return
        }
        opened = CACurrentMediaTime()
        warned = opened
        hasNews = !low.isEmpty || dials.contains { ($0.remaining ?? 0) - (model.seen[$0.id] ?? 100) >= 5 }
        idle = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.reload() }
        animate()
    }

    func reload() {
        readings = model.readings(now: Date().timeIntervalSince1970 * 1000)
        let full = readings.allSatisfy { ($0.headline?.remaining ?? 0) >= 99.5 }
        festival = Festival.on(model.pretendDate ?? Date(), allFull: full)
        let nowLow = Set(readings.flatMap(\.dials).filter { ($0.remaining ?? 100) <= 10 }.map(\.id))
        if !nowLow.isSubset(of: low) { warned = CACurrentMediaTime() }
        low = nowLow
        needsDisplay = true
        if window != nil { animate() }
    }

    func open(_ id: String?) {
        expanded = id
        if let id {
            // New lines fade in where the old ones were.
            if shown != nil, shown != id { springs["detail"] = Spring(0, speed: 16) }
            shown = id
        }
        needsDisplay = true
        if window != nil { animate() }
    }

    /// Skips the opening sweep, for still pictures.
    func settle() {
        _ = step(0)
        for key in springs.keys { springs[key]?.settle() }
    }

    /// Option-click a ring and three of them tell the time for a moment.
    func showClock(for seconds: Double = 10) {
        guard !isClock else { return }
        isClock = true
        animate()
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in self?.endClock() }
    }

    private func endClock() {
        isClock = false
        springs = springs.filter { !$0.key.hasSuffix("-clock") }
        needsDisplay = true
        animate()
    }

    // MARK: Motion

    // A ring moves for one reason at a time, and the more useful reason wins:
    // 1. Its number changed. It goes from what you last saw to what is true now.
    // 2. Little is left. It blinks three times.
    // 3. You asked for a refresh. A light goes round until the answer is in.
    // 4. It is a festival. Six seconds after opening, or until you click.
    // With nothing to say, nothing moves.

    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    private var dials: [Dial] { isClock ? Dial.clock(Date()) : readings.flatMap(\.dials) }

    private func animate() {
        guard frames == nil else { return }
        lastFrame = CACurrentMediaTime()
        let link = displayLink(target: self, selector: #selector(frame(_:)))
        link.add(to: .main, forMode: .common)
        frames = link
    }

    private func rest() {
        frames?.invalidate()
        frames = nil
    }

    @objc private func frame(_ link: CADisplayLink) {
        let seconds = min(1.0 / 20, max(0, link.timestamp - lastFrame))
        lastFrame = link.timestamp
        if !step(seconds) { rest() }
    }

    /// Moves one value toward its target and says whether it changed.
    private func ease(_ key: String, from start: @autoclosure () -> Double, to target: Double, speed: Double, _ seconds: Double) -> Bool {
        var spring = springs[key] ?? Spring(start(), speed: speed)
        let before = spring.value
        spring.target = target
        if reduceMotion { spring.settle() } else { spring.step(seconds) }
        springs[key] = spring
        return spring.value != before || !spring.isResting
    }

    /// Advances everything by one frame and redraws only what changed. Returns whether anything still moves.
    private func step(_ seconds: Double) -> Bool {
        let now = CACurrentMediaTime(), dials = self.dials, areas = columns(dials)
        var moving = isClock

        let isLow = !isClock && !low.isEmpty
        glow.warning = isLow && !reduceMotion ? Glow.blink(now - warned) : 0
        let isWarning = isLow && !reduceMotion && now - warned < 3
        let isSearching = model.asked && !reduceMotion
        let isParty = festival != nil && !hasNews && !isSearching && !isClock && expanded == nil
            && !reduceMotion && now - opened < Festival.playTime - 1

        let hadLight = glow.party > 0 || glow.search > 0
        let party = ease("party", from: 0, to: isParty ? 1 : 0, speed: 6, seconds)
        let search = ease("search", from: 0, to: isSearching ? 1 : 0, speed: 8, seconds)
        glow.party = springs["party"]?.value ?? 0
        glow.partyPhase += seconds * glow.party
        glow.search = springs["search"]?.value ?? 0
        glow.searchPhase += seconds
        let isLit = hadLight || party || search || isParty || isSearching || isWarning
        moving = moving || isLit

        for (dial, area) in zip(dials, areas) {
            let target = dial.remaining ?? 0
            let level = ease("level " + dial.id, from: isClock ? 0 : model.seen[dial.id] ?? 0, to: target, speed: 8, seconds)
            let focus = ease(
                "focus " + dial.provider, from: 1,
                to: isClock || expanded == nil || expanded == dial.provider ? 1 : 0.64, speed: 16, seconds
            )
            let lift = ease("lift " + dial.id, from: 0, to: hovered == dial.id ? 1 : 0, speed: 20, seconds)
            if level || focus || lift {
                setNeedsDisplay(area)
                moving = true
            } else if isLit {
                setNeedsDisplay(ringArea(in: area))
            }
            if !level, !isClock, dial.remaining != nil { model.seen[dial.id] = target }
        }
        if ease("detail", from: 1, to: 1, speed: 16, seconds) {
            setNeedsDisplay(NSRect(x: 0, y: Metrics.rings, width: bounds.width, height: bounds.height - Metrics.rings))
            moving = true
        }
        return moving
    }

    private func ringArea(in area: NSRect) -> NSRect { NSRect(x: area.minX, y: 0, width: area.width, height: 112) }

    // MARK: Drawing

    /// Rings of one provider sit together; a little more space parts them from the next.
    private func columns(_ dials: [Dial]) -> [NSRect] {
        let parted = zip(dials, dials.dropFirst()).filter { $0.provider != $1.provider }.count
        let width = (bounds.width - 24 - Double(parted) * Metrics.gap) / Double(max(dials.count, 1))
        var x = 12.0, previous = dials.first?.provider
        return dials.map { dial in
            if dial.provider != previous { x += Metrics.gap }
            previous = dial.provider
            defer { x += width }
            return NSRect(x: x, y: 0, width: width, height: Metrics.rings)
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        let now = Date().timeIntervalSince1970 * 1000
        let dials = self.dials, areas = columns(dials)
        let detail = readings.first { $0.id == shown }
        let failure = model.failure == nil ? 0 : Metrics.failure
        let reveal = detail.map { min(1, max(0, (bounds.height - Metrics.rings - failure) / Metrics.detail($0))) } ?? 0

        for (area, dial) in zip(areas, dials) where needsToDraw(area) {
            let center = NSPoint(x: area.midX, y: 64)
            let alpha = (dial.isStale ? 0.6 : 1) * (springs["focus " + dial.provider]?.value ?? 1)
            let lift = springs["lift " + dial.id]?.value ?? 0
            NSGraphicsContext.saveGraphicsState()
            // Faded as one, or the logo would stay bright.
            let context = NSGraphicsContext.current?.cgContext
            context?.setAlpha(alpha)
            if alpha < 1 { context?.beginTransparencyLayer(in: area, auxiliaryInfo: nil) }
            if lift > 0 {
                let zoom = NSAffineTransform()
                zoom.translateX(by: center.x, yBy: center.y)
                zoom.scale(by: 1 + 0.035 * lift)
                zoom.translateX(by: -center.x, yBy: -center.y)
                zoom.concat()
            }

            let target = dial.remaining ?? 0
            let level = springs["level " + dial.id]?.value ?? target
            // Whole marks at rest, parts of one on the way there. Anything left at all lights one.
            let whole = target > 0 ? min(72, max(1, (target * 0.72).rounded())) : 0
            let isLow = !isClock && target <= 10
            let look = isClock ? Festival.none : festival ?? .none
            drawDial(
                center: center, lit: min(72, max(0, whole + (level - target) * 0.72)),
                tint: isLow ? .red : .of(dial.provider), isLow: isLow, look: look, glow: glow
            )
            // A heart leaves less room, and more of it below the notch.
            let isHeart = if case .heart = look.shape { true } else { false }
            drawLogo(
                dial.provider, center: NSPoint(x: center.x, y: center.y + (isHeart ? 2 : 0)),
                size: isHeart ? (dial.provider == "antigravity" ? 17 : 20) : 27, opacity: dial.remaining == nil ? 0.55 : 1
            )

            if needsToDraw(NSRect(x: area.minX, y: 114, width: area.width, height: area.height - 114)) {
                func label(_ string: String, y: Double, height: Double, size: Double, weight: NSFont.Weight, opacity: Double = 1) {
                    text(
                        string, in: NSRect(x: area.minX, y: y, width: area.width, height: height),
                        size: size, weight: weight, side: .center, opacity: opacity
                    )
                }
                figure(
                    isClock || dial.remaining == nil || level == target ? dial.value : percent(level),
                    in: NSRect(x: area.minX, y: 112, width: area.width, height: 30)
                )
                label(dial.title, y: 142, height: 18, size: 12, weight: .semibold)
                label(dial.caption, y: 160, height: 16, size: 11.5, weight: .regular, opacity: 0.82)
            }
            if alpha < 1 { context?.endTransparencyLayer() }
            NSGraphicsContext.restoreGraphicsState()
        }

        if let detail, reveal > 0 {
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current?.cgContext.setAlpha(reveal * (springs["detail"]?.value ?? 1))
            draw(detail, now: now)
            NSGraphicsContext.restoreGraphicsState()
        }
        if let message = model.failure {
            let y = bounds.height - Metrics.failure
            text(message, in: NSRect(x: 24, y: y, width: bounds.width - 48, height: 20), size: 11.5, side: .center)
        }
    }

    private var moreButton: NSRect {
        NSRect(x: bounds.width - 24 - 20, y: Metrics.rings, width: 28, height: Metrics.detailHeader)
    }

    private func draw(_ reading: Reading, now: Double) {
        let left = 24.0, width = bounds.width - 48
        var row = NSRect(x: left, y: Metrics.rings, width: width, height: Metrics.detailHeader)
        text(reading.name, in: row, size: 14, weight: .semibold)
        text(
            model.refreshing ? "正在更新" : updatedText(model.snapshot, now: now),
            in: NSRect(x: left, y: row.minY, width: width - 28, height: row.height), size: 11.5, side: .right
        )
        NSColor.white.setFill()
        for dot in 0..<3 {
            let x = left + width - 14 + Double(dot) * 5
            NSBezierPath(ovalIn: NSRect(x: x, y: row.midY - 1.5, width: 3, height: 3)).fill()
        }

        row.origin.y = row.maxY
        row.size.height = Metrics.line
        let leftWidth = (width * 0.42).rounded(), gap = 24.0
        draw(reading.windows, from: NSRect(x: left, y: row.minY, width: leftWidth, height: row.height), now: now)
        draw(reading.notes, from: NSRect(
            x: left + leftWidth + gap, y: row.minY, width: width - leftWidth - gap, height: row.height
        ), now: now)
    }

    private func draw(_ lines: [Reading.Line], from first: NSRect, now: Double) {
        var row = first
        for line in lines {
            switch line {
            case .window(let quota):
                pair(quota.name + "  " + percent(quota.remaining), clock(quota.resetAt, now: now) + " 重置", in: row)
            case .group(let name): pair(name, "", in: row, weight: .semibold)
            case .note(let title, let value): pair(title, value, in: row)
            }
            row.origin.y += Metrics.line
        }
    }

    // MARK: Pointer

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self
        ))
    }

    private func ring(at event: NSEvent) -> Int? {
        let point = convert(event.locationInWindow, from: nil)
        return columns(dials).firstIndex { $0.insetBy(dx: 2, dy: 14).contains(point) }
    }

    private func hover(_ id: String?) {
        guard hovered != id else { return }
        hovered = id
        animate()
    }

    override func mouseMoved(with event: NSEvent) { hover(ring(at: event).map { dials[$0].id }) }
    override func mouseExited(with event: NSEvent) { hover(nil) }
    /// Rings and the more button take clicks; anywhere else drags a desktop panel.
    override var mouseDownCanMoveWindow: Bool { false }

    override func mouseDown(with event: NSEvent) {
        if let index = ring(at: event) {
            if event.modifierFlags.contains(.option) { showClock() } else { toggle(dials[index].provider) }
        } else if expanded != nil, moreButton.contains(convert(event.locationInWindow, from: nil)) {
            showMenu()
        } else if window?.isMovableByWindowBackground == true {
            window?.performDrag(with: event)
        }
    }

    override func rightMouseDown(with event: NSEvent) { showMenu() }

    fileprivate func toggle(_ id: String) {
        open(expanded == id ? nil : id)
        onResize?()
    }

    // MARK: VoiceOver

    override func isAccessibilityElement() -> Bool { false }

    override func accessibilityChildren() -> [Any]? {
        let dials = readings.flatMap(\.dials), areas = columns(dials)
        return dials.enumerated().map { index, dial in
            let element = RingElement()
            element.press = { [weak self] in self?.toggle(dial.provider) }
            element.setAccessibilityParent(self)
            element.setAccessibilityRole(.button)
            element.setAccessibilityLabel(dial.title)
            element.setAccessibilityValue(dial.remaining == nil ? dial.caption : "剩余 \(dial.value)，\(dial.caption)")
            element.setAccessibilityHelp("展开或收起明细")
            element.setAccessibilityFrameInParentSpace(convertToParentSpace(areas[index]))
            return element
        }
    }

    private func convertToParentSpace(_ rect: NSRect) -> NSRect {
        NSRect(x: rect.minX, y: bounds.height - rect.maxY, width: rect.width, height: rect.height)
    }
}

private final class RingElement: NSAccessibilityElement {
    var press: (() -> Void)?

    override func accessibilityPerformPress() -> Bool {
        press?()
        return true
    }
}

/// What the small bubble says: why an allowance changed.
struct Bubble {
    let title: String
    let lines: [String]
    let provider: String

    init(_ event: QuotaEvent, now: Double) {
        title = event.title(now: now)
        lines = event.body(now: now)
        provider = event.provider
    }
}

final class BubbleView: NSView {
    private let bubble: Bubble
    private let action: () -> Void

    init(_ bubble: Bubble, action: @escaping () -> Void) {
        self.bubble = bubble
        self.action = action
        super.init(frame: NSRect(x: 0, y: 0, width: Metrics.bubbleWidth, height: Metrics.bubbleHeight))
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityValue(([bubble.title] + bubble.lines).joined(separator: "，"))
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { action() }

    override func draw(_ dirtyRect: NSRect) {
        drawLogo(bubble.provider, center: NSPoint(x: 35, y: bounds.midY), size: 26)
        let height = 20 + Double(bubble.lines.count) * 17
        var row = NSRect(x: 64, y: bounds.midY - height / 2, width: bounds.width - 84, height: 20)
        text(bubble.title, in: row, size: 13, weight: .semibold)
        row.origin.y += 20
        row.size.height = 17
        for line in bubble.lines {
            text(line, in: row, size: 11.5)
            row.origin.y += 17
        }
    }
}

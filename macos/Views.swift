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

private func litMarks(_ remaining: Double, of count: Int) -> Int {
    // Anything left at all lights one mark.
    remaining > 0 ? min(count, max(1, Int((remaining / 100 * Double(count)).rounded()))) : 0
}

private let marks: [String: NSImage] = Dictionary(uniqueKeysWithValues: ["codex", "claude", "antigravity"].compactMap { id in
    Bundle.main.url(forResource: id, withExtension: "svg").flatMap { NSImage(contentsOf: $0) }.map { (id, white($0)) }
})

private func white(_ image: NSImage) -> NSImage {
    NSImage(size: image.size, flipped: false) { rect in
        image.draw(in: rect)
        NSColor.white.set()
        rect.fill(using: .sourceAtop)
        return true
    }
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

/// Draws one line, vertically centered in `rect`.
private func text(_ string: String, in rect: NSRect, size: Double, weight: NSFont.Weight = .medium, side: Side = .left) {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    style.alignment = side == .left ? .left : side == .right ? .right : .center
    let line = NSAttributedString(string: string, attributes: [
        .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight),
        .foregroundColor: NSColor.white, .paragraphStyle: style,
    ])
    let height = line.size().height
    withShadow { line.draw(in: NSRect(x: rect.minX, y: rect.midY - height / 2, width: rect.width, height: height)) }
}

private func stroke(from start: NSPoint, to end: NSPoint, width: Double, color: NSColor) {
    let path = NSBezierPath()
    path.move(to: start)
    path.line(to: end)
    path.lineWidth = width
    path.lineCapStyle = .round
    color.setStroke()
    path.stroke()
}

private func drawDial(center: NSPoint, remaining: Double, tint: Tint, backwards: Bool) {
    let count = 72, outer = 42.0, lit = litMarks(remaining, of: count)
    for index in 0..<count {
        let angle = Double(index) / Double(count) * 2 * .pi * (backwards ? -1 : 1)
        let isLit = index < lit
        // The leading mark reaches a little further in.
        let inner = outer - (index == lit - 1 ? 11 : 8.5)
        stroke(
            from: NSPoint(x: center.x + inner * sin(angle), y: center.y - inner * cos(angle)),
            to: NSPoint(x: center.x + outer * sin(angle), y: center.y - outer * cos(angle)),
            width: isLit ? 1.9 : 1.5,
            color: isLit ? tint.color(Double(index) / Double(max(1, lit - 1))) : NSColor.white.withAlphaComponent(0.34)
        )
    }
}

private func drawBar(in rect: NSRect, remaining: Double, tint: Tint) {
    let count = 24, lit = litMarks(remaining, of: count)
    for index in 0..<count {
        let x = rect.minX + 1 + (rect.width - 2) * Double(index) / Double(count - 1)
        stroke(
            from: NSPoint(x: x, y: rect.midY - 4), to: NSPoint(x: x, y: rect.midY + 4), width: 1.6,
            color: index < lit ? tint.color(Double(index) / Double(count - 1)) : NSColor.white.withAlphaComponent(0.32)
        )
    }
}

/// The three dials, and one provider's detail under them. The window's height decides how much detail shows.
final class PanelView: NSView {
    private let model: Model
    private let showMenu: () -> Void
    var onResize: (() -> Void)?
    private(set) var expanded: String?
    /// Stays set while the detail closes, so it does not go blank on the way out.
    private var shown: String?
    private var hovered: Int?
    private var readings: [Reading] = []
    private var levels: [String: Double] = [:]
    private var isClock = false
    private var backwards = false
    private var falling: (symbol: NSImage, start: Date)?
    /// Runs only while something moves; otherwise the view wakes twice a minute to keep its times right.
    private var animation: Timer?
    private var idle: Timer?

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        self.showMenu = showMenu
        super.init(frame: NSRect(x: 0, y: 0, width: Metrics.width, height: Metrics.rings))
        layerContentsRedrawPolicy = .duringViewResize
        reload()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        idle?.invalidate()
        guard window != nil else {
            animation?.invalidate()
            return
        }
        idle = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.reload() }
        animate()
    }

    func reload() {
        readings = model.readings(now: Date().timeIntervalSince1970 * 1000)
        needsDisplay = true
        if window != nil { animate() }
    }

    func open(_ id: String?) {
        expanded = id
        if let id { shown = id }
        needsDisplay = true
    }

    /// Skips the opening sweep, for still pictures.
    func settle() {
        for reading in readings { levels[reading.id] = target(reading) }
    }

    func celebrate(_ festival: Festival, reversed: Bool) {
        backwards = reversed
        let symbol = NSImage(systemSymbolName: festival.symbol, accessibilityDescription: nil)
            ?? NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
        guard let symbol, !reduceMotion else { return }
        falling = (white(symbol), Date())
        animate()
    }

    /// Option-click a ring and the three dials tell the time for a moment.
    func showClock(for seconds: Double = 10) {
        guard !isClock else { return }
        isClock = true
        animate()
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in self?.isClock = false }
    }

    // MARK: Motion

    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    private func target(_ reading: Reading) -> Double { min(max(reading.headline?.remaining ?? 0, 0), 100) }

    private func targets() -> [Double] {
        isClock ? clockHands(Date()).map { $0.share * 100 } : readings.map(target)
    }

    private func animate() {
        guard animation == nil || animation?.isValid == false else { return }
        let timer = Timer(timeInterval: 1.0 / 60, repeats: true) { [weak self] timer in
            guard let self, self.step() else {
                timer.invalidate()
                return
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        animation = timer
    }

    /// Eases every dial toward its value. Returns whether anything is still moving.
    private func step() -> Bool {
        var moving = isClock
        for (reading, target) in zip(readings, targets()) {
            let level = levels[reading.id] ?? 0
            let next = reduceMotion || abs(target - level) < 0.2 ? target : level + (target - level) * 0.11
            if next != level { moving = true }
            levels[reading.id] = next
        }
        if let start = falling?.start {
            if Date().timeIntervalSince(start) > 5 { falling = nil }
            moving = true
        }
        if moving { needsDisplay = true }
        return moving
    }

    // MARK: Drawing

    private func column(_ index: Int) -> NSRect {
        let width = (bounds.width - 32) / Double(max(readings.count, 1))
        return NSRect(x: 16 + width * Double(index), y: 0, width: width, height: Metrics.rings)
    }

    override func draw(_ dirtyRect: NSRect) {
        let now = Date().timeIntervalSince1970 * 1000
        let hands = isClock ? clockHands(Date()) : nil
        let detail = readings.first { $0.id == shown }
        let failure = model.failure == nil ? 0 : Metrics.failure
        let reveal = detail.map { min(1, max(0, (bounds.height - Metrics.rings - failure) / Metrics.detail($0))) } ?? 0

        for (index, reading) in readings.enumerated() {
            let area = column(index)
            let center = NSPoint(x: area.midX, y: 68)
            var alpha = 1.0
            if hands == nil {
                if reading.isStale { alpha = 0.6 }
                if reading.id != shown { alpha *= 1 - 0.55 * reveal }
            }
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current?.cgContext.setAlpha(alpha)
            if hovered == index, !reduceMotion {
                let zoom = NSAffineTransform()
                zoom.translateX(by: center.x, yBy: center.y)
                zoom.scale(by: 1.035)
                zoom.translateX(by: -center.x, yBy: -center.y)
                zoom.concat()
            }
            let isLow = hands == nil && target(reading) <= 10
            drawDial(
                center: center, remaining: levels[reading.id] ?? 0,
                tint: isLow ? .red : .of(reading.id), backwards: backwards
            )
            withShadow {
                marks[reading.id]?.draw(
                    in: NSRect(x: center.x - 13.5, y: center.y - 13.5, width: 27, height: 27),
                    from: .zero, operation: .sourceOver, fraction: reading.headline == nil ? 0.55 : 1,
                    respectFlipped: true, hints: nil
                )
            }
            text(
                hands?[index].text ?? reading.headline.map { percent($0.remaining) } ?? "—",
                in: NSRect(x: area.minX, y: 122, width: area.width, height: 30),
                size: 23, weight: .semibold, side: .center
            )
            NSGraphicsContext.restoreGraphicsState()
        }

        if let detail, reveal > 0 {
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current?.cgContext.setAlpha(reveal)
            draw(detail, now: now)
            NSGraphicsContext.restoreGraphicsState()
        }
        if let message = model.failure {
            let y = bounds.height - Metrics.failure
            text(message, in: NSRect(x: 24, y: y, width: bounds.width - 48, height: 20), size: 11.5, side: .center)
        }
        drawFalling()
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
        for line in reading.lines {
            switch line {
            case .window(let quota):
                text(quota.name, in: NSRect(x: left, y: row.minY, width: 44, height: row.height), size: 11.5)
                drawBar(
                    in: NSRect(x: left + 50, y: row.minY, width: 88, height: row.height),
                    remaining: quota.remaining, tint: quota.remaining <= 10 ? .red : .of(reading.id)
                )
                text(
                    percent(quota.remaining),
                    in: NSRect(x: left + 142, y: row.minY, width: 38, height: row.height), size: 11.5, side: .right
                )
                text(clock(quota.resetAt, now: now) + " 重置", in: row, size: 11.5, side: .right)
            case .group(let name):
                text(name, in: row, size: 11.5, weight: .semibold)
            case .note(let title, let value):
                text(title, in: row, size: 11.5)
                text(value, in: row, size: 11.5, side: .right)
            }
            row.origin.y += Metrics.line
        }
    }

    private func drawFalling() {
        guard let falling else { return }
        let time = Date().timeIntervalSince(falling.start)
        for index in 0..<16 {
            // Scattered, but the same way every time.
            let seed = Double(index)
            let x = (seed * 0.618).truncatingRemainder(dividingBy: 1) * bounds.width
            let speed = 46 + (seed * 0.377).truncatingRemainder(dividingBy: 1) * 40
            let y = time * speed - 20 - seed * 7
            let size = 8 + (seed * 0.271).truncatingRemainder(dividingBy: 1) * 7
            falling.symbol.draw(
                in: NSRect(x: x + sin(time * 1.4 + seed) * 7, y: y, width: size, height: size),
                from: .zero, operation: .sourceOver, fraction: min(1, max(0, 5 - time)) * 0.8,
                respectFlipped: true, hints: nil
            )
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
        return readings.indices.first { column($0).insetBy(dx: 4, dy: 16).contains(point) }
    }

    private func hover(_ index: Int?) {
        guard hovered != index else { return }
        hovered = index
        needsDisplay = true
    }

    override func mouseMoved(with event: NSEvent) { hover(ring(at: event)) }
    override func mouseExited(with event: NSEvent) { hover(nil) }
    /// Rings and the more button take clicks; anywhere else drags a desktop panel.
    override var mouseDownCanMoveWindow: Bool { false }

    override func mouseDown(with event: NSEvent) {
        if let index = ring(at: event) {
            if event.modifierFlags.contains(.option) { showClock() } else { toggle(readings[index].id) }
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
        readings.enumerated().map { index, reading in
            let element = RingElement()
            element.press = { [weak self] in self?.toggle(reading.id) }
            element.setAccessibilityParent(self)
            element.setAccessibilityRole(.button)
            element.setAccessibilityLabel(reading.name)
            element.setAccessibilityValue(reading.headline.map { "剩余 " + percent($0.remaining) } ?? "未连接")
            element.setAccessibilityHelp("展开或收起明细")
            element.setAccessibilityFrameInParentSpace(convertToParentSpace(column(index)))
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

/// What the small bubble says: why an allowance changed, or a greeting.
struct Bubble {
    let title: String
    let lines: [String]
    let provider: String?
    let symbol: String?

    init(_ event: QuotaEvent, now: Double) {
        title = event.title(now: now)
        lines = event.body(now: now)
        provider = event.provider
        symbol = nil
    }

    init(_ festival: Festival) {
        title = festival.name
        lines = [festival.greeting]
        provider = nil
        symbol = festival.symbol
    }
}

final class BubbleView: NSView {
    private let bubble: Bubble
    private let action: () -> Void

    init(_ bubble: Bubble, action: @escaping () -> Void) {
        self.bubble = bubble
        self.action = action
        super.init(frame: NSRect(x: 0, y: 0, width: Metrics.width, height: Metrics.bubbleHeight))
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityValue(([bubble.title] + bubble.lines).joined(separator: "，"))
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { action() }

    override func draw(_ dirtyRect: NSRect) {
        let icon = bubble.provider.flatMap { marks[$0] }
            ?? bubble.symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }.map(white)
        withShadow {
            icon?.draw(
                in: NSRect(x: 22, y: bounds.midY - 13, width: 26, height: 26),
                from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil
            )
        }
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

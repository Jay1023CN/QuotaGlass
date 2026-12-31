import AppKit

/// One line of the menu with its choices drawn next to each other. A click takes effect at once and leaves the menu open,
/// so the card behind it shows what was chosen.
final class PictureRow: NSView, MenuLine {
    struct Choice {
        let title: String
        let isOn: () -> Bool
        let choose: () -> Void
        /// Draws into the space above the title.
        let draw: (NSRect) -> Void
    }

    static let width = 256.0
    /// As far in as the system's own lines are marked.
    static let inset = 10.0
    private let name: String, choices: [Choice], picture: Double
    private var hovered: Int?, pressed: Int?
    /// The choice the arrow keys are at.
    private var cursor: Int?
    /// Where the light under the chosen one is.
    private var plate: Spring
    private var frames: CADisplayLink?
    private var lastFrame = 0.0
    private lazy var parts: [Part] = choices.indices.map { Part(row: self, index: $0) }

    init(_ name: String, picture: Double, _ choices: [Choice]) {
        self.name = name
        self.picture = picture
        self.choices = choices
        plate = Spring(Double(choices.firstIndex { $0.isOn() } ?? 0), speed: 24)
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width, height: picture + 31))
        autoresizingMask = [.width]
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect, .enabledDuringMouseDrag], owner: self
        ))
    }

    required init?(coder: NSCoder) { fatalError("not used") }
    deinit { frames?.invalidate() }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    private var well: NSRect { NSRect(x: Self.inset, y: 2, width: bounds.width - Self.inset * 2, height: bounds.height - 6) }

    private func cell(_ index: Double) -> NSRect {
        let room = well.insetBy(dx: 3, dy: 3), width = room.width / Double(choices.count)
        return NSRect(x: room.minX + width * index, y: room.minY, width: width, height: room.height)
    }

    fileprivate func choice(at point: NSPoint) -> Int? {
        well.contains(point) ? choices.indices.first { point.x < cell(Double($0)).maxX } ?? choices.count - 1 : nil
    }

    override func draw(_ dirtyRect: NSRect) {
        let isDark = effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        let light = isDark ? NSColor.paper : .ink
        light.withAlphaComponent(isDark ? 0.06 : 0.05).setFill()
        NSBezierPath(roundedRect: well, xRadius: 13, yRadius: 13).fill()

        let on = choices.firstIndex { $0.isOn() }
        if on != nil {
            let area = cell(plate.value), shape = NSBezierPath(roundedRect: area, xRadius: 10, yRadius: 10)
            (isDark ? NSColor.paper.withAlphaComponent(0.17) : .paper.withAlphaComponent(0.85)).setFill()
            shape.fill()
            let rim = NSBezierPath(roundedRect: area.insetBy(dx: 0.5, dy: 0.5), xRadius: 9.5, yRadius: 9.5)
            (isDark ? NSColor.paper.withAlphaComponent(0.2) : .ink.withAlphaComponent(0.1)).setStroke()
            rim.stroke()
        }
        for (index, choice) in choices.enumerated() {
            let area = cell(Double(index)), isOn = index == on
            if index == cursor || index == hovered && !isOn {
                light.withAlphaComponent(index == pressed ? 0.13 : 0.08).setFill()
                NSBezierPath(roundedRect: area, xRadius: 10, yRadius: 10).fill()
            }
            if index == cursor {
                NSColor.controlAccentColor.setStroke()
                let ring = NSBezierPath(roundedRect: area.insetBy(dx: 1, dy: 1), xRadius: 9, yRadius: 9)
                ring.lineWidth = 2
                ring.stroke()
            }
            NSGraphicsContext.saveGraphicsState()
            choice.draw(NSRect(x: area.minX, y: area.minY + 6, width: area.width, height: picture - 4))
            NSGraphicsContext.restoreGraphicsState()
            let title = NSAttributedString(string: choice.title, attributes: [
                .font: NSFont.systemFont(ofSize: 11, weight: isOn ? .semibold : .medium),
                .foregroundColor: light.withAlphaComponent(isOn ? 0.95 : index == hovered ? 0.85 : 0.62),
            ])
            title.draw(at: NSPoint(x: area.midX - title.size().width / 2, y: area.maxY - title.size().height - 4))
        }
    }

    // MARK: Choosing

    func update() { needsDisplay = true }

    fileprivate func choose(_ index: Int) {
        choices[index].choose()
        // One choice can change what other lines may offer.
        for item in enclosingMenuItem?.menu?.items ?? [] { (item.view as? MenuLine)?.update() }
        needsDisplay = true
        NSAccessibility.post(element: parts[index], notification: .valueChanged)
        plate.target = Double(index)
        guard window != nil, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return plate.settle() }
        guard frames == nil else { return }
        lastFrame = CACurrentMediaTime()
        let link = displayLink(target: self, selector: #selector(frame(_:)))
        link.add(to: .main, forMode: .common)
        frames = link
    }

    @objc private func frame(_ link: CADisplayLink) {
        plate.step(min(1.0 / 20, max(0, link.timestamp - lastFrame)))
        lastFrame = link.timestamp
        needsDisplay = true
        if plate.isResting { stop() }
    }

    private func stop() {
        frames?.invalidate()
        frames = nil
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            stop()
            (hovered, pressed, cursor) = (nil, nil, nil)
        }
        plate = Spring(Double(choices.firstIndex { $0.isOn() } ?? 0), speed: 24)
    }

    private func hover(_ event: NSEvent) {
        let now = choice(at: convert(event.locationInWindow, from: nil))
        guard now != hovered || cursor != nil else { return }
        (hovered, cursor) = (now, nil)
        needsDisplay = true
    }

    override func mouseEntered(with event: NSEvent) { hover(event) }
    override func mouseMoved(with event: NSEvent) { hover(event) }
    override func mouseExited(with event: NSEvent) {
        (hovered, pressed) = (nil, nil)
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        hover(event)
        pressed = hovered
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) { hover(event) }

    /// Also comes when the button went down on another line and the pointer was dragged here, as in any menu.
    override func mouseUp(with event: NSEvent) {
        hover(event)
        pressed = nil
        if let hovered { choose(hovered) }
    }

    override func keyDown(with event: NSEvent) {
        let now = cursor ?? choices.firstIndex { $0.isOn() } ?? 0
        switch event.keyCode {
        case 123: cursor = cursor == nil ? now : max(0, now - 1)
        case 124: cursor = cursor == nil ? now : min(choices.count - 1, now + 1)
        case 36, 49, 76: if let cursor { choose(cursor) } else { super.keyDown(with: event) }
        default: return super.keyDown(with: event)
        }
        needsDisplay = true
    }

    // MARK: Accessibility

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .radioGroup }
    override func accessibilityLabel() -> String? { name }
    override func accessibilityChildren() -> [Any]? { parts }

    private final class Part: NSAccessibilityElement {
        private weak var row: PictureRow?
        private let index: Int

        init(row: PictureRow, index: Int) {
            self.row = row
            self.index = index
            super.init()
            setAccessibilityParent(row)
            setAccessibilityRole(.radioButton)
            setAccessibilityLabel(row.choices[index].title)
        }

        override func accessibilityValue() -> Any? { row?.choices[index].isOn() == true ? 1 : 0 }
        override func accessibilityFrame() -> NSRect {
            guard let row, let window = row.window else { return .zero }
            return window.convertToScreen(row.convert(row.cell(Double(index)), to: nil))
        }
        override func accessibilityPerformPress() -> Bool {
            row?.choose(index)
            return row != nil
        }
    }
}

/// What the choices below it are about. The system's own header all but vanishes on glass over a colorful desktop.
final class TitleRow: NSView {
    init(_ title: String) {
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: 24))
        autoresizingMask = [.width]
        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 11.5, weight: .semibold)
        // Fading the color itself would fix it to the look the app has now, not the menu's.
        label.textColor = .labelColor
        label.alphaValue = 0.8
        label.sizeToFit()
        label.setFrameOrigin(NSPoint(x: PictureRow.inset + 6, y: 3))
        addSubview(label)
    }

    required init?(coder: NSCoder) { fatalError("not used") }
}

/// A line that changes with the others while the menu is open.
protocol MenuLine: NSView { func update() }

/// A line with a switch, which leaves the menu open too.
final class SwitchRow: NSView, MenuLine {
    private let control = NSSwitch(), label: NSTextField
    private let isOn: () -> Bool, isEnabled: () -> Bool, toggle: () -> Void
    /// Under the pointer, or where the arrow keys are.
    private var isLit = false { didSet { if isLit != oldValue { needsDisplay = true } } }

    init(_ title: String, isOn: @escaping () -> Bool, isEnabled: @escaping () -> Bool = { true }, toggle: @escaping () -> Void) {
        label = NSTextField(labelWithString: title)
        (self.isOn, self.isEnabled, self.toggle) = (isOn, isEnabled, toggle)
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: 28))
        autoresizingMask = [.width]
        label.font = .menuFont(ofSize: 0)
        label.sizeToFit()
        label.setFrameOrigin(NSPoint(x: PictureRow.inset + 6, y: (28 - label.frame.height) / 2))
        control.controlSize = .mini
        control.sizeToFit()
        control.setFrameOrigin(NSPoint(x: bounds.width - PictureRow.inset - 6 - control.frame.width, y: (28 - control.frame.height) / 2))
        control.autoresizingMask = [.minXMargin]
        control.refusesFirstResponder = true
        control.target = self
        control.action = #selector(flip)
        control.setAccessibilityLabel(title)
        addSubview(label)
        addSubview(control)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
        update()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var acceptsFirstResponder: Bool { isEnabled() }
    override func becomeFirstResponder() -> Bool { isLit = true; return true }
    override func resignFirstResponder() -> Bool { isLit = false; return true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseEntered(with event: NSEvent) { isLit = isEnabled() }
    override func mouseExited(with event: NSEvent) { isLit = false }
    /// The whole line is the switch, not only its small end.
    override func mouseUp(with event: NSEvent) {
        guard isEnabled(), bounds.contains(convert(event.locationInWindow, from: nil)) else { return }
        flip()
    }
    override func keyDown(with event: NSEvent) {
        if [36, 49, 76].contains(event.keyCode), isEnabled() { flip() } else { super.keyDown(with: event) }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard isLit else { return }
        NSColor.labelColor.withAlphaComponent(0.1).setFill()
        NSBezierPath(roundedRect: bounds.insetBy(dx: PictureRow.inset - 4, dy: 1), xRadius: 8, yRadius: 8).fill()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil { isLit = false }
    }

    @objc private func flip() {
        toggle()
        // One switch can decide whether another one means anything.
        for item in enclosingMenuItem?.menu?.items ?? [] { (item.view as? MenuLine)?.update() }
    }

    func update() {
        control.state = isOn() ? .on : .off
        control.isEnabled = isEnabled()
        label.textColor = isEnabled() ? .labelColor : .disabledControlTextColor
    }
}

/// Where the menu goes so the card stays in sight while its look is chosen: beside it, on whichever side is nearest to the pointer.
/// Returns the menu's top left corner, or nothing if there is no room anywhere.
func menuPlace(_ size: NSSize, beside card: NSRect, pointer: NSPoint, in room: NSRect) -> NSPoint? {
    let gap = 8.0
    guard size.height <= room.height, size.width <= room.width else { return nil }
    let x = max(room.minX, min(pointer.x - size.width / 2, room.maxX - size.width))
    let top = max(room.minY + size.height, min(card.maxY, room.maxY))
    let places = [
        NSPoint(x: x, y: card.minY - gap), NSPoint(x: card.maxX + gap, y: top),
        NSPoint(x: card.minX - gap - size.width, y: top), NSPoint(x: x, y: card.maxY + gap + size.height),
    ].filter { room.insetBy(dx: -1, dy: -1).contains(NSRect(x: $0.x, y: $0.y - size.height, width: size.width, height: size.height)) }
    func far(_ place: NSPoint) -> Double {
        let across = max(0, place.x - pointer.x, pointer.x - place.x - size.width)
        return hypot(across, max(0, pointer.y - place.y, place.y - size.height - pointer.y))
    }
    return places.min { far($0) < far($1) }
}

// MARK: Pictures

/// A dial a few points wide: how much is left as one line of light.
private func drawSmallDial(_ center: NSPoint, radius: Double, line: Double, left: Double, tint: Tint, isGauge: Bool = false, track: NSColor) {
    let from = isGauge ? -0.3 : 0, whole = isGauge ? 0.6 : 1.0
    func arc(_ share: Double) -> NSBezierPath {
        let path = NSBezierPath(), steps = max(2, Int(60 * share))
        for step in 0...steps {
            let angle = (from + whole * share * Double(step) / Double(steps)) * 2 * .pi
            let point = NSPoint(x: center.x + radius * sin(angle), y: center.y - radius * cos(angle))
            if step == 0 { path.move(to: point) } else { path.line(to: point) }
        }
        path.lineWidth = line
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        return path
    }
    track.setStroke()
    arc(1).stroke()
    guard left > 0 else { return }
    tint.color(0.35).setStroke()
    arc(min(1, max(0.03, left / 100))).stroke()
}

/// One of the layouts, with what is really left.
func drawArrangement(_ arrangement: Arrangement, _ dials: [(id: String, left: Double)], in rect: NSRect) {
    let track = NSColor.secondaryLabelColor.withAlphaComponent(0.28), middle = NSPoint(x: rect.midX, y: rect.midY)
    func dial(_ index: Int, _ x: Double, _ y: Double, _ radius: Double, _ line: Double) {
        guard dials.indices.contains(index) else { return }
        drawSmallDial(
            NSPoint(x: middle.x + x, y: middle.y + y), radius: radius, line: line, left: dials[index].left, tint: .of(dials[index].id),
            isGauge: arrangement == .gauges, track: track
        )
    }
    if arrangement == .spotlight {
        dial(0, -9, 0, 11, 3)
        dial(1, 14, dials.count > 2 ? -7 : 0, 4.75, 2.2)
        dial(2, 14, 7, 4.75, 2.2)
    } else {
        for index in dials.indices {
            dial(index, (Double(index) - Double(dials.count - 1) / 2) * 20.5, arrangement == .gauges ? 2 : 0, 7.25, 2.6)
        }
    }
}

/// The card itself, small: its light, its dials and its edge.
func drawSmallCard(_ backdrop: Backdrop, in rect: NSRect, radius: Double, opacity: Double = 1, hasDials: Bool = true) {
    let shape = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
    NSGraphicsContext.saveGraphicsState()
    shape.addClip()
    let depth = backdrop == .deep ? (0x335EE6, 0x2C38B4) : (0x3B4390, 0x24246A)
    NSGradient(starting: NSColor(hex: depth.0).withAlphaComponent(opacity), ending: NSColor(hex: depth.1).withAlphaComponent(opacity))!
        .draw(in: rect, angle: 70)
    let ids = ["codex", "claude", "antigravity"]
    func place(_ id: String) -> NSPoint {
        NSPoint(x: rect.minX + rect.width * (Double(ids.firstIndex(of: id)!) + 0.6) / 3.2, y: rect.midY)
    }
    func shine(_ id: String, _ strength: Double, reach: Double) {
        let color = Tint.light(id), center = place(id)
        NSGradient(colors: [1, 0.65, 0.22, 0].map { color.withAlphaComponent($0 * strength * opacity) }, atLocations: [0, 0.4, 0.75, 1], colorSpace: .sRGB)!
            .draw(fromCenter: center, radius: 0, toCenter: center, radius: reach, options: [])
    }
    if let own = backdrop.provider {
        shine(own, 0.9, reach: rect.width * 1.05)
        for id in ids where id != own { shine(id, own == "claude" ? 0.2 : 0.38, reach: rect.width * 0.42) }
    } else {
        for id in ids { shine(id, 0.4, reach: rect.width * 0.26) }
    }
    if hasDials {
        let size = min(rect.height * 0.21, rect.width * 0.105)
        for (id, left) in zip(ids, [38.0, 72, 61]) {
            drawSmallDial(place(id), radius: size, line: size * 0.42, left: left, tint: Tint.of(id).inner, track: .paper.withAlphaComponent(0.22))
        }
    }
    NSGraphicsContext.restoreGraphicsState()
    let rim = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: radius - 0.5, yRadius: radius - 0.5)
    NSColor.paper.withAlphaComponent(0.4).setStroke()
    rim.stroke()
}

/// The card over something bright, which shows how much comes through.
func drawGlass(_ style: GlassStyle, _ backdrop: Backdrop, in rect: NSRect) {
    let behind = NSRect(x: rect.midX - 23, y: rect.midY - 13, width: 24, height: 24)
    NSGradient(starting: NSColor(hex: 0xFFD27A), ending: NSColor(hex: 0xFF7A59))!
        .draw(in: NSBezierPath(ovalIn: behind), angle: 60)
    drawSmallCard(
        backdrop, in: NSRect(x: rect.midX - 15, y: rect.midY - 6, width: 38, height: 18), radius: 6,
        opacity: style == .clear ? 0.4 : style == .regular ? 0.68 : 0.94, hasDials: false
    )
}

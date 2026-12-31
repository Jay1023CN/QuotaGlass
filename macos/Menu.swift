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
    private var appeared = 0.0
    /// The second half of a double click that turned the page is not meant for what came up under it.
    private var isFresh: Bool { CACurrentMediaTime() - appeared < 0.3 }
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
        appeared = CACurrentMediaTime()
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
        needsDisplay = true
        if let hovered, !isFresh { choose(hovered) }
    }
    /// The same with the right button held since it opened the menu.
    override func rightMouseUp(with event: NSEvent) { mouseUp(with: event) }
    override func rightMouseDragged(with event: NSEvent) { hover(event) }

    /// Reached with the arrow keys, it shows where they are at once.
    override func becomeFirstResponder() -> Bool {
        if NSApp.currentEvent?.type == .keyDown { cursor = choices.firstIndex { $0.isOn() } ?? 0 }
        needsDisplay = true
        return true
    }
    override func resignFirstResponder() -> Bool {
        cursor = nil
        needsDisplay = true
        return true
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

/// A line that changes with the others while the menu is open.
protocol MenuLine: NSView { func update() }

/// What the choices below it are about. The system's own header all but vanishes on glass over a colorful desktop.
final class TitleRow: NSView, MenuLine {
    private let label = NSTextField(labelWithString: ""), title: () -> String

    init(_ title: @escaping @autoclosure () -> String) {
        self.title = title
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: 24))
        autoresizingMask = [.width]
        label.font = .systemFont(ofSize: 11.5, weight: .semibold)
        // Fading the color itself would fix it to the look the app has now, not the menu's.
        label.textColor = .labelColor
        label.alphaValue = 0.8
        addSubview(label)
        update()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    func update() {
        guard label.stringValue != title() else { return }
        label.stringValue = title()
        label.sizeToFit()
        label.setFrameOrigin(NSPoint(x: PictureRow.inset + 6, y: 3))
    }
}

/// A line of words. All of them light up, give way under a press and answer to the keys in the same way.
class WordRow: NSView, MenuLine {
    static let height = 28.0
    let label = NSTextField(labelWithString: "")
    /// Leads to the page before, on pages that have one.
    var back: (() -> Void)?
    private var appeared = 0.0
    private var isLit = false { didSet { if isLit != oldValue { needsDisplay = true } } }
    private var isPressed = false { didSet { if isPressed != oldValue { needsDisplay = true } } }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: Self.height))
        autoresizingMask = [.width]
        label.font = .menuFont(ofSize: 0)
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect, .enabledDuringMouseDrag], owner: self
        ))
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    var isEnabled: Bool { true }
    func perform() {}
    func update() {}

    func put(_ title: String, from x: Double = PictureRow.inset + 6, room: Double) {
        if label.stringValue != title { label.stringValue = title }
        label.textColor = isEnabled ? .labelColor : .disabledControlTextColor
        label.sizeToFit()
        label.frame = NSRect(x: x, y: ((Self.height - label.frame.height) / 2).rounded(), width: min(label.frame.width, room), height: label.frame.height)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard isLit, isEnabled else { return }
        NSColor.labelColor.withAlphaComponent(isPressed ? 0.2 : 0.12).setFill()
        NSBezierPath(roundedRect: bounds.insetBy(dx: PictureRow.inset - 4, dy: 1), xRadius: 8, yRadius: 8).fill()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        appeared = CACurrentMediaTime()
        (isLit, isPressed) = (false, false)
    }

    private func isInside(_ event: NSEvent) -> Bool { bounds.contains(convert(event.locationInWindow, from: nil)) }
    /// Words do not take the click away from the line they stand on.
    override func hitTest(_ point: NSPoint) -> NSView? { frame.contains(point) ? self : nil }
    override var acceptsFirstResponder: Bool { isEnabled }
    override func becomeFirstResponder() -> Bool { isLit = true; return true }
    override func resignFirstResponder() -> Bool { isLit = false; return true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseEntered(with event: NSEvent) { isLit = true }
    override func mouseExited(with event: NSEvent) { (isLit, isPressed) = (false, false) }
    override func mouseDown(with event: NSEvent) { (isLit, isPressed) = (true, true) }
    override func mouseDragged(with event: NSEvent) { isLit = isInside(event); isPressed = isLit }
    override func rightMouseDragged(with event: NSEvent) { mouseDragged(with: event) }
    override func rightMouseUp(with event: NSEvent) { mouseUp(with: event) }
    /// Leaving the line before letting go changes nothing.
    override func mouseUp(with event: NSEvent) {
        isPressed = false
        // The second half of a double click that turned the page is not meant for what came up under it.
        guard isEnabled, isInside(event), CACurrentMediaTime() - appeared > 0.3 else { return }
        perform()
    }
    override func keyDown(with event: NSEvent) {
        if [36, 49, 76].contains(event.keyCode), isEnabled { perform() }
        else if [51, 123].contains(event.keyCode), let back { back() }
        else { super.keyDown(with: event) }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityLabel() -> String? { label.stringValue }
    override func isAccessibilityEnabled() -> Bool { isEnabled }
    override func accessibilityPerformPress() -> Bool {
        if isEnabled { perform() }
        return isEnabled
    }
}

/// Something to do, or the way to another page. What it is about to say can change while the menu is open.
final class ActionRow: WordRow {
    enum Way { case closes, stays, forward, back }
    private let title: () -> String, note: () -> String?, enabled: () -> Bool, way: Way, action: () -> Void
    private let side = NSTextField(labelWithString: "")

    init(
        _ title: @escaping @autoclosure () -> String, note: @escaping @autoclosure () -> String? = nil,
        enabled: @escaping @autoclosure () -> Bool = true, _ way: Way = .closes, action: @escaping () -> Void
    ) {
        (self.title, self.note, self.enabled, self.way, self.action) = (title, note, enabled, way, action)
        super.init()
        side.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        side.textColor = .labelColor
        side.alphaValue = 0.62
        addSubview(side)
        if way == .back { label.font = .systemFont(ofSize: 13, weight: .semibold) }
        update()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isEnabled: Bool { enabled() }

    override func update() {
        let edge = bounds.width - PictureRow.inset - 6, note = note() ?? ""
        if side.stringValue != note { side.stringValue = note }
        side.sizeToFit()
        let width = note.isEmpty ? 0 : side.frame.width
        side.setFrameOrigin(NSPoint(x: edge - width, y: ((Self.height - side.frame.height) / 2).rounded()))
        let left = PictureRow.inset + (way == .back ? 20 : 6)
        put(title(), from: left, room: edge - width - (width > 0 ? 8 : 0) - left)
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard way == .forward || way == .back else { return }
        let x = way == .back ? PictureRow.inset + 8 : bounds.width - PictureRow.inset - 9, tip = way == .back ? 4.5 : -4.5
        let arrow = NSBezierPath()
        arrow.move(to: NSPoint(x: x + tip, y: bounds.midY + 4.5))
        arrow.line(to: NSPoint(x: x, y: bounds.midY))
        arrow.line(to: NSPoint(x: x + tip, y: bounds.midY - 4.5))
        arrow.lineWidth = 1.6
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        NSColor.labelColor.withAlphaComponent(0.75).setStroke()
        arrow.stroke()
    }

    override func perform() {
        guard way == .closes else {
            action()
            return update()
        }
        let action = self.action
        enclosingMenuItem?.menu?.cancelTracking()
        DispatchQueue.main.async(execute: action)
    }

    override func keyDown(with event: NSEvent) {
        if way == .forward, event.keyCode == 124 { perform() } else { super.keyDown(with: event) }
    }
}

/// A line with a switch, which leaves the menu open. The whole line is the switch, not only its small end.
final class SwitchRow: WordRow {
    private let control = NSSwitch(), title: String
    private let isOn: () -> Bool, enabled: () -> Bool, toggle: () -> Void

    init(_ title: String, isOn: @escaping () -> Bool, isEnabled: @escaping () -> Bool = { true }, toggle: @escaping () -> Void) {
        (self.title, self.isOn, enabled, self.toggle) = (title, isOn, isEnabled, toggle)
        super.init()
        control.controlSize = .mini
        control.sizeToFit()
        control.setFrameOrigin(NSPoint(x: bounds.width - PictureRow.inset - 6 - control.frame.width, y: (Self.height - control.frame.height) / 2))
        control.autoresizingMask = [.minXMargin]
        control.refusesFirstResponder = true
        addSubview(control)
        update()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isEnabled: Bool { enabled() }

    override func perform() {
        toggle()
        // One switch can decide whether another one means anything.
        for item in enclosingMenuItem?.menu?.items ?? [] { (item.view as? MenuLine)?.update() }
        NSAccessibility.post(element: self, notification: .valueChanged)
    }

    override func update() {
        let state: NSControl.StateValue = isOn() ? .on : .off
        if control.state != state {
            if window == nil || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { control.state = state } else { control.animator().state = state }
        }
        control.isEnabled = isEnabled
        put(title, room: control.frame.minX - PictureRow.inset - 14)
    }

    override func accessibilityRole() -> NSAccessibility.Role? { .checkBox }
    override func accessibilityValue() -> Any? { isOn() ? 1 : 0 }
}

/// The menu as one window whose pages take each other's place, so nothing flies out sideways over the card.
final class PagedMenu {
    let menu = NSMenu()
    /// The lines of each page; nothing stands for a line between them.
    private var pages: [() -> [NSView?]] = []
    private var clock: Timer?

    init(_ pages: [() -> [NSView?]]) {
        self.pages = pages
        menu.autoenablesItems = false
        // Dark like the card it belongs to.
        menu.appearance = NSAppearance(named: .darkAqua)
        fill(0)
    }

    private func fill(_ page: Int) {
        guard pages.indices.contains(page) else { return }
        menu.removeAllItems()
        for view in pages[page]() {
            guard let view else {
                menu.addItem(.separator())
                continue
            }
            if page > 0 { (view as? WordRow)?.back = { [weak self] in self?.turn(to: 0) } }
            let entry = NSMenuItem()
            entry.view = view
            // Nothing to stop at with the arrow keys.
            entry.isEnabled = !(view is TitleRow)
            menu.addItem(entry)
        }
    }

    /// Once the click is through, as the line that was clicked goes away with its page.
    func turn(to page: Int) {
        RunLoop.main.perform(inModes: [.common]) { [weak self] in self?.fill(page) }
    }

    /// Comes back when the menu is closed.
    func open(at place: NSPoint) {
        // What is going on shows in the lines while they are being looked at.
        let clock = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in
            for item in self?.menu.items ?? [] { (item.view as? ActionRow)?.update() }
        }
        RunLoop.main.add(clock, forMode: .common)
        menu.popUp(positioning: nil, at: place, in: nil)
        clock.invalidate()
        pages = []
    }
}

/// Where the menu goes so the card stays in sight while its look is chosen: beside it, on whichever side is nearest to the pointer.
/// Returns the menu's top left corner, or nothing if there is no room anywhere.
func menuPlace(_ size: NSSize, beside card: NSRect, pointer: NSPoint, in room: NSRect) -> NSPoint? {
    let gap = 12.0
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

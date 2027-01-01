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
        (window as? MenuPanel)?.refresh()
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
    private let lamp = NSView()
    private var isLit = false { didSet { if isLit != oldValue { shine() } } }
    private var isPressed = false { didSet { if isPressed != oldValue { shine() } } }

    private func shine() { lamp.alphaValue = isLit && isEnabled ? (isPressed ? 0.2 : 0.12) : 0 }

    /// The line that led to the page one comes back from is still lit, and goes out while one looks.
    func glowOut() {
        guard !isLit else { return }
        lamp.alphaValue = 0.16
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.7
            context.timingFunction = CAMediaTimingFunction(name: .easeIn)
            lamp.animator().alphaValue = 0
        }
    }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: Self.height))
        autoresizingMask = [.width]
        label.font = .menuFont(ofSize: 0)
        label.lineBreakMode = .byTruncatingTail
        lamp.frame = bounds.insetBy(dx: PictureRow.inset - 4, dy: 1)
        lamp.autoresizingMask = [.width]
        lamp.wantsLayer = true
        lamp.layer?.cornerRadius = 8
        lamp.layer?.cornerCurve = .continuous
        lamp.layer?.backgroundColor = NSColor.paper.cgColor
        lamp.alphaValue = 0
        addSubview(lamp)
        addSubview(label)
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

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        appeared = CACurrentMediaTime()
        (isLit, isPressed) = (false, false)
    }

    /// By its height alone: while its page still slides in, a line can already be clicked where it is going to be.
    private func isInside(_ event: NSEvent) -> Bool {
        let y = convert(event.locationInWindow, from: nil).y
        return y >= bounds.minY && y < bounds.maxY && window.map { NSRect(origin: .zero, size: $0.frame.size).contains(event.locationInWindow) } == true
    }
    override var acceptsFirstResponder: Bool { isEnabled }
    override func becomeFirstResponder() -> Bool { isLit = true; return true }
    override func resignFirstResponder() -> Bool { isLit = false; return true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseEntered(with event: NSEvent) { isLit = true }
    override func mouseMoved(with event: NSEvent) { isLit = true }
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
    let way: Way
    private let title: () -> String, note: () -> String?, enabled: () -> Bool, action: () -> Void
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
        guard let menu = window as? MenuPanel else { return action() }
        menu.close(then: action)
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
        (window as? MenuPanel)?.refresh()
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

/// A thin line between two groups.
final class RuleRow: NSView {
    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: 11))
        autoresizingMask = [.width]
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.paper.withAlphaComponent(0.16).setFill()
        NSRect(x: PictureRow.inset + 6, y: 5, width: bounds.width - PictureRow.inset * 2 - 12, height: 1).fill()
    }
}

/// The lines of one page, one below the other.
private final class MenuPage: NSView {
    static let padding = 5.0
    let rows: [NSView]
    override var isFlipped: Bool { true }

    /// Nothing stands for a line between groups.
    static func with(_ lines: [NSView?]) -> MenuPage {
        var rows: [NSView] = [], y = padding
        for line in lines {
            let row = line ?? RuleRow()
            row.setFrameOrigin(NSPoint(x: 0, y: y))
            y += row.frame.height
            rows.append(row)
        }
        return MenuPage(rows, height: y + padding)
    }

    private init(_ rows: [NSView], height: Double) {
        self.rows = rows
        super.init(frame: NSRect(x: 0, y: 0, width: PictureRow.width, height: height))
        // It is drawn once and then only moved.
        wantsLayer = true
        for row in rows { addSubview(row) }
    }

    required init?(coder: NSCoder) { fatalError("not used") }
}

private final class MenuClip: NSView {
    override var isFlipped: Bool { true }
}

/// The pages of the menu and who is pointed at. Pages push each other aside the way they do in the system's own settings:
/// the next one comes in from the right over one that gives way, and goes back out the way it came.
private final class MenuStage: NSView {
    private let builders: [() -> [NSView?]]
    private var pages: [Int: MenuPage] = [:]
    /// Holds the first page and cuts it off where the second covers it.
    private let under = MenuClip()
    private(set) var at = 0
    /// How far the second page is in.
    private var turn = Spring(0, speed: 17)
    private var tall: Spring
    private var frames: CADisplayLink?
    private var hovered: NSView?
    /// The last thing that moved was a key, so the pointer does not count until it moves again.
    private var isByKeys = false
    var onHeight: (() -> Void)?
    /// The color of the card, so the menu is never grey, whatever lies behind it.
    private let shade = CAGradientLayer(), colors: () -> [NSColor]
    var onCancel: (() -> Void)?

    init(_ builders: [() -> [NSView?]], colors: @escaping () -> [NSColor]) {
        self.builders = builders
        self.colors = colors
        let first = MenuPage.with(builders[0]())
        tall = Spring(first.frame.height, speed: 17)
        super.init(frame: first.frame)
        pages[0] = first
        under.frame = first.frame
        under.wantsLayer = true
        under.clipsToBounds = true
        under.autoresizesSubviews = false
        under.addSubview(first)
        addSubview(under)
        wantsLayer = true
        layer?.masksToBounds = true
        shade.startPoint = CGPoint(x: 0.35, y: 0)
        shade.endPoint = CGPoint(x: 0.65, y: 1)
        shade.frame = bounds
        shade.colors = colors().map(\.cgColor)
        layer?.insertSublayer(shade, at: 0)
        layer?.cornerRadius = MenuPanel.radius
        layer?.cornerCurve = .continuous
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect, .enabledDuringMouseDrag], owner: self
        ))
    }

    required init?(coder: NSCoder) { fatalError("not used") }
    deinit { frames?.invalidate() }

    var height: Double { tall.value.rounded() }
    /// The most room any page needs.
    lazy var tallest = builders.map { MenuPage.with($0()).frame.height }.max() ?? 0

    // MARK: Turning

    private var isStill: Bool { window == nil || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    func show(_ page: Int) {
        guard page != at, builders.indices.contains(page) else { return }
        // Turned back halfway, the page that was leaving is still there and comes back from where it is.
        if pages[page] == nil {
            let next = MenuPage.with(builders[page]())
            pages[page] = next
            (page == 0 ? under : self).addSubview(next)
        }
        (hovered, at) = (nil, page)
        window?.makeFirstResponder(self)
        if page == 0 { (pages[0]?.rows.first { ($0 as? ActionRow)?.way == .forward } as? ActionRow)?.glowOut() }
        if isByKeys, let stop = pages[page]?.rows.first(where: { page == 0 ? ($0 as? ActionRow)?.way == .forward : $0.acceptsFirstResponder }) {
            window?.makeFirstResponder(stop)
        }
        turn.target = Double(page)
        tall.target = pages[page]!.frame.height
        NSAccessibility.post(element: self, notification: .layoutChanged)
        run()
    }

    /// Everything says what it is now. Lines that came or went do so with the page growing or shrinking around them.
    func refresh() {
        // Another background was chosen: it changes with the card.
        shade.colors = colors().map(\.cgColor)
        guard let now = pages[at] else { return }
        for case let row as MenuLine in now.rows { row.update() }
        guard turn.isResting else { return }
        let fresh = MenuPage.with(builders[at]())
        guard fresh.rows.count != now.rows.count else { return }
        hovered = nil
        window?.makeFirstResponder(self)
        (at == 0 ? under : self).addSubview(fresh)
        now.removeFromSuperview()
        pages[at] = fresh
        tall.target = fresh.frame.height
        run()
    }

    func tick() {
        for case let row as ActionRow in pages[at]?.rows ?? [] { row.update() }
    }

    private func run() {
        guard !isStill else {
            turn.settle()
            tall.settle()
            return arrange()
        }
        arrange()
        guard frames == nil else { return }
        let link = displayLink(target: self, selector: #selector(frame(_:)))
        link.add(to: .main, forMode: .common)
        frames = link
    }

    @objc private func frame(_ link: CADisplayLink) {
        let seconds = min(1.0 / 30, max(0, link.targetTimestamp - link.timestamp)) * MenuPanel.pace
        turn.step(seconds)
        tall.step(seconds)
        arrange()
    }

    private func arrange() {
        let share = turn.value, width = bounds.width
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        shade.frame = NSRect(x: 0, y: 0, width: width, height: height)
        if let main = pages[0] {
            main.setFrameOrigin(NSPoint(x: -width * 0.3 * share, y: 0))
            // Both are written on the same glass, so the one below ends where the other begins.
            under.frame = NSRect(x: 0, y: 0, width: width * (1 - share), height: main.frame.height)
            under.alphaValue = max(0, 1 - share * 1.1)
        }
        if let more = pages[1] {
            more.setFrameOrigin(NSPoint(x: width * (1 - share), y: 0))
            more.alphaValue = min(1, share * 2.5)
        }
        CATransaction.commit()
        onHeight?()
        guard turn.isResting, tall.isResting else { return }
        frames?.invalidate()
        frames = nil
        for (index, page) in pages where index != at {
            page.removeFromSuperview()
            pages[index] = nil
        }
        if let window, !isByKeys { point(at: window.mouseLocationOutsideOfEventStream, with: nil) }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard window == nil else { return }
        frames?.invalidate()
        frames = nil
    }

    // MARK: The pointer

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    /// The lines hear of the pointer from here, so that a button held down can wander over all of them, as in any menu.
    override func hitTest(_ point: NSPoint) -> NSView? { frame.contains(point) ? self : nil }

    private func row(at place: NSPoint) -> NSView? {
        let point = convert(place, from: nil)
        guard bounds.contains(point), let page = pages[at] else { return nil }
        // Pages move sideways, so what is at this height is what will be under the pointer.
        return page.rows.first { $0.acceptsFirstResponder && point.y >= $0.frame.minY && point.y < $0.frame.maxY }
    }

    private func point(at place: NSPoint, with event: NSEvent?) {
        let over = row(at: place)
        guard over !== hovered else { return }
        let any = event ?? NSEvent()
        hovered?.mouseExited(with: any)
        hovered = over
        if let event { over?.mouseEntered(with: event) } else { (over as? WordRow)?.mouseEntered(with: any) }
        if over != nil, window?.firstResponder !== self { window?.makeFirstResponder(self) }
    }

    private func follow(_ event: NSEvent) {
        isByKeys = false
        point(at: event.locationInWindow, with: event)
    }

    override func mouseEntered(with event: NSEvent) { follow(event) }
    override func mouseMoved(with event: NSEvent) { follow(event); hovered?.mouseMoved(with: event) }
    override func mouseExited(with event: NSEvent) { hovered?.mouseExited(with: event); hovered = nil }
    override func mouseDragged(with event: NSEvent) { follow(event); hovered?.mouseDragged(with: event) }
    override func mouseDown(with event: NSEvent) { follow(event); hovered?.mouseDown(with: event) }
    override func mouseUp(with event: NSEvent) { follow(event); hovered?.mouseUp(with: event) }
    override func rightMouseDown(with event: NSEvent) { mouseDown(with: event) }
    override func rightMouseDragged(with event: NSEvent) { mouseDragged(with: event) }
    override func rightMouseUp(with event: NSEvent) { mouseUp(with: event) }

    // MARK: Keys

    /// Whatever the line with the keys has no use for.
    override func keyDown(with event: NSEvent) {
        let isShifted = event.modifierFlags.contains(.shift)
        switch event.keyCode {
        case 53: onCancel?()
        case 125: walk(1)
        case 126: walk(-1)
        case 48: walk(isShifted ? -1 : 1)
        case 115, 116: walk(1, fromEnd: true)
        case 119, 121: walk(-1, fromEnd: true)
        case 51, 123: if at > 0 { show(0) }
        default: break
        }
    }

    private func walk(_ step: Int, fromEnd: Bool = false) {
        let stops = (pages[at]?.rows ?? []).filter(\.acceptsFirstResponder)
        guard !stops.isEmpty else { return }
        let now = fromEnd ? nil : stops.firstIndex { $0 === window?.firstResponder || $0 === hovered }
        isByKeys = true
        hovered?.mouseExited(with: NSEvent())
        hovered = nil
        let next = now.map { ($0 + step + stops.count) % stops.count } ?? (step > 0 ? 0 : stops.count - 1)
        window?.makeFirstResponder(stops[next])
        NSAccessibility.post(element: stops[next], notification: .focusedUIElementChanged)
    }

    override func accessibilityRole() -> NSAccessibility.Role? { .group }
}

/// The menu: one piece of glass like the card's. The system's own menu can only swap its lines, never move them.
/// Like the card, the window has room for the largest page and only the glass in it changes size.
final class MenuPanel: NSPanel {
    static let radius = 16.0
    /// Slower than it is, to look at what moves: `-menuPace 0.05`.
    static let pace = { $0 > 0 ? $0 : 1 }(UserDefaults.standard.double(forKey: "menuPace"))
    private static let margin = 40.0
    private let stage: MenuStage, pane: NSView
    /// The glass keeps this edge: the lower one when it stands on top of the card.
    private var edge = 0.0, standsOnCard = false
    private var monitors: [Any] = []
    private var clock: Timer?
    private var isClosing = false
    private var onClose: (() -> Void)?

    init(_ pages: [() -> [NSView?]], colors: @escaping () -> [NSColor]) {
        stage = MenuStage(pages, colors: colors)
        pane = glass(around: stage, radius: Self.radius)
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        title = "QuotaGlass 菜单"
        colorSpace = .sRGB
        makeClear()
        level = NSWindow.Level(rawValue: NSWindow.Level.popUpMenu.rawValue + 1)
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        let root = PaneView(frame: .zero)
        root.addSubview(pane)
        contentView = root
        stage.onHeight = { [weak self] in self?.fit() }
        stage.onCancel = { [weak self] in self?.close(then: nil) }
    }

    /// Room for every page.
    var size: NSSize { NSSize(width: PictureRow.width, height: stage.tallest) }

    func show(_ page: Int) { stage.show(page) }
    func refresh() { stage.refresh() }

    override var canBecomeKey: Bool { true }
    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect { frame }

    /// Something else took the keys: another window, or another app.
    override func resignKey() {
        super.resignKey()
        DispatchQueue.main.async { [weak self] in
            guard let self, isVisible, !isKeyWindow else { return }
            close(then: nil)
        }
    }

    private func fit() {
        let height = stage.height, whole = max(stage.tallest, height), margin = Self.margin
        let bottom = standsOnCard ? edge : edge - whole
        let needed = NSRect(x: frame.minX, y: bottom - margin, width: PictureRow.width + margin * 2, height: whole + margin * 2)
        if needed != frame { setFrame(needed, display: false) }
        let place = NSRect(x: margin, y: margin + (standsOnCard ? whole - height : 0), width: PictureRow.width, height: height)
        if pane.frame != place { pane.frame = place }
    }

    /// `corner` is the upper left one of a menu as large as `size`.
    func open(at corner: NSPoint, onCard: Bool, then done: @escaping () -> Void) {
        standsOnCard = onCard
        edge = onCard ? corner.y - size.height : corner.y
        onClose = done
        setFrameOrigin(NSPoint(x: corner.x - Self.margin, y: 0))
        fit()
        let isStill = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let home = frame
        alphaValue = 0
        // It comes out from under the card.
        if !isStill { setFrameOrigin(NSPoint(x: home.minX, y: home.minY + (onCard ? -8 : 8))) }
        makeKeyAndOrderFront(nil)
        makeFirstResponder(stage)
        NSAnimationContext.runAnimationGroup { context in
            context.duration = isStill ? 0.01 : 0.2 / Self.pace
            context.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.9, 0.3, 1)
            animator().alphaValue = 1
            if !isStill { animator().setFrame(home, display: false) }
        }
        listen()
        // What is going on shows in the lines while they are being looked at.
        clock = Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { [weak self] _ in self?.stage.tick() }
    }

    private func listen() {
        let downs: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .otherMouseDown]
        let held: NSEvent.EventTypeMask = [.rightMouseDragged, .rightMouseUp, .leftMouseDragged, .leftMouseUp]
        monitors = [
            NSEvent.addGlobalMonitorForEvents(matching: downs) { [weak self] _ in self?.close(then: nil) },
            NSEvent.addLocalMonitorForEvents(matching: downs) { [weak self] event in
                guard let self, event.window !== self else { return event }
                // Away with the menu, and nothing else yet.
                close(then: nil)
                return nil
            },
            // The button that opened the menu may still be down. It can be let go over a line.
            NSEvent.addLocalMonitorForEvents(matching: held) { [weak self] event in
                guard let self, event.window !== self, frame.contains(NSEvent.mouseLocation), let here = NSEvent.mouseEvent(
                    with: event.type, location: convertPoint(fromScreen: NSEvent.mouseLocation), modifierFlags: event.modifierFlags,
                    timestamp: event.timestamp, windowNumber: windowNumber, context: nil, eventNumber: event.eventNumber,
                    clickCount: event.clickCount, pressure: event.pressure
                ) else { return event }
                if [.rightMouseUp, .leftMouseUp].contains(event.type) { stage.mouseUp(with: here) } else { stage.mouseDragged(with: here) }
                return event
            },
        ].compactMap { $0 }
    }

    /// Done with at once, even while it is still fading.
    func close(then action: (() -> Void)?) {
        guard !isClosing else { return }
        isClosing = true
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
        clock?.invalidate()
        ignoresMouseEvents = true
        let done = onClose
        onClose = nil
        done?()
        fade(to: 0, duration: 0.14 / Self.pace) { [self] in orderOut(nil) }
        if let action { DispatchQueue.main.async(execute: action) }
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

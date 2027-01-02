import AppKit

/// Where everything on the sheet about versions goes. The Windows one (`Letter` in paint.rs) has the same measures.
private enum Sheet {
    static let width = 400.0, inset = 26.0, button = 38.0
    /// The middle of the ring, how far its marks reach and how many there are.
    static let seal = NSPoint(x: 200, y: 82), reach = 46.0, marks = 48
    /// The notes lie in a field of their own, this far from its edge.
    static let field = 16.0, fieldRadius = 18.0
    static let across = width - inset * 2
    static let head = seal.y + reach + 62
    static let below = 22 + button + 24
}

/// What the ring at the top says.
enum Seal: Equatable {
    /// Looking or fetching: a light runs around, or the marks light up with what has arrived.
    case busy
    /// Nothing newer.
    case done
    /// A newer version.
    case new
    /// What changed.
    case notes
    case problem

    /// Once around from the top: the lights of the dials, running into each other.
    static func color(_ turn: Double) -> NSColor {
        let lights: [(Double, Double, Double)] = [(0.36, 0.80, 1), (0.50, 0.58, 1), (0.82, 0.50, 1), (1, 0.58, 0.48), (0.36, 0.80, 1)]
        let at = (turn - floor(turn)) * 4, index = min(3, Int(at)), share = at - Double(index)
        let (a, b) = (lights[index], lights[index + 1])
        return NSColor(srgbRed: a.0 + (b.0 - a.0) * share, green: a.1 + (b.1 - a.1) * share, blue: a.2 + (b.2 - a.2) * share, alpha: 1)
    }
}

/// The ring: 48 marks that light up one after the other, and a sign written in the middle.
private final class SealView: NSView {
    /// How long it takes until nothing moves any more.
    static let settles = 1.05
    private(set) var seal = Seal.busy
    private var age = 0.0
    /// What has arrived of a download.
    private var share: Spring?
    private var isStill: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    var isMoving: Bool { !isStill && (seal == .busy || age < Self.settles) }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { true }

    func show(_ next: Seal) {
        // Still looking: the light goes on from where it is.
        if next == .busy, seal == .busy, age > 0 { return }
        seal = next
        share = nil
        age = 0
        needsDisplay = true
    }

    func step(_ seconds: Double, arrived: Double?) {
        guard isMoving else { return }
        age += seconds
        if seal == .busy, let arrived {
            var next = share ?? Spring(0, speed: 14)
            next.target = max(next.target, min(1, arrived))
            next.step(seconds)
            share = next
        }
        needsDisplay = true
    }

    private func lit(_ index: Int) -> Double {
        let at = Double(index) / Double(Sheet.marks)
        if seal == .busy {
            if let share { return min(1, max(0, (share.value - at) * Double(Sheet.marks))) }
            let behind = (isStill ? 0.26 : age / 1.15) - at
            return pow(max(0, 1 - (behind - floor(behind)) / 0.62), 1.5) * (isStill ? 1 : min(1, age / 0.25))
        }
        return isStill ? 1 : min(1, max(0, (age - at * 0.55) / 0.14))
    }

    private func tint(_ index: Int) -> NSColor {
        let at = Double(index) / Double(Sheet.marks)
        return seal == .problem ? NSColor(srgbRed: 1, green: 0.56 + 0.24 * at, blue: 0.34 + 0.16 * at, alpha: 1) : Seal.color(at)
    }

    override func draw(_ dirty: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        let middle = NSPoint(x: bounds.midX, y: bounds.midY)
        // Shadows are measured in the screen's own pixels.
        let fine = window?.backingScaleFactor ?? 2
        func mark(_ index: Int, _ from: Double, _ to: Double, _ width: Double) -> NSBezierPath {
            let angle = Double(index) / Double(Sheet.marks) * 2 * .pi, path = NSBezierPath()
            path.move(to: NSPoint(x: middle.x + sin(angle) * from, y: middle.y - cos(angle) * from))
            path.line(to: NSPoint(x: middle.x + sin(angle) * to, y: middle.y - cos(angle) * to))
            path.lineWidth = width
            path.lineCapStyle = .round
            return path
        }
        for index in 0..<Sheet.marks {
            let on = lit(index)
            // A mark leaps a little as it lights up.
            let leap = seal == .busy ? on * 0.9 : 6.4 * on * (1 - on)
            let inner = 34.5 - leap, outer = Sheet.reach - 1.5 + leap
            NSColor.paper.withAlphaComponent(0.17 * (1 - on)).setStroke()
            mark(index, inner, outer, 2.6).stroke()
            guard on > 0 else { continue }
            let color = tint(index)
            context.saveGState()
            context.setShadow(offset: .zero, blur: 12 * fine, color: color.withAlphaComponent(0.85 * on).cgColor)
            color.paler(0.06 + 0.2 * min(1, leap)).withAlphaComponent(on).setStroke()
            mark(index, inner, outer, 2.6 + 0.3 * min(1, leap)).stroke()
            context.restoreGState()
        }
        // The sign in the middle is written rather than shown.
        let passed = isStill ? 1 : min(1, max(0, (age - 0.38) / 0.5)), written = 1 - pow(1 - passed, 4)
        context.setShadow(offset: .zero, blur: 9 * fine, color: NSColor.paper.withAlphaComponent(0.5).cgColor)
        NSColor.paper.setStroke()
        func write(_ points: [(Double, Double)], _ share: Double, width: Double = 4.7) {
            guard share > 0 else { return }
            let places = points.map { NSPoint(x: middle.x + $0.0 * 1.15, y: middle.y + $0.1 * 1.15) }
            func length(_ a: NSPoint, _ b: NSPoint) -> Double { hypot(b.x - a.x, b.y - a.y) }
            var left = zip(places, places.dropFirst()).reduce(0) { $0 + length($1.0, $1.1) } * min(1, share)
            let path = NSBezierPath()
            path.move(to: places[0])
            for (a, b) in zip(places, places.dropFirst()) where left > 0 {
                let whole = length(a, b), t = min(1, left / whole)
                path.line(to: NSPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t))
                left -= whole
            }
            path.lineWidth = width
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            path.stroke()
        }
        switch seal {
        case .busy: break
        case .done: write([(-11, 0.8), (-3.4, 8.4), (11.4, -7.6)], written)
        case .new:
            write([(0, 11), (0, -10.5)], written * 1.5)
            write([(0, -10.5), (-8.8, -1.7)], (written - 0.5) * 2)
            write([(0, -10.5), (8.8, -1.7)], (written - 0.5) * 2)
        case .notes:
            for (index, y) in [-8.0, 0, 8].enumerated() {
                write([(-10.5, y), (index == 2 ? 2.5 : 10.5, y)], (written - Double(index) * 0.2) / 0.6)
            }
        case .problem:
            write([(0, -11.5), (0, 2.5)], written * 1.4)
            NSColor.paper.withAlphaComponent(max(0, (written - 0.75) * 4)).setStroke()
            write([(0, 10.2), (0, 10.25)], 1, width: 5.6)
        }
    }
}

/// One of the ring's marks, lying beside the notes.
private final class MarkView: NSView {
    init(_ color: NSColor, at middle: NSPoint) {
        super.init(frame: NSRect(x: middle.x - 1.5, y: middle.y - 6, width: 3, height: 12))
        wantsLayer = true
        layer?.backgroundColor = color.paler(0.06).cgColor
        layer?.cornerRadius = 1.5
        layer?.shadowColor = color.cgColor
        layer?.shadowOpacity = 0.9
        layer?.shadowRadius = 3.5
        layer?.shadowOffset = .zero
    }

    required init?(coder: NSCoder) { fatalError("not used") }
}

/// With a mouse the system wants a scroller that takes up room beside the text. This one always lies over the edge.
private final class NotesScroll: NSScrollView {
    override var scrollerStyle: NSScroller.Style {
        get { .overlay }
        set { super.scrollerStyle = .overlay }
    }
}

/// Keeps what a push button does for the keyboard and for VoiceOver, with the look of the sheet.
private final class SheetButton: NSButton {
    private let isMain: Bool, perform: () -> Void
    private var isOver = false, isDown = false, isFocused = false

    init(_ label: String, isMain: Bool, frame: NSRect, perform: @escaping () -> Void) {
        self.isMain = isMain
        self.perform = perform
        super.init(frame: frame)
        isBordered = false
        focusRingType = .none
        setButtonType(.momentaryPushIn)
        wantsLayer = true
        layer?.cornerRadius = frame.height / 2
        layer?.cornerCurve = .continuous
        title = label
        attributedTitle = NSAttributedString(string: label, attributes: [
            .font: SheetType.font(14, isStrong: true),
            .foregroundColor: isMain ? NSColor(srgbRed: 0.13, green: 0.17, blue: 0.52, alpha: 1) : .paper,
        ])
        target = self
        action = #selector(act)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .activeAlways, .mouseEnteredAndExited], owner: self))
        dress(animated: false)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    @objc private func act() { perform() }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseEntered(with event: NSEvent) { isOver = true; dress() }
    override func mouseExited(with event: NSEvent) { isOver = false; dress() }
    override func mouseDown(with event: NSEvent) {
        isDown = true
        dress()
        super.mouseDown(with: event)
        isDown = false
        dress()
    }

    func setFocused(_ value: Bool) {
        isFocused = value
        dress(animated: false)
    }

    override func resignFirstResponder() -> Bool {
        setFocused(false)
        return super.resignFirstResponder()
    }

    private func dress(animated: Bool = true) {
        guard let layer else { return }
        let alpha = isMain ? (isDown ? 0.72 : isOver ? 1 : 0.92) : isDown ? 0.32 : isOver ? 0.25 : 0.15
        CATransaction.begin()
        CATransaction.setDisableActions(!animated || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
        CATransaction.setAnimationDuration(isDown ? 0.08 : 0.18)
        let before = layer.presentation()?.backgroundColor ?? layer.backgroundColor
        layer.backgroundColor = NSColor.paper.withAlphaComponent(alpha).cgColor
        layer.borderWidth = isFocused ? 2 : isMain ? 0 : 0.75
        layer.borderColor = (isFocused ? Seal.color(0) : NSColor.paper.withAlphaComponent(0.2)).cgColor
        // A view's own layer does not animate by itself.
        if !CATransaction.disableActions(), window != nil, let before {
            let move = CABasicAnimation(keyPath: "backgroundColor")
            move.fromValue = before
            layer.add(move, forKey: "dress")
        }
        CATransaction.commit()
    }
}

/// Chinese faces by name, so that a strong title cannot make the text after it strong as well.
private enum SheetType {
    static func font(_ size: Double, isStrong: Bool = false) -> NSFont {
        NSFont(name: isStrong ? "PingFangSC-Semibold" : "PingFangSC-Regular", size: size) ?? .systemFont(ofSize: size, weight: isStrong ? .semibold : .regular)
    }

    static func line(_ text: String, height: Double, size: Double, isStrong: Bool = false, alpha: Double = 1, before: Double = 0) -> NSAttributedString {
        let style = NSMutableParagraphStyle(), font = font(size, isStrong: isStrong)
        style.minimumLineHeight = height
        style.maximumLineHeight = height
        style.paragraphSpacingBefore = before
        return NSAttributedString(string: text, attributes: [
            .font: font, .foregroundColor: NSColor.paper.withAlphaComponent(alpha), .paragraphStyle: style,
            // A line of a fixed height puts its letters at the bottom.
            .baselineOffset: (height - (font.ascender - font.descender)) / 2,
        ])
    }
}

/// What the sheet says at one moment.
struct Bulletin {
    struct Button {
        let label: String
        var isMain = false
        let perform: () -> Void
    }
    var seal: Seal
    var title: String
    var subtitle: String
    /// A line on its own, in the middle.
    var remark = ""
    /// Above the notes, if anything.
    var caption = ""
    var items: [ReleaseLetterItem] = []
    var buttons: [Button]
}

/// Everything below the ring. Another one takes its place when there is something else to say.
private final class SheetPage: PaneView {
    override var mouseDownCanMoveWindow: Bool { true }
    private(set) var height = 0.0
    private(set) var buttons: [SheetButton] = []
    private let scroll = NotesScroll(), sight = PaneView(), fade = CAGradientLayer()
    private var observation: NSObjectProtocol?
    private var unseen = 0.0
    private let notes = NSTextView(frame: .zero)

    static func with(_ bulletin: Bulletin, limit: Double) -> SheetPage {
        let page = SheetPage(frame: .zero)
        page.fill(bulletin, limit: limit)
        return page
    }

    deinit { if let observation { NotificationCenter.default.removeObserver(observation) } }

    private static let centered = {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        style.lineBreakMode = .byTruncatingTail
        return style
    }()

    private func label(_ text: NSAttributedString, _ frame: NSRect) {
        let field = NSTextField(labelWithAttributedString: text)
        field.frame = frame
        addSubview(field)
    }

    private func fill(_ bulletin: Bulletin, limit: Double) {
        wantsLayer = true
        label(Lettering.line(bulletin.title, size: 21, weight: .bold, color: .paper, style: Self.centered),
              NSRect(x: Sheet.inset, y: Sheet.seal.y + Sheet.reach + 12, width: Sheet.across, height: 28))
        label(Lettering.line(bulletin.subtitle, size: 13.5, weight: .regular, color: .paper.withAlphaComponent(0.76), style: Self.centered),
              NSRect(x: Sheet.inset, y: Sheet.seal.y + Sheet.reach + 43, width: Sheet.across, height: 19))
        var end = Sheet.head
        if !bulletin.remark.isEmpty {
            let field = NSTextField(wrappingLabelWithString: bulletin.remark)
            field.font = SheetType.font(13.5)
            field.textColor = .paper.withAlphaComponent(0.86)
            field.alignment = .center
            field.isSelectable = false
            let size = field.sizeThatFits(NSSize(width: Sheet.across, height: 200))
            field.frame = NSRect(x: Sheet.inset, y: end + 8, width: Sheet.across, height: ceil(size.height))
            addSubview(field)
            end = field.frame.maxY
        }
        if !bulletin.items.isEmpty { end = put(bulletin, limit: limit) }
        height = end + Sheet.below
        frame.size = NSSize(width: Sheet.width, height: height)
        // All are equally wide.
        let count = Double(max(1, bulletin.buttons.count)), width = (Sheet.across - (count - 1) * 10) / count
        buttons = bulletin.buttons.enumerated().map { index, button in
            let place = NSRect(x: Sheet.inset + Double(index) * (width + 10), y: height - 24 - Sheet.button, width: width, height: Sheet.button)
            return SheetButton(button.label, isMain: button.isMain, frame: place, perform: button.perform)
        }
        buttons.forEach(addSubview)
    }

    /// The buttons keep to the lower edge of the glass while it changes its height.
    func fit(_ tall: Double) {
        for button in buttons { button.setFrameOrigin(NSPoint(x: button.frame.minX, y: tall - 24 - Sheet.button)) }
    }

    /// The notes in their field. Returns where it ends.
    private func put(_ bulletin: Bulletin, limit: Double) -> Double {
        let text = NSMutableAttributedString()
        func add(_ line: NSAttributedString) {
            if text.length > 0 { text.append(NSAttributedString(string: "\n")) }
            text.append(line)
        }
        func indented(_ line: NSAttributedString) -> NSAttributedString {
            let line = NSMutableAttributedString(attributedString: line), all = NSRange(location: 0, length: line.length)
            line.enumerateAttribute(.paragraphStyle, in: all) { value, range, _ in
                guard let style = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle else { return }
                style.firstLineHeadIndent = 16
                style.headIndent = 16
                line.addAttribute(.paragraphStyle, value: style, range: range)
            }
            return line
        }
        if !bulletin.caption.isEmpty { add(SheetType.line(bulletin.caption, height: 18, size: 12, isStrong: true, alpha: 0.64)) }
        // Titles alone are set closer together than titles with something to say.
        let gap = bulletin.items.allSatisfy(\.body.isEmpty) ? 7.0 : 14.0
        var starts: [Int] = []
        for item in bulletin.items {
            let before = text.length == 0 ? 0 : gap
            let at = text.length == 0 ? 0 : text.length + 1
            starts.append(at)
            if let title = item.title, !title.isEmpty {
                add(indented(SheetType.line(title, height: 22, size: 14.5, isStrong: true, before: before)))
                if !item.body.isEmpty { add(indented(SheetType.line(item.body, height: 21.5, size: 13.5, alpha: 0.82))) }
            } else {
                add(indented(SheetType.line(item.body, height: 21.5, size: 13.5, alpha: 0.9, before: before)))
            }
        }
        let width = Sheet.across - Sheet.field * 2
        notes.isEditable = false
        notes.drawsBackground = false
        notes.focusRingType = .none
        notes.importsGraphics = false
        notes.isVerticallyResizable = false
        notes.isHorizontallyResizable = false
        notes.textContainerInset = NSSize(width: Sheet.field, height: Sheet.field)
        notes.textContainer?.lineFragmentPadding = 0
        notes.textContainer?.widthTracksTextView = false
        notes.textContainer?.heightTracksTextView = false
        notes.textContainer?.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
        notes.selectedTextAttributes = [.backgroundColor: NSColor.paper.withAlphaComponent(0.24)]
        notes.textStorage?.setAttributedString(text)
        guard let manager = notes.layoutManager, let container = notes.textContainer else { return Sheet.head }
        manager.ensureLayout(for: container)
        // Each item starts with one of the ring's marks.
        for (index, start) in starts.enumerated() {
            let glyph = manager.glyphIndexForCharacter(at: start)
            let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            // The middle of a Chinese character, above the line it stands on.
            let y = Sheet.field + line.minY + manager.location(forGlyphAt: glyph).y - 5.2
            notes.addSubview(MarkView(Seal.color(Double(index) / Double(max(1, starts.count - 1)) * 0.68), at: NSPoint(x: Sheet.field + 3, y: y)))
        }
        let whole = ceil(manager.usedRect(for: container).maxY) + Sheet.field * 2
        let top = Sheet.head + 20, shown = min(whole, max(120, limit - top - Sheet.below))
        let area = NSRect(x: Sheet.inset, y: top, width: Sheet.across, height: shown)

        let well = PaneView(frame: area)
        well.wantsLayer = true
        well.layer?.cornerRadius = Sheet.fieldRadius
        well.layer?.cornerCurve = .continuous
        well.layer?.backgroundColor = NSColor.paper.withAlphaComponent(0.075).cgColor
        well.layer?.borderWidth = 0.75
        well.layer?.borderColor = NSColor.paper.withAlphaComponent(0.13).cgColor
        addSubview(well)

        unseen = whole - shown
        sight.frame = area
        scroll.frame = sight.bounds
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.scrollerStyle = .overlay
        scroll.hasVerticalScroller = unseen > 0
        scroll.verticalScrollElasticity = unseen > 0 ? .allowed : .none
        scroll.verticalScroller?.knobStyle = .light
        notes.frame = NSRect(x: 0, y: 0, width: area.width, height: whole)
        scroll.horizontalScrollElasticity = .none
        scroll.documentView = notes
        sight.addSubview(scroll)
        addSubview(sight)
        if unseen > 0 {
            // Notes fade out toward an edge that has more behind it.
            sight.wantsLayer = true
            fade.frame = sight.bounds
            fade.startPoint = CGPoint(x: 0.5, y: 0)
            fade.endPoint = CGPoint(x: 0.5, y: 1)
            sight.layer?.mask = fade
            scroll.contentView.postsBoundsChangedNotifications = true
            observation = NotificationCenter.default.addObserver(
                forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main
            ) { [weak self] _ in self?.shadeEdges() }
            shadeEdges()
        }
        return area.maxY
    }

    private func shadeEdges() {
        let at = scroll.documentVisibleRect.minY, reach = 30 / sight.bounds.height
        func clear(_ more: Double) -> CGColor { NSColor.ink.withAlphaComponent(1 - min(1, max(0, more / 18))).cgColor }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        fade.colors = [clear(at), NSColor.ink.cgColor, NSColor.ink.cgColor, clear(unseen - at)]
        fade.locations = [0, NSNumber(value: reach), NSNumber(value: 1 - reach), 1]
        CATransaction.commit()
    }

    /// Whether the very last line can be brought into sight, for the tests.
    func scrollToEnd() -> Bool {
        notes.scroll(NSPoint(x: 0, y: notes.frame.height))
        guard let manager = notes.layoutManager, let container = notes.textContainer else { return false }
        return scroll.documentVisibleRect.maxY >= manager.usedRect(for: container).maxY + Sheet.field
    }
}

/// Moves the sheet wherever it is taken hold of, and holds the light in its glass.
private final class SheetView: PaneView {
    override var mouseDownCanMoveWindow: Bool { true }
}

private final class SheetPanel: NSPanel {
    var dismiss: (() -> Void)?
    var onTab: (() -> Void)?
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.keyCode == 53 || event.keyCode == 13 && event.modifierFlags.contains(.command) {
            dismiss?()
            return
        }
        super.sendEvent(event)
        if event.type == .keyDown, event.keyCode == 48 { onTab?() }
    }
    override func cancelOperation(_ sender: Any?) { dismiss?() }
}

/// Everything about versions on one sheet of the card's own glass: looking for a newer one, what it brings, fetching it,
/// and what the installed one changed. The ring stays while the words below it change and the glass grows or shrinks to fit.
final class UpdateDialog: NSObject, NSWindowDelegate {
    private static let margin = 44.0
    private let updates: Updates, isPreview: Bool, colors: () -> [NSColor]
    private let panel = SheetPanel(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
    private let root = PaneView(frame: .zero), sheet: SheetView, pane: NSView
    private let shade = CAGradientLayer(), lights = [CAGradientLayer(), CAGradientLayer()]
    private let seal = SealView(frame: NSRect(x: Sheet.seal.x - 64, y: Sheet.seal.y - 64, width: 128, height: 128))
    private var page: SheetPage?
    private var leaving: SheetPage?
    private var room = NSRect.zero
    private var height = Spring(300, speed: 15), turn = Spring(1, speed: 15), presence = Spring(0, speed: 15)
    private var frames: CADisplayLink?
    private var closing = false
    /// An answer that comes after something else was asked is not shown.
    private var request = 0
    private var offered: ReleaseMetadata?
    private var isInstalling = false
    var onClose: (() -> Void)?

    init(updates: Updates, preview: Bool = false, colors: @escaping () -> [NSColor]) {
        self.updates = updates
        self.isPreview = preview
        self.colors = colors
        sheet = SheetView(frame: NSRect(x: 0, y: 0, width: Sheet.width, height: 300))
        pane = glass(around: sheet, radius: Metrics.radius)
        super.init()
        panel.makeClear()
        panel.colorSpace = .sRGB
        panel.level = .floating
        panel.isMovableByWindowBackground = true
        panel.delegate = self
        panel.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        panel.dismiss = { [weak self] in self?.dismiss() }
        panel.onTab = { [weak self] in
            guard let self else { return }
            page?.buttons.forEach { $0.setFocused(self.panel.firstResponder === $0) }
        }
        sheet.wantsLayer = true
        sheet.layer?.cornerRadius = Metrics.radius
        sheet.layer?.cornerCurve = .continuous
        sheet.layer?.masksToBounds = true
        shade.startPoint = CGPoint(x: 0.35, y: 0)
        shade.endPoint = CGPoint(x: 0.65, y: 1)
        sheet.layer?.insertSublayer(shade, at: 0)
        for (index, light) in lights.enumerated() {
            light.type = .radial
            light.startPoint = CGPoint(x: 0.5, y: 0.5)
            light.endPoint = CGPoint(x: 1, y: 1)
            light.frame = CGRect(x: (index == 0 ? Sheet.seal.x + 70 : Sheet.seal.x - 80) - 230, y: Sheet.seal.y - 14 - 190, width: 460, height: 380)
            sheet.layer?.insertSublayer(light, above: shade)
        }
        sheet.addSubview(seal)
        root.addSubview(pane)
        panel.contentView = root
    }

    deinit { frames?.invalidate() }

    // MARK: Showing

    /// The glass stands in the middle of a window with room for the tallest sheet, so only the glass has to change its size.
    private var limit: Double { min(620, max(300, room.height - 24)) }

    func show(notes: Bool) {
        let isNew = !panel.isVisible || closing
        closing = false
        panel.ignoresMouseEvents = false
        if isNew {
            room = (NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main)?.visibleFrame ?? .zero
            let size = NSSize(width: Sheet.width + Self.margin * 2, height: limit + Self.margin * 2)
            panel.setFrame(NSRect(x: room.midX - size.width / 2, y: room.midY - size.height / 2, width: size.width, height: size.height), display: false)
            if !panel.isVisible { presence = Spring(0, speed: 15) }
        }
        presence.target = 1
        if notes { tellNotes() } else { look() }
        arrange()
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
        run()
    }

    private func say(_ bulletin: Bulletin) {
        let next = SheetPage.with(bulletin, limit: limit), isFirst = page == nil || !panel.isVisible
        leaving?.removeFromSuperview()
        leaving = page
        page = next
        sheet.addSubview(next, positioned: .below, relativeTo: seal)
        seal.show(bulletin.seal)
        panel.title = "QuotaGlass · \(bulletin.title)"
        height.target = next.height
        turn = Spring(0, speed: 15)
        turn.target = 1
        if isFirst {
            height.settle()
            turn.settle()
        }
        dress(bulletin.seal)
        // Return means the main button, except that nothing is installed by a stray key.
        let main = Array(zip(next.buttons, bulletin.buttons)).last(where: { $0.1.isMain })?.0 ?? next.buttons.last
        (bulletin.seal == .new ? next.buttons.first : main)?.keyEquivalent = "\r"
        for (index, button) in next.buttons.enumerated() { button.nextKeyView = next.buttons[(index + 1) % next.buttons.count] }
        panel.makeFirstResponder(next.buttons.last)
        arrange()
        run()
    }

    private func dress(_ seal: Seal) {
        CATransaction.begin()
        CATransaction.setAnimationDuration(NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.45)
        shade.colors = colors().map(\.cgColor)
        let warm = seal == .problem
        for (light, color) in zip(lights, warm
            ? [NSColor(srgbRed: 1, green: 0.5, blue: 0.3, alpha: 1), NSColor(srgbRed: 0.9, green: 0.36, blue: 0.5, alpha: 1)]
            : [NSColor(srgbRed: 0.36, green: 0.62, blue: 1, alpha: 1), NSColor(srgbRed: 0.72, green: 0.4, blue: 1, alpha: 1)]) {
            light.colors = [0.36, 0.20, 0.06, 0].map { color.withAlphaComponent($0).cgColor }
            light.locations = [0, 0.35, 0.7, 1]
        }
        CATransaction.commit()
    }

    private func run() {
        guard frames == nil, panel.isVisible else { return }
        let link = root.displayLink(target: self, selector: #selector(frame(_:)))
        link.add(to: .main, forMode: .common)
        frames = link
    }

    @objc private func frame(_ link: CADisplayLink) {
        let seconds = min(1.0 / 30, max(0, link.targetTimestamp - link.timestamp)) * MenuPanel.pace
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            height.settle()
            turn.settle()
            presence.settle()
        } else {
            height.step(seconds)
            turn.step(seconds)
            presence.step(seconds)
        }
        seal.step(seconds, arrived: isInstalling ? updates.arrived : nil)
        arrange()
        if closing, presence.isResting { return panel.close() }
        guard height.isResting, turn.isResting, presence.isResting, !seal.isMoving else { return }
        stop()
    }

    private func stop() {
        frames?.invalidate()
        frames = nil
    }

    private func arrange() {
        let tall = height.value, shown = min(1, max(0, presence.value))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        // It rises a little as it comes up.
        pane.frame = NSRect(x: Self.margin, y: ((root.bounds.height - tall) / 2 + 14 * (1 - shown)).rounded(), width: Sheet.width, height: tall.rounded())
        shade.frame = NSRect(x: 0, y: 0, width: Sheet.width, height: tall)
        panel.alphaValue = shown
        // The old words go at once; the new ones wait until the glass has made room.
        let share = turn.value
        leaving?.alphaValue = max(0, 1 - share * 3.5)
        if let page {
            let clear = min(1, max(0, (share - 0.4) / 0.58))
            page.alphaValue = clear
            page.setFrameOrigin(NSPoint(x: 0, y: 8 * (1 - clear)))
            page.fit(tall.rounded())
        }
        CATransaction.commit()
        if turn.isResting {
            leaving?.removeFromSuperview()
            leaving = nil
        }
    }

    private func dismiss() {
        guard !closing else { return }
        closing = true
        request += 1
        panel.ignoresMouseEvents = true
        presence = Spring(presence.value, speed: 30)
        presence.target = 0
        run()
    }

    func windowWillClose(_ notification: Notification) {
        request += 1
        stop()
        onClose?()
    }

    // MARK: What there is to say

    private var using: String { "现在用的是 \(Updates.installed)" }

    private func closeButton(_ label: String, isMain: Bool = false) -> Bulletin.Button {
        .init(label: label, isMain: isMain) { [weak self] in self?.dismiss() }
    }

    private func look() {
        request += 1
        let asked = request
        offered = nil
        isInstalling = false
        say(Bulletin(seal: .busy, title: "正在检查更新", subtitle: using, buttons: [closeButton("关闭")]))
        if isPreview { return rehearse(asked) }
        updates.inspect { [weak self] result in
            guard let self, asked == request else { return }
            switch result {
            case .success(let found?): offer(found)
            case .success(nil): sayCurrent()
            case .failure(let error): sayProblem("没能检查更新", error.localizedDescription)
            }
        }
    }

    private func sayCurrent() {
        // What there is to know without opening the whole list.
        let titles = Self.items(Updates.bundledNotes).filter { $0.title != nil }.prefix(5).map { ReleaseLetterItem(title: $0.title, body: "") }
        let day = ReleaseLetterItem.dayLabel(Updates.installed).map { " · \($0)" } ?? ""
        say(Bulletin(seal: .done, title: "已经是最新版", subtitle: Updates.installed + day, caption: "这一版更新了", items: titles, buttons: [
            .init(label: "完整日志") { [weak self] in self?.tellNotes() }, closeButton("好", isMain: true),
        ]))
    }

    private func offer(_ release: ReleaseMetadata) {
        offered = release
        say(Bulletin(seal: .new, title: "新版 \(release.version)", subtitle: using, items: Self.items(release.body), buttons: [
            closeButton("以后再说"), .init(label: "立即更新", isMain: true) { [weak self] in self?.install() },
        ]))
    }

    private func install() {
        guard let offered else { return }
        isInstalling = true
        say(Bulletin(seal: .busy, title: "正在更新到 \(offered.version)", subtitle: "装好后会自己重新打开", buttons: [closeButton("关闭")]))
        if !isPreview { updates.check(expectedVersion: offered.version) }
    }

    /// How an update that was asked for here goes on.
    func report(_ message: String) {
        guard isInstalling, panel.isVisible, !message.hasPrefix("正在") else { return }
        isInstalling = false
        sayProblem("更新没有完成", message)
    }

    private func sayProblem(_ title: String, _ message: String) {
        say(Bulletin(seal: .problem, title: title, subtitle: using, remark: message, buttons: [
            closeButton("关闭"), .init(label: "重试", isMain: true) { [weak self] in self?.look() },
        ]))
    }

    private func tellNotes() {
        request += 1
        let asked = request
        isInstalling = false
        offered = nil
        func tell(_ body: String?) {
            let items = Self.items(body), day = ReleaseLetterItem.dayLabel(Updates.installed).map { "\($0)的更新" } ?? "更新说明"
            say(Bulletin(seal: .notes, title: "QuotaGlass \(Updates.installed)", subtitle: day,
                         remark: items.isEmpty ? "这个版本没有附上更新说明。" : "", items: items, buttons: [closeButton("好", isMain: true)]))
        }
        if let notes = Updates.bundledNotes { return tell(notes) }
        say(Bulletin(seal: .busy, title: "正在读取更新说明", subtitle: using, buttons: [closeButton("关闭")]))
        updates.notes { [weak self] result in
            guard let self, asked == request else { return }
            switch result {
            case .success(let body): tell(body)
            case .failure(let error): sayProblem("没能读取更新说明", error.localizedDescription)
            }
        }
    }

    /// Without what only concerns Windows.
    private static func items(_ notes: String?) -> [ReleaseLetterItem] {
        ReleaseLetterItem.parse(notes ?? "").filter { !($0.title ?? $0.body).hasPrefix("Windows") }
    }

    /// Nothing is looked up or installed in a demo: `-sheet new|problem|long` picks the answer.
    private func rehearse(_ asked: Int) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.6) { [weak self] in
            guard let self, asked == request else { return }
            let notes = Updates.bundledNotes ?? ""
            switch UserDefaults.standard.string(forKey: "sheet") {
            case "problem": sayProblem("没能检查更新", "连不上 GitHub，稍后再试")
            case "new", "long":
                let body = UserDefaults.standard.string(forKey: "sheet") == "long" ? Array(repeating: notes, count: 4).joined(separator: "\n") : notes
                offer(ReleaseMetadata(tag_name: "v9999.1231.1", assets: [], draft: false, prerelease: false, body: body))
                if body != notes {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                        print("last line in sight:", self?.page?.scrollToEnd() ?? false)
                        fflush(stdout)
                    }
                }
            default: sayCurrent()
            }
        }
    }
}

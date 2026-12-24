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

/// The small words of one dial: a row for each ring with its color, window, share and countdown.
/// Kept as a picture, because they move far more often than they change.
private struct Words {
    let key: String
    let width: Double
    let image: NSImage

    init(key: String, rows: [(color: NSColor, title: String, value: String, caption: String)]) {
        self.key = key
        func line(_ string: String, _ weight: NSFont.Weight, _ opacity: Double) -> NSAttributedString {
            NSAttributedString(string: string, attributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: weight),
                .foregroundColor: NSColor.white.withAlphaComponent(opacity),
            ])
        }
        let lines = rows.map { (line($0.title, .regular, 0.88), line($0.value, .semibold, 1), line($0.caption, .regular, 0.72)) }
        let titles = lines.map { $0.0.size().width }.max() ?? 0, values = lines.map { $0.1.size().width }.max() ?? 0
        let captions = lines.map { $0.2.size().width }.max() ?? 0
        let gap = 9.0, first = 9.0
        width = (first + titles + gap + values + (captions > 0 ? gap + captions : 0)).rounded(.up)
        // Room around the words for their shadow.
        let margin = Self.margin
        image = NSImage(
            size: NSSize(width: width + margin * 2, height: Spot.row * Double(rows.count) + margin * 2), flipped: true
        ) { _ in
            withShadow {
                for (index, (row, line)) in zip(rows, lines).enumerated() {
                    let middle = margin + Spot.row * (Double(index) + 0.5)
                    row.color.setFill()
                    NSBezierPath(roundedRect: NSRect(x: margin, y: middle - 5, width: 3, height: 10), xRadius: 1.5, yRadius: 1.5).fill()
                    func draw(_ text: NSAttributedString, at x: Double) {
                        text.draw(at: NSPoint(x: margin + x, y: middle - text.size().height / 2))
                    }
                    draw(line.0, at: first)
                    draw(line.1, at: first + titles + gap + values - line.1.size().width)
                    draw(line.2, at: first + titles + gap + values + gap)
                }
            }
            return true
        }
    }

    static let margin = 6.0
}

/// `lit` may end between two marks: the leading one then fades in, which keeps a moving ring smooth.
private func drawRing(_ ring: Ring, center: NSPoint, lit: Double, opening: Double, tint: Tint, isLow: Bool, look: Festival, glow: Glow) {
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

private extension NSColor {
    convenience init(hex: Int) {
        self.init(
            srgbRed: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255, alpha: 1
        )
    }
}

/// The marks of a dial, flying. It exists only while they do, so the panel under it need not be redrawn.
private final class ConfettiView: NSView {
    private let middle: NSPoint
    private let colors: [NSColor]
    var time = 0.0 { didSet { needsDisplay = true } }

    init(frame: NSRect, middle: NSPoint, tint: Tint) {
        self.middle = middle
        colors = [tint.color(0), tint.color(1), .white, NSColor(hex: 0xFFD66B)]
        super.init(frame: frame)
        autoresizingMask = [.width, .height]
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        for index in 0..<Piece.count {
            guard let piece = Piece(index, at: time) else { continue }
            let x = middle.x + piece.x, y = middle.y + piece.y
            let dx = sin(piece.turn) * piece.length, dy = -cos(piece.turn) * piece.length
            let path = NSBezierPath()
            path.move(to: NSPoint(x: x - dx, y: y - dy))
            path.line(to: NSPoint(x: x + dx, y: y + dy))
            path.lineWidth = 2.4
            path.lineCapStyle = .round
            colors[piece.color].withAlphaComponent(piece.opacity).setStroke()
            path.stroke()
        }
    }
}

/// The dials, and one provider's detail under them. It is as large as the panel can get; `size` is how much of it shows.
final class PanelView: NSView {
    private let model: Model
    private let showMenu: () -> Void
    /// Called for each step of the way when the panel grows or shrinks.
    var onSize: (() -> Void)?
    private(set) var size = NSSize.zero
    /// What the panel may need without asking the window for more.
    private(set) var room = NSSize.zero
    private(set) var expanded: String?
    /// Stays set while the detail closes, so it does not go blank on the way out.
    private var shown: String?
    private var hovered: String?
    /// The dials' readings, from left to right.
    private var readings: [Reading] = []
    private var isClock = false
    private var festival: Festival?
    /// Every moving value, by what it moves: a ring's level, a dial's presence, the pointer's lift.
    private var springs: [String: Spring] = [:]
    /// Where each dial is, one spring for each of `Spot.fields`.
    private var spots: [String: [Spring]] = [:]
    private var words: [String: Words] = [:]
    private var glow = Glow()
    private var opened = 0.0, warned = 0.0, lastFrame = 0.0
    /// A ring that has something to tell comes before a festival.
    private var hasNews = false
    private var low: Set<String> = []
    /// Rings on their way back to full, seen lower before.
    private var refilling: Set<String> = []
    private var cheer: Cheer?
    private var confetti: ConfettiView?
    /// Exists only while something moves; otherwise the view wakes twice a minute to keep its times right.
    private var frames: CADisplayLink?
    private var idle: Timer?

    /// A dial under the pointer's button. It counts as a drag after five points; until then it is a click.
    private struct Hold {
        let id: String
        let from: NSPoint
        /// From the pointer to the dial's center, so it does not jump into the hand.
        let grip: NSPoint
        var isDragging = false
    }
    /// The lower edge under the pointer's button.
    private struct Pull {
        let from: NSPoint
        let height: Double
        var share: Double?
    }
    private var hold: Hold?
    private var pull: Pull?
    private var pointer = NSPoint.zero
    /// The last few places of the pointer, for how fast it was going when let go.
    private var trail: [(time: Double, point: NSPoint)] = []
    private var lookBefore: Look?
    private var isAtEdge = false
    private var swipe = 0.0, hasSwiped = false

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        self.showMenu = showMenu
        super.init(frame: .zero)
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        reload()
        settleSize()
    }

    required init?(coder: NSCoder) { fatalError("not used") }
    deinit { idle?.invalidate() }

    /// The panel's picture and the part of it that is out of date.
    private var picture: CGContext?
    private var outdated = NSRect.null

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
        hasNews = !low.isEmpty || readings.contains { model.uncheered($0.id) != nil }
            || dials.flatMap(\.hands).contains { ($0.remaining ?? 0) - (model.seen[$0.id] ?? 100) >= 5 }
        idle = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.reload() }
        animate()
    }

    func reload() {
        readings = model.visible(model.readings(now: Date().timeIntervalSince1970 * 1000))
        let full = readings.allSatisfy { ($0.headline?.remaining ?? 0) >= 99.5 }
        festival = Festival.on(model.pretendDate ?? Date(), allFull: full)
        let nowLow = Set(readings.flatMap(\.dial.hands).filter { ($0.remaining ?? 100) <= 10 }.map(\.id))
        if !nowLow.isSubset(of: low) { warned = CACurrentMediaTime() }
        low = nowLow
        if let expanded, !readings.contains(where: { $0.id == expanded }) { self.expanded = nil }
        updateRoom()
        needsDisplay = true
        if window != nil { animate() }
    }

    /// The layout or the order changed, here or on the other panel.
    func rearrange() {
        readings = model.visible(readings)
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
        // Twice: the words are written from the rings' levels, and the dials then make room for the words.
        for _ in 0..<2 {
            _ = step(0)
            for key in springs.keys { springs[key]?.settle() }
            for id in spots.keys { for field in Spot.fields.indices { spots[id]?[field].settle() } }
        }
        settleSize()
    }

    /// Takes the right size at once.
    func settleSize() {
        for (key, value) in sizeGoals { springs[key] = Spring(value, speed: 13) }
        takeSize()
    }

    /// Option-click a dial and the three of them tell the time for a moment.
    func showClock(for seconds: Double = 10) {
        guard !isClock else { return }
        isClock = true
        needsDisplay = true
        animate()
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in self?.endClock() }
    }

    private func endClock() {
        isClock = false
        springs = springs.filter { !$0.key.hasSuffix("-clock") }
        needsDisplay = true
        animate()
    }

    // MARK: Size

    private var arrangement: Arrangement { model.look.arrangement(for: readings.count) }
    private var failureHeight: Double { model.failure == nil ? 0 : Metrics.failure }
    private var stage: Double { springs["stage"]?.value ?? arrangement.height }

    private var sizeGoals: [(String, Double)] {
        let width = arrangement.width(readings.count)
        let detail = readings.first { $0.id == expanded }.map { Metrics.detail($0, width: width) } ?? 0
        return [("stage", arrangement.height), ("fold", detail), ("width", width), ("failure", failureHeight)]
    }

    private func takeSize() {
        func value(_ key: String) -> Double { springs[key]?.value ?? 0 }
        size = NSSize(width: value("width"), height: value("stage") + value("fold") + value("failure"))
        onSize?()
    }

    private func updateRoom() {
        let count = readings.count
        let shapes = Arrangement.allCases.filter { $0 != .spotlight || count > 1 }
        let width = shapes.map { $0.width(count) }.max() ?? 0
        let height = shapes.map { shape in
            shape.height + (readings.map { Metrics.detail($0, width: shape.width(count)) }.max() ?? 0)
        }.max() ?? 0
        // The edge gives a little beyond its end.
        let needed = NSSize(width: width, height: height + Metrics.failure + 10)
        guard needed != room else { return }
        room = needed
        onSize?()
    }

    // MARK: Motion

    // A ring moves for one reason at a time, and the more useful reason wins:
    // 1. Its number changed. It goes from what you last saw to what is true now, and a reset gets its cheer on arrival.
    // 2. Little is left. It blinks three times.
    // 3. You asked for a refresh. A light goes round until the answer is in.
    // 4. It is a festival. Six seconds after opening, or until you click.
    // With nothing to say, nothing moves. While something is in your hand, only that and what makes way for it does.

    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    private var dials: [Dial] { isClock ? Dial.clock(Date(), on: readings.map(\.id)) : readings.map(\.dial) }
    /// A dial or the edge is being dragged.
    var isPulling: Bool { hold?.isDragging == true || pull?.share != nil }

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
        endCheer()
        // Or the logos would keep the pixels of a size they only passed through.
        marks.values.forEach { $0.recache() }
    }

    @objc private func frame(_ link: CADisplayLink) {
        let seconds = min(1.0 / 20, max(0, link.timestamp - lastFrame))
        lastFrame = link.timestamp
        if !step(seconds) {
            let wasMoved = needsFinalDraw
            needsFinalDraw = false
            rest()
            if wasMoved { needsDisplay = true }
        }
    }

    /// Dials changed size, so the logos need one last drawing.
    private var needsFinalDraw = false

    /// Moves one value toward its target and says whether it changed.
    private func ease(_ key: String, from start: @autoclosure () -> Double, to target: Double, speed: Double, _ seconds: Double) -> Bool {
        var spring = springs[key] ?? Spring(start(), speed: speed)
        let before = spring.value
        spring.target = target
        if reduceMotion { spring.settle() } else { spring.step(seconds) }
        springs[key] = spring
        return spring.value != before || !spring.isResting
    }

    /// Moves the dials to their places and the panel to its size. Returns whether anything did.
    private func arrange(_ dials: [Dial], _ seconds: Double) -> Bool {
        var moving = false, resized = false
        for (key, goal) in sizeGoals {
            if key == "stage", let share = pull?.share {
                let height = Arrangement.gauges.height + (Arrangement.rings.height - Arrangement.gauges.height) * share
                resized = resized || springs[key]?.value != height
                springs[key] = Spring(height, speed: 13)
            } else if ease(key, from: goal, to: goal, speed: 13, seconds) {
                resized = true
            }
        }
        if resized {
            takeSize()
            moving = true
        }

        let isHeart = if !isClock, case .heart = festival?.shape { true } else { false }
        for (index, dial) in dials.enumerated() {
            let id = dial.provider
            func place(_ arrangement: Arrangement) -> Spot {
                Spot(
                    arrangement, index: index, count: dials.count, rows: dial.hands.count,
                    wordsWidth: words[id]?.width ?? 0, isHeart: isHeart
                )
            }
            let goal = pull?.share.map { Spot.between(place(.gauges), place(.rings), $0) } ?? place(arrangement)
            var values = spots[id] ?? Spot.fields.map { Spring(goal[keyPath: $0], speed: 13) }
            for (field, key) in Spot.fields.enumerated() {
                let before = values[field].value
                values[field].target = goal[keyPath: key]
                if pull?.share != nil || reduceMotion { values[field].settle() } else { values[field].step(seconds) }
                moving = moving || values[field].value != before || !values[field].isResting
            }
            if let hold, hold.isDragging, hold.id == id {
                // The dial stays inside the glass even when the hand does not.
                let reach = 52 * values[2].value + 9
                let x = max(reach, min(size.width - reach, pointer.x + hold.grip.x))
                let y = max(reach, min(max(reach, stage - reach), pointer.y + hold.grip.y))
                values[0] = Spring(x, speed: 13)
                values[1] = Spring(y, speed: 13)
                moving = true
            }
            spots[id] = values
        }
        return moving
    }

    private func spot(_ id: String) -> Spot? {
        guard let values = spots[id] else { return nil }
        var spot = Spot(.rings, index: 0, count: 1, rows: 1, wordsWidth: 0, isHeart: false)
        for (field, key) in Spot.fields.enumerated() { spot[keyPath: key] = values[field].value }
        return spot
    }

    /// Advances everything by one frame and redraws only what changed. Returns whether anything still moves.
    private func step(_ seconds: Double) -> Bool {
        let now = CACurrentMediaTime(), dials = self.dials
        var moving = isClock || isPulling

        let isLow = !isClock && !low.isEmpty
        glow.warning = isLow && !reduceMotion ? Glow.blink(now - warned) : 0
        let isWarning = isLow && !reduceMotion && now - warned < 3
        let isSearching = model.asked && !reduceMotion
        let isParty = festival != nil && !hasNews && !isSearching && !isClock && expanded == nil && cheer == nil
            && !isPulling && !reduceMotion && now - opened < Festival.playTime - 1

        let hadLight = glow.party > 0 || glow.search > 0
        let party = ease("party", from: 0, to: isParty ? 1 : 0, speed: 6, seconds)
        let search = ease("search", from: 0, to: isSearching ? 1 : 0, speed: 8, seconds)
        glow.party = springs["party"]?.value ?? 0
        glow.partyPhase += seconds * glow.party
        glow.search = springs["search"]?.value ?? 0
        glow.searchPhase += seconds
        let isLit = hadLight || party || search || isParty || isSearching || isWarning
        moving = moving || isLit

        var levels: Set<String> = []
        for dial in dials {
            for hand in dial.hands {
                let target = hand.remaining ?? 0
                if ease("level " + hand.id, from: isClock ? 0 : model.seen[hand.id] ?? 0, to: target, speed: 8, seconds) {
                    levels.insert(dial.provider)
                } else if !isClock, hand.remaining != nil {
                    model.seen[hand.id] = target
                }
                guard !isClock, hand.remaining != nil else { continue }
                let left = target - (springs["level " + hand.id]?.value ?? target)
                if left >= 5, target >= 95, model.seen[hand.id] != nil { refilling.insert(hand.id) }
                if left < 1.5 { arrive(hand, on: dial, now: now) }
            }
            write(dial)
        }

        let isArranging = arrange(dials, seconds)
        var isWhole = isArranging
        for dial in dials {
            let id = dial.provider, isHeld = hold?.isDragging == true && hold?.id == id
            let focus = ease("focus " + id, from: 1, to: isClock || expanded == nil || expanded == id ? 1 : 0.64, speed: 16, seconds)
            let lift = ease("lift " + id, from: 0, to: isHeld ? 2 : hovered == id && !isPulling ? 1 : 0, speed: 20, seconds)
            let held = ease("held " + id, from: 0, to: isHeld ? 1 : 0, speed: 18, seconds)
            if focus || lift || held {
                moving = true
                needsFinalDraw = true
                setNeedsDisplay(dialArea(id))
                setNeedsDisplay(wordsArea(id))
            } else if levels.contains(id) {
                moving = true
                setNeedsDisplay(dialArea(id))
                setNeedsDisplay(wordsArea(id))
            } else if isLit || cheer?.provider == id {
                setNeedsDisplay(dialArea(id))
            }
        }
        for arrangement in Arrangement.allCases {
            isWhole = ease("dot \(arrangement)", from: 0, to: arrangement == self.arrangement ? 1 : 0, speed: 16, seconds) || isWhole
        }
        if ease("edge", from: 0, to: pull != nil ? 1 : isAtEdge ? 0.7 : 0, speed: 16, seconds) {
            moving = true
            setNeedsDisplay(NSRect(x: 0, y: size.height - 12, width: size.width, height: 12))
        }
        if let cheer {
            moving = true
            confetti?.time = now - cheer.start
            if now - cheer.start >= cheer.length || isClock { endCheer() }
        }
        if ease("detail", from: 1, to: 1, speed: 16, seconds) {
            setNeedsDisplay(NSRect(x: 0, y: stage, width: size.width, height: size.height - stage))
            moving = true
        }
        if isWhole {
            moving = true
            needsFinalDraw = true
            needsDisplay = true
        }
        return moving
    }

    /// A ring reached its number. Says so if that was a reset: once, one dial at a time, and not while something is held.
    private func arrive(_ hand: Hand, on dial: Dial, now: Double) {
        guard cheer == nil, window != nil, hold == nil, pull == nil, let spot = spot(dial.provider) else { return }
        let reset = hand.id == dial.hands.last?.id ? model.uncheered(dial.provider) : nil
        guard reset != nil || refilling.contains(hand.id) else { return }
        refilling.remove(hand.id)
        if let reset { model.didCheer(reset) }
        guard !reduceMotion else { return }
        cheer = Cheer(provider: dial.provider, hand: hand.id, isBig: reset != nil, start: now)
        if reset != nil {
            let view = ConfettiView(frame: bounds, middle: NSPoint(x: spot.x, y: spot.y), tint: .of(dial.provider))
            addSubview(view)
            confetti = view
        }
    }

    private func endCheer() {
        guard cheer != nil else { return }
        cheer = nil
        confetti?.removeFromSuperview()
        confetti = nil
        needsDisplay = true
    }

    // MARK: Drawing

    private func dialArea(_ id: String) -> NSRect {
        guard let spot = spot(id) else { return .zero }
        let reach = 60 * spot.scale
        return NSRect(x: spot.x - reach, y: spot.y - reach, width: reach * 2, height: reach * 2)
    }

    private func wordsArea(_ id: String) -> NSRect {
        guard let spot = spot(id), let image = words[id]?.image else { return .zero }
        let margin = Words.margin
        return NSRect(
            x: spot.x + spot.wordsX - margin, y: spot.y + spot.wordsY - margin, width: image.size.width, height: image.size.height
        )
    }

    /// What a hand reads right now, on its way or there.
    private func value(_ hand: Hand) -> String {
        let target = hand.remaining ?? 0, level = springs["level " + hand.id]?.value ?? target
        return isClock || hand.remaining == nil || level == target ? hand.value : percent(level)
    }

    private func write(_ dial: Dial) {
        let rows = dial.hands.enumerated().map { index, hand in
            let tint = index == dial.hands.count - 1 ? Tint.of(dial.provider) : Tint.of(dial.provider).inner
            return (color: tint.color(0), title: hand.title, value: hand.remaining == nil ? "" : value(hand), caption: hand.caption)
        }
        let key = rows.map { "\($0.title) \($0.value) \($0.caption)" }.joined(separator: "/")
        if words[dial.provider]?.key != key { words[dial.provider] = Words(key: key, rows: rows) }
    }

    override var needsDisplay: Bool { didSet { if needsDisplay { outdated = .infinite } } }

    override func setNeedsDisplay(_ rect: NSRect) {
        outdated = outdated.union(rect)
        super.setNeedsDisplay(rect)
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        needsDisplay = true
    }

    override var wantsUpdateLayer: Bool { true }

    /// Draws into a picture of our own. Left to itself, the system moves a layer this busy to the GPU after a while,
    /// which costs 50 MB and a dropped frame or two.
    override func updateLayer() {
        let scale = window?.backingScaleFactor ?? 2
        let width = Int(bounds.width * scale), height = Int(bounds.height * scale)
        guard width > 0, height > 0 else { return }
        if picture?.width != width || picture?.height != height {
            picture = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: window?.colorSpace?.cgColorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
            )
            picture?.translateBy(x: 0, y: Double(height))
            picture?.scaleBy(x: scale, y: -scale)
            outdated = bounds
        }
        let area = outdated.intersection(bounds).integral
        outdated = .null
        guard let picture, !area.isEmpty else { return }
        picture.saveGState()
        picture.clip(to: area)
        picture.clear(area)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: picture, flipped: true)
        paint(area)
        NSGraphicsContext.restoreGraphicsState()
        picture.restoreGState()
        layer?.contents = picture.makeImage()
    }

    /// Only for still pictures; on screen `updateLayer` paints.
    override func draw(_ dirtyRect: NSRect) { paint(dirtyRect) }

    private func paint(_ area: NSRect) {
        NSBezierPath(rect: NSRect(origin: .zero, size: size)).addClip()
        let now = Date().timeIntervalSince1970 * 1000, time = CACurrentMediaTime()
        // The one in your hand goes over the others.
        let held = hold?.isDragging == true ? hold?.id : nil
        let dials = self.dials.filter { $0.provider != held } + self.dials.filter { $0.provider == held }
        for dial in dials { draw(dial, in: area, time: time) }
        drawDots()

        let detail = readings.first { $0.id == shown }
        let fold = springs["fold"]?.value ?? 0
        if let detail, fold > 0 {
            let reveal = min(1, fold / Metrics.detail(detail, width: arrangement.width(readings.count)))
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: NSRect(x: 0, y: stage, width: size.width, height: fold)).addClip()
            NSGraphicsContext.current?.cgContext.setAlpha(reveal * (springs["detail"]?.value ?? 1))
            draw(detail, now: now)
            NSGraphicsContext.restoreGraphicsState()
        }
        if let message = model.failure {
            let row = NSRect(x: 24, y: size.height - Metrics.failure, width: size.width - 48, height: 20)
            text(message, in: row, size: 11.5, side: .center)
        }
        let edge = springs["edge"]?.value ?? 0
        if edge > 0.01 {
            let width = 64 + 20 * edge
            NSColor.white.withAlphaComponent(0.8 * edge).setFill()
            NSBezierPath(
                roundedRect: NSRect(x: (size.width - width) / 2, y: size.height - 6, width: width, height: 3), xRadius: 1.5, yRadius: 1.5
            ).fill()
        }
    }

    private func draw(_ dial: Dial, in outdated: NSRect, time: Double) {
        let id = dial.provider, area = dialArea(id), wordsRect = wordsArea(id)
        guard outdated.intersects(area) || outdated.intersects(wordsRect), let spot = spot(id) else { return }
        let alpha = (dial.isStale ? 0.6 : 1) * (springs["focus " + id]?.value ?? 1)
        let center = NSPoint(x: spot.x, y: spot.y), scale = spot.scale * (1 + 0.03 * (springs["lift " + id]?.value ?? 0))
        let context = NSGraphicsContext.current?.cgContext

        if outdated.intersects(area) {
            NSGraphicsContext.saveGraphicsState()
            // Faded as one, or the logo would stay bright.
            context?.setAlpha(alpha)
            if alpha < 1 { context?.beginTransparencyLayer(in: area, auxiliaryInfo: nil) }
            let look = isClock ? Festival.none : festival ?? .none
            NSGraphicsContext.saveGraphicsState()
            context?.translateBy(x: center.x, y: center.y)
            context?.scaleBy(x: scale, y: scale)
            for (index, hand) in dial.hands.enumerated() {
                let isOuter = index == dial.hands.count - 1
                let target = hand.remaining ?? 0
                let level = springs["level " + hand.id]?.value ?? target
                // Whole marks at rest, parts of one on the way there. Anything left at all lights one.
                let whole = target > 0 ? min(72, max(1, (target * 0.72).rounded())) : 0
                let isLow = !isClock && target <= 10
                let light = cheer.flatMap { cheer in
                    cheer.provider == id && (cheer.isBig || cheer.hand == hand.id)
                        ? cheer.glow(time - cheer.start, over: glow) : nil
                }
                drawRing(
                    isOuter ? .outer : .inner, center: .zero, lit: min(72, max(0, whole + (level - target) * 0.72)),
                    opening: max(0, min(1, spot.opening)), tint: isLow ? .red : isOuter ? .of(id) : Tint.of(id).inner,
                    isLow: isLow, look: look, glow: light ?? glow
                )
            }
            NSGraphicsContext.restoreGraphicsState()
            drawLogo(
                id, center: NSPoint(x: center.x, y: center.y + spot.logoY * scale), size: spot.logoSize * scale,
                opacity: dial.hands.contains { $0.remaining != nil } ? 1 : 0.55
            )
            if spot.figureAlpha > 0.01 {
                figure(
                    value(dial.tightest), center: NSPoint(x: center.x, y: center.y + spot.figureY * scale),
                    size: spot.figureSize * scale, opacity: spot.figureAlpha
                )
            }
            if alpha < 1 { context?.endTransparencyLayer() }
            NSGraphicsContext.restoreGraphicsState()
        }
        if outdated.intersects(wordsRect), let image = words[id]?.image {
            // A dial on the move leaves its words behind, or they would run into the others'.
            image.draw(
                in: wordsRect, from: .zero, operation: .sourceOver, fraction: alpha * (1 - (springs["held " + id]?.value ?? 0)),
                respectFlipped: true, hints: nil
            )
        }
    }

    private var choices: [Arrangement] { Arrangement.allCases.filter { $0 != .spotlight || readings.count > 1 } }

    private func dot(_ index: Int) -> NSPoint {
        NSPoint(x: size.width / 2 + (Double(index) - Double(choices.count - 1) / 2) * 22, y: stage - 13)
    }

    private func drawDots() {
        for (index, choice) in choices.enumerated() {
            let center = dot(index), chosen = springs["dot \(choice)"]?.value ?? 0, side = 6 + 0.9 * chosen
            NSColor.white.withAlphaComponent(0.35 + 0.6 * chosen).setFill()
            NSBezierPath(ovalIn: NSRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side)).fill()
        }
    }

    private var moreButton: NSRect {
        NSRect(x: size.width - 24 - 20, y: stage, width: 28, height: Metrics.detailHeader)
    }

    private func draw(_ reading: Reading, now: Double) {
        let left = 24.0, full = arrangement.width(readings.count), width = full - 48
        var row = NSRect(x: left, y: stage, width: width, height: Metrics.detailHeader)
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
        guard !Metrics.isNarrow(full) else {
            draw(reading.windows + reading.notes, from: row, now: now)
            return
        }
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

    /// Where the pointer is, measured from the panel's top left corner, which never moves while it changes size.
    private var pointerNow: NSPoint {
        guard let window else { return .zero }
        let mouse = NSEvent.mouseLocation
        return NSPoint(x: mouse.x - window.frame.minX, y: window.frame.maxY - mouse.y)
    }

    private func dial(at point: NSPoint) -> String? {
        readings.first { reading in
            guard let spot = spot(reading.id) else { return false }
            return hypot(point.x - spot.x, point.y - spot.y) < 56 * spot.scale || wordsArea(reading.id).contains(point)
        }?.id
    }

    private func isEdge(_ point: NSPoint) -> Bool {
        arrangement != .spotlight && !isClock && point.y > size.height - 8 && point.y < size.height + 4
            && point.x > Metrics.radius && point.x < size.width - Metrics.radius
    }

    private func hover(at point: NSPoint?) {
        let id = point.flatMap(dial(at:)), edge = point.map(isEdge) ?? false
        guard hovered != id || isAtEdge != edge else { return }
        if isAtEdge != edge { (edge ? NSCursor.resizeUpDown : .arrow).set() }
        hovered = id
        isAtEdge = edge
        animate()
    }

    override func mouseMoved(with event: NSEvent) { hover(at: pointerNow) }
    override func mouseExited(with event: NSEvent) { if !isPulling { hover(at: nil) } }
    /// Dials, dots, the edge and the more button take clicks; anywhere else drags a desktop panel.
    override var mouseDownCanMoveWindow: Bool { false }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let place = superview.map { convert(point, from: $0) } ?? point
        return NSRect(origin: .zero, size: size).contains(place) ? self : nil
    }

    override func mouseDown(with event: NSEvent) {
        let point = pointerNow
        pointer = point
        trail = [(event.timestamp, point)]
        if let index = choices.indices.first(where: { hypot(point.x - dot($0).x, point.y - dot($0).y) < 10 }) {
            choose(choices[index])
        } else if isEdge(point) {
            pull = Pull(from: point, height: stage)
            animate()
        } else if let id = dial(at: point), let spot = spot(id) {
            hold = Hold(id: id, from: point, grip: NSPoint(x: spot.x - point.x, y: spot.y - point.y))
        } else if expanded != nil, moreButton.contains(point) {
            showMenu()
        } else if window?.isMovableByWindowBackground == true {
            window?.performDrag(with: event)
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard hold != nil || pull != nil else { return }
        pointer = pointerNow
        trail = trail.suffix(4) + [(event.timestamp, pointer)]
        if let pull {
            var share = edgeShare(height: pull.height + pointer.y - pull.from.y)
            if reduceMotion { share = share > 0.5 ? 1 : 0 }
            if pull.share != nil || abs(pointer.y - pull.from.y) >= 2 { self.pull?.share = share }
        } else if let held = hold {
            if !held.isDragging {
                guard !isClock, hypot(pointer.x - held.from.x, pointer.y - held.from.y) >= 5 else { return }
                hold?.isDragging = true
                lookBefore = model.look
                NSCursor.closedHand.set()
            }
            model.look.drag(held.id, x: pointer.x + held.grip.x, y: pointer.y + held.grip.y, among: readings.map(\.id))
        }
        animate()
    }

    /// Points per second over the last few places.
    private func speed(at time: Double) -> NSPoint {
        guard let first = trail.first, let last = trail.last, time - last.time < 0.06 else { return .zero }
        let seconds = max(0.016, last.time - first.time)
        func limited(_ value: Double) -> Double { max(-1500, min(1500, value / seconds)) }
        return NSPoint(x: limited(last.point.x - first.point.x), y: limited(last.point.y - first.point.y))
    }

    override func mouseUp(with event: NSEvent) {
        let speed = speed(at: event.timestamp)
        if let pull {
            self.pull = nil
            if let share = pull.share { choose(abs(speed.y) > 350 ? (speed.y > 0 ? .rings : .gauges) : share > 0.5 ? .rings : .gauges) }
        } else if let held = hold {
            hold = nil
            if held.isDragging {
                // It carries on the way the hand was going, then settles.
                spots[held.id]?[0].velocity = speed.x
                spots[held.id]?[1].velocity = speed.y
                lookBefore = nil
                model.keepLook()
                NSCursor.arrow.set()
            } else if event.modifierFlags.contains(.option) {
                showClock()
            } else if !isClock {
                toggle(held.id)
            }
        }
        hover(at: pointerNow)
        animate()
    }

    /// Escape puts everything back. Says whether there was anything to put back.
    func cancelDrag() -> Bool {
        guard hold != nil || pull != nil else { return false }
        hold = nil
        pull = nil
        if let lookBefore { model.look = lookBefore }
        lookBefore = nil
        NSCursor.arrow.set()
        animate()
        return true
    }

    /// A sideways swipe with two fingers goes to the next layout, once for each swipe.
    override func scrollWheel(with event: NSEvent) {
        if event.phase == .began { (swipe, hasSwiped) = (0, false) }
        guard event.phase == .changed, !hasSwiped, !isPulling, abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY) else { return }
        swipe += event.scrollingDeltaX
        guard abs(swipe) > 40, let index = choices.firstIndex(of: arrangement) else { return }
        hasSwiped = true
        let next = index + (swipe < 0 ? 1 : -1)
        if choices.indices.contains(next) { choose(choices[next]) }
    }

    override func rightMouseDown(with event: NSEvent) { showMenu() }

    private func choose(_ arrangement: Arrangement) {
        model.look.choose(arrangement)
        model.keepLook()
        animate()
    }

    fileprivate func toggle(_ id: String) { open(expanded == id ? nil : id) }

    // MARK: VoiceOver

    override func isAccessibilityElement() -> Bool { false }

    override func accessibilityChildren() -> [Any]? {
        func element(_ label: String, _ value: String, _ help: String, _ area: NSRect, press: @escaping () -> Void) -> DialElement {
            let element = DialElement()
            element.press = press
            element.setAccessibilityParent(self)
            element.setAccessibilityRole(.button)
            element.setAccessibilityLabel(label)
            element.setAccessibilityValue(value)
            element.setAccessibilityHelp(help)
            element.setAccessibilityFrameInParentSpace(NSRect(
                x: area.minX, y: bounds.height - area.maxY, width: area.width, height: area.height
            ))
            return element
        }
        let dials = readings.map { reading in
            element(reading.name, reading.dial.hands.map {
                $0.remaining == nil ? $0.caption : "\($0.title)剩余 \($0.value)，\($0.caption)重置"
            }.joined(separator: "；"), "展开或收起明细", dialArea(reading.id)) { [weak self] in self?.toggle(reading.id) }
        }
        let dots = choices.enumerated().map { index, choice in
            let center = dot(index)
            return element(
                choice.title, choice == arrangement ? "已选" : "", "换成这种排版",
                NSRect(x: center.x - 11, y: center.y - 11, width: 22, height: 22)
            ) { [weak self] in self?.choose(choice) }
        }
        return dials + dots
    }
}

private final class DialElement: NSAccessibilityElement {
    var press: (() -> Void)?

    override func accessibilityPerformPress() -> Bool {
        press?()
        return true
    }
}

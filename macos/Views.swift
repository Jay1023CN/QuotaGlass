import AppKit

// Everything is drawn by hand in AppKit. SwiftUI alone would cost more memory than the rest of the app.

private enum Side { case left, center, right }

/// Draws one line, vertically centered in `rect`, and returns its width. `beside` is the size of the words it shares a line with.
@discardableResult
private func text(
    _ string: String, in rect: NSRect, size: Double, weight: NSFont.Weight = .medium, side: Side = .left,
    color: NSColor = .paper, opacity: Double = 1, beside: Double? = nil
) -> Double {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    style.alignment = side == .left ? .left : side == .right ? .right : .center
    let line = Lettering.line(string, size: size, weight: weight, color: color.withAlphaComponent(opacity), style: style)
    let bounds = line.size()
    withShadow {
        // Words of any height and script share one baseline. Only a line that has to be cut needs its rectangle.
        guard bounds.width > rect.width else {
            let spare = rect.width - bounds.width
            line.draw(with: NSRect(
                x: rect.minX + (side == .left ? 0 : side == .right ? spare : spare / 2), y: Lettering.baseline(rect.midY, size: beside ?? size),
                width: 0, height: 0
            ), options: [])
            return
        }
        line.draw(in: NSRect(x: rect.minX, y: rect.midY - bounds.height / 2, width: rect.width, height: bounds.height))
    }
    return bounds.width
}

/// A name on the left and its value on the right; a long name gives way.
/// `isClose` puts the value right after its name.
private func pair(_ name: String, _ value: String, in rect: NSRect, weight: NSFont.Weight = .medium, valueOffset: Double? = nil) {
    if let used = valueOffset, !value.isEmpty {
        let title = NSRect(x: rect.minX, y: rect.minY, width: used - 7, height: rect.height)
        text(name, in: title, size: 13.5, weight: weight, opacity: 0.86)
        text(value, in: NSRect(x: rect.minX + used, y: rect.minY, width: rect.width - used, height: rect.height), size: Lettering.size(of: value), weight: .bold, beside: 13.5)
        return
    }
    let measured = Lettering.line(value, size: Lettering.size(of: value), weight: .bold, color: .paper).size().width
    let needed = Lettering.line(name, size: 13.5, weight: weight, color: .paper).size().width
    let factor = value.isEmpty ? 1 : min(1, max(0.85, (rect.width - 9) / (needed + measured)))
    let used = value.isEmpty ? 0 : text(value, in: rect, size: Lettering.size(of: value) * factor, weight: .bold, side: .right, beside: 13.5) + 8
    text(
        name, in: NSRect(x: rect.minX, y: rect.minY, width: max(0, rect.width - used), height: rect.height), size: 13.5 * factor, weight: weight,
        opacity: value.isEmpty ? 1 : 0.86, beside: 13.5
    )
}

/// The small words of one dial: a row for each ring with its window in the color of the ring, its share and countdown.
/// Kept as a picture, because they move far more often than they change.
private struct Words {
    typealias Row = (color: NSColor, title: String, value: String, caption: String, isLow: Bool)
    struct Text: Equatable {
        let title, value, caption: String
        let isLow: Bool
    }
    let text: [Text]
    let lit: Bool
    let width: Double
    let image: NSImage

    init(provider: String, text: [Text], lit: Bool, limit: Double) {
        self.text = text
        self.lit = lit
        let tint = Tint.of(provider)
        let rows: [Row] = text.enumerated().map { index, row in
            let color = (index == text.count - 1 ? tint : tint.inner).color(0.6).paler(lit ? 0.5 : 0)
            return (color, row.title, row.value, row.caption, row.isLow)
        }
        let full = Self.measure(rows, size: 13.5)
        // A long row takes slightly smaller letters rather than an ellipsis.
        let size = full.width > limit ? max(11.5, 13.5 * limit / full.width) : 13.5
        let (lines, titles, values, plain) = size < 13.5 ? Self.measure(rows, size: size) : full
        let gap = Self.gap
        width = min(plain, limit)
        // Room around the words for their shadow.
        let margin = Self.margin
        let fit = plain > limit ? limit / plain : 1
        image = NSImage(
            size: NSSize(width: width + margin * 2, height: Spot.row * Double(rows.count) + margin * 2), flipped: true
        ) { _ in
            withShadow {
                if fit < 1, let context = NSGraphicsContext.current?.cgContext {
                    context.translateBy(x: margin * (1 - fit), y: 0)
                    context.scaleBy(x: fit, y: 1)
                }
                for (index, line) in lines.enumerated() {
                    let middle = margin + Spot.row * (Double(index) + 0.5)
                    func draw(_ text: NSAttributedString, at x: Double) {
                        text.draw(with: NSRect(x: margin + x, y: Lettering.baseline(middle, size: size), width: 0, height: 0), options: [])
                    }
                    draw(line.0, at: 0)
                    draw(line.1, at: titles + gap + values - line.1.size().width)
                    draw(line.2, at: titles + gap + values + gap)
                }
            }
            return true
        }
    }

    private static let gap = 6.5

    private typealias Line = (NSAttributedString, NSAttributedString, NSAttributedString)

    private static func measure(
        _ rows: [Row], size: Double
    ) -> (lines: [Line], titles: Double, values: Double, width: Double) {
        func line(_ string: String, _ weight: NSFont.Weight, _ color: NSColor, size: Double = size) -> NSAttributedString {
            Lettering.line(string, size: size, weight: weight, color: color)
        }
        let lines = rows.map { (line($0.title, .bold, $0.color), line($0.value, .bold, $0.isLow ? .lowText : .paper, size: Lettering.size(of: $0.value, beside: size)), line($0.caption, .medium, .paper.withAlphaComponent(0.87))) }
        let titles = lines.map { $0.0.size().width }.max() ?? 0, values = lines.map { $0.1.size().width }.max() ?? 0
        let captions = lines.map { $0.2.size().width }.max() ?? 0
        return (
            lines, titles, values, (titles + gap + values + (captions > 0 ? gap + captions : 0)).rounded(.up)
        )
    }

    static let margin = 6.0
}

/// The marks of a dial, flying off the card and across what is around it.
private final class ConfettiView: NSView {
    private let middle: NSPoint, scale: Double
    private let colors: [NSColor]
    var time = 0.0 { didSet { needsDisplay = true } }

    init(size: NSSize, middle: NSPoint, scale: Double, tint: Tint) {
        self.middle = middle
        self.scale = scale
        colors = [tint.color(0), tint.color(1), .paper, NSColor(hex: 0xFFD66B)]
        super.init(frame: NSRect(origin: .zero, size: size))
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        for index in 0..<Piece.count {
            guard let piece = Piece(index, at: time) else { continue }
            let x = middle.x + piece.x * scale, y = middle.y + piece.y * scale
            let dx = sin(piece.turn) * piece.length * scale, dy = -cos(piece.turn) * piece.length * scale
            let path = NSBezierPath()
            path.move(to: NSPoint(x: x - dx, y: y - dy))
            path.line(to: NSPoint(x: x + dx, y: y + dy))
            path.lineWidth = 2.6 * scale
            path.lineCapStyle = .round
            colors[piece.color].withAlphaComponent(piece.opacity).setStroke()
            path.stroke()
        }
    }
}

/// The card after a shake: a globe full of whatever suits the day, clipped to the glass.
private final class GlobeView: NSView {
    private let charm: Festival.Charm, colors: [NSColor], zoom: Double
    var time = 0.0 { didSet { needsDisplay = true } }

    init(frame: NSRect, charm: Festival.Charm, colors: [NSColor], zoom: Double) {
        self.charm = charm
        self.colors = colors
        self.zoom = zoom
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = Metrics.radius * zoom
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        for index in 0..<Flake.count {
            let flake = Flake(index, at: time)
            guard flake.opacity > 0.02 else { continue }
            drawCharm(
                charm, at: NSPoint(x: flake.x * bounds.width, y: flake.y * bounds.height), size: 2.9 * flake.size * zoom,
                turn: flake.turn, color: colors[flake.color % colors.count], opacity: 0.92 * flake.opacity, seed: index
            )
        }
    }
}

/// The dials, and one provider's detail under them. It is as large as the panel can get; `size` is how much of it shows.
final class PanelView: NSView {
    private let model: Model
    private let showMenu: () -> Void
    /// Called for each step of the way when the panel grows or shrinks.
    var onSize: (() -> Void)?
    /// The card was carried somewhere and has arrived.
    var onCarried: (() -> Void)?
    var refresh: () -> Void = {}
    weak var light: LightView?
    /// The card turns to the color of whoever is opened, and keeps it.
    var followsOpen = false
    /// Both are in the card's own points, before `zoom`.
    private(set) var size = NSSize.zero
    /// What the panel may need without asking the window for more.
    private(set) var room = NSSize.zero
    private var zoomMotion: Spring
    var zoom: Double { zoomMotion.value }
    private(set) var expanded: String?
    /// Stays set while the detail closes, so it does not go blank on the way out.
    private var shown: String?
    private var hovered: String?, hoveredButton: String?
    /// The dials' readings, from left to right.
    private var readings: [Reading] = []
    /// A menu bar link can temporarily reveal a fourth, normally hidden provider.
    var temporarilyShown: String?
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
    private var globe: GlobeView?
    private var shaken = 0.0
    /// Exists only while something moves; otherwise the view wakes twice a minute to keep its times right.
    private var frames: CADisplayLink?
    private var idle: Timer?
    /// Folds an open detail up again once nobody is with it. Only the card on the desktop does so by itself.
    var closesItself = false
    /// The menu beside it is open. What it is about stays as it is.
    var hasMenu = false
    private var closing: Timer?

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
        /// Where the edge was when it was taken, 0 for gauges and 1 for rings.
        let start: Double
        var share: Double?
    }
    private var hold: Hold?
    private var pull: Pull?
    private var pointer = NSPoint.zero
    /// The last few places of the pointer, for how fast it was going when let go.
    private var trail: [(time: Double, point: NSPoint)] = []
    private var lookBefore: Look?
    private var isInside = false, isAtEdge = false, isAtCorner = false
    /// The corner under the pointer's button: where it was taken, and the size before.
    private var stretch: (from: Double, zoom: Double)?
    /// The card under the pointer's button, on its way across the desktop.
    private var carry: Carry?
    private static let cornerCursor: NSCursor = {
        if #available(macOS 15.0, *) { return .frameResize(position: .bottomRight, directions: .all) }
        return .crosshair
    }()
    private var swipe = 0.0, hasSwiped = false

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        zoomMotion = Spring(model.zoom, speed: 25)
        self.showMenu = showMenu
        super.init(frame: .zero)
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        reload()
        settleSize()
    }

    required init?(coder: NSCoder) { fatalError("not used") }
    deinit {
        idle?.invalidate()
        closing?.invalidate()
    }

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
        idle = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.reload(tick: true) }
        idle?.tolerance = 10
        animate()
    }

    func reload(_ current: [Reading]? = nil, tick: Bool = false) {
        let previous = readings
        readings = model.visible(current ?? model.readings(now: Date().timeIntervalSince1970 * 1000), including: temporarilyShown)
        let full = readings.allSatisfy { ($0.headline?.remaining ?? 0) >= 99.5 }
        let today = Festival.on(model.pretendDate ?? Date(), allFull: full)
        if tick, expanded == nil, !isClock, today?.name == festival?.name,
           previous.elementsEqual(readings, by: { $0.dial == $1.dial && $0.nextReset == $1.nextReset }) { return }
        // The card is there all day, so a festival that begins gets its entrance too.
        if window != nil, let today, today.name != festival?.name { opened = CACurrentMediaTime() }
        festival = today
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
        readings = model.visible(model.readings(now: Date().timeIntervalSince1970 * 1000), including: temporarilyShown)
        if window != nil { animate() }
    }

    func open(_ id: String?) {
        if let pin = temporarilyShown, pin != id {
            temporarilyShown = nil
            reload()
        }
        expanded = id
        if let id {
            // New lines fade in where the old ones were.
            if shown != nil, shown != id { springs["detail"] = Spring(0, speed: 16) }
            shown = id
            if followsOpen {
                model.look.lit = id
                model.keepLook()
            }
        }
        needsDisplay = true
        stayOpen()
        guard window != nil else { return }
        animate()
        if id != nil { model.freshen() }
    }

    /// Someone is here: the detail stays a while longer. Less long once the pointer has left the card, but a pointer that
    /// only lies there does not hold it open either.
    private func stayOpen() {
        guard closesItself, expanded != nil else {
            closing?.invalidate()
            closing = nil
            return
        }
        let end = Date(timeIntervalSinceNow: isInside ? 20 : 8)
        if let closing, closing.isValid {
            closing.fireDate = end
            return
        }
        let timer = Timer(fire: end, interval: 0, repeats: false) { [weak self] _ in
            guard let self else { return }
            closing = nil
            if isPulling || hasMenu { stayOpen() } else { open(nil) }
        }
        timer.tolerance = 1
        RunLoop.main.add(timer, forMode: .default)
        closing = timer
    }

    /// Whose light the whole card lies in, if any.
    private var lit: String? {
        MenuInteraction.lit(follows: followsOpen, opened: model.look.lit, selected: light?.backdrop.provider)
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
    private var openWidth: Double { arrangement.openWidth(readings.count) }
    private var hasFooter: Bool { readings.count > 1 && readings.contains { $0.nextReset != nil } }
    private var panelStage: Double { Arrangement.height + (hasFooter ? Arrangement.footer : 0) }
    private var stage: Double { springs["stage"]?.value ?? panelStage }
    /// What the card takes up on the desktop while no detail is open.
    var closedSize: NSSize { NSSize(width: arrangement.width(readings.count) * zoom, height: panelStage * zoom) }

    private var sizeGoals: [(String, Double)] {
        // A small card opens as wide as its detail needs.
        let across = arrangement.width(readings.count), width = expanded == nil ? across : openWidth
        let detail = readings.first { $0.id == expanded }.map { Metrics.detail($0, width: openWidth) } ?? 0
        return [("stage", panelStage), ("across", across), ("fold", detail), ("width", width), ("failure", failureHeight)]
    }

    private func takeSize() {
        func value(_ key: String) -> Double { springs[key]?.value ?? 0 }
        size = NSSize(width: value("width"), height: value("stage") + value("fold") + value("failure"))
        onSize?()
    }

    private func updateRoom() {
        // The edge gives a little beyond its end.
        let needed = NSSize(
            width: Arrangement.fullWidth,
            height: Arrangement.height + Arrangement.footer + (readings.map { Metrics.detail($0, width: 0) }.max() ?? 0) + Metrics.failure + 10
        )
        guard needed != room else { return }
        room = needed
        onSize?()
    }

    // MARK: Motion

    // A ring moves for one reason at a time, and the more useful reason wins:
    // 1. Its number changed. It goes from what you last saw to what is true now, and a reset gets its cheer on arrival.
    // 2. Little is left. It swells once, slowly.
    // 3. You asked for a refresh. A light goes round until the answer is in.
    // 4. It is a festival. One soft light after opening, or until you click.
    // With nothing to say, nothing moves. While something is in your hand, only that and what makes way for it does.

    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    private var dials: [Dial] { isClock ? Dial.clock(Date(), on: readings.map(\.id)) : readings.map(\.dial) }
    /// A dial or the edge is being dragged.
    var isPulling: Bool { hold?.isDragging == true || pull?.share != nil || stretch != nil }

    /// Closed and still, so nothing is lost if the app starts again.
    var isAtRest: Bool { expanded == nil && carry == nil && hold == nil && pull == nil && stretch == nil && cheer == nil && globe == nil && frames == nil }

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
        recacheDialMarks()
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
                let height = panelStage + pullLength * (share - min(1, max(0, share)))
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
        let isDressed = !isClock && (festival.map { $0.hangs != nil || $0.crown != nil || $0.hasSnow } ?? false)
        for (index, dial) in dials.enumerated() {
            let id = dial.provider
            func place(_ arrangement: Arrangement) -> Spot {
                Spot(
                    arrangement, index: index, count: dials.count, rows: dial.hands.count,
                    wordsWidth: words[id]?.width ?? 0, isHeart: isHeart, isDressed: isDressed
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
        let beforeZoom = zoom
        if reduceMotion || isPulling { zoomMotion.settle() }
        else { zoomMotion.step(seconds) }
        if beforeZoom != zoom {
            onSize?()
            needsDisplay = true
            needsFinalDraw = true
            moving = moving || !zoomMotion.isResting
        }

        let isLow = !isClock && !low.isEmpty
        glow.warning = isLow && !reduceMotion ? Glow.blink(now - warned) : 0
        let isWarning = isLow && !reduceMotion && now - warned < 3
        let isSearching = model.asked && !reduceMotion
        let isParty = festival != nil && !hasNews && !isSearching && !isClock && expanded == nil && cheer == nil
            && !isPulling && !reduceMotion && now - opened < Festival.playTime - 0.6

        let hadLight = glow.party > 0 || glow.search > 0
        let party = ease("party", from: 0, to: isParty ? 1 : 0, speed: 6, seconds)
        let search = ease("search", from: 0, to: isSearching ? 1 : 0, speed: 8, seconds)
        glow.party = springs["party"]?.value ?? 0
        glow.partyPhase += seconds * glow.party
        glow.age = isParty || party ? now - opened : .infinity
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
            let focus = ease("focus " + id, from: 1, to: isClock || expanded == nil || expanded == id ? 1 : 0.93, speed: 16, seconds)
            // In one provider's light, the others' stay back a little, the same open and closed.
            let isBack = !isClock && (lit ?? expanded ?? id) != id
            let glow = ease("glow " + id, from: isBack ? 0.95 : 1, to: isBack ? 0.95 : 1, speed: 16, seconds)
            let lift = ease("lift " + id, from: 0, to: isHeld ? 2 : hold?.id == id ? -1 : hovered == id && !isPulling ? 1 : 0, speed: 20, seconds)
            let isFar = !isHeld && spots[id].map { abs($0[0].target - $0[0].value) > 24 } == true
            let away = ease("away " + id, from: 0, to: isFar ? 1 : 0, speed: isFar ? 30 : 16, seconds)
            let held = ease("held " + id, from: 0, to: isHeld ? 1 : 0, speed: 18, seconds)
            if focus || lift || held || away {
                moving = true
                needsFinalDraw = true
                setNeedsDisplay(dialArea(id))
                setNeedsDisplay(wordsArea(id))
            } else if levels.contains(id) {
                moving = true
                setNeedsDisplay(dialArea(id))
                setNeedsDisplay(wordsArea(id))
            } else if glow || isLit || cheer?.provider == id {
                moving = moving || glow
                setNeedsDisplay(dialArea(id))
            }
        }
        for arrangement in Arrangement.allCases {
            isWhole = ease("dot \(arrangement)", from: 0, to: arrangement == self.arrangement ? 1 : 0, speed: 16, seconds) || isWhole
        }
        if ease("dots", from: 0, to: isInside || isPulling ? 1 : 0, speed: 14, seconds) {
            moving = true
            setNeedsDisplay(NSRect(x: 0, y: stage - 28, width: size.width, height: 28))
        }
        for (key, button) in [("refresh", refreshButton), ("more", moreButton)] {
            let isOver = expanded != nil && isInside && hoveredButton == key
            if ease("over " + key, from: 0, to: isOver ? 1 : 0, speed: 18, seconds) {
                moving = true
                setNeedsDisplay(button)
            }
        }
        if isSearching, expanded != nil { setNeedsDisplay(refreshButton) }
        if ease("edge", from: 0, to: pull != nil ? 1 : isAtEdge ? 0.7 : 0, speed: 16, seconds) {
            moving = true
            setNeedsDisplay(NSRect(x: 0, y: size.height - 14, width: size.width, height: 14))
            if hasFooter { setNeedsDisplay(NSRect(x: 0, y: stage-30, width: size.width, height: 30)) }
        }
        if ease("corner", from: 0, to: stretch != nil ? 1 : isAtCorner ? 0.8 : isInside && !isPulling ? 0.35 : 0, speed: 16, seconds) {
            moving = true
            setNeedsDisplay(NSRect(x: size.width - 24, y: size.height - 24, width: 24, height: 24))
        }
        if let cheer {
            moving = true
            confetti?.time = now - cheer.start
            if now - cheer.start >= cheer.length || isClock { endCheer() }
        }
        if let globe {
            moving = true
            globe.time = now - shaken
            if globe.frame.size != superview?.bounds.size, let holder = superview { globe.frame = holder.bounds }
            if globe.time >= Flake.longest {
                globe.removeFromSuperview()
                self.globe = nil
            }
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
            throwConfetti(from: spot, tint: .of(dial.provider))
        }
    }

    /// The card is a snow globe: shaking it stirs up what the day has to offer.
    private func shake() {
        guard !reduceMotion, let holder = superview else { return }
        globe?.removeFromSuperview()
        let look = festival ?? .none
        let palette: [Int] = switch look.shaken {
        case .snow: [0xFFFFFF]
        case .coin: [0xFFC23D, 0xFFE08A]
        default: look.palette
        }
        let colors = palette.isEmpty
            ? readings.flatMap { [Tint.of($0.id).color(0.2), Tint.of($0.id).color(1)] } + [.paper] : palette.map(NSColor.init(hex:))
        let view = GlobeView(frame: holder.bounds, charm: look.shaken, colors: colors, zoom: zoom)
        holder.addSubview(view)
        globe = view
        shaken = CACurrentMediaTime()
        animate()
    }

    /// The pieces get a window of their own, for as long as they fly, so the card need not be redrawn under them.
    private func throwConfetti(from spot: Spot, tint: Tint) {
        guard let panel = window as? GlassPanel else { return }
        let reach = 190.0, card = panel.visibleFrame
        let sky = NSPanel(
            contentRect: card.insetBy(dx: -reach, dy: -reach), styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        sky.makeClear()
        sky.ignoresMouseEvents = true
        sky.collectionBehavior = panel.collectionBehavior
        let view = ConfettiView(
            size: sky.frame.size, middle: NSPoint(x: reach + spot.x * zoom, y: reach + spot.y * zoom),
            scale: max(0.8, spot.scale) * zoom, tint: tint
        )
        sky.contentView = view
        panel.addChildWindow(sky, ordered: .above)
        sky.level = panel.level
        confetti = view
    }

    private func endCheer() {
        guard cheer != nil else { return }
        cheer = nil
        if let sky = confetti?.window {
            sky.parent?.removeChildWindow(sky)
            sky.orderOut(nil)
        }
        confetti = nil
        needsDisplay = true
    }

    // MARK: Drawing

    private func dialArea(_ id: String) -> NSRect {
        guard let spot = spot(id) else { return .zero }
        let reach = 69 * spot.scale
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

    private func isLow(_ hand: Hand) -> Bool { (hand.remaining ?? 100) <= 10 }

    private func write(_ dial: Dial) {
        let text = dial.hands.map { hand in
            Words.Text(title: hand.title, value: hand.remaining == nil ? "" : value(hand),
                       caption: hand.caption, isLow: !isClock && isLow(hand))
        }
        let lit = dial.provider == self.lit
        if let previous = words[dial.provider], previous.lit == lit, previous.text == text { return }
        words[dial.provider] = Words(provider: dial.provider, text: text, lit: lit, limit: 146)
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

    /// The colors' own. In the display's, the system keeps tables for every color it converts, and more of them the longer
    /// the card is used: 20 MB after an hour. The window server matches the finished picture to the display instead.
    private static let space = CGColorSpace(name: CGColorSpace.sRGB)!

    /// Draws into a picture of our own. Left to itself, the system moves a layer this busy to the GPU after a while,
    /// which costs 50 MB and a dropped frame or two.
    override func updateLayer() {
        light?.show(dials.compactMap { dial in
            spot(dial.provider).map { spot in
                var spot = spot
                // The light grows a little under the pointer.
                spot.scale *= 1 + 0.06 * max(0, springs["lift " + dial.provider]?.value ?? 0)
                return (spot, dial.provider, (dial.isStale ? 0.85 : 1) * (springs["glow " + dial.provider]?.value ?? 1))
            }
        }, lit: lit, size: size, zoom: zoom)
        let scale = (window?.backingScaleFactor ?? 2) * zoom
        let width = Int(bounds.width * scale), height = Int(bounds.height * scale)
        guard width > 0, height > 0 else { return }
        if picture?.width != width || picture?.height != height {
            picture = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: Self.space,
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
        if area.intersects(NSRect(x: 0, y: stage-30, width: size.width, height: 30)) { drawResetSchedule() }
        drawDots()

        let detail = readings.first { $0.id == shown }
        let fold = springs["fold"]?.value ?? 0
        if let detail, fold > 0 {
            let reveal = min(1, fold / Metrics.detail(detail, width: openWidth))
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: NSRect(x: 0, y: stage, width: size.width, height: fold)).addClip()
            NSGraphicsContext.current?.cgContext.setAlpha(reveal * (springs["detail"]?.value ?? 1))
            NSGraphicsContext.current?.cgContext.translateBy(x: 0, y: -10 * (1 - reveal))
            draw(detail, now: now)
            NSGraphicsContext.restoreGraphicsState()
        }
        if let message = model.failure {
            let row = NSRect(x: 12, y: size.height - Metrics.failure, width: size.width - 24, height: 20)
            text(message, in: row, size: 12.5, side: .center)
        }
        let corner = springs["corner"]?.value ?? 0
        if corner > 0.01 {
            let path = NSBezierPath()
            path.appendArc(
                withCenter: NSPoint(x: size.width - Metrics.radius, y: size.height - Metrics.radius), radius: Metrics.radius - 4.2,
                startAngle: 20, endAngle: 70
            )
            path.lineWidth = 2.5
            path.lineCapStyle = .round
            NSColor.paper.withAlphaComponent(0.8 * corner).setStroke()
            path.stroke()
        }
        let edge = springs["edge"]?.value ?? 0
        if edge > 0.01 {
            let width = 46 + 16 * edge
            NSColor.paper.withAlphaComponent(0.8 * edge).setFill()
            NSBezierPath(
                roundedRect: NSRect(x: (size.width - width) / 2, y: size.height - 5, width: width, height: 3), xRadius: 1.5, yRadius: 1.5
            ).fill()
        }
    }

    private func draw(_ dial: Dial, in outdated: NSRect, time: Double) {
        let id = dial.provider, area = dialArea(id), wordsRect = wordsArea(id)
        guard outdated.intersects(area) || outdated.intersects(wordsRect), let spot = spot(id) else { return }
        let alpha = (dial.isStale ? 0.92 : 1) * (springs["focus " + id]?.value ?? 1)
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
                if !isClock, isOuter, let reserve=hand.targetReserve {
                    drawPlanMarker(.outer, reserve: reserve, pressure: hand.planPressure,
                        opening: max(0,min(1,spot.opening)), look: look, phase: glow.partyPhase)
                }
            }
            drawFestival(look, opening: max(0, min(1, spot.opening)), age: glow.age)
            NSGraphicsContext.restoreGraphicsState()
            drawLogo(
                id, center: NSPoint(x: center.x, y: center.y + spot.logoY * scale), size: spot.logoSize * scale,
                opacity: dial.hands.contains { $0.remaining != nil } ? 1 : 0.55
            )
            if spot.figureAlpha > 0.01 {
                let value = value(dial.tightest)
                // One size for every dial, whether or not it has a second ring. Three digits need more room.
                let fitting = value.count > 3 ? 0.82 : 1.0
                figure(
                    value, center: NSPoint(x: center.x, y: center.y + spot.figureY * scale),
                    size: spot.figureSize * scale * fitting, color: !isClock && isLow(dial.tightest) ? .lowText : .paper,
                    opacity: spot.figureAlpha
                )
            }
            if alpha < 1 { context?.endTransparencyLayer() }
            NSGraphicsContext.restoreGraphicsState()
        }
        if outdated.intersects(wordsRect), let image = words[id]?.image {
            // A dial on its way to another column leaves its words behind, or they would run into the others'.
            image.draw(
                in: wordsRect, from: .zero, operation: .sourceOver, fraction: alpha * (1 - max(springs["held " + id]?.value ?? 0, springs["away " + id]?.value ?? 0)),
                respectFlipped: true, hints: nil
            )
        }
    }

    private var choices: [Arrangement] { Arrangement.allCases.filter { $0 != .spotlight || readings.count > 1 } }

    private func dot(_ index: Int) -> NSPoint {
        NSPoint(x: (springs["across"]?.value ?? arrangement.width(readings.count)) / 2 + (Double(index) - Double(choices.count - 1) / 2) * 16, y: stage - 7)
    }

    private func isDot(_ index: Int, at point: NSPoint) -> Bool {
        abs(point.x - dot(index).x) <= 8 && abs(point.y - dot(index).y) < 9
    }

    /// A compact agenda: separate visual weight for the label and the two readings.
    private func drawResetSchedule() {
        guard !isClock, hold == nil, hasFooter, stage >= Arrangement.height+14 else { return }
        let opacity = max(0, 1 - max(springs["dots"]?.value ?? 0, springs["edge"]?.value ?? 0) * 2)
        guard opacity > 0.01 else { return }
        let entries = resetSchedule(readings)
        guard !entries.isEmpty else { return }
        let center = stage - 12
        let divider = center - 12
        let row = NSRect(x: 18, y: center-7, width: size.width-36, height: 14)
        guard let layout = ResetFooterLayout.fit(entries, width: row.width, measure: { value, size in
            Lettering.line(value, size: size, weight: .medium, color: .paper).size().width
        }) else { return }
        let x = (size.width - layout.width) / 2
        let rule = NSBezierPath()
        rule.move(to: NSPoint(x: Metrics.margin, y: divider))
        rule.line(to: NSPoint(x: size.width - Metrics.margin, y: divider))
        rule.lineWidth = 0.5
        NSColor.paper.withAlphaComponent(0.22 * opacity).setStroke(); rule.stroke()
        text(layout.label, in: NSRect(x: x, y: row.minY, width: layout.labelWidth, height: row.height),
             size: layout.labelSize, color: NSColor(srgbRed: 0.86, green: 0.91, blue: 1, alpha: 1),
             opacity: 0.96 * opacity, beside: layout.itemSize)
        var left = x + layout.labelWidth + layout.gap
        for (i, item) in layout.items.enumerated() {
            if i > 0 {
                let center = left - layout.gap / 2
                let separator = NSBezierPath()
                separator.move(to: NSPoint(x: center, y: row.midY - 4))
                separator.line(to: NSPoint(x: center, y: row.midY + 4))
                separator.lineWidth = 0.7
                NSColor.paper.withAlphaComponent(0.48 * opacity).setStroke(); separator.stroke()
            }
            let w = layout.itemWidths[i]
            text(item, in: NSRect(x: left, y: row.minY, width: w, height: row.height), size: layout.itemSize, opacity: 0.94 * opacity)
            left += w + layout.gap
        }
    }

    private func drawDots() {
        // The handle of the lower edge takes their place.
        let shown = (springs["dots"]?.value ?? 0) * (1 - (springs["edge"]?.value ?? 0))
        guard shown > 0.01 else { return }
        for (index, choice) in choices.enumerated() {
            let center = dot(index), chosen = springs["dot \(choice)"]?.value ?? 0, side = 5 + 0.8 * chosen
            NSColor.paper.withAlphaComponent((0.43 + 0.53 * chosen) * shown).setFill()
            NSBezierPath(ovalIn: NSRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side)).fill()
        }
    }

    private var moreButton: NSRect {
        let width = DetailHeadingLayout.buttonWidth
        return NSRect(x: openWidth - Metrics.margin - width, y: stage + 4, width: width, height: Metrics.detailHeader - 6)
    }

    private var refreshButton: NSRect { moreButton.offsetBy(dx: -DetailHeadingLayout.buttonWidth, dy: 0) }

    private static func detailMark(_ symbol: String) -> NSImage? {
        NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 13.5, weight: .medium).applying(.init(paletteColors: [.paper])))
    }

    private static let refreshMark = detailMark("arrow.clockwise")
    private static let moreMark = detailMark("ellipsis")

    private func mark(_ image: NSImage, in button: NSRect) {
        let place = NSRect(x: button.midX - image.size.width / 2, y: button.midY - image.size.height / 2,
                           width: image.size.width, height: image.size.height)
        image.draw(in: place, from: .zero, operation: .sourceOver, fraction: 0.96, respectFlipped: true, hints: nil)
    }

    private func draw(_ reading: Reading, now: Double) {
        let left = Metrics.margin, width = openWidth - left * 2
        var row = NSRect(x: left, y: stage + 2, width: width, height: Metrics.detailHeader - 2)
        // A darker well in the glass holds the detail, its corners in step with those of the card.
        let well = NSRect(x: Metrics.well, y: stage + 1, width: openWidth - Metrics.well * 2,
                          height: Metrics.detail(reading, width: openWidth) - Metrics.well - 1)
        NSColor.ink.withAlphaComponent(0.2).setFill()
        NSBezierPath(roundedRect: well, xRadius: Metrics.radius - Metrics.well, yRadius: Metrics.radius - Metrics.well).fill()
        let status = model.asked ? "正在更新" : updatedText(model.snapshot, provider: reading.id, now: now)
        let titleWidth = Lettering.line(reading.name, size: 15, weight: .bold, color: .paper).size().width
        let statusWidth = Lettering.line(status, size: 12, weight: .medium, color: .paper).size().width
        let heading = DetailHeadingLayout.fit(width: width, title: titleWidth, status: statusWidth)
        text(reading.name, in: NSRect(x: left, y: row.minY, width: heading.titleWidth, height: row.height), size: 15, weight: .bold)
        if heading.statusWidth > 0 {
            // The status is secondary but legible, and shares the title's
            // baseline rather than floating between two different centers.
            let fitted = max(11.5, min(12, 12 * heading.statusWidth / max(1, statusWidth)))
            text(status, in: NSRect(x: left + heading.statusOffset, y: row.minY, width: heading.statusWidth, height: row.height),
                 size: fitted, side: .right, opacity: 0.88, beside: 15)
        }
        for (key, button) in [("refresh", refreshButton), ("more", moreButton)] {
            NSColor.paper.withAlphaComponent(0.16 * (springs["over " + key]?.value ?? 0)).setFill()
            NSBezierPath(roundedRect: button.insetBy(dx: 1, dy: 1), xRadius: 8, yRadius: 8).fill()
        }
        if let mark = Self.refreshMark {
            NSGraphicsContext.saveGraphicsState()
            // It turns with the light on the dials until the answer is in.
            if model.asked, !reduceMotion, let context = NSGraphicsContext.current?.cgContext {
                context.translateBy(x: refreshButton.midX, y: row.midY)
                context.rotate(by: glow.searchPhase * 5)
                context.translateBy(x: -refreshButton.midX, y: -row.midY)
            }
            self.mark(mark, in: refreshButton)
            NSGraphicsContext.restoreGraphicsState()
        }
        if let mark = Self.moreMark { self.mark(mark, in: moreButton) }
        else {
            // Keep a visible affordance on any older system missing the symbol.
            NSColor.paper.withAlphaComponent(0.9).setFill()
            for dot in 0..<3 {
                let x = moreButton.midX - 7 + Double(dot) * 5.5
                NSBezierPath(ovalIn: NSRect(x: x, y: moreButton.midY - 1.5, width: 3, height: 3)).fill()
            }
        }
        row.origin.y = stage + Metrics.detailHeader
        row.size.height = Metrics.line
        if Metrics.isWide(openWidth) {
            row.size.width = (width - Metrics.gap) / 2
            draw(reading.windows, of: reading.id, from: row, now: now, conditionalResetAt: reading.conditionalResetAt)
            row.origin.x += row.width + Metrics.gap
            draw(reading.notes, of: reading.id, from: row, now: now, conditionalResetAt: reading.conditionalResetAt)
        } else { draw(reading.windows + reading.notes, of: reading.id, from: row, now: now, conditionalResetAt: reading.conditionalResetAt) }
    }

    private func draw(_ lines: [Reading.Line], of provider: String, from first: NSRect, now: Double, conditionalResetAt: Double? = nil) {
        let windows: [Quota] = lines.compactMap { line in
            if case .window(let quota) = line { return quota }
            return nil
        }
        func width(_ value: String, _ size: Double, _ weight: NSFont.Weight) -> Double {
            Lettering.line(value, size: size, weight: weight, color: .paper).size().width
        }
        func resetCaption(_ q:Quota) -> String {
            if q.durationMinutes == 10080, let at=conditionalResetAt { return "预计" + compactResetClock(at,now:now) }
            return q.resetUnknown == true ? "重置时间未知" : resetClock(q.resetAt,now:now) + "重置"
        }
        let columns = DetailQuotaColumns.fit(width: first.width,
            titles: windows.map { width($0.name, 13.5, .bold) },
            values: windows.map { width(percent($0.remaining), Lettering.size(of: percent($0.remaining)), .bold) },
            captions: windows.map { width(resetCaption($0), 13.5, .medium) })
        let noteOffset = lines.compactMap { line -> Double? in
            guard case .note(let name, let value) = line, !value.isEmpty else { return nil }
            return ceil(width(name, 13.5, .medium)) + 9
        }.max()
        var row = first
        for line in lines {
            switch line {
            case .window(let quota):
                if let columns {
                    let tint = Tint.of(provider), title = (quota.durationMinutes ?? 0) >= 10080 ? tint : tint.inner
                    text(quota.name, in: NSRect(x: row.minX, y: row.minY, width: columns.titleWidth, height: row.height),
                         size: 13.5, weight: .bold, color: title.color(0.66))
                    let value = percent(quota.remaining)
                    text(value, in: NSRect(x: row.minX + columns.valueOffset, y: row.minY, width: columns.valueWidth, height: row.height),
                         size: Lettering.size(of: value), weight: .bold, side: .right,
                         color: quota.remaining <= 10 ? .lowText : .paper, beside: 13.5)
                    let caption = resetCaption(quota)
                    let fitted = max(11.5, min(13.5, 13.5 * columns.captionWidth / max(1, width(caption, 13.5, .medium))))
                    text(caption, in: NSRect(x: row.minX + columns.captionOffset, y: row.minY, width: columns.captionWidth, height: row.height),
                         size: fitted, side: Metrics.isWide(openWidth) ? .left : .right, opacity: 0.91, beside: 13.5)
                }
            case .group(let name): pair(name, "", in: row, weight: .semibold)
            case .note(let title, let value):
                let offset = noteOffset.flatMap { $0 + width(value, Lettering.size(of: value), .bold) <= row.width ? $0 : nil }
                pair(title, value, in: row, valueOffset: Metrics.isWide(openWidth) ? offset : nil)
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
        let mouse = NSEvent.mouseLocation, corner = GlassPanel.corner(of: window)
        return NSPoint(x: (mouse.x - corner.x) / zoom, y: (corner.y - mouse.y) / zoom)
    }

    private func dial(at point: NSPoint) -> String? {
        readings.first { reading in
            guard let spot = spot(reading.id) else { return false }
            return hypot(point.x - spot.x, point.y - spot.y) < 56 * spot.scale
        }?.id
    }

    private func words(at point: NSPoint) -> String? { readings.first { wordsArea($0.id).contains(point) }?.id }

    private func isEdge(_ point: NSPoint) -> Bool {
        arrangement != .spotlight && !isClock && !choices.indices.contains { isDot($0, at: point) } && point.y > size.height - 8 && point.y < size.height + 4
            && point.x > Metrics.radius && point.x < size.width - Metrics.radius
    }

    /// The lower right corner makes the whole card larger.
    private func isCorner(_ point: NSPoint) -> Bool {
        let x = size.width - point.x, y = size.height - point.y
        return x > -4 && y > -4 && x < 22 && y < 22
    }

    private func help(at point: NSPoint) -> String? {
        if let index = choices.indices.first(where: { isDot($0, at: point) }) { return choices[index].title }
        if isCorner(point) { return "拖动调整大小" }
        if isEdge(point) { return "上下拖动，换成半圆或整圆" }
        guard expanded != nil else { return nil }
        return refreshButton.contains(point) ? "刷新额度" : moreButton.contains(point) ? "更多" : nil
    }

    private func hover(at point: NSPoint?) {
        let id = point.flatMap { dial(at: $0) ?? words(at: $0) }, edge = point.map(isEdge) ?? false, corner = point.map(isCorner) ?? false
        let inside = point.map(NSRect(origin: .zero, size: size).contains) ?? false
        defer { stayOpen() }
        let help = point.flatMap(help(at:))
        if toolTip != help { toolTip = help }
        let button = expanded == nil ? nil : point.flatMap { refreshButton.contains($0) ? "refresh" : moreButton.contains($0) ? "more" : nil }
        guard hovered != id || hoveredButton != button || isAtEdge != edge || isAtCorner != corner || isInside != inside else { return }
        isInside = inside
        if isAtEdge != edge || isAtCorner != corner { (corner ? Self.cornerCursor : edge ? .resizeUpDown : .arrow).set() }
        hovered = id
        hoveredButton = button
        isAtEdge = edge
        isAtCorner = corner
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
        if let index = choices.indices.first(where: { isDot($0, at: point) }) {
            choose(choices[index])
        } else if isCorner(point) {
            window?.makeKey()
            stretch = (Double(event.locationInWindow.x), zoom)
        } else if isEdge(point) {
            window?.makeKey()
            pull = Pull(from: point, start: arrangement == .rings ? 1 : 0)
            animate()
        } else if let id = dial(at: point), let spot = spot(id) {
            window?.makeKey()
            hold = Hold(id: id, from: point, grip: NSPoint(x: spot.x - point.x, y: spot.y - point.y))
        } else if expanded != nil, moreButton.contains(point) {
            showMenu()
        } else if expanded != nil, refreshButton.contains(point) {
            refresh()
        } else if window?.isMovableByWindowBackground == true {
            window?.makeKey()
            carry = Carry(window)
            carry?.onShake = { [weak self] in self?.shake() }
        } else if let id = words(at: point) {
            toggle(id)
        }
    }

    override func mouseDragged(with event: NSEvent) {
        if let stretch {
            let wide = size.width * stretch.zoom + event.locationInWindow.x - stretch.from
            let zoom = min(max(wide / size.width, Model.zooms.lowerBound), min(Model.zooms.upperBound, largestZoom))
            // It holds on to its own size for a moment.
            model.zoom = abs(zoom - 1) < 0.04 ? 1 : zoom
            return
        }
        if let carry {
            carry.follow(event)
            return
        }
        guard hold != nil || pull != nil else { return }
        pointer = pointerNow
        trail = trail.suffix(4) + [(event.timestamp, pointer)]
        if let pull {
            var share = edgeShare(pull.start + (pointer.y - pull.from.y) / pullLength)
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

    /// The words are pictures, drawn again for the size the card has ended up with.
    private func sharpen() {
        words = [:]
        dials.forEach(write)
        needsDisplay = true
        animate()
    }

    private var largestZoom: Double {
        guard let screen = window?.screen?.visibleFrame else { return Model.zooms.upperBound }
        return max(Model.zooms.lowerBound, min(screen.width / size.width, screen.height / size.height) * 0.9)
    }

    /// The card is another size, here or on the other panel.
    func rescale() {
        zoomMotion.target = model.zoom
        if window == nil || stretch != nil || reduceMotion {
            zoomMotion.settle()
            onSize?()
            needsDisplay = true
            if stretch == nil { sharpen() }
        } else { animate() }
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
        // The words open their dial's detail, and carry the card when dragged.
        if let carry {
            self.carry = nil
            if carry.hasMoved { carry.drop { [weak self] in self?.onCarried?() } }
            if !carry.hasMoved, !isClock, let id = words(at: pointerNow) { toggle(id) }
        } else if stretch != nil {
            stretch = nil
            model.keepZoom()
            sharpen()
        } else if let pull {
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
        if let carry {
            carry.goBack { [weak self] in self?.onCarried?() }
            self.carry = nil
            return true
        }
        if let stretch {
            model.zoom = stretch.zoom
            self.stretch = nil
            sharpen()
            return true
        }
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
                if $0.remaining == nil { return $0.caption }
                let plan=$0.targetReserve.map { "，今日建议留到 \(budgetPercent($0))" } ?? ""
                return "\($0.title)剩余 \($0.value)，\($0.caption)" + plan + ($0.planPressure ? "，已超计划" : "")
            }.joined(separator: "；") + (reading.nextReset.map { "；周额重置 " + $0.label } ?? ""), "展开或收起明细", dialArea(reading.id)) { [weak self] in self?.toggle(reading.id) }
        }
        let dots = choices.enumerated().map { index, choice in
            let center = dot(index)
            return element(
                choice.title, choice == arrangement ? "已选" : "", "换成这种排版",
                NSRect(x: center.x - 8, y: center.y - 9, width: 16, height: 18)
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

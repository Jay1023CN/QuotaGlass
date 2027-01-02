import AppKit
import ServiceManagement

/// The light in the glass. The first three let the dials' lights run into each other and lay the whole card in one provider's;
/// deep keeps one blue with each light behind its dial.
enum Backdrop: String, CaseIterable {
    case purple, blue, orange, deep

    var title: String {
        switch self {
        case .purple: "紫色"
        case .blue: "蓝色"
        case .orange: "橙色"
        case .deep: "深蓝"
        }
    }

    /// The menu beside the card: its color at the top and at the bottom.
    var sheet: [Int] {
        switch self {
        case .purple: [0x4038A8, 0x56208A]
        case .blue: [0x1F52B8, 0x38289A]
        case .orange: [0x93443F, 0x4A2A78]
        case .deep: [0x2647B8, 0x242C96]
        }
    }

    /// Whose light it is.
    var provider: String? {
        switch self {
        case .purple: "antigravity"
        case .blue: "codex"
        case .orange: "claude"
        case .deep: nil
        }
    }
}

enum GlassStyle: String, CaseIterable {
    case clear, regular, shaded

    var title: String {
        switch self {
        case .clear: "透一点"
        case .regular: "适中"
        case .shaded: "实一点"
        }
    }
}

func glass(around content: NSView, radius: Double) -> NSView {
    let frame = content.frame
    content.autoresizingMask = [.width, .height]

    if #available(macOS 26.0, *) {
        let glass = NSGlassEffectView(frame: frame)
        glass.style = .regular
        glass.cornerRadius = radius
        glass.contentView = content
        return glass
    }
    let container = NSView(frame: frame)
    container.wantsLayer = true
    container.layer?.cornerRadius = radius
    container.layer?.cornerCurve = .continuous
    container.layer?.masksToBounds = true
    let blur = NSVisualEffectView(frame: frame)
    blur.blendingMode = .behindWindow
    blur.material = .hudWindow
    blur.alphaValue = 0.7
    blur.state = .active
    blur.autoresizingMask = [.width, .height]
    container.addSubview(blur)
    container.addSubview(content)
    return container
}

extension NSPanel {
    func makeClear() {
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        appearance = NSAppearance(named: .darkAqua)
    }

    func fade(to alpha: Double, duration: Double, then finish: (() -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : duration
            animator().alphaValue = alpha
        }, completionHandler: finish)
    }
}

/// The window is as large as the card can get and stays that way; only the glass inside it changes size.
/// A margin around it leaves room for the shadow of the glass, which would otherwise end in straight lines.
final class GlassPanel: NSPanel {
    let view: PanelView
    var onCancel: (() -> Void)?
    private let pane: NSView
    /// Where the card's top belongs, while it is moved up to keep an open detail on the screen.
    private var home: Double?
    private static let margin = 40.0

    /// The top left corner of the card in `window`.
    static func corner(of window: NSWindow) -> NSPoint {
        NSPoint(x: window.frame.minX + margin, y: window.frame.maxY - margin)
    }

    /// On its way to where it lines up, after it was let go.
    private var glide: (link: CADisplayLink, x: Spring, y: Spring, done: () -> Void)?

    func slide(to corner: NSPoint, then done: @escaping () -> Void) {
        stopSliding()
        let now = Self.corner(of: self)
        guard now != corner, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            place(at: corner)
            return done()
        }
        // As quick as the system's own widgets.
        var x = Spring(now.x, speed: 36), y = Spring(now.y, speed: 36)
        (x.target, y.target) = (corner.x, corner.y)
        let link = view.displayLink(target: self, selector: #selector(slideOn(_:)))
        glide = (link, x, y, done)
        link.add(to: .main, forMode: .common)
    }

    @objc private func slideOn(_ link: CADisplayLink) {
        guard var now = glide else { return link.invalidate() }
        let seconds = min(1.0 / 30, max(0, link.targetTimestamp - link.timestamp))
        now.x.step(seconds)
        now.y.step(seconds)
        glide = now
        place(at: NSPoint(x: now.x.value, y: now.y.value))
        guard now.x.isResting, now.y.isResting else { return }
        stopSliding()
        now.done()
    }

    func stopSliding() {
        glide?.link.invalidate()
        glide = nil
    }

    func place(at corner: NSPoint) {
        home = nil
        setFrameTopLeftPoint(NSPoint(x: corner.x - Self.margin, y: corner.y + Self.margin))
    }

    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect { frame }

    func applyGlass(_ style: GlassStyle) {
        let duration = isVisible && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0.24 : 0
        if #available(macOS 26.0, *), let glass = pane as? NSGlassEffectView {
            // Keep the original system material, tint and palette. Only the
            // LightView transition animates the appearance of this glass.
            glass.style = style == .shaded ? .regular : .clear
            glass.tintColor = style == .shaded ? .black.withAlphaComponent(0.3) : nil
            view.light?.water = style == .clear ? .shallow : style == .regular ? .full : .none
            view.needsDisplay = true
        } else if let blur = pane.subviews.first as? NSVisualEffectView {
            let alpha: Double = style == .clear ? 0.45 : style == .regular ? 0.7 : 1
            if duration == 0 { blur.alphaValue = alpha }
            else {
                NSAnimationContext.runAnimationGroup { context in
                    context.duration = duration
                    context.timingFunction = CAMediaTimingFunction(name: .easeOut)
                    blur.animator().alphaValue = alpha
                }
            }
        }
    }

    init(model: Model, showMenu: @escaping () -> Void) {
        view = PanelView(model: model, showMenu: showMenu)
        let holder = PaneView(frame: NSRect(origin: .zero, size: view.size * view.zoom))
        let light = LightView(frame: holder.bounds)
        light.autoresizingMask = [.width, .height]
        holder.addSubview(light)
        view.light = light
        holder.addSubview(view)
        pane = glass(around: holder, radius: Metrics.radius * view.zoom)
        super.init(
            contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        title = "QuotaGlass"
        // The one all our colors are in. In the display's own, the system converts each of them and keeps the tables.
        colorSpace = .sRGB
        makeClear()
        let root = PaneView(frame: .zero)
        root.addSubview(pane)
        contentView = root
        view.onSize = { [weak self] in self?.fit() }
        fit()
    }

    override var canBecomeKey: Bool { true }
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.keyCode == 53, view.cancelDrag() { return }
        super.sendEvent(event)
    }

    override func cancelOperation(_ sender: Any?) {
        if !view.cancelDrag() { onCancel?() }
    }

    /// The card, without the margin.
    var visibleFrame: NSRect {
        let size = view.size * view.zoom, corner = Self.corner(of: self)
        return NSRect(x: corner.x, y: corner.y - size.height, width: size.width, height: size.height)
    }

    /// Where the menu below begins, while it is open. A card that is made larger grows up from there, and comes back afterwards.
    var floor: Double? { didSet { if floor != oldValue { fit() } } }

    /// Gives the glass the view's size, keeping the top left corner where it is.
    private func fit() {
        let zoom = view.zoom, room = view.room * zoom, margin = Self.margin
        let needed = NSSize(width: room.width + margin * 2, height: room.height + margin * 2)
        if needed != frame.size {
            setFrame(NSRect(x: frame.minX, y: frame.maxY - needed.height, width: needed.width, height: needed.height), display: false)
        }
        let size = NSSize(width: (view.size.width * zoom).rounded(), height: (view.size.height * zoom).rounded())
        let place = NSRect(origin: NSPoint(x: margin, y: margin), size: size)
        if pane.frame != place { pane.frame = place }
        if #available(macOS 26.0, *), let glass = pane as? NSGlassEffectView {
            if glass.cornerRadius != Metrics.radius * zoom { glass.cornerRadius = Metrics.radius * zoom }
        } else { pane.layer?.cornerRadius = Metrics.radius * zoom }
        view.frame = NSRect(origin: .zero, size: room)
        view.setBoundsSize(view.room)
        guard isVisible, !view.isPulling, let bounds = screen?.visibleFrame else { return }
        // A card that opens past the bottom of the screen moves up for as long as it is open.
        let corner = Self.corner(of: self), wanted = home ?? corner.y
        let x = max(bounds.minX, min(corner.x, bounds.maxX - size.width))
        let top = min(bounds.maxY, max(wanted, (floor ?? bounds.minY) + size.height))
        if x != corner.x || top != corner.y { self.place(at: NSPoint(x: x, y: top)) }
        home = top == wanted ? nil : wanted
    }
}

private func * (size: NSSize, factor: Double) -> NSSize {
    NSSize(width: size.width * factor, height: size.height * factor)
}

private extension NSScreen {
    var number: Int { deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? Int ?? 0 }
}

/// Holds its content from the top left corner.
class PaneView: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
}

/// Twenty marks that follow whichever provider has the least left.
func statusImage(_ readings: [Reading]) -> NSImage {
    let lowest = readings.compactMap { $0.headline?.remaining }.min()
    let count = 20
    let lit = lowest.map { $0 > 0 ? max(1, Int(($0 / 100 * Double(count)).rounded())) : 0 } ?? 0
    let image = NSImage(size: NSSize(width: 22, height: 22), flipped: false) { rect in
        for index in 0..<count {
            let angle = Double(index) / Double(count) * 2 * .pi
            let path = NSBezierPath()
            path.move(to: NSPoint(x: rect.midX + 4.9 * sin(angle), y: rect.midY + 4.9 * cos(angle)))
            path.line(to: NSPoint(x: rect.midX + 8.2 * sin(angle), y: rect.midY + 8.2 * cos(angle)))
            path.lineWidth = 1.2
            path.lineCapStyle = .round
            NSColor.black.withAlphaComponent(index < lit ? 1 : 0.3).setStroke()
            path.stroke()
        }
        return true
    }
    image.isTemplate = true
    image.accessibilityDescription = readings.map {
        "\($0.name) \($0.headline.map { percent($0.remaining) } ?? "未连接")"
    }.joined(separator: "，")
    return image
}

/// The menu bar icon. When something changed it opens into a capsule that says why, then closes again.
final class StatusIcon: NSObject {
    private struct Notice {
        let text: NSAttributedString, provider: String
        var quotaEvent: QuotaEvent?
        /// How much the item gains next to its icon.
        var width: Double { (text.size().width + 12).rounded(.up) }
    }

    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private var icon = NSImage()
    private var waiting: [Notice] = []
    private var showing: Notice?
    private var opening = Spring(0, speed: 14)
    private var frames: CADisplayLink?
    private var lastFrame = 0.0
    private var closing: Timer?
    /// Something is being dragged, so the capsule waits its turn.
    var isBusy: () -> Bool = { false }
    var quotaNotice: (QuotaEvent) -> String? = { _ in nil }
    private static let holdTime = 6.0, iconSize = 22.0

    /// The provider an open capsule is about.
    var provider: String? { showing?.provider }

    /// Where the icon rests, whether or not the capsule is open.
    var anchor: NSRect? {
        guard let button = item.button, let window = button.window else { return nil }
        var frame = window.convertToScreen(button.convert(button.bounds, to: nil))
        if let showing {
            frame.origin.x += showing.width
            frame.size.width -= showing.width
        }
        return frame
    }

    func contains(_ point: NSPoint) -> Bool {
        guard let button = item.button, let window = button.window else { return false }
        return window.convertToScreen(button.convert(button.bounds, to: nil)).contains(point)
    }

    func update(_ readings: [Reading]) {
        icon = statusImage(readings)
        if showing == nil { item.button?.image = icon } else { render() }
    }

    func say(_ text: String, about provider: String, quotaEvent: QuotaEvent? = nil) {
        waiting.append(Notice(text: NSAttributedString(string: text, attributes: [
            .font: NSFont.menuBarFont(ofSize: 0), .foregroundColor: NSColor.black,
        ]), provider: provider, quotaEvent: quotaEvent))
        next()
    }

    func discardQuotaNotices() { waiting.removeAll { $0.quotaEvent != nil } }

    func close() {
        waiting = []
        aim(at: 0)
    }

    private func next(attempt: Int = 0) {
        guard showing == nil else { return }
        waiting = waiting.compactMap { notice in
            guard let event = notice.quotaEvent else { return notice }
            guard let text = quotaNotice(event) else { return nil }
            return Notice(text: NSAttributedString(string: text, attributes: [
                .font: NSFont.menuBarFont(ofSize: 0), .foregroundColor: NSColor.black,
            ]), provider: notice.provider, quotaEvent: event)
        }
        guard let notice = waiting.first else { return }
        guard !isBusy() else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in self?.next() }
            return
        }
        guard let button = item.button, isInMenuBar else {
            // Right after launch the item is not in its place yet. If it never gets there, the detail still says why.
            if attempt >= 10 { waiting = [] } else {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.next(attempt: attempt + 1) }
            }
            return
        }
        waiting.removeFirst()
        showing = notice
        aim(at: 1)
        NSAccessibility.post(element: button, notification: .announcementRequested, userInfo: [
            .announcement: notice.text.string, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
        ])
        closing?.invalidate()
        closing = Timer.scheduledTimer(withTimeInterval: Self.holdTime, repeats: false) { [weak self] _ in self?.aim(at: 0) }
    }

    private var isInMenuBar: Bool {
        guard let frame = anchor,
              let screen = NSScreen.screens.first(where: { $0.frame.minX <= frame.midX && frame.midX < $0.frame.maxX })
        else { return false }
        return frame.width > 0 && frame.maxY >= screen.frame.maxY - 12
    }

    private func aim(at target: Double) {
        guard showing != nil else { return }
        opening.target = target
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { opening.settle() }
        guard frames == nil, let button = item.button else { return }
        lastFrame = CACurrentMediaTime()
        let link = button.displayLink(target: self, selector: #selector(frame(_:)))
        link.add(to: .main, forMode: .common)
        frames = link
    }

    @objc private func frame(_ link: CADisplayLink) {
        opening.step(min(1.0 / 20, max(0, link.timestamp - lastFrame)))
        lastFrame = link.timestamp
        render()
        guard opening.isResting else { return }
        frames?.invalidate()
        frames = nil
        if opening.value == 0 {
            showing = nil
            item.button?.image = icon
            next()
        }
    }

    /// The item takes its full width at once and the capsule grows inside it, out of the icon, which stays put.
    /// Drawn in black and used as a template, so the menu bar colors it like its other icons.
    private func render() {
        guard let showing else { return }
        let open = opening.value, icon = self.icon, side = Self.iconSize
        let image = NSImage(size: NSSize(width: showing.width + side, height: side), flipped: false) { rect in
            let left = showing.width * (1 - open)
            let capsule = NSBezierPath(
                roundedRect: NSRect(x: left, y: 0, width: rect.width - left, height: side), xRadius: side / 2, yRadius: side / 2
            )
            NSColor.black.withAlphaComponent(0.16 * open).setFill()
            capsule.fill()
            icon.draw(in: NSRect(x: showing.width, y: 0, width: side, height: side))
            capsule.addClip()
            NSGraphicsContext.current?.cgContext.setAlpha(max(0, (open - 0.35) / 0.65))
            showing.text.draw(at: NSPoint(x: 11, y: (side - showing.text.size().height) / 2))
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = icon.accessibilityDescription
        item.button?.image = image
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let model: Model
    private let updates = Updates()
    private let defaults = UserDefaults.standard
    private var icon: StatusIcon!
    /// Built when opened and thrown away when closed, so nothing is held in between.
    private var popup: GlassPanel?
    private var desktop: GlassPanel?
    private var outsideClicks: Any?
    private var floating: Bool { get { defaults.bool(forKey: "floating") } set { defaults.set(newValue, forKey: "floating") } }
    private var lastEvent = 0.0
    private var menu: MenuPanel?
    private var updateDialog: UpdateDialog?
    private var screens = NSScreen.screens.map(\.frame)
    private var openingURL: URL?
    private var backdrop: Backdrop { defaults.string(forKey: "backdrop").flatMap(Backdrop.init) ?? .purple }
    /// The card turns to the color of whoever is opened, and keeps it.
    private var backdropFollows: Bool { defaults.bool(forKey: "backdropFollows") }

    private var glassStyle: GlassStyle {
        defaults.string(forKey: "glassStyle").flatMap(GlassStyle.init) ?? .regular
    }

    init(model: Model) {
        self.model = model
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        icon = StatusIcon()
        icon.item.button?.target = self
        icon.item.button?.action = #selector(statusClicked)
        icon.item.button?.sendAction(on: [.leftMouseDown, .rightMouseDown])

        icon.quotaNotice = { [weak self] event in
            guard let self else { return nil }
            let now = Date().timeIntervalSince1970 * 1000
            if model.still { return event.notice(now: now) }
            guard allowsQuotaNotice(), let current = model.snapshot?.currentNotice(event, now: now) else { return nil }
            return current.notice(now: now)
        }
        icon.isBusy = { [weak self] in self?.popup?.view.isPulling == true || self?.desktop?.view.isPulling == true }
        model.onLook = { [weak self] in
            for panel in [self?.popup, self?.desktop] { panel?.view.rearrange() }
        }
        model.onZoom = { [weak self] in
            for panel in [self?.popup, self?.desktop] { panel?.view.rescale() }
        }
        model.onChange = { [weak self] in self?.modelChanged() }
        // A demo starts from whatever its last run left behind; a fixed state shows its capsule every time.
        lastEvent = model.still ? 0 : model.demo
            ? model.snapshot?.events?.map(\.at).max() ?? 0
            : defaults.double(forKey: "lastEvent")
        modelChanged()
        if model.onDesktop { showDesktop() }
        NotificationCenter.default.addObserver(
            self, selector: #selector(screensChanged), name: NSApplication.didChangeScreenParametersNotification, object: nil
        )
        model.start()
        if !model.demo {
            updates.say = { [weak self] text in
                self?.updateDialog?.report(text)
                self?.icon.say(text, about: "")
            }
            updates.isInUse = { [weak self] in
                guard let self else { return false }
                return menu != nil || updateDialog != nil || popup != nil || desktop.map { !$0.view.isAtRest || $0.visibleFrame.contains(NSEvent.mouseLocation) } ?? false
            }
            updates.start()
            let arguments = CommandLine.arguments
            if arguments.contains("--update-now") {
                let say = updates.say
                updates.say = { print($0); fflush(stdout); say($0) }
                updates.check()
            }
            if let index = arguments.firstIndex(of: "--update"), arguments.count > index + 2 {
                updates.install(archive: URL(fileURLWithPath: arguments[index + 1]), version: arguments[index + 2])
            }
        }
        // Opens the sheet about versions in a demo, which looks nothing up: `-sheet notes|current|new|long|problem`.
        if model.demo, let sheet = defaults.string(forKey: "sheet") { showUpdates(notes: sheet == "notes") }
        if let openingURL {
            self.openingURL = nil
            open(openingURL)
        }

    }

    func application(_ application: NSApplication, open urls: [URL]) {
        guard let url = urls.first(where: { $0.scheme == "quotaglass" }) else { return }
        if icon == nil { openingURL = url } else { open(url) }
    }

    private func open(_ url: URL) {
        switch url.host {
        case "refresh": refresh()
        case "panel":
            let provider = url.lastPathComponent
            openPopup(showing: providerIDs.contains(provider) ? provider : nil)
        default: break
        }
    }

    func applicationWillTerminate(_ notification: Notification) { model.stop() }

    private func modelChanged() {
        let readings = model.readings(now: Date().timeIntervalSince1970 * 1000)
        icon.update(readings)
        for panel in [popup, desktop] { panel?.view.reload(readings) }

        let news = (model.snapshot?.events ?? []).filter { $0.at > lastEvent && ($0.provider != "gemini" || model.geminiEnabled || model.demo) }
        guard let newest = news.map(\.at).max() else { return }
        lastEvent = newest
        if !model.demo { defaults.set(newest, forKey: "lastEvent") }
        let now = Date().timeIntervalSince1970 * 1000
        guard allowsQuotaNotice() else { return }
        for event in news where model.still || (event.isMajorNotice && event.at > now - 6 * 3600000) {
            icon.say(event.notice(now: now), about: event.provider, quotaEvent: event)
        }
    }

    private func allowsQuotaNotice() -> Bool {
        if model.still { return true }
        let hour = Calendar.current.component(.hour, from: Date())
        return !defaults.bool(forKey: "muteQuotaReminders") && hour >= 8 && hour < 23
    }

    private func toggleQuotaReminders() {
        defaults.set(!defaults.bool(forKey: "muteQuotaReminders"), forKey: "muteQuotaReminders")
        if defaults.bool(forKey: "muteQuotaReminders") { icon.discardQuotaNotices() }
    }

    // MARK: Menu bar panel

    @objc private func statusClicked() {
        if NSApp.currentEvent?.type == .rightMouseDown {
            closePopup()
            showMenu()
        } else if popup != nil {
            closePopup()
        } else {
            openPopup(showing: icon.provider.flatMap { $0.isEmpty ? nil : $0 })
        }
    }

    private func panelX(under anchor: NSRect, width: Double) -> Double {
        let screen = NSScreen.screens.first { $0.frame.intersects(anchor) } ?? NSScreen.main
        let bounds = screen?.visibleFrame ?? anchor
        return max(bounds.minX + 8, min(anchor.minX, bounds.maxX - width - 8))
    }

    private func openPopup(showing provider: String? = nil) {
        guard let anchor = icon.anchor else { return }
        icon.close()
        closePopup()
        let panel = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu(beside: self?.popup) })
        panel.applyGlass(glassStyle)
        panel.view.light?.backdrop = backdrop
        panel.view.followsOpen = backdropFollows
        panel.view.refresh = { [weak self] in self?.refresh() }
        panel.level = .popUpMenu
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.onCancel = { [weak self] in self?.closePopup() }
        let readings = model.readings(now: Date().timeIntervalSince1970 * 1000)
        let visible = model.visible(readings)
        if let id = provider, !visible.contains(where: { $0.id == id }), readings.contains(where: { $0.id == id && $0.isConnected }) {
            panel.view.temporarilyShown = id
            panel.view.reload(readings)
        }
        let popupReadings = model.visible(readings, including: panel.view.temporarilyShown)
        panel.view.open(provider.flatMap { id in popupReadings.contains(where: { $0.id == id }) ? id : nil })
        panel.view.settleSize()
        panel.place(at: NSPoint(x: panelX(under: anchor, width: panel.visibleFrame.width), y: anchor.minY - 6))
        panel.alphaValue = 0
        panel.makeKeyAndOrderFront(nil)
        panel.fade(to: 1, duration: 0.16)
        popup = panel
        countDownYear(on: panel)
        DispatchQueue.main.async { [weak self] in self?.icon.item.button?.highlight(true) }

        outsideClicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            // The menu bar button closes the panel itself.
            guard let self, menu == nil, !self.icon.contains(NSEvent.mouseLocation) else { return }
            self.closePopup()
        }
    }

    private func closePopup() {
        if let outsideClicks { NSEvent.removeMonitor(outsideClicks) }
        outsideClicks = nil
        icon.item.button?.highlight(false)
        guard let panel = popup else { return }
        popup = nil
        panel.fade(to: 0, duration: 0.12) { panel.orderOut(nil) }
    }

    /// In the year's last hour, the first opening counts the seconds for a minute.
    private func countDownYear(on panel: GlassPanel) {
        let day = Calendar.current.dateComponents([.year, .month, .day, .hour], from: Date())
        guard day.month == 12, day.day == 31, day.hour == 23, let year = day.year,
              defaults.integer(forKey: "countedDown") != year else { return }
        defaults.set(year, forKey: "countedDown")
        panel.view.showClock(for: 60)
    }

    // MARK: Desktop panel

    private func toggleDesktop() {
        model.onDesktop.toggle()
        if model.onDesktop {
            showDesktop()
        } else {
            desktop?.orderOut(nil)
            desktop = nil
        }
    }

    private func showDesktop() {
        let panel = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu(beside: self?.desktop) })
        panel.applyGlass(glassStyle)
        panel.view.light?.backdrop = backdrop
        panel.view.followsOpen = backdropFollows
        panel.view.refresh = { [weak self] in self?.refresh() }
        panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]
        panel.isMovableByWindowBackground = true
        panel.view.closesItself = true
        panel.view.onCarried = { [weak self] in
            // It was over everything while it was carried.
            self?.applyLevel()
            self?.rememberDesktop()
        }
        desktop = panel
        placeDesktop()
        applyLevel()
        panel.orderFrontRegardless()
    }

    /// The card keeps its distance to the nearest edges, so it is still in sight when the screen changes its size.
    /// Positive distances are from the left and the top, negative ones from the right and the bottom.
    private func rememberDesktop() {
        guard let desktop, let screen = desktop.screen else { return }
        let corner = GlassPanel.corner(of: desktop), frame = screen.frame
        let left = max(0, corner.x - frame.minX), down = max(0, frame.maxY - corner.y)
        let isLeft = left + desktop.visibleFrame.width / 2 < frame.width / 2
        defaults.set(isLeft ? left : left - frame.width, forKey: "cardX")
        defaults.set(down < frame.height / 2 ? down : down - frame.height, forKey: "cardY")
        defaults.set(screen.number, forKey: "cardScreen")
    }

    private func placeDesktop() {
        guard let desktop, !desktop.view.isPulling else { return }
        let size = desktop.visibleFrame.size
        guard let x = defaults.object(forKey: "cardX") as? Double, let y = defaults.object(forKey: "cardY") as? Double,
              let screen = NSScreen.screens.first(where: { $0.number == defaults.integer(forKey: "cardScreen") }) ?? NSScreen.screens.first
        else { return desktop.place(at: Widgets.freePlace(for: size)) }
        let frame = screen.frame, room = screen.visibleFrame
        let left = x < 0 ? frame.maxX + x : frame.minX + x, top = y < 0 ? frame.minY - y : frame.maxY - y
        let place = NSPoint(
            x: max(room.minX, min(left, room.maxX - size.width)), y: min(room.maxY, max(top, room.minY + size.height))
        )
        // A card left a few points beside its neighbors moves into line, unless someone wanted it there.
        let closed = desktop.view.closedSize
        let card = NSRect(x: place.x, y: place.y - closed.height, width: closed.width, height: closed.height)
        let slot = defaults.bool(forKey: "cardIsLoose") ? nil : Landing.slot(for: card, among: Widgets.frames(), in: room, reach: 20)
        desktop.place(at: slot.map { NSPoint(x: $0.minX, y: $0.maxY) } ?? place)
    }

    /// Also comes when only the Dock moves, which is no reason to move the card.
    @objc private func screensChanged() {
        let frames = NSScreen.screens.map(\.frame)
        guard frames != screens, !frames.isEmpty else { return }
        screens = frames
        placeDesktop()
        // The system rearranges windows of its own accord a moment later.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.placeDesktop() }
    }

    private func applyLevel() {
        desktop?.level = floating ? .floating : NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 2)
    }

    private func toggleFloating() {
        floating.toggle()
        applyLevel()
        desktop?.orderFrontRegardless()
    }

    // MARK: More menu

    /// What is changed often stands on the first page as it is, and the menu stays open meanwhile.
    /// What is set once and forgotten is on the second.
    private func showMenu(beside card: GlassPanel? = nil) {
        if let menu {
            if menu.reopenIfClosing() { return }
            return menu.close(then: nil)
        }
        let menu = MenuPanel([
            { [unowned self] in mainPage { [weak self] in self?.menu?.show(1) } },
            { [unowned self] in morePage { [weak self] in self?.menu?.show(0) } },
        ], colors: { [weak self] in (self?.backdrop ?? .deep).sheet.map { NSColor(hex: $0).withAlphaComponent(0.66) } })
        let pointer = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { $0.frame.contains(pointer) } ?? card?.screen ?? NSScreen.main
        guard let room = screen?.visibleFrame else { return }
        self.menu = menu
        card?.view.hasMenu = true
        if card == nil { DispatchQueue.main.async { [weak self] in self?.icon.item.button?.highlight(self?.menu != nil) } }
        // Status-bar clicks must never place glass over the menu bar. Desktop
        // clicks use the pointer directly, flipping at screen edges.
        menu.open(at: pointer, in: room, forceDown: card == nil) { [weak self, weak card] in
            self?.menu = nil
            card?.view.hasMenu = false
            if card == nil { self?.icon.item.button?.highlight(false) }
            // The card that was open over everything has the keys again.
            if let popup = self?.popup { popup.makeKey() }
        }
    }

    private func mainPage(more: @escaping () -> Void) -> [NSView?] {
        let model = self.model, sizes = self.sizes
        var lines: [NSView?] = []
        // Updates come by themselves, so this is only here when one is ready.
        if let version = updates.waiting {
            lines += [ActionRow("更新到 \(version)", enabled: !model.demo) { [weak self] in self?.showUpdates(notes: false) }, nil]
        }
        return lines + [
            TitleRow("排版"), arrangements(),
            TitleRow("背景"), backdrops(),
            // Pulled at its corner, the card can have any size.
            TitleRow(sizes.contains { abs(model.zoom - $0.zoom) < 0.01 } ? "大小" : "大小（现在 \(Int((model.zoom * 100).rounded()))%）"), sizeRow(),
            nil,
            SwitchRow("放在桌面上", isOn: { model.onDesktop }, toggle: { [weak self] in self?.toggleDesktop() }),
            SwitchRow(
                "不被其他窗口挡住", isOn: { [weak self] in self?.floating == true }, isEnabled: { model.onDesktop },
                toggle: { [weak self] in self?.toggleFloating() }
            ),
            nil,
            ActionRow(
                "刷新额度", note: model.refreshing ? "正在刷新…" : updatedText(model.snapshot, provider: "", now: Date().timeIntervalSince1970 * 1000),
                enabled: !model.refreshing, .stays
            ) { [weak self] in self?.refresh() },
            ActionRow("更多设置", .forward, action: more),
            nil,
            ActionRow("退出 QuotaGlass") { NSApp.terminate(nil) },
        ]
    }

    private func morePage(back: @escaping () -> Void) -> [NSView?] {
        let model = self.model, updates = self.updates
        let readings = model.readings(now: Date().timeIntervalSince1970 * 1000), connected = readings.filter(\.isConnected).count
        var lines: [NSView?] = [
            ActionRow("更多设置", .back, action: back),
            TitleRow("玻璃"), glasses(),
            SwitchRow(
                "点开哪家换哪家的颜色", isOn: { [weak self] in self?.backdropFollows == true }, toggle: { [weak self] in self?.toggleBackdropFollows() }
            ),
            NoteRow("打开哪家的额度就切换为其配色，重新选择背景可恢复。"),
        ]
        if connected > 0, connected < readings.count {
            lines.append(SwitchRow("显示还没连接的", isOn: { model.showsAll }, toggle: { [weak self] in self?.toggleUnconnected() }))
        }
        lines += [
            nil,
            TitleRow("Gemini"),
            SwitchRow("读取 Gemini 额度", isOn: { model.geminiEnabled }, isEnabled: { !model.demo },
                      toggle: { model.toggleGemini() }),
            NoteRow("可选权限：只读已打开的 Gemini 用量面板，不读聊天、不发请求。可在系统设置随时关闭。"),
            ActionRow("打开辅助功能设置", note: GeminiUsage.trusted ? "已授权" : "未授权", enabled: !model.demo) {
                GeminiUsage.openPermissionSettings()
            },
        ]
        if model.geminiEnabled || model.demo && readings.contains(where: { $0.id == "gemini" }) {
            lines += [TitleRow("四家同时连接时隐藏"), PictureRow("四家同时连接时隐藏", picture: 28, providerIDs.map { id in
                PictureRow.Choice(title: ["codex": "Codex", "claude": "Claude", "antigravity": "Anti", "gemini": "Gemini"][id] ?? id,
                                  isOn: { model.hiddenProvider == id }, choose: { [weak self] in
                    model.hiddenProvider = id
                    for panel in [self?.popup, self?.desktop] { panel?.view.reload() }
                }, draw: { area in
                    Tint.light(id).setFill()
                    NSBezierPath(roundedRect: NSRect(x: area.midX-13, y: area.midY-13, width: 26, height: 26), xRadius: 7, yRadius: 7).fill()
                    drawLogo(id, center: NSPoint(x: area.midX, y: area.midY), size: 18)
                })
            })]
            if connected == 4 {
                lines.append(ActionRow("查看隐藏额度", note: ["codex":"Codex", "claude":"Claude", "antigravity":"Anti", "gemini":"Gemini"][model.hiddenProvider]) { [weak self] in
                    self?.openPopup(showing: model.hiddenProvider)
                })
            }
        }
        lines += [
            nil,
            SwitchRow("额度提醒（夜里不响）", isOn: { [weak self] in
                self?.defaults.bool(forKey: "muteQuotaReminders") == false
            }, toggle: { [weak self] in self?.toggleQuotaReminders() }),
            SwitchRow("登录时打开", isOn: { SMAppService.mainApp.status == .enabled }, isEnabled: { !model.demo }, toggle: { [weak self] in self?.toggleLogin() }),
            SwitchRow("自动更新", isOn: { updates.automaticallyInstalls }, isEnabled: { !model.demo }, toggle: { [weak self] in self?.toggleAutomaticUpdates() }),
            nil,
            ActionRow(updates.hasRefusedNewerVersion ? "检查更新（上次已回退）" : "检查更新",
                note: Updates.installed
            ) { [weak self] in self?.showUpdates(notes: false) },
            ActionRow("更新日志") { [weak self] in self?.showUpdates(notes: true) },
            nil,
        ]
        for (title, page) in [
            ("Codex 重置公告", "https://codex-reset.com/zh/"), ("Claude 重置公告", "https://aihot.news/claude-reset"),
            ("Antigravity 重置公告", "https://aihot.news/antigravity-reset"),
        ] {
            lines.append(ActionRow(title) { if let url = URL(string: page) { NSWorkspace.shared.open(url) } })
        }
        return lines
    }

    private func showUpdates(notes: Bool) {
        let dialog = updateDialog ?? UpdateDialog(updates: updates, preview: model.demo) { [weak self] in
            (self?.backdrop ?? .deep).sheet.map { NSColor(hex: $0).withAlphaComponent(0.82) }
        }
        updateDialog = dialog
        dialog.onClose = { [weak self, weak dialog] in
            if self?.updateDialog === dialog { self?.updateDialog = nil }
        }
        dialog.show(notes: notes)
    }

    /// The layouts, each with what the providers have left right now.
    private func arrangements() -> PictureRow {
        let readings = model.visible(model.readings(now: Date().timeIntervalSince1970 * 1000)), count = readings.count, model = self.model
        return PictureRow("排版", picture: 34, Arrangement.allCases.filter { $0 != .spotlight || count > 1 }.map { arrangement in
            var look = model.look
            look.choose(arrangement)
            let left = Dictionary(uniqueKeysWithValues: readings.map { ($0.id, $0.headline?.remaining ?? 0) })
            let dials = look.sorted(readings.map(\.id)) { id in readings.first { $0.id == id }?.dial.tightest.remaining ?? 101 }
                .map { (id: $0, left: left[$0] ?? 0) }
            return PictureRow.Choice(title: arrangement.title, isOn: { model.look.arrangement(for: count) == arrangement }, choose: {
                model.look.choose(arrangement)
                model.keepLook()
            }, draw: { drawArrangement(arrangement, dials, in: $0) })
        })
    }

    private func backdrops() -> PictureRow {
        PictureRow("背景", picture: 38, Backdrop.allCases.map { choice in
            PictureRow.Choice(title: choice.title, isOn: { [weak self] in self?.backdrop == choice }, choose: { [weak self] in
                self?.defaults.set(choice.rawValue, forKey: "backdrop")
                self?.recolor()
            }, draw: { area in
                drawSmallCard(choice, in: NSRect(x: area.midX - 24, y: area.midY - 14.5, width: 48, height: 29), radius: 8)
            })
        })
    }

    private let sizes: [(title: String, zoom: Double)] = [("小", 0.8), ("标准", 1.0), ("大", 1.25), ("特大", 1.5)]

    private func sizeRow() -> PictureRow {
        let model = self.model
        return PictureRow("大小", picture: 34, sizes.map { title, zoom in
            PictureRow.Choice(title: title, isOn: { abs(model.zoom - zoom) < 0.01 }, choose: {
                model.zoom = zoom
                model.keepZoom()
            }, draw: { [weak self] area in
                let size = NSSize(width: 28 * zoom, height: 16 * zoom)
                drawSmallCard(self?.backdrop ?? .purple, in: NSRect(
                    x: area.midX - size.width / 2, y: area.midY - size.height / 2, width: size.width, height: size.height
                ), radius: 4.5 * zoom)
            })
        })
    }

    private func glasses() -> PictureRow {
        PictureRow("玻璃", picture: 36, GlassStyle.allCases.map { style in
            PictureRow.Choice(title: style.title, isOn: { [weak self] in self?.glassStyle == style }, choose: { [weak self] in
                self?.defaults.set(style.rawValue, forKey: "glassStyle")
                for panel in [self?.popup, self?.desktop] { panel?.applyGlass(style) }
            }, draw: { [weak self] in drawGlass(style, self?.backdrop ?? .purple, in: $0) })
        })
    }

    private func toggleBackdropFollows() {
        defaults.set(!backdropFollows, forKey: "backdropFollows")
        recolor()
    }

    /// Back to the color of choice, until the next one is opened.
    private func recolor() {
        model.look.lit = nil
        model.keepLook()
        for panel in [popup, desktop].compactMap({ $0 }) {
            panel.view.light?.backdrop = backdrop
            panel.view.followsOpen = backdropFollows
            panel.view.needsDisplay = true
            panel.view.rearrange()
        }
    }

    private func toggleUnconnected() {
        model.showsAll.toggle()
        for panel in [popup, desktop] { panel?.view.reload() }
    }

    private func toggleLogin() {
        let service = SMAppService.mainApp
        do {
            if service.status == .enabled { try service.unregister() } else { try service.register() }
        } catch { SMAppService.openSystemSettingsLoginItems() }
    }

    @objc private func refresh() { model.refresh(asked: true) }
    private func toggleAutomaticUpdates() { updates.automaticallyInstalls.toggle() }
}

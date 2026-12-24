import AppKit

private func glass(around content: NSView, radius: Double) -> NSView {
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

private extension NSPanel {
    func makeClear() {
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        appearance = NSAppearance(named: .darkAqua)
    }

    func fade(to alpha: Double, duration: Double, then finish: (() -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = duration
            animator().alphaValue = alpha
        }, completionHandler: finish)
    }
}

final class GlassPanel: NSPanel {
    let view: PanelView
    var onCancel: (() -> Void)?
    private let model: Model

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        view = PanelView(model: model, showMenu: showMenu)
        super.init(
            contentRect: view.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false
        )
        title = "QuotaGlass"
        makeClear()
        contentView = glass(around: view, radius: Metrics.radius)
        view.onHeight = { [weak self] in self?.setHeight($0) }
        view.onResize = { [weak self] in self?.fit(animated: true) }
        fit(animated: false)
    }

    override var canBecomeKey: Bool { true }
    override func cancelOperation(_ sender: Any?) { onCancel?() }

    /// Match the content height, keeping the top edge where it is.
    func fit(animated: Bool) {
        var target = frame
        target.size = model.panelSize(expanded: view.expanded)
        target.origin.y = frame.maxY - target.height
        if animated, isVisible, target.width == frame.width {
            // Asked even when the height is right already, in case it is on its way elsewhere.
            view.glide(to: target.height)
        } else if target != frame {
            setFrame(target, display: true)
        }
    }

    private func setHeight(_ height: Double) {
        var target = frame
        target.size.height = height.rounded()
        target.origin.y = frame.maxY - target.height
        if target != frame { setFrame(target, display: true) }
    }
}

extension Model {
    func panelSize(expanded: String?) -> NSSize {
        let readings = self.readings(now: Date().timeIntervalSince1970 * 1000)
        return NSSize(
            width: Metrics.width(readings),
            height: Metrics.panel(readings, expanded: expanded, failed: failure != nil)
        )
    }
}

/// Twenty marks that follow whichever provider has the least left.
func statusImage(_ readings: [Reading]) -> NSImage {
    let lowest = readings.compactMap { $0.headline?.remaining }.min()
    let count = 20
    let lit = lowest.map { $0 > 0 ? max(1, Int(($0 / 100 * Double(count)).rounded())) : 0 } ?? 0
    let image = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { rect in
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
    private struct Notice { let text: NSAttributedString, provider: String }

    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private var icon = NSImage()
    private var waiting: [Notice] = []
    private var showing: Notice?
    private var opening = Spring(0, speed: 14)
    private var frames: CADisplayLink?
    private var lastFrame = 0.0
    /// The item's own width, which the capsule starts from and returns to.
    private var idleWidth = 0.0
    private static let holdTime = 6.0

    /// The provider an open capsule is about.
    var provider: String? { showing?.provider }

    /// Where the icon rests, whether or not the capsule is open.
    var anchor: NSRect? {
        guard let button = item.button, let window = button.window else { return nil }
        var frame = window.convertToScreen(button.convert(button.bounds, to: nil))
        if showing != nil, idleWidth > 0 {
            frame.origin.x = frame.maxX - idleWidth
            frame.size.width = idleWidth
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

    func say(_ text: String, about provider: String) {
        waiting.append(Notice(text: NSAttributedString(string: text, attributes: [
            .font: NSFont.menuBarFont(ofSize: 0), .foregroundColor: NSColor.black,
        ]), provider: provider))
        next()
    }

    func close() {
        waiting = []
        aim(at: 0)
    }

    private func next(attempt: Int = 0) {
        guard showing == nil, let notice = waiting.first else { return }
        guard let button = item.button, isInMenuBar else {
            // Right after launch the item is not in its place yet. If it never gets there, the detail still says why.
            if attempt >= 10 { waiting = [] } else {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.next(attempt: attempt + 1) }
            }
            return
        }
        waiting.removeFirst()
        idleWidth = button.bounds.width
        showing = notice
        aim(at: 1)
        NSAccessibility.post(element: button, notification: .announcementRequested, userInfo: [
            .announcement: notice.text.string, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
        ])
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.holdTime) { [weak self] in self?.aim(at: 0) }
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
            item.length = NSStatusItem.variableLength
            item.button?.image = icon
            next()
        }
    }

    /// Drawn in black and used as a template, so the menu bar colors it like its other icons.
    private func render() {
        guard let showing else { return }
        let open = opening.value, icon = self.icon, idle = idleWidth
        let words = showing.text.size()
        let width = (idle + (words.width + 10) * open).rounded()
        let image = NSImage(size: NSSize(width: width, height: 22), flipped: false) { rect in
            let capsule = NSBezierPath(roundedRect: rect, xRadius: 11, yRadius: 11)
            NSColor.black.withAlphaComponent(0.16 * open).setFill()
            capsule.fill()
            capsule.addClip()
            icon.draw(in: NSRect(x: (idle - 18) / 2, y: 2, width: 18, height: 18))
            let context = NSGraphicsContext.current?.cgContext
            context?.setAlpha(max(0, (open - 0.35) / 0.65))
            showing.text.draw(at: NSPoint(x: idle - 2, y: (22 - words.height) / 2))
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = icon.accessibilityDescription
        item.length = width
        item.button?.image = image
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let model: Model
    private let defaults = UserDefaults.standard
    private var icon: StatusIcon!
    /// Built when opened and thrown away when closed, so nothing is held in between.
    private var popup: GlassPanel?
    private var desktop: GlassPanel?
    private var outsideClicks: Any?
    private var floating = false
    private var lastEvent = 0.0

    init(model: Model) {
        self.model = model
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        icon = StatusIcon()
        icon.item.button?.target = self
        icon.item.button?.action = #selector(statusClicked)
        icon.item.button?.sendAction(on: [.leftMouseDown, .rightMouseDown])

        model.onChange = { [weak self] in self?.modelChanged() }
        // A demo starts from whatever its last run left behind; a fixed state shows its capsule every time.
        lastEvent = model.still ? 0 : model.demo
            ? model.snapshot?.events?.map(\.at).max() ?? 0
            : defaults.double(forKey: "lastEvent")
        modelChanged()
        if model.onDesktop { showDesktop() }
        model.start()

        if !defaults.bool(forKey: "opened") {
            defaults.set(true, forKey: "opened")
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in self?.openPopup() }
        }
    }

    func applicationWillTerminate(_ notification: Notification) { model.stop() }

    private func modelChanged() {
        icon.update(model.readings(now: Date().timeIntervalSince1970 * 1000))
        for panel in [popup, desktop] {
            panel?.view.reload()
            panel?.fit(animated: true)
        }

        let news = (model.snapshot?.events ?? []).filter { $0.at > lastEvent }
        guard let newest = news.map(\.at).max() else { return }
        lastEvent = newest
        if !model.demo { defaults.set(newest, forKey: "lastEvent") }
        let now = Date().timeIntervalSince1970 * 1000
        for event in news { icon.say(event.notice(now: now), about: event.provider) }
    }

    // MARK: Menu bar panel

    @objc private func statusClicked() {
        if NSApp.currentEvent?.type == .rightMouseDown {
            closePopup()
            showMenu()
        } else if popup != nil {
            closePopup()
        } else {
            openPopup(showing: icon.provider)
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
        let panel = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu() })
        panel.level = .popUpMenu
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.onCancel = { [weak self] in self?.closePopup() }
        panel.view.open(provider)
        panel.fit(animated: false)
        panel.setFrameTopLeftPoint(NSPoint(x: panelX(under: anchor, width: panel.frame.width), y: anchor.minY - 6))
        panel.alphaValue = 0
        panel.makeKeyAndOrderFront(nil)
        panel.fade(to: 1, duration: 0.16)
        popup = panel
        countDownYear(on: panel)
        DispatchQueue.main.async { [weak self] in self?.icon.item.button?.highlight(true) }

        outsideClicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            // The menu bar button closes the panel itself.
            guard let self, !self.icon.contains(NSEvent.mouseLocation) else { return }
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

    @objc private func toggleDesktop() {
        model.onDesktop.toggle()
        if model.onDesktop {
            showDesktop()
        } else {
            desktop?.orderOut(nil)
            desktop = nil
        }
    }

    private func showDesktop() {
        let panel = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu() })
        panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]
        panel.isMovableByWindowBackground = true
        let saved = defaults.object(forKey: "left").map { _ in
            NSPoint(x: defaults.double(forKey: "left"), y: defaults.double(forKey: "top"))
        }
        let screen = saved.flatMap { point in NSScreen.screens.first { $0.frame.contains(point) } } ?? NSScreen.main
        if let bounds = screen?.visibleFrame {
            let point = saved ?? NSPoint(x: bounds.minX + 20, y: bounds.maxY - 20)
            panel.setFrameTopLeftPoint(NSPoint(
                x: max(bounds.minX, min(point.x, bounds.maxX - panel.frame.width)),
                y: max(bounds.minY + panel.frame.height, min(point.y, bounds.maxY))
            ))
        }
        panel.delegate = self
        desktop = panel
        applyLevel()
        panel.orderFrontRegardless()
    }

    private func applyLevel() {
        desktop?.level = floating ? .floating : NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
    }

    @objc private func toggleFloating() {
        floating.toggle()
        applyLevel()
        desktop?.orderFrontRegardless()
    }

    func windowDidMove(_ notification: Notification) {
        guard let desktop else { return }
        defaults.set(desktop.frame.minX, forKey: "left")
        defaults.set(desktop.frame.maxY, forKey: "top")
    }

    // MARK: More menu

    private func showMenu() {
        let menu = NSMenu()
        menu.autoenablesItems = false
        func add(_ title: String, _ action: Selector, on: Bool = false, enabled: Bool = true) {
            let entry = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            entry.target = self
            entry.state = on ? .on : .off
            entry.isEnabled = enabled
        }
        add(model.refreshing ? "正在刷新…" : "刷新额度", #selector(refresh), enabled: !model.refreshing)
        menu.addItem(.separator())
        add("固定在桌面", #selector(toggleDesktop), on: model.onDesktop)
        add("桌面面板保持在最前", #selector(toggleFloating), on: floating, enabled: model.onDesktop)
        menu.addItem(.separator())
        add("Codex 重置公告", #selector(openCodexNews))
        add("Claude 重置公告", #selector(openClaudeNews))
        add("Antigravity 重置公告", #selector(openAntigravityNews))
        menu.addItem(.separator())
        add("退出 QuotaGlass", #selector(quit))
        menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
    }

    @objc private func refresh() { model.refresh(asked: true) }
    @objc private func openCodexNews() { NSWorkspace.shared.open(URL(string: "https://codex-resets.com/zh-CN")!) }
    @objc private func openClaudeNews() { NSWorkspace.shared.open(URL(string: "https://claude-reset.com/")!) }
    @objc private func openAntigravityNews() { NSWorkspace.shared.open(URL(string: "https://antigravity-resets.com/")!) }
    @objc private func quit() { NSApp.terminate(nil) }
}

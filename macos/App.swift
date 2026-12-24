import AppKit

let panelAnimation = 0.24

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
    /// Called with the frame the panel is about to take.
    var onFit: ((NSRect) -> Void)?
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
        guard target != frame else { return }
        onFit?(target)
        if animated, isVisible, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = panelAnimation
                context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                animator().setFrame(target, display: true)
            }
        } else {
            setFrame(target, display: true)
        }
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

/// Twelve marks that follow whichever provider has the least left.
func statusImage(_ readings: [Reading]) -> NSImage {
    let lowest = readings.compactMap { $0.headline?.remaining }.min()
    let count = 12
    let lit = lowest.map { $0 > 0 ? max(1, Int(($0 / 100 * Double(count)).rounded())) : 0 } ?? 0
    let image = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { rect in
        for index in 0..<count {
            let angle = Double(index) / Double(count) * 2 * .pi
            let path = NSBezierPath()
            path.move(to: NSPoint(x: rect.midX + 4.4 * sin(angle), y: rect.midY + 4.4 * cos(angle)))
            path.line(to: NSPoint(x: rect.midX + 7.6 * sin(angle), y: rect.midY + 7.6 * cos(angle)))
            path.lineWidth = 1.7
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

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let model: Model
    private let defaults = UserDefaults.standard
    private var item: NSStatusItem!
    /// Built when opened and thrown away when closed, so nothing is held in between.
    private var popup: GlassPanel?
    private var desktop: GlassPanel?
    private var outsideClicks: Any?
    private var floating = false
    private var bubble: NSPanel?
    private var waiting: [Bubble] = []
    private var lastEvent = 0.0

    init(model: Model) {
        self.model = model
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(statusClicked)
        item.button?.sendAction(on: [.leftMouseDown, .rightMouseDown])

        model.onChange = { [weak self] in self?.modelChanged() }
        // A demo starts from whatever its last run left behind; a fixed state shows its bubble every time.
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
        item.button?.image = statusImage(model.readings(now: Date().timeIntervalSince1970 * 1000))
        for panel in [popup, desktop] {
            panel?.view.reload()
            panel?.fit(animated: true)
        }

        let news = (model.snapshot?.events ?? []).filter { $0.at > lastEvent }
        guard let newest = news.map(\.at).max() else { return }
        lastEvent = newest
        if !model.demo { defaults.set(newest, forKey: "lastEvent") }
        let now = Date().timeIntervalSince1970 * 1000
        waiting += news.map { Bubble($0, now: now) }
        showNextBubble()
    }

    // MARK: Event bubble

    private func showNextBubble(attempt: Int = 0) {
        guard bubble == nil, !waiting.isEmpty else { return }
        guard let anchor = buttonFrame, isInMenuBar(anchor) || attempt >= 5 else {
            // Right after launch the menu bar item is not in its place yet.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                self?.showNextBubble(attempt: attempt + 1)
            }
            return
        }
        let content = waiting.removeFirst()
        let view = BubbleView(content) { [weak self] in
            self?.closeBubble()
            if let provider = content.provider { self?.openPopup(showing: provider) }
        }
        let panel = NSPanel(
            contentRect: view.frame,
            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false
        )
        panel.makeClear()
        panel.level = .statusBar
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = glass(around: view, radius: Metrics.bubbleRadius)
        let top = (popup?.frame.minY).map { $0 - 8 } ?? anchor.minY - 6
        panel.setFrameTopLeftPoint(NSPoint(x: popup?.frame.minX ?? panelX(under: anchor, width: Metrics.bubbleWidth), y: top))
        panel.alphaValue = 0
        panel.orderFrontRegardless()
        panel.fade(to: 1, duration: 0.25)
        bubble = panel
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) { [weak self, weak panel] in
            if let panel, self?.bubble === panel { self?.closeBubble() }
        }
    }

    private func isInMenuBar(_ frame: NSRect) -> Bool {
        guard let screen = NSScreen.screens.first(where: { $0.frame.minX <= frame.midX && frame.midX < $0.frame.maxX })
        else { return false }
        return frame.maxY >= screen.frame.maxY - 12
    }

    /// The bubble moves along when the open panel grows or shrinks above it.
    private func keepBubble(under frame: NSRect) {
        guard let bubble else { return }
        var target = bubble.frame
        target.origin = NSPoint(x: frame.minX, y: frame.minY - 8 - target.height)
        NSAnimationContext.runAnimationGroup { context in
            context.duration = panelAnimation
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            bubble.animator().setFrame(target, display: true)
        }
    }

    private func closeBubble() {
        guard let panel = bubble else { return }
        panel.fade(to: 0, duration: 0.25) { [weak self] in
            panel.orderOut(nil)
            if self?.bubble === panel { self?.bubble = nil }
            self?.showNextBubble()
        }
    }

    // MARK: Menu bar panel

    @objc private func statusClicked() {
        if NSApp.currentEvent?.type == .rightMouseDown {
            closePopup()
            showMenu()
        } else if popup != nil {
            closePopup()
        } else {
            openPopup()
        }
    }

    private var buttonFrame: NSRect? {
        guard let button = item.button, let window = button.window else { return nil }
        return window.convertToScreen(button.convert(button.bounds, to: nil))
    }

    private func panelX(under anchor: NSRect, width: Double) -> Double {
        let screen = NSScreen.screens.first { $0.frame.intersects(anchor) } ?? NSScreen.main
        let bounds = screen?.visibleFrame ?? anchor
        return max(bounds.minX + 8, min(anchor.minX, bounds.maxX - width - 8))
    }

    private func openPopup(showing provider: String? = nil) {
        guard let anchor = buttonFrame else { return }
        closeBubble()
        closePopup()
        let panel = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu() })
        panel.level = .popUpMenu
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.onCancel = { [weak self] in self?.closePopup() }
        panel.onFit = { [weak self] frame in self?.keepBubble(under: frame) }
        panel.view.open(provider)
        panel.fit(animated: false)
        panel.setFrameTopLeftPoint(NSPoint(x: panelX(under: anchor, width: panel.frame.width), y: anchor.minY - 6))
        panel.makeKeyAndOrderFront(nil)
        popup = panel
        greet(on: panel)
        DispatchQueue.main.async { [weak self] in self?.item.button?.highlight(true) }

        outsideClicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            // The menu bar button closes the panel itself.
            guard let self, self.buttonFrame?.contains(NSEvent.mouseLocation) != true else { return }
            self.closePopup()
        }
    }

    private func closePopup() {
        if let outsideClicks { NSEvent.removeMonitor(outsideClicks) }
        outsideClicks = nil
        item.button?.highlight(false)
        guard let panel = popup else { return }
        popup = nil
        panel.fade(to: 0, duration: 0.12) { panel.orderOut(nil) }
    }

    /// Festivals show once a day, the first time the panel opens.
    private func greet(on panel: GlassPanel) {
        let date = model.pretendDate ?? Date()
        let readings = model.readings(now: Date().timeIntervalSince1970 * 1000)
        let full = readings.allSatisfy { ($0.headline?.remaining ?? 0) >= 99.5 }
        guard let festival = Festival.on(date, allFull: full) else { return }
        let day = Calendar.current.dateComponents([.year, .month, .day, .hour], from: date)
        let key = "\(day.year ?? 0)-\(day.month ?? 0)-\(day.day ?? 0) \(festival.name)"
        guard model.pretendDate != nil || defaults.string(forKey: "greeted") != key else { return }
        if model.pretendDate == nil { defaults.set(key, forKey: "greeted") }
        panel.view.celebrate(festival, reversed: day.month == 4 && day.day == 1)
        if day.month == 12, day.day == 31, day.hour == 23 { panel.view.showClock(for: 60) }
        waiting.append(Bubble(festival))
        showNextBubble()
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
        add("Claude 和 Antigravity 重置公告", #selector(openClaudeNews))
        menu.addItem(.separator())
        add("退出 QuotaGlass", #selector(quit))
        menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
    }

    @objc private func refresh() { model.refresh() }
    @objc private func openCodexNews() { NSWorkspace.shared.open(URL(string: "https://codex-resets.com/zh-CN")!) }
    @objc private func openClaudeNews() { NSWorkspace.shared.open(URL(string: "https://claude-resets.com/?lang=zh-Hans")!) }
    @objc private func quit() { NSApp.terminate(nil) }
}

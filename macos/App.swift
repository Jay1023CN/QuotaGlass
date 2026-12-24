import AppKit
import Combine
import SwiftUI

let panelAnimation = 0.24

/// Takes the first click even when another app is in front.
private final class PanelHost<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

private func glass<Content: View>(around content: Content, size: NSSize, radius: Double) -> NSView {
    let frame = NSRect(origin: .zero, size: size)
    let host = PanelHost(rootView: content)
    host.sizingOptions = []
    host.frame = frame
    host.autoresizingMask = [.width, .height]

    if #available(macOS 26.0, *) {
        let glass = NSGlassEffectView(frame: frame)
        glass.style = .clear
        glass.cornerRadius = radius
        // Clear glass has no backing of its own; a trace of black keeps white text readable.
        glass.tintColor = NSColor.black.withAlphaComponent(0.2)
        glass.contentView = host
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
    blur.state = .active
    blur.alphaValue = 0.6
    blur.autoresizingMask = [.width, .height]
    container.addSubview(blur)
    container.addSubview(host)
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
    let state = PanelState()
    var onCancel: (() -> Void)?
    private let model: Model
    private let showMenu: () -> Void

    init(model: Model, showMenu: @escaping () -> Void) {
        self.model = model
        self.showMenu = showMenu
        let frame = NSRect(x: 0, y: 0, width: Metrics.width, height: 100)
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        title = "QuotaGlass"
        makeClear()
        contentView = glass(
            around: QuotaPanel(
                model: model, state: state,
                resize: { [weak self] in self?.fit(animated: true) },
                showMenu: showMenu
            ),
            size: frame.size, radius: Metrics.radius
        )
        fit(animated: false)
    }

    override var canBecomeKey: Bool { true }
    override func cancelOperation(_ sender: Any?) { onCancel?() }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .rightMouseDown { showMenu() } else { super.sendEvent(event) }
    }

    /// Match the content height, keeping the top edge where it is.
    func fit(animated: Bool) {
        var target = frame
        target.size.height = model.panelHeight(expanded: state.expanded)
        target.origin.y = frame.maxY - target.height
        guard target != frame else { return }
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
    func panelHeight(expanded: String?) -> Double {
        let now = Date().timeIntervalSince1970 * 1000
        return Metrics.panel(readings(now: now), expanded: expanded, failed: failure != nil)
    }
}

/// A ring that follows whichever provider has the least left.
func statusImage(_ readings: [Reading]) -> NSImage {
    let lowest = readings.compactMap { $0.headline?.remaining }.min()
    let image = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { rect in
        let center = NSPoint(x: rect.midX, y: rect.midY)
        func arc(_ share: Double, alpha: Double) {
            let path = NSBezierPath()
            path.appendArc(withCenter: center, radius: 6.5, startAngle: 90, endAngle: 90 - 360 * share, clockwise: true)
            path.lineWidth = 2.6
            path.lineCapStyle = .round
            NSColor.black.withAlphaComponent(alpha).setStroke()
            path.stroke()
        }
        arc(0.9999, alpha: 0.3)
        if let lowest, lowest > 0 { arc(min(lowest / 100, 0.9999), alpha: 1) }
        return true
    }
    image.isTemplate = true
    image.accessibilityDescription = readings.map {
        "\($0.name) \($0.headline.map { percent($0.remaining) } ?? "未连接")"
    }.joined(separator: "，")
    return image
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let model = Model(demo: CommandLine.arguments.contains("--demo"))
    private let defaults = UserDefaults.standard
    private var item: NSStatusItem!
    private var popup: GlassPanel!
    private var desktop: GlassPanel?
    private var outsideClicks: Any?
    private var updates: AnyCancellable?
    private var floating = false
    private var bubble: NSPanel?
    private var waiting: [QuotaEvent] = []
    private var lastEvent = 0.0

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(statusClicked)
        item.button?.sendAction(on: [.leftMouseDown, .rightMouseDown])

        popup = GlassPanel(model: model, showMenu: { [weak self] in self?.showMenu() })
        popup.level = .popUpMenu
        popup.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        popup.onCancel = { [weak self] in self?.closePopup() }

        // This fires before the value lands, so read it on the next pass.
        updates = model.objectWillChange.receive(on: DispatchQueue.main).sink { [weak self] _ in self?.modelChanged() }
        // A demo starts from whatever its last run left behind.
        lastEvent = model.demo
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
        popup.fit(animated: true)
        desktop?.fit(animated: true)

        let news = (model.snapshot?.events ?? []).filter { $0.at > lastEvent }
        guard let newest = news.map(\.at).max() else { return }
        lastEvent = newest
        if !model.demo { defaults.set(newest, forKey: "lastEvent") }
        waiting += news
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
        let event = waiting.removeFirst()
        let size = NSSize(width: Metrics.width, height: Metrics.bubbleHeight)
        let panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false
        )
        panel.makeClear()
        panel.level = .statusBar
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = glass(
            around: EventBubble(event: event) { [weak self] in
                self?.openPopup(showing: event.provider)
            },
            size: size, radius: Metrics.bubbleRadius
        )
        let top = popup.isVisible ? popup.frame.minY - 8 : anchor.minY - 6
        panel.setFrameTopLeftPoint(NSPoint(x: panelX(under: anchor), y: top))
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
        } else if popup.isVisible, popup.alphaValue == 1 {
            closePopup()
        } else {
            openPopup()
        }
    }

    private var buttonFrame: NSRect? {
        guard let button = item.button, let window = button.window else { return nil }
        return window.convertToScreen(button.convert(button.bounds, to: nil))
    }

    private func panelX(under anchor: NSRect) -> Double {
        let screen = NSScreen.screens.first { $0.frame.intersects(anchor) } ?? NSScreen.main
        let bounds = screen?.visibleFrame ?? anchor
        return max(bounds.minX + 8, min(anchor.minX, bounds.maxX - Metrics.width - 8))
    }

    private func openPopup(showing provider: String? = nil) {
        guard let anchor = buttonFrame else { return }
        closeBubble()
        popup.state.open(provider)
        popup.fit(animated: false)
        popup.setFrameTopLeftPoint(NSPoint(x: panelX(under: anchor), y: anchor.minY - 6))
        popup.alphaValue = 1
        popup.makeKeyAndOrderFront(nil)
        DispatchQueue.main.async { [weak self] in self?.item.button?.highlight(true) }

        guard outsideClicks == nil else { return }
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
        guard popup.isVisible else { return }
        popup.fade(to: 0, duration: 0.12) { [weak self] in
            // Reopened while fading out.
            guard let popup = self?.popup, popup.alphaValue == 0 else { return }
            popup.orderOut(nil)
        }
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

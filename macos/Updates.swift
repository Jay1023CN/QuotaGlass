import AppKit
import CryptoKit

final class Updates {
    static let repository = "Jay1023CN/QuotaGlass"
    #if arch(arm64)
    private static let assetName = "QuotaGlass-macOS-arm64.zip"
    #else
    private static let assetName = "QuotaGlass-macOS-x64.zip"
    #endif
    private let queue = DispatchQueue(label: "com.quotaglass.updates")
    private let defaults = UserDefaults.standard
    private var checking = false
    /// Someone chose the menu item while a look was already under way.
    private var askedMeanwhile = false
    private var expectedMeanwhile: String?
    /// Runs only while a downloaded version waits for its moment.
    private var watch: Timer?
    /// A newer version that is not installed yet, and whether it is downloaded and checked.
    private(set) var waiting: String?
    private var staged: Staged? {
        didSet {
            watch?.invalidate()
            watch = staged == nil ? nil : Timer.scheduledTimer(withTimeInterval: 20, repeats: true) { [weak self] _ in self?.installIfResting() }
            watch?.tolerance = 5
        }
    }
    /// Nothing here opens a window. What is worth knowing goes through the menu bar icon.
    var say: (String) -> Void = { _ in }
    /// Someone has the card open or in hand.
    var isInUse: () -> Bool = { false }
    private var restSince: Date?
    var automaticallyInstalls: Bool {
        get { defaults.object(forKey: "automaticallyInstallsUpdates") as? Bool ?? true }
        set { defaults.set(newValue, forKey: "automaticallyInstallsUpdates") }
    }

    /// On the older version after a rollback, the menu exposes a manual retry.
    var hasRefusedNewerVersion: Bool {
        guard let refused = defaults.string(forKey: "refusedUpdate"),
              let failed = ReleaseVersion(refused),
              let installed = ReleaseVersion(Self.installed) else { return false }
        return failed > installed
    }

    private struct Staged {
        let version: String
        let app: URL
    }

    private struct Problem: LocalizedError {
        let errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }

    func start() {
        // The one that installed this version waits for a sign of life, and puts the old one back if none comes.
        if FileManager.default.fileExists(atPath: Self.previous.path) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [say] in
                FileManager.default.createFile(atPath: Self.alive.path, contents: nil)
                say("已更新到 \(Self.installed)")
            }
        }
        check(asked: false)
        Timer.scheduledTimer(withTimeInterval: 12 * 3600, repeats: true) { [weak self] _ in self?.check(asked: false) }.tolerance = 3 * 3600
    }

    /// `asked` comes from the menu: it answers, and installs right away.
    func check(asked: Bool = true, expectedVersion: String? = nil) {
        if asked, !checking, let staged, staged.version == waiting,
           ReleaseMetadata.matchesExpected(staged.version, expectedVersion) { return swap(staged) }
        if asked, !askedMeanwhile { say("正在检查更新") }
        guard !checking else {
            if asked { askedMeanwhile = true; expectedMeanwhile = expectedVersion }
            return
        }
        askedMeanwhile = false
        expectedMeanwhile = nil
        checking = true
        let automatic = automaticallyInstalls, refused = defaults.string(forKey: "refusedUpdate")
        queue.async {
            var found: ReleaseMetadata?, staged: Staged?, problem: String?
            var listed = false
            do {
                guard let installed = ReleaseVersion(Self.installed) else { throw Problem("当前版本号无法识别，没有更新") }
                let releases = try Self.releases()
                listed = true
                found = ReleaseMetadata.newest(in: releases, after: installed,
                                                 asset: Self.assetName, refused: asked ? nil : refused)
                guard ReleaseMetadata.matchesExpected(found?.version, expectedVersion) else {
                    throw Problem("可用版本已变化，请重新检查更新")
                }
                if let found, asked || automatic {
                    if asked { DispatchQueue.main.async { self.say("正在下载 \(found.version)") } }
                    staged = try Self.download(found)
                }
            } catch { problem = error.localizedDescription }
            DispatchQueue.main.async {
                self.checking = false
                let isNew = self.waiting != found?.version
                // Keep the already verified archive until a new one is actually verified.
                // A known different target cannot trigger an install of the old stage.
                if listed { self.waiting = found?.version }
                if let staged {
                    if let old = self.staged, old.app != staged.app { Self.discard(old) }
                    self.staged = staged
                } else if listed && found == nil {
                    // A successful listing no longer offers that release, even
                    // when an explicit expected version changed or was withdrawn.
                    if let old = self.staged { Self.discard(old) }
                    self.staged = nil
                }
                // Ready, or look again: this look may have skipped a version that only a person may retry.
                if self.askedMeanwhile, !asked {
                    let expected = self.expectedMeanwhile
                    self.askedMeanwhile = false
                    self.expectedMeanwhile = nil
                    if let staged, ReleaseMetadata.matchesExpected(staged.version, expected) { return self.swap(staged) }
                    return self.check(expectedVersion: expected)
                }
                self.askedMeanwhile = false
                self.expectedMeanwhile = nil
                if asked {
                    if let problem { self.say(problem) } else if let staged { self.swap(staged) } else { self.say("已经是最新版 \(Self.installed)") }
                } else if let found, isNew, !automatic { self.say("新版 \(found.version) 可以更新，右键图标") }
            }
        }
    }

    /// Read-only UI inspection; downloading and swapping remain in check(),
    /// and are only started by the separate explicit update action.
    func inspect(completion: @escaping (Result<String?, Error>) -> Void) {
        queue.async {
            let result = Result { () throws -> String? in
                guard let installed = ReleaseVersion(Self.installed) else { throw Problem("当前版本号无法识别") }
                return ReleaseMetadata.newest(in: try Self.releases(), after: installed, asset: Self.assetName)?.version
            }
            DispatchQueue.main.async { completion(result) }
        }
    }

    /// The current installed tag, not the most recent release on another platform.
    /// Treat the remote Markdown as text: no WebView, scripts or loaded images.
    static var bundledNotes: String? {
        guard let url = Bundle.main.url(forResource: "CHANGELOG", withExtension: "md"),
              let markdown = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return ReleaseMetadata.notes(in: markdown, for: installed)
    }

    func notes(completion: @escaping (Result<String, Error>) -> Void) {
        if let body = Self.bundledNotes { return completion(.success(body)) }
        queue.async {
            let result = Result { () throws -> String in
                guard ReleaseVersion(Self.installed) != nil else { throw Problem("当前版本号无法识别") }
                let tag = "v" + Self.installed
                let data = try Self.fetch("https://api.github.com/repos/\(Self.repository)/releases/tags/\(tag)")
                let release = try JSONDecoder().decode(ReleaseMetadata.self, from: data)
                guard let body = release.notes(for: Self.installed)
                else { throw Problem("此版本暂无更新日志，稍后再试") }
                return body
            }
            DispatchQueue.main.async { completion(result) }
        }
    }

    /// Installs a downloaded version once nobody has touched the card for a minute.
    private func installIfResting() {
        guard !checking, let staged, staged.version == waiting, automaticallyInstalls, !isInUse() else { return restSince = nil }
        let since = restSince ?? Date()
        restSince = since
        if Date().timeIntervalSince(since) >= 60 { swap(staged) }
    }

    /// For macos/tests/update.sh: an archive that is already here.
    func install(archive: URL, version: String) {
        do { swap(try Self.unpack(archive, version: version)) } catch { print(error.localizedDescription) }
    }

    /// Leaves the rest to a small script, since the app cannot replace itself while it runs. The old version stays next to
    /// the new one until that has run for a few seconds. If it does not, the old one comes back and remembers why.
    private func swap(_ staged: Staged) {
        let script = """
        pid=$1 app=$2 new=$3 old=$4 alive=$5 version=$6
        while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
        # Do not remove a previous recoverable copy when the current app is missing.
        [ -d "$app" ] || exit 1
        rm -rf "$old" "$alive" || { open "$app"; exit 1; }
        mv "$app" "$old" || { open "$app"; exit 1; }
        mv "$new" "$app" && open "$app" && for _ in $(seq 40); do
          [ -e "$alive" ] && { rm -rf "$old" "$alive"; rmdir "$(dirname "$new")" 2>/dev/null; exit 0; }
          sleep 0.5
        done
        pkill -f "$app/Contents/MacOS/"
        sleep 0.5
        # Quarantine the failed candidate first; never discard the last known good copy.
        if [ -e "$app" ]; then
          mv "$app" "$new.failed" || exit 1
        fi
        if mv "$old" "$app"; then
          defaults write "$7" refusedUpdate "$version"
          rm -rf "$new.failed" "$alive"
          rmdir "$(dirname "$new")" 2>/dev/null
          open "$app"
        else
          # The previous app remains intact for recovery if the destination is unavailable.
          exit 1
        fi
        """
        let helper = Process()
        helper.executableURL = URL(fileURLWithPath: "/bin/sh")
        helper.arguments = [
            "-c", script, "quotaglass-update", String(ProcessInfo.processInfo.processIdentifier), Bundle.main.bundlePath, staged.app.path,
            Self.previous.path, Self.alive.path, staged.version, Bundle.main.bundleIdentifier ?? "com.quotaglass.desktop",
        ]
        helper.standardOutput = FileHandle.nullDevice
        helper.standardError = FileHandle.nullDevice
        do { try helper.run() } catch { return say("更新没有装上，稍后再试") }
        self.staged = nil
        NSApp.terminate(nil)
    }

    static var installed: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }

    private static let folder = URL.applicationSupportDirectory.appendingPathComponent("QuotaGlass/update")
    private static let previous = folder.appendingPathComponent("previous.app")
    private static let alive = folder.appendingPathComponent("alive")

    /// The API answers only 60 times an hour for everyone behind one address, which a shared proxy uses up. The pages have
    /// no such limit, so they say what the newest version is when the API does not.
    private static func releases() throws -> [ReleaseMetadata] {
        if let data = try? fetch("https://api.github.com/repos/\(repository)/releases?per_page=12"),
           let releases = try? JSONDecoder().decode([ReleaseMetadata].self, from: data) { return releases }
        let pages = "https://github.com/\(repository)/releases"
        let address = String(decoding: try fetch("\(pages)/latest", reading: "%{url_effective}"), as: UTF8.self)
        guard let tag = address.components(separatedBy: "/tag/").last, tag != address,
              tag.hasPrefix("v"), ReleaseVersion(String(tag.dropFirst())) != nil
        else { throw Problem("没有查到新版本，稍后再试") }
        func release(_ candidate: String) throws -> ReleaseMetadata? {
            let page = String(decoding: try fetch("\(pages)/expanded_assets/\(candidate)"), as: UTF8.self)
            switch ReleasePages.digest(page, repository: repository, tag: candidate, asset: assetName) {
            case .missing: return nil
            case .invalid: throw Problem("安装包没有有效校验信息，稍后再试")
            case .found(let digest):
                return ReleaseMetadata(tag_name: candidate, assets: [ReleaseMetadata.Asset(name: assetName, digest: digest)], draft: false, prerelease: false, body: nil)
            }
        }
        if let newest = try release(tag) { return [newest] }
        // The newest public release may be Windows-only. Search the recent public
        // release index rather than misreporting that no Mac version is available.
        let index = String(decoding: try fetch(pages), as: UTF8.self)
        for candidate in ReleasePages.tags(index, repository: repository) where candidate != tag {
            if let matching = try release(candidate) { return [matching] }
        }
        throw Problem("没有查到新版本，稍后再试")
    }

    /// `reading` asks for something about the answer, such as where it came from, in place of its text.
    private static func fetch(_ url: String, to file: URL? = nil, reading: String? = nil) throws -> Data {
        var arguments = ["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", file == nil ? "15" : "120"]
        if let file { arguments += ["--output", file.path] }
        if let reading { arguments += ["--output", "/dev/null", "--write-out", reading] }
        do { return try run("/usr/bin/curl", arguments + [url]) }
        catch { throw Problem("连不上 GitHub，稍后再试") }
    }

    private static func run(_ executable: String, _ arguments: [String]) throws -> Data {
        let task = Process()
        let output = Pipe()
        task.executableURL = URL(fileURLWithPath: executable)
        task.arguments = arguments
        task.standardInput = FileHandle.nullDevice
        task.standardOutput = output
        task.standardError = FileHandle.nullDevice
        try task.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        guard task.terminationStatus == 0 else { throw Problem("安装包打不开，没有更新") }
        return data
    }

    private static func download(_ release: ReleaseMetadata) throws -> Staged {
        guard let digest = release.verifiedAsset(named: assetName)?.digest else { throw Problem("这个版本没有适用的安装包") }
        guard FileManager.default.isWritableFile(atPath: Bundle.main.bundleURL.deletingLastPathComponent().path) else {
            throw Problem("把 QuotaGlass 放进“应用程序”后才能更新")
        }
        let archive = FileManager.default.temporaryDirectory.appendingPathComponent("QuotaGlass-\(UUID().uuidString).zip")
        defer { try? FileManager.default.removeItem(at: archive) }
        _ = try fetch("https://github.com/\(repository)/releases/download/\(release.tag_name)/\(assetName)", to: archive)
        let actual = SHA256.hash(data: try Data(contentsOf: archive)).map { String(format: "%02x", $0) }.joined()
        guard digest.lowercased() == "sha256:" + actual else { throw Problem("安装包校验不一致，没有更新") }
        return try unpack(archive, version: release.version)
    }

    private static func discard(_ staged: Staged) {
        let directory = staged.app.deletingLastPathComponent()
        // Only delete the exact private directory made by unpack, not an application path.
        guard directory.deletingLastPathComponent().standardizedFileURL.path == folder.standardizedFileURL.path,
              directory.lastPathComponent.hasPrefix("new-") else { return }
        try? FileManager.default.removeItem(at: directory)
    }

    private static func unpack(_ archive: URL, version: String) throws -> Staged {
        let files = FileManager.default, place = folder.appendingPathComponent("new-" + UUID().uuidString)
        let app = place.appendingPathComponent("QuotaGlass.app")
        try files.createDirectory(at: place, withIntermediateDirectories: true)
        do {
            _ = try run("/usr/bin/ditto", ["-x", "-k", archive.path, place.path])
            guard let bundle = Bundle(url: app), bundle.bundleIdentifier == Bundle.main.bundleIdentifier,
                  bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == version
            else { throw Problem("安装包不对，没有更新") }
            _ = try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", app.path])
            return Staged(version: version, app: app)
        } catch {
            try? files.removeItem(at: place)
            throw error
        }
    }
}


/// The same blue glass letter layout as Windows: 480 points wide,
/// comfortable inset, native readable text and a blue primary action.
/// The outer window exists only for the explicitly requested letter.
private final class UpdateLetterPanel: NSPanel {
    var dismiss: (() -> Void)?
    var keyboardNavigation: (() -> Void)?
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown,
           event.keyCode == 53 || event.keyCode == 13 && event.modifierFlags.contains(.command) {
            dismiss?()
            return
        }
        super.sendEvent(event)
        if event.type == .keyDown, event.keyCode == 48 { keyboardNavigation?() }
    }
    override func cancelOperation(_ sender: Any?) { dismiss?() }
}

/// Native NSButton keeps keyboard/VoiceOver semantics; the fill is the same
/// restrained blue and paper used by the existing Windows glass Letter.
private final class UpdateLetterButton: NSButton {
    private var main: Bool
    private var over = false, down = false, keyboardFocused = false
    private var area: NSTrackingArea?

    init(_ label: String, main: Bool, frame: NSRect) {
        self.main = main
        super.init(frame: frame)
        isBordered = false
        focusRingType = .none
        setButtonType(.momentaryPushIn)
        wantsLayer = true
        layer?.cornerRadius = frame.height / 2
        layer?.cornerCurve = .continuous
        setLabel(label)
        refresh(animated: false)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    func setLabel(_ label: String) {
        title = label
        attributedTitle = NSAttributedString(string: label, attributes: [
            .font: LetterType.font(13, weight: .medium),
            .foregroundColor: NSColor.paper.withAlphaComponent(isEnabled ? 1 : 0.54)
        ])
        setAccessibilityLabel(label)
    }

    func setPrimary(_ primary: Bool) {
        main = primary
        refresh(animated: false)
    }

    override var isEnabled: Bool {
        didSet { setLabel(title); refresh(animated: false) }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let tracking = NSTrackingArea(rect: .zero, options: [.inVisibleRect, .activeInKeyWindow, .mouseEnteredAndExited], owner: self)
        addTrackingArea(tracking)
        area = tracking
    }

    override func mouseEntered(with event: NSEvent) { over = true; refresh() }
    override func mouseExited(with event: NSEvent) { over = false; refresh() }
    override func mouseDown(with event: NSEvent) {
        guard isEnabled else { return }
        keyboardFocused = false
        down = true
        refresh()
        super.mouseDown(with: event)
        down = false
        refresh()
    }

    func setKeyboardFocus(_ value: Bool) {
        keyboardFocused = value && isEnabled
        refresh(animated: false)
    }

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        setKeyboardFocus(accepted && NSApp.currentEvent?.type == .keyDown)
        return accepted
    }

    override func resignFirstResponder() -> Bool {
        setKeyboardFocus(false)
        return super.resignFirstResponder()
    }

    private func refresh(animated: Bool = true) {
        guard let layer else { return }
        // The letter uses a deeper primary blue so its small white label
        // remains legible even on hover. This does not change the card palette.
        let original = main ? NSColor(srgbRed: 0.12, green: 0.36, blue: 0.82, alpha: 1) : .paper
        let color = isEnabled && over ? original.paler(0.16) : original
        let alpha: Double = !isEnabled ? 0.08 : main ? (down ? 0.78 : 0.92) : down ? 0.25 : over ? 0.22 : 0.13
        let previous = layer.presentation()?.backgroundColor ?? layer.backgroundColor
        layer.removeAnimation(forKey: "letter.button")
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.backgroundColor = color.withAlphaComponent(alpha).cgColor
        layer.borderWidth = keyboardFocused ? 1.6 : 0
        layer.borderColor = NSColor.paper.withAlphaComponent(0.9).cgColor
        CATransaction.commit()
        guard animated, window != nil, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let previous else { return }
        let move = CABasicAnimation(keyPath: "backgroundColor")
        move.fromValue = previous
        move.toValue = layer.backgroundColor
        move.duration = down ? 0.10 : 0.16
        move.timingFunction = CAMediaTimingFunction(name: .easeOut)
        layer.add(move, forKey: "letter.button")
    }
}

/// Chinese font faces are explicit, so the fallback of a bold header cannot
/// accidentally make a whole Chinese release body bold.
private enum LetterType {
    static func font(_ size: Double, weight: NSFont.Weight = .regular) -> NSFont {
        let face = weight == .regular ? "PingFangSC-Regular" : "PingFangSC-Medium"
        return NSFont(name: face, size: size) ?? .systemFont(ofSize: size, weight: weight)
    }
}

/// A compact letter, not a settings window. It uses the actual card's
/// deep-blue light, clear glass and continuous corners. The content determines
/// its height; only the body can scroll when the display is short.
final class UpdateDialog: NSObject, NSWindowDelegate {
    private static let letterWidth = 456.0
    private static let margin = 32.0
    private static let inset = 26.0
    private let panel: UpdateLetterPanel
    private let title = NSTextField(labelWithString: ""), version = NSTextField(labelWithString: "")
    private let versionWell = NSView(), date = NSTextField(labelWithString: "")
    private let status = NSTextField(wrappingLabelWithString: ""), scrollHint = NSTextField(labelWithString: ""), text = NSTextView()
    private let scroll = NSScrollView()
    private let alternate = UpdateLetterButton("重试", main: true, frame: NSRect(x: 0, y: 0, width: 104, height: 32))
    private let close = UpdateLetterButton("关闭", main: false, frame: NSRect(x: 0, y: 0, width: 78, height: 32))
    private let updates: Updates, preview: Bool
    private var isNotes = false, closing = false
    private var generation = 0
    private var offeredVersion: String?
    private var letter: NSView?
    private var glassView: NSView?
    private let shade = CAGradientLayer()
    private var scrollObservation: NSObjectProtocol?
    private var room: NSRect?
    private var contents = NSAttributedString(string: "")
    private var bodyHeight = 0.0, bodyViewport = 0.0
    private var installedVersion = Updates.installed
    var onClose: (() -> Void)?

    init(updates: Updates, preview: Bool = false) {
        self.updates = updates
        self.preview = preview
        panel = UpdateLetterPanel(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
        super.init()
        panel.makeClear()
        panel.title = "QuotaGlass"
        panel.colorSpace = .sRGB
        panel.level = .floating
        panel.delegate = self
        panel.dismiss = { [weak self] in self?.dismiss() }
        panel.keyboardNavigation = { [weak self] in
            guard let self else { return }
            close.setKeyboardFocus(panel.firstResponder === close)
            alternate.setKeyboardFocus(panel.firstResponder === alternate)
        }
        panel.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        let root = PaneView(frame: .zero)
        panel.contentView = root
        let content = PaneView(frame: NSRect(x: 0, y: 0, width: Self.letterWidth, height: 260))
        content.wantsLayer = true
        content.layer?.cornerRadius = Metrics.radius
        content.layer?.cornerCurve = .continuous
        content.layer?.masksToBounds = true

        // A letter is a reading surface, not a glowing quota dial. Derive
        // its quieter navy from the existing deep-blue menu palette, leaving
        // the actual card and all user-selected themes untouched.
        let deep = Backdrop.deep.sheet.map { NSColor(hex: $0) }
        let top = deep[0].blended(withFraction: 0.23, of: .ink) ?? deep[0]
        let bottom = deep[1].blended(withFraction: 0.42, of: .ink) ?? deep[1]
        shade.colors = [top.withAlphaComponent(0.88).cgColor, bottom.withAlphaComponent(0.90).cgColor]
        shade.startPoint = CGPoint(x: 0.28, y: 0)
        shade.endPoint = CGPoint(x: 0.72, y: 1)
        shade.frame = content.bounds
        content.layer?.insertSublayer(shade, at: 0)
        content.layer?.borderWidth = 0.75
        content.layer?.borderColor = NSColor.paper.withAlphaComponent(0.17).cgColor

        title.font = LetterType.font(18, weight: .medium)
        title.textColor = .paper
        date.font = LetterType.font(11.5)
        date.textColor = .paper.withAlphaComponent(0.76)
        versionWell.wantsLayer = true
        versionWell.layer?.cornerRadius = 11
        versionWell.layer?.cornerCurve = .continuous
        versionWell.layer?.backgroundColor = NSColor.paper.withAlphaComponent(0.12).cgColor
        version.font = .monospacedDigitSystemFont(ofSize: 11.5, weight: .medium)
        version.textColor = .paper.withAlphaComponent(0.95)
        version.alignment = .center
        versionWell.addSubview(version)
        status.font = LetterType.font(14, weight: .medium)
        status.textColor = .paper
        scrollHint.font = LetterType.font(11.5)
        scrollHint.textColor = .paper.withAlphaComponent(0.80)
        scrollHint.isHidden = true
        [title, date, versionWell, status, scrollHint].forEach { content.addSubview($0) }

        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.scrollerStyle = .overlay
        scroll.verticalScroller?.knobStyle = .light
        text.isEditable = false
        text.isSelectable = true
        text.isRichText = true
        text.importsGraphics = false
        text.isAutomaticLinkDetectionEnabled = false
        text.drawsBackground = false
        text.focusRingType = .none
        text.isHorizontallyResizable = false
        // The document frame is ours to size. NSTextView's automatic resize
        // otherwise fights the explicit scrolling viewport and can shrink a long
        // document to an earlier layout pass.
        text.isVerticallyResizable = false
        text.minSize = .zero
        text.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        text.autoresizingMask = []
        text.textContainer?.widthTracksTextView = false
        text.textContainer?.heightTracksTextView = false
        text.textContainerInset = .zero
        text.textContainer?.lineFragmentPadding = 0
        text.font = LetterType.font(13)
        text.textColor = .paper.withAlphaComponent(0.9)
        scroll.documentView = text
        content.addSubview(scroll)
        scroll.contentView.postsBoundsChangedNotifications = true
        scrollObservation = NotificationCenter.default.addObserver(
            forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main
        ) { [weak self] _ in self?.updateScrollHint() }
        alternate.target = self
        alternate.action = #selector(retryOrInstall)
        close.target = self
        close.action = #selector(dismiss)
        close.keyEquivalent = "\r"
        content.addSubview(close)
        content.addSubview(alternate)
        let glassView = glass(around: content, radius: Metrics.radius)
        if #available(macOS 26.0, *), let native = glassView as? NSGlassEffectView {
            native.style = .clear
        } else if let blur = glassView.subviews.first as? NSVisualEffectView {
            blur.alphaValue = 0.7
        }
        root.addSubview(glassView)
        self.letter = content
        self.glassView = glassView
    }

    deinit {
        if let scrollObservation { NotificationCenter.default.removeObserver(scrollObservation) }
    }

    private func updateScrollHint() {
        guard scroll.hasVerticalScroller else { return }
        let visible = scroll.documentVisibleRect
        let range = max(1, scroll.contentView.documentRect.height - visible.height)
        let lastVisible = lastGlyphRect().map { visible.maxY + 1 >= $0.maxY } ?? false
        let maxPercent = lastVisible ? 100 : 99
        let position = min(maxPercent, max(0, Int((100 * visible.minY / range).rounded())))
        scrollHint.stringValue = "滚动查看完整日志  ·  \(position)%"
    }

    private func configureHeader(notes: Bool) {
        isNotes = notes
        panel.title = notes ? "QuotaGlass · 更新日志" : "QuotaGlass · 检查更新"
        title.stringValue = notes ? "更新日志" : "检查更新"
        version.stringValue = installedVersion
        date.stringValue = notes
            ? ReleaseLetterItem.dateLabel(installedVersion).map { "版本日期  " + $0 } ?? "当前版本"
            : "当前安装版本"
    }

    /// Measure the actual NSTextView's own TextKit container, not a separate
    /// approximate layout. Both visible size and document height must come from
    /// the same glyph positions that AppKit will draw.
    private func measureDocument(width: Double) -> Double {
        guard let manager = text.layoutManager, let container = text.textContainer else { return 0 }
        container.containerSize = NSSize(width: width, height: CGFloat.greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        let used = manager.usedRect(for: container)
        let glyphs = manager.glyphRange(for: container)
        let drawn = glyphs.length > 0 ? manager.boundingRect(forGlyphRange: glyphs, in: container) : .zero
        return ceil(max(used.maxY, drawn.maxY) + text.textContainerOrigin.y)
    }

    private func lastGlyphRect() -> NSRect? {
        guard contents.length > 0, let manager = text.layoutManager, let container = text.textContainer else { return nil }
        manager.ensureLayout(for: container)
        let chars = (contents.string as NSString).rangeOfComposedCharacterSequence(at: contents.length - 1)
        let glyphs = manager.glyphRange(forCharacterRange: chars, actualCharacterRange: nil)
        guard glyphs.length > 0 else { return nil }
        let rect = manager.boundingRect(forGlyphRange: glyphs, in: container)
        return rect.offsetBy(dx: text.textContainerOrigin.x, dy: text.textContainerOrigin.y)
    }

    private func layout(in room: NSRect) {
        self.room = room
        let width = min(Self.letterWidth, max(236, room.width - 32))
        let inset = Self.inset, across = width - inset * 2
        let statusVisible = !status.stringValue.isEmpty
        status.isHidden = !statusVisible
        let bodyY = statusVisible ? 99.0 : 75.0
        bodyHeight = measureDocument(width: across)
        let footer = 18.0 + close.frame.height + 23
        let limit = min(480, max(150, room.height - 24))
        let height = min(limit, bodyY + max(24, bodyHeight + 2) + footer)
        bodyViewport = max(24, height - bodyY - footer)
        let scrollable = bodyHeight > bodyViewport
        let textWidth = across - (scrollable ? 10 : 0)
        if scrollable { bodyHeight = measureDocument(width: textWidth) }
        let margin = Self.margin
        let windowSize = NSSize(width: width + margin * 2, height: height + margin * 2)
        panel.setFrame(NSRect(x: room.midX - windowSize.width / 2, y: room.midY - windowSize.height / 2,
                              width: windowSize.width, height: windowSize.height), display: false)
        glassView?.frame = NSRect(x: margin, y: margin, width: width, height: height)
        letter?.frame = NSRect(x: 0, y: 0, width: width, height: height)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        shade.frame = NSRect(x: 0, y: 0, width: width, height: height)
        CATransaction.commit()
        let badgeWidth = min(across * 0.5, max(100, version.intrinsicContentSize.width + 18))
        versionWell.frame = NSRect(x: width - inset - badgeWidth, y: 22, width: badgeWidth, height: 23)
        version.frame = NSRect(x: 3, y: 3, width: badgeWidth - 6, height: 17)
        title.frame = NSRect(x: inset, y: 20, width: across - badgeWidth - 8, height: 27)
        date.frame = NSRect(x: inset, y: 50, width: across, height: 18)
        status.frame = NSRect(x: inset, y: 73, width: across, height: 22)
        scroll.frame = NSRect(x: inset, y: bodyY, width: across, height: bodyViewport)
        scroll.hasVerticalScroller = scrollable
        let documentWidth = min(textWidth, scroll.contentSize.width)
        bodyHeight = measureDocument(width: documentWidth)
        text.frame = NSRect(x: 0, y: 0, width: documentWidth, height: max(bodyHeight + 2, bodyViewport))
        scroll.reflectScrolledClipView(scroll.contentView)
        scrollHint.isHidden = !scrollable
        let hintWidth = max(0, across - close.frame.width - (alternate.isHidden ? 0 : alternate.frame.width + 10) - 8)
        scrollHint.frame = NSRect(x: inset, y: height - 23 - close.frame.height + 6, width: hintWidth, height: 20)
        updateScrollHint()
        alternate.frame.origin = NSPoint(x: width - inset - alternate.frame.width, y: height - 23 - alternate.frame.height)
        close.frame.origin = NSPoint(x: width - inset - close.frame.width - (alternate.isHidden ? 0 : alternate.frame.width + 10),
                                    y: height - 23 - close.frame.height)
    }

    private func relayout() {
        if let room { layout(in: room) }
    }

    func show(notes: Bool) {
        closing = false
        panel.ignoresMouseEvents = false
        configureHeader(notes: notes)
        room = (NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main)?.visibleFrame
        load()
        relayout()
        let wasVisible = panel.isVisible
        if !wasVisible { panel.alphaValue = 0 }
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(close)
        close.setKeyboardFocus(false)
        panel.fade(to: 1, duration: 0.20)
    }

    private static func attributedBody(_ source: String) -> NSAttributedString {
        let out = NSMutableAttributedString(string: "")
        let items = ReleaseLetterItem.parse(source)
        for (index, item) in items.enumerated() {
            if let title = item.title, !title.isEmpty {
                let style = NSMutableParagraphStyle()
                style.lineSpacing = 2
                style.paragraphSpacing = item.body.isEmpty ? 10 : 3
                out.append(NSAttributedString(string: title + (item.body.isEmpty && index == items.count - 1 ? "" : "\n"), attributes: [
                    .font: LetterType.font(14.5, weight: .medium), .foregroundColor: NSColor.paper, .paragraphStyle: style,
                ]))
            }
            if !item.body.isEmpty {
                let style = NSMutableParagraphStyle()
                style.lineSpacing = 4
                style.paragraphSpacing = index == items.count - 1 ? 0 : 11
                out.append(NSAttributedString(string: item.body + (index == items.count - 1 ? "" : "\n"), attributes: [
                    .font: LetterType.font(13, weight: .regular),
                    .foregroundColor: NSColor.paper.withAlphaComponent(0.88), .paragraphStyle: style,
                ]))
            }
        }
        return out
    }

    private func setText(_ source: String) {
        contents = Self.attributedBody(source)
        text.textStorage?.setAttributedString(contents)
        relayout()
        text.scrollRangeToVisible(NSRange(location: 0, length: 0))
    }

    private func primary(_ title: String, enabled: Bool) {
        alternate.setLabel(title)
        alternate.isEnabled = enabled
        alternate.isHidden = !enabled
        close.setPrimary(!enabled)
        close.nextKeyView = enabled ? alternate : text
        alternate.nextKeyView = text
        text.nextKeyView = close
        relayout()
    }

    private func load() {
        generation += 1
        let request = generation
        offeredVersion = nil
        primary("重试", enabled: false)
        status.stringValue = isNotes ? "正在读取此版本的日志…" : "正在检查更新…"
        setText("")
        if preview {
            if isNotes, let notes = Updates.bundledNotes {
                status.stringValue = ""
                setText(notes)
            } else {
                status.stringValue = "测试状态"
                setText("当前测试不会连接 GitHub、下载或安装更新。")
            }
            return
        }
        if isNotes {
            updates.notes { [weak self] result in
                guard let self, request == generation else { return }
                switch result {
                case .success(let body):
                    status.stringValue = ""
                    setText(body)
                case .failure(let error): failure(error)
                }
            }
        } else {
            updates.inspect { [weak self] result in
                guard let self, request == generation else { return }
                switch result {
                case .success(let version):
                    if let version {
                        status.stringValue = "可更新到 " + version
                        setText("已找到适用于此 Mac 的新版本。点击更新后验证并安装；如新版启动失败，将恢复旧版本。")
                        primary("立即更新", enabled: true)
                        offeredVersion = version
                    } else {
                        status.stringValue = "已经是最新版"
                        setText("此 Mac 的 QuotaGlass 已是最新版本。")
                    }
                case .failure(let error): failure(error)
                }
            }
        }
    }

    private func failure(_ error: Error) {
        status.stringValue = "暂时无法获取信息"
        setText(error.localizedDescription)
        primary("重试", enabled: true)
    }

    @objc private func retryOrInstall() {
        if let offeredVersion {
            primary("立即更新", enabled: false)
            status.stringValue = "正在准备更新…"
            setText("正在验证安装包，完成后会重新启动 QuotaGlass。")
            updates.check(expectedVersion: offeredVersion)
        } else { load() }
    }

    func report(_ message: String) {
        guard !isNotes, offeredVersion != nil, panel.isVisible else { return }
        status.stringValue = message
        relayout()
        if !message.hasPrefix("正在") {
            offeredVersion = nil
            primary("重试", enabled: true)
        }
    }

    @objc private func dismiss() {
        guard !closing else { return }
        closing = true
        generation += 1
        panel.ignoresMouseEvents = true
        panel.fade(to: 0, duration: 0.14) { [weak self] in
            if self?.closing == true { self?.panel.close() }
        }
    }

    func windowWillClose(_ notification: Notification) {
        generation += 1
        onClose?()
    }

    /// Offscreen test entry point only: renders the actual production views and
    /// layout; no orderFront, makeKey, NSApp.run, network or preference writes.
    static func renderFixtures(to directory: URL, notes: String, version: String, offered: String) throws {
        let long = Array(repeating: notes, count: 5).joined(separator: "\n\n") + "\n- **最后一条验收标识**：这是离屏长日志末尾，应能完整滚动到此。"
        let fixtures: [(String, Bool, String, String, Bool, NSRect)] = [
            ("short", true, "", notes, false, NSRect(x: 0, y: 0, width: 1440, height: 900)),
            ("long", true, "", long, false, NSRect(x: 0, y: 0, width: 1440, height: 900)),
            ("long-narrow", true, "", long, false, NSRect(x: 0, y: 0, width: 380, height: 420)),
            ("current", false, "已经是最新版", "此 Mac 的 QuotaGlass 已是最新版本。", false, NSRect(x: 0, y: 0, width: 1440, height: 900)),
            ("available", false, "可更新到 " + offered, "已找到适用于此 Mac 的新版本。点击更新后验证并安装；如新版启动失败，将恢复旧版本。", true, NSRect(x: 0, y: 0, width: 1440, height: 900)),
            ("failure", false, "暂时无法获取信息", "连不上 GitHub，稍后再试。", true, NSRect(x: 0, y: 0, width: 1440, height: 900)),
        ]
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        for (name, isNotes, status, body, action, room) in fixtures {
            let dialog = UpdateDialog(updates: Updates(), preview: true)
            dialog.installedVersion = version
            dialog.configureHeader(notes: isNotes)
            dialog.room = room
            dialog.status.stringValue = status
            dialog.primary(name == "available" ? "立即更新" : "重试", enabled: action)
            dialog.setText(body)
            guard let view = dialog.letter else { throw CocoaError(.fileWriteUnknown) }
            view.layoutSubtreeIfNeeded()
            view.displayIfNeeded()
            // Each image starts from a fresh, explicitly cleared buffer. The
            // first render and the scrolled render must never be composited
            // into the same transparent destination (which leaves ghost text).
            func capture(_ suffix: String) throws {
                view.layoutSubtreeIfNeeded()
                view.displayIfNeeded()
                guard let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
                    throw CocoaError(.fileWriteUnknown)
                }
                if let bytes = bitmap.bitmapData { memset(bytes, 0, bitmap.bytesPerRow * bitmap.pixelsHigh) }
                view.cacheDisplay(in: view.bounds, to: bitmap)
                guard let png = bitmap.representation(using: .png, properties: [:]) else {
                    throw CocoaError(.fileWriteUnknown)
                }
                try png.write(to: directory.appendingPathComponent(name + suffix + ".png"))
            }
            try capture("")
            // The actual keyboard-focus treatment remains capsule-shaped.
            if name == "short" {
                dialog.close.setKeyboardFocus(true)
                try capture("-keyboard")
                dialog.close.setKeyboardFocus(false)
            }
            print("\(name): \(Int(view.bounds.width))×\(Int(view.bounds.height))pt body=\(Int(dialog.bodyHeight)) viewport=\(Int(dialog.bodyViewport)) scroll=\(dialog.scroll.hasVerticalScroller)")
            precondition(dialog.bodyHeight <= dialog.bodyViewport || dialog.scroll.hasVerticalScroller)
            if dialog.scroll.hasVerticalScroller {
                let clip = dialog.scroll.contentView
                guard let last = dialog.lastGlyphRect(), let manager = dialog.text.layoutManager,
                      let container = dialog.text.textContainer else { throw CocoaError(.fileReadCorruptFile) }
                manager.ensureLayout(for: container)
                let document = clip.documentRect
                let used = manager.usedRect(for: container)
                // Fail if the document itself was truncated; a 100% scrollbar
                // alone cannot prove that the last real glyph is reachable.
                precondition(document.height + 1 >= dialog.bodyHeight && document.maxY + 1 >= last.maxY)
                let bottom = max(0, document.maxY - clip.bounds.height)
                clip.scroll(to: NSPoint(x: 0, y: bottom))
                dialog.scroll.reflectScrolledClipView(clip)
                dialog.text.needsDisplay = true
                clip.needsDisplay = true
                view.needsDisplay = true
                view.layoutSubtreeIfNeeded()
                let visible = dialog.scroll.documentVisibleRect
                precondition(visible.minY - 1 <= last.minY && visible.maxY + 1 >= last.maxY)
                dialog.updateScrollHint()
                print("\(name)-end: used=\(Int(used.height)) doc=\(Int(document.height)) visible=\(Int(visible.minY))…\(Int(visible.maxY)) lastGlyph=\(Int(last.minY))…\(Int(last.maxY))")
                try capture("-end")
            }
        }
    }
}

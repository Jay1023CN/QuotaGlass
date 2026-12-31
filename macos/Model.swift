import AppKit

final class Model {
    var onChange: (() -> Void)?

    private(set) var snapshot: Snapshot?
    private(set) var refreshing = false
    private(set) var failure: String?
    /// A refresh someone asked for, as opposed to the one every five minutes.
    private(set) var asked = false
    /// What each ring showed last, so the next opening starts from there.
    var seen: [String: Double] = [:]
    /// The layout and order someone chose. Every panel follows it.
    var look = Look() {
        didSet {
            guard look != oldValue else { return }
            onLook?()
        }
    }
    var onLook: (() -> Void)?
    /// Also shows providers that were never read.
    var geminiEnabled = UserDefaults.standard.bool(forKey: "geminiEnabled")
    private var refreshAfterGeminiChange = false
    var hiddenProvider = UserDefaults.standard.string(forKey: "hiddenProvider") ?? "claude" {
        didSet { if !demo { UserDefaults.standard.set(hiddenProvider, forKey: "hiddenProvider") } }
    }
    func toggleGemini() {
        guard !demo else { return }
        geminiEnabled.toggle()
        UserDefaults.standard.set(geminiEnabled, forKey: "geminiEnabled")
        onChange?()
        if refreshing { refreshAfterGeminiChange = true }
        else { refresh(asked: true) }
    }
    var showsAll = UserDefaults.standard.bool(forKey: "showsAll") {
        didSet { UserDefaults.standard.set(showsAll, forKey: "showsAll") }
    }
    /// How much larger than a system widget the card is.
    var zoom = 1.0 {
        didSet { if zoom != oldValue { onZoom?() } }
    }
    var onZoom: (() -> Void)?
    static let zooms = 0.75...1.8
    private var cheered: [String: Double] = [:]
    /// On unless someone turned it off: the card on the desktop is what the app is for.
    var onDesktop = UserDefaults.standard.object(forKey: "onDesktop") as? Bool ?? true {
        didSet { UserDefaults.standard.set(onDesktop, forKey: "onDesktop") }
    }

    let demo: Bool
    /// A fixed state file to look at, never refreshed.
    let still: Bool
    /// Stands in for today when looking at festivals.
    let pretendDate: Date?
    private let source: URL
    private var task: Process?
    private var timer: Timer?
    /// Reasons why nobody can see the card: the display sleeps, the screen is locked, or someone else is logged in.
    private var hidden: Set<String> = []
    private var refreshed = Date.distantPast
    private var second: Timer?
    private var isSecond = false

    /// Options for looking at the app: --demo, --state <json>, --date <yyyy-mm-dd>, --arrange <rings|gauges|spotlight>,
    /// --zoom <0.75...1.8>.
    init(arguments: [String]) {
        func value(_ name: String) -> String? {
            arguments.firstIndex(of: name).flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
        }
        let file = value("--state")
        still = file != nil
        demo = still || arguments.contains("--demo")
        pretendDate = value("--date").flatMap {
            let format = DateFormatter()
            format.locale = Locale(identifier: "en_US_POSIX")
            format.dateFormat = "yyyy-MM-dd"
            return format.date(from: $0)?.addingTimeInterval(12 * 3600)
        }
        source = file.map { URL(fileURLWithPath: $0) } ?? FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/QuotaGlass")
            .appendingPathComponent(demo ? "demo.json" : "state.json")
        if !demo {
            cheered = UserDefaults.standard.dictionary(forKey: "cheered") as? [String: Double] ?? [:]
            if let data = UserDefaults.standard.data(forKey: "look"), let saved = try? JSONDecoder().decode(Look.self, from: data) {
                look = saved
            }
            let saved = UserDefaults.standard.double(forKey: "zoom")
            if Self.zooms.contains(saved) { zoom = saved }
        }
        if let name = value("--arrange"), let arrangement = Arrangement(rawValue: name) { look.choose(arrangement) }
        if let size = value("--zoom").flatMap(Double.init), Self.zooms.contains(size) { zoom = size }
        load()
    }

    func readings(now: Double) -> [Reading] {
        var providers = snapshot?.providers ?? placeholderProviders
        if !demo {
            if !geminiEnabled { providers.removeAll { $0.id == "gemini" } }
            else if !GeminiUsage.trusted {
                providers.removeAll { $0.id == "gemini" }
                providers.append(geminiPlaceholder)
            } else if !providers.contains(where: { $0.id == "gemini" }) { providers.append(geminiPlaceholder) }
        }
        return providers.map { provider in
            var safe = provider
            if !demo, (!geminiEnabled || !GeminiUsage.trusted), safe.suggestion?.provider == "gemini" { safe.suggestion = nil }
            return Reading(
                safe,
                event: snapshot?.events?.last { $0.provider == provider.id },
                now: now
            )
        }
    }

    /// The readings a panel has dials for, in their order. With nothing connected yet it shows them all.
    func visible(_ readings: [Reading], including provider: String? = nil) -> [Reading] {
        let ids = visibleProviderIDs(readings, showsAll: showsAll, hidden: hiddenProvider, including: provider)
        let shown = readings.filter { ids.contains($0.id) }
        let order = look.sorted(shown.map(\.id)) { id in
            shown.first { $0.id == id }?.dial.tightest.remaining ?? 101
        }
        return order.compactMap { id in shown.first { $0.id == id } }
    }

    /// A reset that has not had its cheer yet. It waits until a panel is there to show it.
    func uncheered(_ provider: String) -> QuotaEvent? {
        if provider == "gemini", !demo, !geminiEnabled || !GeminiUsage.trusted { return nil }
        return snapshot?.events?.last { $0.provider == provider && $0.isReset && $0.at > cheered[provider] ?? 0 }
    }

    func didCheer(_ event: QuotaEvent) {
        cheered[event.provider] = event.at
        if !demo { UserDefaults.standard.set(cheered, forKey: "cheered") }
    }

    func keepLook() {
        if !demo { UserDefaults.standard.set(try? JSONEncoder().encode(look), forKey: "look") }
    }

    func keepZoom() {
        if !demo { UserDefaults.standard.set(zoom, forKey: "zoom") }
    }

    func start() {
        if still { return }
        refresh()
        timer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { [weak self] _ in
            if let self, hidden.isEmpty { refresh() }
        }
        timer?.tolerance = 30
        let workspace = NSWorkspace.shared.notificationCenter, system = DistributedNotificationCenter.default()
        watch(workspace, "display", from: NSWorkspace.screensDidSleepNotification, to: NSWorkspace.screensDidWakeNotification)
        watch(workspace, "user", from: NSWorkspace.sessionDidResignActiveNotification, to: NSWorkspace.sessionDidBecomeActiveNotification)
        watch(system, "lock", from: .init("com.apple.screenIsLocked"), to: .init("com.apple.screenIsUnlocked"))
    }

    private func watch(_ center: NotificationCenter, _ reason: String, from start: Notification.Name, to end: Notification.Name) {
        center.addObserver(forName: start, object: nil, queue: .main) { [weak self] _ in self?.hidden.insert(reason) }
        center.addObserver(forName: end, object: nil, queue: .main) { [weak self] _ in
            guard let self, hidden.remove(reason) != nil, hidden.isEmpty, Date().timeIntervalSince(refreshed) > 240 else { return }
            refresh()
        }
    }

    func stop() {
        timer?.invalidate()
        second?.invalidate()
        task?.terminate()
    }

    /// Someone looks closer: what they see should be about now.
    func freshen() {
        if Date().timeIntervalSince(refreshed) > 30 { refresh() }
    }

    func refresh(asked: Bool = false) {
        guard !still else { return }
        // One that runs already answers this one too.
        if refreshing {
            if asked, !self.asked { self.asked = true; onChange?() }
            return
        }
        self.asked = asked
        guard let node = nodePath() else {
            failure = "没有找到 Node.js，请安装 20 以上版本"
            self.asked = false
            onChange?()
            return
        }
        refreshing = true
        refreshed = Date()
        failure = nil
        onChange?()
        // AX calls may be slow while Gemini is busy. Do not block AppKit.
        if geminiEnabled && !demo {
            DispatchQueue.global(qos: .utility).async { [weak self] in
                let sample = GeminiUsage.read()
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.launchRefresh(node, gemini: self.geminiEnabled ? sample : ("off", nil))
                }
            }
        } else { launchRefresh(node, gemini: ("off", nil)) }
    }

    private func launchRefresh(_ node: String, gemini: (mode: String, lines: String?)) {
        let resources = Bundle.main.resourceURL!
        let process = Process()
        var environment = ProcessInfo.processInfo.environment
        environment["QG_GEMINI_MODE"] = gemini.mode
        environment["QG_GEMINI_LINES"] = gemini.lines
        process.environment = environment
        process.executableURL = URL(fileURLWithPath: node)
        process.arguments = [resources.appendingPathComponent("src/refresh.mjs").path] + (demo ? ["--demo"] : [])
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        process.terminationHandler = { [weak self] process in
            DispatchQueue.main.async { self?.finish(succeeded: process.terminationStatus == 0) }
        }
        task = process
        do { try process.run() } catch { finish(succeeded: false) }
    }

    private func finish(succeeded: Bool) {
        refreshing = false
        task = nil
        // An answer often takes less time than the eye needs to see that something happened.
        let started = refreshed, rest = asked ? 0.8 - Date().timeIntervalSince(started) : 0
        if rest > 0 {
            DispatchQueue.main.asyncAfter(deadline: .now() + rest) { [weak self] in
                guard let self, refreshed == started else { return }
                asked = false
                onChange?()
            }
        } else { asked = false }
        if succeeded {
            load()
            if !isSecond { lookAgain() }
        } else { failure = "更新失败，右键面板可以重新刷新" }
        isSecond = false
        onChange?()
        if refreshAfterGeminiChange {
            refreshAfterGeminiChange = false
            refresh(asked: true)
        }
    }

    /// Antigravity may answer with what it knew and only then look for itself, so it is asked once more a little later.
    private func lookAgain() {
        second?.invalidate()
        guard !demo, snapshot?.providers.first(where: { $0.id == "antigravity" })?.status == "live" else { return }
        second = Timer.scheduledTimer(withTimeInterval: 8, repeats: false) { [weak self] _ in
            guard let self, hidden.isEmpty, !refreshing else { return }
            refresh()
            isSecond = true
        }
    }

    private func load() {
        if let data = try? Data(contentsOf: source), let decoded = try? JSONDecoder().decode(Snapshot.self, from: data) {
            snapshot = decoded.primaryScoped(now: (pretendDate ?? Date()).timeIntervalSince1970 * 1000)
            if still { failure = decoded.failure }
        }
    }

    private func nodePath() -> String? {
        let files = FileManager.default
        let versions = files.homeDirectoryForCurrentUser.path + "/.nvm/versions/node"
        let nvm = ((try? files.contentsOfDirectory(atPath: versions)) ?? []).sorted().reversed()
            .map { "\(versions)/\($0)/bin/node" }
        let candidates = [
            Bundle.main.resourceURL!.appendingPathComponent("bin/node").path,
            ProcessInfo.processInfo.environment["QUOTAGLASS_NODE"] ?? "",
            "/opt/homebrew/bin/node", "/usr/local/bin/node",
        ] + nvm
        return candidates.first { !$0.isEmpty && files.isExecutableFile(atPath: $0) }
    }
}

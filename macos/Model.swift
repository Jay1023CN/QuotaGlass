import Foundation

final class Model {
    var onChange: (() -> Void)?

    private(set) var snapshot: Snapshot?
    private(set) var refreshing = false
    private(set) var failure: String?
    /// A refresh someone asked for, as opposed to the one every five minutes.
    private(set) var asked = false
    /// What each ring showed last, so the next opening starts from there.
    var seen: [String: Double] = [:]
    private var cheered: [String: Double] = [:]
    var onDesktop = UserDefaults.standard.bool(forKey: "onDesktop") {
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

    /// Options for looking at the app: --demo, --state <json>, --date <yyyy-mm-dd>.
    init(arguments: [String]) {
        func value(_ name: String) -> String? {
            arguments.firstIndex(of: name).flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
        }
        let file = value("--state")
        still = file != nil
        demo = still || arguments.contains("--demo")
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd"
        pretendDate = value("--date").flatMap(format.date).map { $0.addingTimeInterval(12 * 3600) }
        source = file.map { URL(fileURLWithPath: $0) } ?? FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/QuotaGlass")
            .appendingPathComponent(demo ? "demo.json" : "state.json")
        if !demo { cheered = UserDefaults.standard.dictionary(forKey: "cheered") as? [String: Double] ?? [:] }
        load()
    }

    func readings(now: Double) -> [Reading] {
        (snapshot?.providers ?? placeholderProviders).map { provider in
            Reading(
                provider,
                event: snapshot?.events?.last { $0.provider == provider.id },
                now: now
            )
        }
    }

    /// A reset that has not had its cheer yet. It waits until a panel is there to show it.
    func uncheered(_ provider: String) -> QuotaEvent? {
        snapshot?.events?.last { $0.provider == provider && $0.isReset && $0.at > cheered[provider] ?? 0 }
    }

    func didCheer(_ event: QuotaEvent) {
        cheered[event.provider] = event.at
        if !demo { UserDefaults.standard.set(cheered, forKey: "cheered") }
    }

    func start() {
        if still { return }
        refresh()
        timer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { [weak self] _ in self?.refresh() }
    }

    func stop() {
        timer?.invalidate()
        task?.terminate()
    }

    func refresh(asked: Bool = false) {
        guard !refreshing, !still else { return }
        self.asked = asked
        guard let node = nodePath() else {
            failure = "没有找到 Node.js，请安装 20 以上版本"
            self.asked = false
            onChange?()
            return
        }
        let resources = Bundle.main.resourceURL!
        let process = Process()
        process.executableURL = URL(fileURLWithPath: node)
        process.arguments = [resources.appendingPathComponent("src/refresh.mjs").path] + (demo ? ["--demo"] : [])
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "/opt/homebrew/bin:/usr/local/bin:\(home)/.local/bin:\(home)/.gemini/bin:"
            + (environment["PATH"] ?? "/usr/bin:/bin")
        process.environment = environment
        process.terminationHandler = { [weak self] process in
            DispatchQueue.main.async { self?.finish(succeeded: process.terminationStatus == 0) }
        }
        refreshing = true
        failure = nil
        task = process
        onChange?()
        do { try process.run() } catch { finish(succeeded: false) }
    }

    private func finish(succeeded: Bool) {
        refreshing = false
        asked = false
        task = nil
        if succeeded { load() } else { failure = "更新失败，右键面板可以重新刷新" }
        onChange?()
    }

    private func load() {
        if let data = try? Data(contentsOf: source), let decoded = try? JSONDecoder().decode(Snapshot.self, from: data) {
            snapshot = decoded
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

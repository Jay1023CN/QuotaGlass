import Combine
import Foundation

final class Model: ObservableObject {
    @Published var snapshot: Snapshot?
    @Published var refreshing = false
    @Published var failure: String?
    @Published var onDesktop = UserDefaults.standard.bool(forKey: "onDesktop") {
        didSet { UserDefaults.standard.set(onDesktop, forKey: "onDesktop") }
    }

    let demo: Bool
    private let source: URL
    private var task: Process?
    private var timer: Timer?

    init(demo: Bool) {
        self.demo = demo
        source = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/QuotaGlass")
            .appendingPathComponent(demo ? "demo.json" : "state.json")
        load()
    }

    func readings(now: Double) -> [Reading] {
        (snapshot?.providers ?? placeholderProviders).map { provider in
            Reading(
                provider,
                scheduledReset: provider.id == "codex" ? snapshot?.resetSignal?.scheduled?.at : nil,
                event: snapshot?.events?.last { $0.provider == provider.id },
                now: now
            )
        }
    }

    func start() {
        refresh()
        timer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { [weak self] _ in self?.refresh() }
    }

    func stop() {
        timer?.invalidate()
        task?.terminate()
    }

    func refresh() {
        guard !refreshing else { return }
        guard let node = nodePath() else {
            failure = "没有找到 Node.js，请安装 20 以上版本"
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
        do { try process.run() } catch { finish(succeeded: false) }
    }

    private func finish(succeeded: Bool) {
        refreshing = false
        task = nil
        if succeeded { load() } else { failure = "更新失败，右键面板可以重新刷新" }
    }

    private func load() {
        if let data = try? Data(contentsOf: source), let decoded = try? JSONDecoder().decode(Snapshot.self, from: data) {
            snapshot = decoded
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

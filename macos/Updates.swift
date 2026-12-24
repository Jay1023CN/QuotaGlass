import AppKit
import CryptoKit

final class Updates {
    static let repository = "Jay1023CN/QuotaGlass"
    static let notesURL = URL(string: "https://github.com/\(repository)/releases/latest")!
    #if arch(arm64)
    private static let assetName = "QuotaGlass-macOS-arm64.zip"
    #else
    private static let assetName = "QuotaGlass-macOS-x64.zip"
    #endif
    private let queue = DispatchQueue(label: "com.quotaglass.updates")
    private var checking = false
    private var timer: Timer?
    /// A newer version someone has not installed yet. Looking on its own says so once and never opens a window.
    private(set) var waiting: String?
    var onFound: ((String) -> Void)?
    var automaticallyInstalls: Bool {
        get { UserDefaults.standard.bool(forKey: "automaticallyInstallsUpdates") }
        set { UserDefaults.standard.set(newValue, forKey: "automaticallyInstallsUpdates") }
    }

    private struct Release: Decodable {
        struct Asset: Decodable {
            let name: String
            let digest: String?
        }
        let tag_name: String
        let body: String?
        let assets: [Asset]
        let draft: Bool
        let prerelease: Bool
        var version: String {
            let tag = tag_name.hasPrefix("macos-") ? String(tag_name.dropFirst(6)) : tag_name
            return tag.hasPrefix("v") ? String(tag.dropFirst()) : tag
        }
    }

    private struct Problem: LocalizedError {
        let errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }

    func start() {
        check(manual: false)
        timer = Timer.scheduledTimer(withTimeInterval: 12 * 3600, repeats: true) { [weak self] _ in self?.check(manual: false) }
    }

    func check(manual: Bool = true) {
        guard !checking else { return }
        checking = true
        queue.async {
            do {
                let data = try Self.fetch("https://api.github.com/repos/\(Self.repository)/releases?per_page=12")
                let release = try JSONDecoder().decode([Release].self, from: data).filter {
                    !$0.draft && !$0.prerelease
                        && $0.assets.contains { $0.name == Self.assetName && $0.digest != nil }
                        && $0.version.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+$"#, options: .regularExpression) != nil
                }.max { $0.version.compare($1.version, options: .numeric) == .orderedAscending }
                let installed = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
                DispatchQueue.main.async {
                    self.checking = false
                    if let release, release.version.compare(installed, options: .numeric) == .orderedDescending {
                        let isNew = self.waiting != release.version
                        self.waiting = release.version
                        if manual || self.automaticallyInstalls { self.offer(release) } else if isNew { self.onFound?(release.version) }
                    } else if manual {
                        self.message("没有可用的更新", detail: "QuotaGlass \(installed)")
                    }
                }
            } catch {
                DispatchQueue.main.async {
                    self.checking = false
                    if manual { self.message("无法检查更新", detail: error.localizedDescription) }
                }
            }
        }
    }

    private func offer(_ release: Release) {
        if !automaticallyInstalls {
            NSApp.activate(ignoringOtherApps: true)
            let alert = NSAlert()
            alert.messageText = "QuotaGlass \(release.version) 可以更新"
            alert.informativeText = String((release.body ?? "").prefix(380))
            alert.addButton(withTitle: "下载并安装")
            alert.addButton(withTitle: "稍后")
            guard alert.runModal() == .alertFirstButtonReturn else { return }
        }
        checking = true
        queue.async {
            do {
                try Self.install(release)
                DispatchQueue.main.async { NSApp.terminate(nil) }
            } catch {
                DispatchQueue.main.async {
                    self.checking = false
                    self.message("更新失败", detail: error.localizedDescription)
                }
            }
        }
    }

    private func message(_ title: String, detail: String) {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.runModal()
    }

    private static func fetch(_ url: String, to file: URL? = nil) throws -> Data {
        var arguments = ["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", file == nil ? "15" : "120"]
        if let file { arguments += ["--output", file.path] }
        do { return try run("/usr/bin/curl", arguments + [url]) }
        catch { throw Problem("无法读取 GitHub Releases，请检查网络连接。") }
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
        guard task.terminationStatus == 0 else { throw Problem("无法验证或解包新版应用。") }
        return data
    }

    private static func install(_ release: Release) throws {
        let name = assetName
        guard let digest = release.assets.first(where: { $0.name == name })?.digest else {
            throw Problem("GitHub Release 没有适用于这台 Mac 的可校验安装包。")
        }
        let files = FileManager.default
        let installed = Bundle.main.bundleURL
        let temp = try files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: installed, create: true)
        defer { try? files.removeItem(at: temp) }
        let archive = temp.appendingPathComponent(name)
        _ = try fetch("https://github.com/\(repository)/releases/download/\(release.tag_name)/\(name)", to: archive)
        let actual = SHA256.hash(data: try Data(contentsOf: archive)).map { String(format: "%02x", $0) }.joined()
        guard digest.lowercased() == "sha256:" + actual else { throw Problem("安装包的 SHA-256 和 GitHub Release 不一致。") }
        _ = try run("/usr/bin/ditto", ["-x", "-k", archive.path, temp.path])
        let replacement = temp.appendingPathComponent("QuotaGlass.app")
        guard let bundle = Bundle(url: replacement), bundle.bundleIdentifier == Bundle.main.bundleIdentifier,
              bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == release.version else {
            throw Problem("安装包的应用标识或版本不匹配。")
        }
        _ = try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", replacement.path])
        _ = try files.replaceItemAt(installed, withItemAt: replacement)

        let relaunch = Process()
        relaunch.executableURL = URL(fileURLWithPath: "/bin/sh")
        relaunch.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open \"$2\"", "quotaglass-relaunch", String(ProcessInfo.processInfo.processIdentifier), installed.path]
        try relaunch.run()
    }
}

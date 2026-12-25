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
    private let defaults = UserDefaults.standard
    private var checking = false
    /// Someone chose the menu item while a look was already under way.
    private var askedMeanwhile = false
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

    private struct Staged {
        let version: String
        let app: URL
    }

    private struct Release: Decodable {
        struct Asset: Decodable {
            let name: String
            let digest: String?
        }
        let tag_name: String
        let assets: [Asset]
        let draft: Bool
        let prerelease: Bool
        /// Both systems share one release, tagged v1.2.3.
        var version: String { tag_name.hasPrefix("v") ? String(tag_name.dropFirst()) : "" }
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
    func check(asked: Bool = true) {
        if asked, let staged { return swap(staged) }
        if asked, !askedMeanwhile { say("正在检查更新") }
        guard !checking else { return askedMeanwhile = askedMeanwhile || asked }
        askedMeanwhile = false
        checking = true
        let automatic = automaticallyInstalls, refused = defaults.string(forKey: "refusedUpdate")
        queue.async {
            var found: Release?, staged: Staged?, problem: String?
            do {
                found = try Self.releases().filter {
                    !$0.draft && !$0.prerelease
                        && $0.assets.contains { $0.name == Self.assetName && $0.digest != nil }
                        && $0.version.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+$"#, options: .regularExpression) != nil
                        && $0.version.compare(Self.installed, options: .numeric) == .orderedDescending
                        // A version that did not start here is not tried again by itself.
                        && (asked || $0.version != refused)
                }.max { $0.version.compare($1.version, options: .numeric) == .orderedAscending }
                if let found, asked || automatic {
                    if asked { DispatchQueue.main.async { self.say("正在下载 \(found.version)") } }
                    staged = try Self.download(found)
                }
            } catch { problem = error.localizedDescription }
            DispatchQueue.main.async {
                self.checking = false
                let isNew = self.waiting != found?.version
                self.waiting = found?.version
                self.staged = staged
                // Ready, or look again: this look may have skipped a version that only a person may retry.
                if self.askedMeanwhile, !asked { return staged.map(self.swap) ?? self.check() }
                self.askedMeanwhile = false
                if asked {
                    if let problem { self.say(problem) } else if let staged { self.swap(staged) } else { self.say("已经是最新版 \(Self.installed)") }
                } else if let found, isNew, !automatic { self.say("新版 \(found.version) 可以更新，右键图标") }
            }
        }
    }

    /// Installs a downloaded version once nobody has touched the card for a minute.
    private func installIfResting() {
        guard let staged, automaticallyInstalls, !isInUse() else { return restSince = nil }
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
        self.staged = nil
        let script = """
        pid=$1 app=$2 new=$3 old=$4 alive=$5 version=$6
        while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
        rm -rf "$old" "$alive"
        mv "$app" "$old" || { open "$app"; exit; }
        mv "$new" "$app" && open "$app" && for _ in $(seq 40); do
          [ -e "$alive" ] && { rm -rf "$old" "$alive"; exit; }
          sleep 0.5
        done
        pkill -f "$app/Contents/MacOS/"
        sleep 0.5
        rm -rf "$app"
        mv "$old" "$app"
        defaults write "$7" refusedUpdate "$version"
        open "$app"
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
        NSApp.terminate(nil)
    }

    private static var installed: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }

    private static let folder = URL.applicationSupportDirectory.appendingPathComponent("QuotaGlass/update")
    private static let previous = folder.appendingPathComponent("previous.app")
    private static let alive = folder.appendingPathComponent("alive")

    /// The API answers only 60 times an hour for everyone behind one address, which a shared proxy uses up. The pages have
    /// no such limit, so they say what the newest version is when the API does not.
    private static func releases() throws -> [Release] {
        if let data = try? fetch("https://api.github.com/repos/\(repository)/releases?per_page=12"),
           let releases = try? JSONDecoder().decode([Release].self, from: data) { return releases }
        let pages = "https://github.com/\(repository)/releases"
        let address = String(decoding: try fetch("\(pages)/latest", reading: "%{url_effective}"), as: UTF8.self)
        guard let tag = address.components(separatedBy: "/tag/").last, tag != address,
              tag.range(of: #"^v[0-9]+\.[0-9]+\.[0-9]+$"#, options: .regularExpression) != nil
        else { throw Problem("没有查到新版本，稍后再试") }
        let page = String(decoding: try fetch("\(pages)/expanded_assets/\(tag)"), as: UTF8.self)
        guard let name = page.range(of: assetName),
              let digest = page.range(of: "sha256:[0-9a-f]{64}", options: .regularExpression, range: name.upperBound..<page.endIndex)
        else { throw Problem("没有查到新版本，稍后再试") }
        let asset = Release.Asset(name: assetName, digest: String(page[digest]))
        return [Release(tag_name: tag, assets: [asset], draft: false, prerelease: false)]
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

    private static func download(_ release: Release) throws -> Staged {
        guard let digest = release.assets.first(where: { $0.name == assetName })?.digest else { throw Problem("这个版本没有适用的安装包") }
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

    private static func unpack(_ archive: URL, version: String) throws -> Staged {
        let files = FileManager.default, place = folder.appendingPathComponent("new"), app = place.appendingPathComponent("QuotaGlass.app")
        try? files.removeItem(at: place)
        try files.createDirectory(at: place, withIntermediateDirectories: true)
        _ = try run("/usr/bin/ditto", ["-x", "-k", archive.path, place.path])
        guard let bundle = Bundle(url: app), bundle.bundleIdentifier == Bundle.main.bundleIdentifier,
              bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == version
        else { throw Problem("安装包不对，没有更新") }
        _ = try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", app.path])
        return Staged(version: version, app: app)
    }
}

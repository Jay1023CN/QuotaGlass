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

    /// How much of a download is here, if its size is known.
    private var fetching: (file: URL, size: Int)?
    var arrived: Double? {
        guard let fetching else { return nil }
        let size = (try? FileManager.default.attributesOfItem(atPath: fetching.file.path)[.size] as? Int) ?? 0
        return Double(size) / Double(fetching.size)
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
                    staged = try Self.download(found) { file, size in DispatchQueue.main.async { self.fetching = (file, size) } }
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
    func inspect(completion: @escaping (Result<ReleaseMetadata?, Error>) -> Void) {
        queue.async {
            let result = Result { () throws -> ReleaseMetadata? in
                guard let installed = ReleaseVersion(Self.installed) else { throw Problem("当前版本号无法识别") }
                return ReleaseMetadata.newest(in: try Self.releases(), after: installed, asset: Self.assetName)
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

    private static func download(_ release: ReleaseMetadata, starting: (URL, Int) -> Void) throws -> Staged {
        guard let asset = release.verifiedAsset(named: assetName), let digest = asset.digest else { throw Problem("这个版本没有适用的安装包") }
        guard FileManager.default.isWritableFile(atPath: Bundle.main.bundleURL.deletingLastPathComponent().path) else {
            throw Problem("把 QuotaGlass 放进“应用程序”后才能更新")
        }
        let archive = FileManager.default.temporaryDirectory.appendingPathComponent("QuotaGlass-\(UUID().uuidString).zip")
        defer { try? FileManager.default.removeItem(at: archive) }
        if let size = asset.size, size > 0 { starting(archive, size) }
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

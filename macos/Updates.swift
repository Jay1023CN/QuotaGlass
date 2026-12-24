import AppKit
import CryptoKit
import Darwin
import Security

final class Updates {
    static let repository = "Jay1023CN/QuotaGlass"
    static let notesURL = URL(string: "https://github.com/\(repository)/releases?q=macos-v")!
    #if arch(arm64)
    private static let assetName = "QuotaGlass-macos-arm64.zip"
    private static let architecture = "arm64"
    #else
    private static let assetName = "QuotaGlass-macos-x64.zip"
    private static let architecture = "x86_64"
    #endif
    private let queue = DispatchQueue(label: "com.quotaglass.updates")
    private var checking = false
    private var manualRequested = false
    private var timer: Timer?
    var automaticallyChecks: Bool {
        get { Self.defaults.object(forKey: "automaticallyChecksUpdates") as? Bool ?? true }
        set { Self.defaults.set(newValue, forKey: "automaticallyChecksUpdates") }
    }
    var automaticallyInstalls: Bool {
        get { UserDefaults.standard.bool(forKey: "automaticallyInstallsUpdates") }
        set { UserDefaults.standard.set(newValue, forKey: "automaticallyInstallsUpdates") }
    }
    private struct Problem: LocalizedError {
        let errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }
    private static let defaults = UserDefaults.standard
    // The standalone helper has no bundle preferences domain. Write the target app's key
    // explicitly only from its helper-only path. Do not use an app's own identifier as a suite.
    private static func reportFailure(_ message: String) {
        let domain = "com.quotaglass.desktop" as CFString
        CFPreferencesSetAppValue("updateFailure" as CFString, message as CFString, domain)
        CFPreferencesAppSynchronize(domain)
    }
    private static let checkInterval: TimeInterval = 12 * 3600

    func start() {
        // Persist throttle even across relaunches; failed checks also avoid hot loops.
        check(manual: false)
        timer = Timer.scheduledTimer(withTimeInterval: Self.checkInterval, repeats: true) { [weak self] _ in self?.check(manual: false) }
        if let failure = Self.defaults.string(forKey: "updateFailure") {
            Self.defaults.removeObject(forKey: "updateFailure")
            message("更新未完成，已保留可用版本", detail: failure)
        }
    }
    func check(manual: Bool = true) {
        if checking {
            if manual { manualRequested = true }
            return
        }
        guard manual || automaticallyChecks else { return }
        manualRequested = manual
        let now = Date().timeIntervalSince1970
        if !manual, now - Self.defaults.double(forKey: "lastUpdateCheck") < Self.checkInterval { return }
        Self.defaults.set(now, forKey: "lastUpdateCheck")
        checking = true
        queue.async {
            do {
                let catalog = try Self.fetchCatalog()
                let releases = catalog.releases
                let installed = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
                let release = UpdatePolicy.latest(releases, assetName: Self.assetName, installed: installed)
                DispatchQueue.main.async {
                    let manual = self.manualRequested
                    if let release, (manual || self.automaticallyChecks), UpdatePolicy.shouldOffer(version: release.version, ignoredVersion: Self.defaults.string(forKey: "ignoredUpdateVersion"), manual: manual) {
                        self.downloadAndOffer(release, authenticated: catalog.authenticated, manual: manual)
                    } else {
                        self.checking = false
                        if manual { self.message("没有可用的更新", detail: "QuotaGlass \(installed)") }
                    }
                }
            } catch {
                DispatchQueue.main.async {
                    self.checking = false
                    if self.manualRequested {
                        let alert = NSAlert(); alert.messageText = "无法检查更新"
                        alert.informativeText = "公开发布查询失败；私有仓库可选用已经登录且具备读取权限的 GitHub CLI，也可手动打开发布页。\n\(error.localizedDescription)"
                        alert.addButton(withTitle: "关闭"); alert.addButton(withTitle: "查看发布信息")
                        if alert.runModal() == .alertSecondButtonReturn { NSWorkspace.shared.open(Self.notesURL) }
                    }
                }
            }
        }
    }
    /// Download and verify before asking. One consent dialog is sufficient for an
    /// ad-hoc build; no separate download dialog or manual package replacement.
    private func downloadAndOffer(_ release: UpdateRelease, authenticated: Bool, manual: Bool) {
        queue.async {
            do {
                let stage = try Self.stage(release, authenticated: authenticated)
                DispatchQueue.main.async {
                    let manual = manual || self.manualRequested
                    let automatic = self.automaticallyInstalls
                    let silently = UpdatePolicy.canInstallWithoutConfirmation(publisherVerified: stage.trusted, automaticInstallEnabled: automatic)
                    // A background check that was disabled while downloading must not replace the app.
                    guard manual || self.automaticallyChecks else {
                        try? FileManager.default.removeItem(at: stage.root); self.checking = false; return
                    }
                    if !silently {
                        let alert = NSAlert()
                        alert.alertStyle = stage.trusted ? .informational : .warning
                        alert.messageText = "QuotaGlass \(release.version) 已下载，可以安装"
                        let notes = String((release.body ?? "暂无更新说明").prefix(1800))
                        let verification = stage.trusted
                            ? "已校验安装包、架构、应用标识和原发布者签名。"
                            : "已校验 SHA-256、架构、应用标识和代码完整性，但使用临时签名，无法独立证明发布者身份。仅在信任该发行来源时安装。"
                        alert.informativeText = notes + "\n\n" + verification + "\n安装将自动重启软件，若新版未能启动，将尝试恢复旧版。"
                        alert.addButton(withTitle: "安装并重启"); alert.addButton(withTitle: "稍后"); alert.addButton(withTitle: "忽略此版本")
                        let response = alert.runModal()
                        guard response == .alertFirstButtonReturn else {
                            if response == .alertThirdButtonReturn { Self.defaults.set(release.version, forKey: "ignoredUpdateVersion") }
                            try? FileManager.default.removeItem(at: stage.root); self.checking = false; return
                        }
                    }
                    Self.defaults.removeObject(forKey: "ignoredUpdateVersion")
                    do { try Self.schedule(stage); NSApp.terminate(nil) }
                    catch { try? FileManager.default.removeItem(at: stage.root); self.checking = false; self.message("更新失败，旧版仍可使用", detail: error.localizedDescription) }
                }
            } catch {
                DispatchQueue.main.async {
                    self.checking = false
                    // Routine offline checks are silent; a manual check gives the reason.
                    if manual || self.manualRequested { self.message("下载或验证失败，旧版仍可使用", detail: error.localizedDescription) }
                }
            }
        }
    }
    private func message(_ title: String, detail: String) {
        let alert = NSAlert(); alert.messageText = title; alert.informativeText = detail; alert.runModal()
    }
    private static func run(_ executable: String, _ arguments: [String]) throws -> Data {
        let task = Process(); let output = Pipe()
        task.executableURL = URL(fileURLWithPath: executable); task.arguments = arguments
        var env = ProcessInfo.processInfo.environment
        // Use gh's existing keychain/account login only. Never extract tokens into the app.
        env.removeValue(forKey: "GH_TOKEN"); env.removeValue(forKey: "GITHUB_TOKEN"); env["GH_PROMPT_DISABLED"] = "1"
        env["GH_NO_UPDATE_NOTIFIER"] = "1"; env["GH_NO_EXTENSION_UPDATE_NOTIFIER"] = "1"
        task.environment = env; task.standardInput = FileHandle.nullDevice; task.standardOutput = output; task.standardError = FileHandle.nullDevice
        try task.run()
        let watchdog = DispatchWorkItem {
            if task.isRunning { task.terminate(); Thread.sleep(forTimeInterval: 1); if task.isRunning { kill(task.processIdentifier, SIGKILL) } }
        }
        DispatchQueue.global().asyncAfter(deadline: .now() + 120, execute: watchdog)
        let data = output.fileHandleForReading.readDataToEndOfFile(); task.waitUntilExit(); watchdog.cancel()
        guard task.terminationStatus == 0 else { throw Problem("命令失败或超时。") }
        return data
    }
    private static func curl(_ url: String, output: URL? = nil) throws -> Data {
        var flags = ["-q", "--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "5", "--max-time", output == nil ? "15" : "120"]
        if let output { flags += ["--output", output.path] }
        return try run("/usr/bin/curl", flags + [url])
    }
    private static func fetchCatalog() throws -> (releases: [UpdateRelease], authenticated: Bool) {
        do {
            var all: [UpdateRelease] = []; var page = 1
            while true {
                let data = try curl("https://api.github.com/repos/\(repository)/releases?per_page=100&page=\(page)")
                let releases = try JSONDecoder().decode([UpdateRelease].self, from: data)
                all.append(contentsOf: releases)
                if releases.count < 100 { return (all, false) }
                page += 1
            }
        } catch {
            let data = try github(["api", "--hostname", "github.com", "--paginate", "--slurp", "repos/\(repository)/releases?per_page=100"])
            return (try JSONDecoder().decode([[UpdateRelease]].self, from: data).flatMap { $0 }, true)
        }
    }
    private static func github(_ arguments: [String]) throws -> Data {
        let paths = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"]
        guard let executable = paths.first(where: FileManager.default.isExecutableFile(atPath:)) else { throw Problem("未找到 GitHub CLI。") }
        do { return try run(executable, arguments) } catch { throw Problem("GitHub CLI 无法访问发布信息，请检查登录、仓库权限和网络。") }
    }
    private static func hash(_ archive: URL) throws -> String {
        let fd = try FileHandle(forReadingFrom: archive); defer { try? fd.close() }
        var hasher = SHA256()
        while let data = try fd.read(upToCount: 1 << 20), !data.isEmpty { hasher.update(data: data) }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }
    private static func signingIdentity(_ url: URL) -> (String, SecRequirement)? {
        var code: SecStaticCode?; var info: CFDictionary?; var requirement: SecRequirement?
        guard SecStaticCodeCreateWithPath(url as CFURL, SecCSFlags(), &code) == errSecSuccess, let code,
              SecStaticCodeCheckValidity(code, SecCSFlags(rawValue: UInt32(kSecCSStrictValidate)), nil) == errSecSuccess,
              SecCodeCopySigningInformation(code, SecCSFlags(rawValue: UInt32(kSecCSSigningInformation)), &info) == errSecSuccess,
              let info = info as? [String: Any], let team = info[kSecCodeInfoTeamIdentifier as String] as? String, !team.isEmpty,
              SecCodeCopyDesignatedRequirement(code, SecCSFlags(), &requirement) == errSecSuccess, let requirement else { return nil }
        return (team, requirement)
    }
    private struct Stage { let root: URL; let candidate: URL; let trusted: Bool }
    private static func stage(_ release: UpdateRelease, authenticated: Bool) throws -> Stage {
        guard let asset = release.asset(named: assetName), let digest = asset.digest else { throw Problem("缺少适用的安装包或校验值。") }
        let files = FileManager.default; let installed = Bundle.main.bundleURL.resolvingSymlinksInPath().standardizedFileURL
        let root = installed.deletingLastPathComponent().appendingPathComponent(".quotaglass-update-" + UUID().uuidString, isDirectory: true)
        try files.createDirectory(at: root, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        do {
            try files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: root.path)
            let archive = root.appendingPathComponent(asset.name)
            if authenticated {
                _ = try github(["release", "download", release.tag_name, "--repo", repository, "--pattern", asset.name, "--output", archive.path])
            } else {
                _ = try curl("https://github.com/\(repository)/releases/download/\(release.tag_name)/\(asset.name)", output: archive)
            }
            guard digest.lowercased() == "sha256:" + (try hash(archive)) else { throw Problem("SHA-256 与 GitHub Release 不一致。") }
            // ditto extracts trusted digest bytes; reject unexpected paths and archive symlinks via listing.
            let metadata = try run("/usr/bin/unzip", ["-Zl", archive.path])
            guard let descriptions = String(data: metadata, encoding: .utf8), !descriptions.split(separator: "\n").contains(where: { $0.hasPrefix("l") }) else { throw Problem("安装包不应包含符号链接。") }
            let listing = try run("/usr/bin/unzip", ["-Z1", archive.path])
            guard let entries = String(data: listing, encoding: .utf8), entries.split(separator: "\n").allSatisfy({ entry in
                let parts = entry.split(separator: "/"); return entry == "__MACOSX/" || (parts.first == "QuotaGlass.app" || (parts.first == "__MACOSX" && parts.dropFirst().first == "QuotaGlass.app")) && !entry.hasPrefix("/") && !parts.contains("..") && !parts.contains(".") && !entry.contains("\\")
            }) else { throw Problem("安装包含意外路径。") }
            _ = try run("/usr/bin/ditto", ["-x", "-k", archive.path, root.path])
            let candidate = root.appendingPathComponent("QuotaGlass.app")
            guard !(try candidate.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink ?? true),
                  let bundle = Bundle(url: candidate), bundle.bundleIdentifier == Bundle.main.bundleIdentifier,
                  bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == release.version,
                  let exe = bundle.executableURL else { throw Problem("安装包的应用标识或版本不匹配。") }
            let architectures = try run("/usr/bin/lipo", ["-archs", exe.path])
            guard String(data: architectures, encoding: .utf8)?.split(whereSeparator: { $0.isWhitespace }).contains(Substring(architecture)) == true else { throw Problem("安装包架构不匹配。") }
            _ = try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", candidate.path])
            var trusted = false
            if let current = signingIdentity(installed) {
                guard let incoming = signingIdentity(candidate), incoming.0 == current.0 else { throw Problem("新版签名团队与当前版本不一致。") }
                var newCode: SecStaticCode?
                guard SecStaticCodeCreateWithPath(candidate as CFURL, SecCSFlags(), &newCode) == errSecSuccess, let newCode,
                      SecStaticCodeCheckValidity(newCode, SecCSFlags(rawValue: UInt32(kSecCSStrictValidate)), current.1) == errSecSuccess else { throw Problem("新版不符合当前版本的发布签名要求。") }
                trusted = true
            }
            return Stage(root: root, candidate: candidate, trusted: trusted)
        } catch { try? files.removeItem(at: root); throw error }
    }
    private static func schedule(_ stage: Stage) throws {
        // Detached old-version helper performs swap only after app exits. Copy standalone executable so it remains runnable.
        guard let executable = Bundle.main.executableURL else { throw Problem("找不到当前应用。") }
        let helper = stage.root.appendingPathComponent("update-helper")
        try FileManager.default.copyItem(at: executable, to: helper)
        let task = Process(); task.executableURL = helper
        task.arguments = ["--apply-update", String(ProcessInfo.processInfo.processIdentifier), Bundle.main.bundleURL.resolvingSymlinksInPath().standardizedFileURL.path, stage.candidate.path]
        task.standardInput = FileHandle.nullDevice; task.standardOutput = FileHandle.nullDevice; task.standardError = FileHandle.nullDevice
        try task.run()
        let armed = stage.root.appendingPathComponent("armed")
        for _ in 0..<20 {
            if !task.isRunning { break }
            if FileManager.default.fileExists(atPath: armed.path) { return }
            Thread.sleep(forTimeInterval: 0.1)
        }
        if task.isRunning { task.terminate() }
        throw Problem("更新助手未启动，当前版本保持运行。")
    }
    static func signalReady() {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--update-ready"), args.count > i+1 else { return }
        let marker = URL(fileURLWithPath: args[i+1]); let folder = marker.deletingLastPathComponent()
        guard marker.lastPathComponent == "ready", folder.lastPathComponent.hasPrefix(".quotaglass-update-"), folder.deletingLastPathComponent().resolvingSymlinksInPath().standardizedFileURL == Bundle.main.bundleURL.deletingLastPathComponent().resolvingSymlinksInPath().standardizedFileURL else { return }
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) { try? Data(version.utf8).write(to: marker, options: .atomic) }
    }
    static func applyUpdateIfRequested() -> Bool {
        let args = CommandLine.arguments
        guard args.count == 5, args[1] == "--apply-update", let pid = Int32(args[2]) else { return false }
        let installed = URL(fileURLWithPath: args[3]), candidate = URL(fileURLWithPath: args[4]); let root = candidate.deletingLastPathComponent()
        let files = FileManager.default; let marker = root.appendingPathComponent("ready")
        func owned(_ url: URL, directory: Bool, privateDirectory: Bool = false) -> Bool {
            var information = stat()
            guard url.path.withCString({ Darwin.lstat($0, &information) }) == 0, information.st_uid == getuid(),
                  information.st_mode & mode_t(S_IFMT) == mode_t(directory ? S_IFDIR : S_IFREG) else { return false }
            return !privateDirectory || information.st_mode & 0o077 == 0
        }
        func canonical(_ url: URL) -> Bool { url.standardizedFileURL.path == url.resolvingSymlinksInPath().standardizedFileURL.path }
        let helper = URL(fileURLWithPath: args[0]).standardizedFileURL
        let originalExecutable = installed.appendingPathComponent("Contents/MacOS/QuotaGlass")
        let candidateExecutable = candidate.appendingPathComponent("Contents/MacOS/QuotaGlass")
        let prefix = ".quotaglass-update-"
        guard pid > 1, getppid() == pid, installed.lastPathComponent == "QuotaGlass.app", candidate.lastPathComponent == "QuotaGlass.app",
              root.lastPathComponent.hasPrefix(prefix), UUID(uuidString: String(root.lastPathComponent.dropFirst(prefix.count))) != nil,
              root.deletingLastPathComponent().standardizedFileURL.path == installed.deletingLastPathComponent().standardizedFileURL.path,
              installed.standardizedFileURL.path != candidate.standardizedFileURL.path,
              helper.path == root.appendingPathComponent("update-helper").standardizedFileURL.path,
              [root, installed, candidate, helper, originalExecutable, candidateExecutable].allSatisfy(canonical),
              owned(root, directory: true, privateDirectory: true), owned(installed, directory: true), owned(candidate, directory: true),
              owned(helper, directory: false), owned(originalExecutable, directory: false), owned(candidateExecutable, directory: false),
              Bundle(url: installed)?.bundleIdentifier == "com.quotaglass.desktop", Bundle(url: candidate)?.bundleIdentifier == "com.quotaglass.desktop",
              let helperDigest = try? hash(helper), let originalDigest = try? hash(originalExecutable), helperDigest == originalDigest else { return true }
        var processPath = [CChar](repeating: 0, count: 4096)
        let pathLength = processPath.withUnsafeMutableBytes { bytes in proc_pidpath(pid, bytes.baseAddress, UInt32(bytes.count)) }
        guard pathLength > 0, let actualPath = String(validatingUTF8: processPath),
              URL(fileURLWithPath: actualPath).resolvingSymlinksInPath().standardizedFileURL.path == originalExecutable.standardizedFileURL.path else { return true }
        func waitForExit(_ pid: Int32, seconds: Int) -> Bool {
            for _ in 0..<(seconds*5) { if kill(pid, 0) == -1 && errno == ESRCH { return true }; Thread.sleep(forTimeInterval: 0.2) }; return false
        }
        func swap() -> Bool { installed.path.withCString { a in candidate.path.withCString { b in renameatx_np(AT_FDCWD, a, AT_FDCWD, b, UInt32(RENAME_SWAP)) == 0 } } }
        func launch(_ ready: Bool) throws -> Process {
            let p = Process(); p.executableURL = installed.appendingPathComponent("Contents/MacOS/QuotaGlass")
            p.arguments = ready ? ["--update-ready", marker.path] : []
            p.standardInput = FileHandle.nullDevice; p.standardOutput = FileHandle.nullDevice; p.standardError = FileHandle.nullDevice; try p.run(); return p
        }
        guard let expected = Bundle(url: candidate)?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String else { return true }
        do { try Data().write(to: root.appendingPathComponent("armed"), options: .atomic) } catch { return true }
        guard waitForExit(pid, seconds: 30) else { Self.reportFailure("旧版本未能退出，更新已取消。"); try? files.removeItem(at: root); return true }
        try? Data("当前安装路径: \(installed.path)\n备用版本路径: \(candidate.path)\n仅在确认当前应用退出且此目录包含旧版本之后，才可手工恢复。\n".utf8).write(to: root.appendingPathComponent("RECOVERY.txt"), options: .atomic)
        guard swap() else { Self.reportFailure("无法原子替换应用。"); _ = try? launch(false); try? files.removeItem(at: root); return true }
        let newProcess = try? launch(true)
        if let newProcess {
            for _ in 0..<150 {
                if !newProcess.isRunning { break }
                if (try? String(contentsOf: marker, encoding: .utf8)) == expected { try? files.removeItem(at: root); return true }
                Thread.sleep(forTimeInterval: 0.2)
            }
            if newProcess.isRunning { newProcess.terminate() }
            if newProcess.isRunning && !waitForExit(newProcess.processIdentifier, seconds: 5) { kill(newProcess.processIdentifier, SIGKILL) }
            guard waitForExit(newProcess.processIdentifier, seconds: 5) else { return true } // preserve previous good app
            newProcess.waitUntilExit()
        }
        guard swap() else { return true } // do not delete old copy if rollback fails
        let failure = newProcess.map { "新版未能通过本地启动检查，已回滚（退出状态：\($0.terminationStatus)）。" } ?? "新版无法启动，已回滚。"
        Self.reportFailure(failure)
        _ = try? launch(false); try? files.removeItem(at: root)
        return true
    }
}

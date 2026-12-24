import AppKit
import WidgetKit

final class Model {
    private let demo = CommandLine.arguments.contains("--demo")
    private var task: Process?
    private var timer: Timer?
    private var reloadAfterRefresh = false
    private(set) var refreshing = false
    private(set) var error = false

    func start() {
        refresh(reloadWidget: true)
        timer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { [weak self] _ in self?.refresh() }
    }

    func stop() {
        timer?.invalidate()
        task?.terminate()
    }

    func refresh(reloadWidget: Bool = false){if reloadWidget && !demo { reloadAfterRefresh = true };guard !refreshing else{return};let res=Bundle.main.resourceURL!;let fm=FileManager.default
        let bundled=res.appendingPathComponent("bin/node").path
        let home=fm.homeDirectoryForCurrentUser.path
        let nvm=(try? fm.contentsOfDirectory(atPath:home+"/.nvm/versions/node"))?.sorted().reversed().map{home+"/.nvm/versions/node/"+$0+"/bin/node"} ?? []
        let candidates=[bundled,ProcessInfo.processInfo.environment["QUOTAGLASS_NODE"] ?? "","/opt/homebrew/bin/node","/usr/local/bin/node"]+Array(nvm)
        guard let node=candidates.first(where:{!$0.isEmpty&&fm.isExecutableFile(atPath:$0)}) else {error=true;return}
        let p=Process();p.executableURL=URL(fileURLWithPath:node);p.arguments=[res.appendingPathComponent("src/refresh.mjs").path]+(demo ? ["--demo"]:[]);p.standardOutput=FileHandle.nullDevice;p.standardError=FileHandle.nullDevice
        var env=ProcessInfo.processInfo.environment;env["PATH"]="/opt/homebrew/bin:/usr/local/bin:\(home)/.local/bin:\(home)/.gemini/bin:"+(env["PATH"] ?? "/usr/bin:/bin");p.environment=env
        refreshing=true;error=false;task=p
        p.terminationHandler={[weak self] process in DispatchQueue.main.async{guard let self else{return};self.refreshing=false;self.error=process.terminationStatus != 0;if !self.error && self.reloadAfterRefresh { WidgetCenter.shared.reloadTimelines(ofKind: "QuotaGlass") };self.reloadAfterRefresh=false;self.task=nil}}
        do{try p.run()}catch{refreshing=false;self.error=true;task=nil}
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private let model = Model()
    private var item: NSStatusItem!
    private var refreshItem: NSMenuItem!

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = NSImage(systemSymbolName: "gauge.with.dots.needle.50percent", accessibilityDescription: "QuotaGlass")
        let menu = NSMenu()
        menu.delegate = self
        refreshItem = menu.addItem(withTitle: "刷新额度", action: #selector(refresh), keyEquivalent: "r")
        menu.addItem(withTitle: "重置公告（Codex Resets）", action: #selector(news), keyEquivalent: "")
        menu.addItem(.separator())
        menu.addItem(withTitle: "退出 QuotaGlass", action: #selector(quit), keyEquivalent: "q")
        menu.items.forEach { $0.target = self }
        item.menu = menu
        model.start()
    }

    func menuWillOpen(_ menu: NSMenu) {
        refreshItem.title = model.refreshing ? "正在刷新额度…" : model.error ? "刷新额度（上次失败）" : "刷新额度"
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        if urls.contains(URL(string: "quotaglass://refresh")!) { refresh() }
    }

    @objc private func refresh() { model.refresh(reloadWidget: true) }
    @objc private func news() { NSWorkspace.shared.open(URL(string: "https://codex-resets.com/")!) }
    @objc private func quit() { model.stop(); NSApp.terminate(nil) }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let delegate = AppDelegate()
app.delegate = delegate
app.run()

import AppKit
import ApplicationServices

/// Read-only, optional connection to the running Gemini Mac app. No web
/// sessions, model requests, or account data are needed. Only an already-open
/// usage settings window is inspected. No permission prompt is made here.
enum GeminiUsage {
    private static let title = "用量限额"
    static var trusted: Bool { AXIsProcessTrusted() }

    private static func get(_ element: AXUIElement, _ key: String) -> Any? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
        return value
    }

    /// Keep the AX traversal bounded, even if the other application is busy.
    private final class Reader {
        private let deadline = ProcessInfo.processInfo.systemUptime + 1.5
        private var count = 0
        private func visit(_ element: AXUIElement, depth: Int, body: (AXUIElement) -> Bool) {
            guard depth < 18, count < 192, ProcessInfo.processInfo.systemUptime < deadline else { return }
            count += 1
            guard body(element) else { return }
            for child in (get(element, "AXChildren") as? [AXUIElement] ?? []).prefix(96) {
                visit(child, depth: depth + 1, body: body)
            }
        }

        func lines(in window: AXUIElement) -> [String]? {
            var areas: [[String]] = []
            visit(window, depth: 0) { item in
                guard get(item, "AXRole") as? String == "AXScrollArea" else { return true }
                var lines: [String] = [], started = false, ended = false
                visit(item, depth: 0) { node in
                    guard !ended else { return false }
                    guard get(node, "AXRole") as? String == "AXStaticText",
                          let value = get(node, "AXValue") as? String else { return true }
                    let text = value.trimmingCharacters(in: .whitespacesAndNewlines)
                    // Within the settings pane, read exactly the cycle section.
                    // Do not include subsequent AI point balance or unrelated labels.
                    if text.hasPrefix("更新时间：") || text.hasPrefix("更新时间:") { started = true }
                    if text == "使用 AI 点数" { ended = true; return false }
                    if started { lines.append(text) }
                    return false
                }
                if started && ended { areas.append(lines) }
                return false
            }
            // Reject ambiguity, partial sections and unrecognized AX schemas.
            guard areas.count == 1, areas[0].count == 7 else { return nil }
            let lines = areas[0]
            guard lines[1] == "当前用量", lines[4] == "每周限额",
                  lines[2].range(of: #"^已使用\s*\d{1,3}%$"#, options: .regularExpression) != nil,
                  lines[5].range(of: #"^已使用\s*\d{1,3}%$"#, options: .regularExpression) != nil,
                  lines[3].range(of: #"^重置时间[：:]\s*\d{1,2}:\d{2}$"#, options: .regularExpression) != nil,
                  lines[6].range(of: #"^重置时间[：:]\s*\d{1,2}月\d{1,2}日\s*\d{1,2}:\d{2}$"#, options: .regularExpression) != nil,
                  lines[0].count <= 40 else { return nil }
            return lines
        }
    }

    static func read() -> (mode: String, lines: String?) {
        guard trusted else { return ("denied", nil) }
        let official = NSRunningApplication.runningApplications(withBundleIdentifier: "com.google.GeminiMacOS")
        guard official.count == 1, let app = official.first,
              let location = app.bundleURL?.standardizedFileURL.path,
              ["/Applications/Gemini.app", FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications/Gemini.app").path].contains(location)
        else { return ("closed", nil) }
        let application = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(application, 0.15)
        let windows = (get(application, "AXWindows") as? [AXUIElement] ?? []).filter {
            get($0, "AXTitle") as? String == title
        }
        guard !windows.isEmpty else { return ("closed", nil) }
        guard windows.count == 1, let lines = Reader().lines(in: windows[0]),
              let data = try? JSONEncoder().encode(lines)
        else { return ("malformed", nil) }
        return ("read", String(data: data, encoding: .utf8))
    }

    static func openPermissionSettings() {
        // Explicitly chosen by the user, not done at startup or in a timer.
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }
}

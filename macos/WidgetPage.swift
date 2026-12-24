import Foundation

enum WidgetSize: String, Codable, CaseIterable {
    case small, medium, large
}

struct WidgetPage: Codable {
    var provider: String? = nil
    var layout: Arrangement = .rings
    var featured: String? = nil

    private static var file: URL? { Snapshot.directory?.appendingPathComponent("widget-view.json") }

    static func load() -> [WidgetSize: WidgetPage] {
        guard let file, let data = try? Data(contentsOf: file) else { return [:] }
        return (try? JSONDecoder().decode([WidgetSize: WidgetPage].self, from: data)) ?? [:]
    }

    static func apply(_ url: URL) throws -> Bool {
        let path = Array(url.pathComponents.dropFirst())
        guard path.count >= 2, let size = WidgetSize(rawValue: path[0]), let file else { return false }
        var pages = load()
        var page = pages[size] ?? WidgetPage()
        switch path[1] {
        case "details":
            guard path.count == 3, ["codex", "claude", "antigravity"].contains(path[2]) else { return false }
            page.provider = page.provider == path[2] ? nil : path[2]
        case "overview": page.provider = nil
        case "layout":
            guard path.count == 3, let layout = Arrangement(rawValue: path[2]) else { return false }
            if layout == .spotlight, let provider = page.provider { page.featured = provider }
            page.layout = layout
        default: return false
        }
        pages[size] = page
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(pages).write(to: file, options: .atomic)
        return true
    }
}

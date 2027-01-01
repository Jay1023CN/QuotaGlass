// Compile with all top-level macos/*.swift except main.swift, then run with
// output directory and repository CHANGELOG.md. This never opens a window.
import AppKit

@main struct UpdateLetterRender {
    static func main() throws {
        let arguments = CommandLine.arguments
        guard (3...5).contains(arguments.count) else { throw CocoaError(.fileReadInvalidFileName) }
        _ = NSApplication.shared
        NSApp.setActivationPolicy(.prohibited)
        let markdown = try String(contentsOfFile: arguments[2], encoding: .utf8)
        let version = arguments.count > 3 ? arguments[3] : "2027.0101.1"
        let parts = version.split(separator: ".")
        guard parts.count == 3, let serial = UInt32(parts[2]), serial < UInt32.max else { throw CocoaError(.fileReadCorruptFile) }
        let offered = arguments.count > 4 ? arguments[4] : "\(parts[0]).\(parts[1]).\(serial + 1)"
        guard let installedVersion = ReleaseVersion(version), let offeredVersion = ReleaseVersion(offered),
              offeredVersion > installedVersion else { throw CocoaError(.fileReadCorruptFile) }
        guard let notes = ReleaseMetadata.notes(in: markdown, for: version) else { throw CocoaError(.fileReadCorruptFile) }
        try UpdateDialog.renderFixtures(to: URL(fileURLWithPath: arguments[1]), notes: notes, version: version, offered: offered)
    }
}

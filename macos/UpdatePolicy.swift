import Foundation

struct UpdateRelease: Decodable {
    struct Asset: Decodable { let id: Int; let name: String; let digest: String? }
    let tag_name: String; let body: String?; let assets: [Asset]; let draft: Bool; let prerelease: Bool
    var components: [Int]? {
        guard tag_name.range(of: #"^macos-v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$"#, options: .regularExpression) != nil else { return nil }
        let numbers = tag_name.dropFirst(7).split(separator: ".").compactMap { Int($0) }
        return numbers.count == 3 ? numbers : nil
    }
    var version: String { String(tag_name.dropFirst(7)) }
    func asset(named name: String) -> Asset? {
        let matches = assets.filter { $0.name == name }
        guard matches.count == 1, let asset = matches.first, let digest = asset.digest,
              digest.range(of: #"^sha256:[0-9a-fA-F]{64}$"#, options: .regularExpression) != nil else { return nil }
        return asset
    }
}
enum UpdatePolicy {
    static func shouldOffer(version: String, ignoredVersion: String?, manual: Bool) -> Bool {
        manual || ignoredVersion != version
    }
    static func canInstallWithoutConfirmation(publisherVerified: Bool, automaticInstallEnabled: Bool) -> Bool {
        publisherVerified && automaticInstallEnabled
    }
    static func latest(_ releases: [UpdateRelease], assetName: String, installed: String) -> UpdateRelease? {
        guard let parts = version(installed) else { return nil }
        return releases.filter { release in
            guard !release.draft, !release.prerelease, release.asset(named: assetName) != nil, let candidate = release.components else { return false }
            return parts.lexicographicallyPrecedes(candidate)
        }.max { $0.components!.lexicographicallyPrecedes($1.components!) }
    }
    static func version(_ version: String) -> [Int]? {
        guard version.range(of: #"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$"#, options: .regularExpression) != nil else { return nil }
        let parts = version.split(separator: ".").compactMap { Int($0) }
        return parts.count == 3 ? parts : nil
    }
}

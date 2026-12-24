import Foundation

@main enum PolicyTests {
    static func main() throws {
        let name = "QuotaGlass-macos-arm64.zip"
        let good = "sha256:" + String(repeating: "a", count: 64)
        func entry(_ tag: String, assets: [[String: Any]]? = nil, draft: Bool = false, pre: Bool = false) -> [String: Any] {
            ["tag_name": tag, "body": "中文更新", "draft": draft, "prerelease": pre, "assets": assets ?? [["id": 42, "name": name, "digest": good]]]
        }
        let invalid = [entry("macos-v100.0.0", assets: [["id": 1, "name": "QuotaGlass-macOS-arm64.zip", "digest": good]]), entry("v99.0.0"), entry("windows-v99.0.0"), entry("macos-v99.0.0-beta"), entry("macos-v01.0.0"), entry("macos-v99.0.0", draft: true), entry("macos-v98.0.0", pre: true), entry("macos-v97.0.0", assets: [["id": 1, "name": "QuotaGlass-macos-x64.zip", "digest": good]]), entry("macos-v96.0.0", assets: [["id": 1, "name": name, "digest": "sha256:abcd"]]), entry("macos-v95.0.0", assets: [["id": 1, "name": name, "digest": good], ["id": 2, "name": name, "digest": good]])]
        let fixtures = invalid + [entry("macos-v0.5.0"), entry("macos-v0.10.0"), entry("macos-v0.9.9")]
        let releases = try JSONDecoder().decode([UpdateRelease].self, from: JSONSerialization.data(withJSONObject: fixtures))
        precondition(UpdatePolicy.latest(releases, assetName: name, installed: "0.5.0")?.version == "0.10.0")
        precondition(UpdatePolicy.latest(releases, assetName: name, installed: "0.10.0") == nil)
        precondition(UpdatePolicy.latest(releases, assetName: name, installed: "0.5.0.0") == nil)
        precondition(UpdatePolicy.latest(releases, assetName: "QuotaGlass-macos-x64.zip", installed: "0.5.0")?.version == "97.0.0")
        precondition(UpdatePolicy.shouldOffer(version: "0.5.3", ignoredVersion: nil, manual: false))
        precondition(!UpdatePolicy.shouldOffer(version: "0.5.3", ignoredVersion: "0.5.3", manual: false))
        precondition(UpdatePolicy.shouldOffer(version: "0.5.3", ignoredVersion: "0.5.3", manual: true))
        precondition(UpdatePolicy.shouldOffer(version: "0.5.4", ignoredVersion: "0.5.3", manual: false))
        for trusted in [false, true] {
            for automatic in [false, true] {
                precondition(UpdatePolicy.canInstallWithoutConfirmation(publisherVerified: trusted, automaticInstallEnabled: automatic) == (trusted && automatic))
            }
        }
        print("Mac release policy: all assertions passed")
    }
}

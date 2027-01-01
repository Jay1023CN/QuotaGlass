// swiftc macos/Motion.swift macos/ReleasePages.swift macos/tests/menu_motion.swift -o /tmp/quotaglass-menu-motion && /tmp/quotaglass-menu-motion
import Foundation
import CoreGraphics

@main struct MenuMotionTest {
    static func main() {
        // Independent quick clicks are not delayed; only a double click that crossed
        // a new page is suppressed.
        precondition(MenuInteraction.acceptsClick(count: 1, age: 0.01))
        precondition(!MenuInteraction.acceptsClick(count: 2, age: 0.01))
        precondition(MenuInteraction.acceptsClick(count: 2, age: 0.31))

        // Deep blue is an ordinary default, even while following providers.
        precondition(MenuInteraction.lit(follows: true, opened: nil, selected: nil) == nil)
        precondition(MenuInteraction.lit(follows: true, opened: "gemini", selected: nil) == "gemini")
        precondition(MenuInteraction.lit(follows: false, opened: "gemini", selected: nil) == nil)
        precondition(MenuInteraction.lit(follows: false, opened: "codex", selected: "claude") == "claude")

        // Reverse at 50/100/200ms, 60 and 120Hz. No teleport, no out-of-range alpha,
        // and all finite visibility animations terminate.
        for rate in [60.0, 120.0] {
            let dt = 1 / rate
            for dwell in [0.05, 0.10, 0.20] {
                var progress = Spring(0, speed: 38)
                progress.target = 1
                for _ in 0..<Int(dwell * rate) {
                    MenuInteraction.advanceVisibility(&progress, elapsed: dt)
                    precondition((0...1).contains(progress.value))
                }
                let before = progress.value
                progress.target = 0
                precondition(progress.value == before)
                for _ in 0..<Int(rate) {
                    MenuInteraction.advanceVisibility(&progress, elapsed: dt)
                    precondition((0...1).contains(progress.value))
                }
                precondition(progress.isResting && progress.value == 0)
            }
        }
        // Actual click, edge flipping, menu-bar safe area, and page growth.
        let screen = CGRect(x: -1200, y: 50, width: 1200, height: 800)
        let menu = CGSize(width: 256, height: 600)
        let center = MenuAnchor(pointer: CGPoint(x: -700, y: 630), size: menu, room: screen, forceDown: false)
        precondition(center.x == -700 && center.y == 630 && !center.opensUp)
        precondition(center.top(for: 400) == 630)
        precondition(center.top(for: 600) == 650) // clamp only when the larger page needs it
        let lowerRight = MenuAnchor(pointer: CGPoint(x: -10, y: 70), size: menu, room: screen, forceDown: false)
        precondition(lowerRight.x == -266 && lowerRight.opensUp)
        precondition(lowerRight.top(for: 400) == 470)
        let bar = MenuAnchor(pointer: CGPoint(x: -10, y: 900), size: menu, room: screen, forceDown: true)
        precondition(bar.x == -266 && !bar.opensUp && bar.top(for: 400) == 850)
        let short = CGRect(x: 0, y: 45, width: 600, height: 400)
        let clamped = MenuAnchor(pointer: CGPoint(x: 599, y: 46), size: menu, room: short, forceDown: false)
        for height in [100.0, 400.0, 600.0] {
            for progress in [0.0, 0.3, 0.8, 1.0] {
                let top = clamped.animatedTop(for: height, progress: progress)
                precondition(top <= short.maxY && top - min(height, short.height) >= short.minY)
            }
        }

        // Release selection is platform-specific, ordered numerically, strict on
        // digest and draft status. Notes must match the actual installed tag.
        let mac = "QuotaGlass-macOS-arm64.zip", win = "QuotaGlass-Windows.zip"
        let digest = "sha256:" + String(repeating: "a", count: 64)
        func release(_ version: String, _ asset: String, _ hash: String? = nil, draft: Bool = false, pre: Bool = false) -> ReleaseMetadata {
            ReleaseMetadata(tag_name: "v" + version, assets: [.init(name: asset, digest: hash)],
                            draft: draft, prerelease: pre, body: "# " + version)
        }
        let current = release("2027.0101.1", mac, digest)
        let good = release("2027.0101.10", mac, digest)
        let offers = [current, release("2027.0101.9", mac, digest), good, release("2027.0102.1", win, digest),
                      release("2027.0103.1", mac), release("2027.0104.1", mac, digest, draft: true),
                      release("2027.0105.1", mac, digest, pre: true)]
        precondition(ReleaseMetadata.newest(in: offers, after: ReleaseVersion(current.version)!, asset: mac)?.version == good.version)
        precondition(ReleaseMetadata.newest(in: offers, after: ReleaseVersion(current.version)!, asset: mac, refused: good.version)?.version == "2027.0101.9")
        precondition(good.notes(for: current.version) == nil)
        precondition(current.notes(for: current.version) == "# " + current.version)
        let all = "# 更新日志\n\n## 2027.0101.10（仅 Windows）\n- 十\n\n## 2027.0101.1（macOS / Windows）\n- 一\n\n## 0.6.23\n- 旧\n"
        precondition(ReleaseMetadata.notes(in: all, for: "2027.0101.1") == "- 一")
        precondition(ReleaseMetadata.notes(in: all, for: "2027.0101.10") == "- 十")
        precondition(ReleaseMetadata.notes(in: all, for: "2027.0101.2") == nil)
        let parsed = ReleaseLetterItem.parse("- **标题**：正文**不能加粗**。\n- 普通段落。\n  后续内容。")
        precondition(parsed == [.init(title: "标题", body: "正文不能加粗。"), .init(title: nil, body: "普通段落。\n后续内容。")])
        precondition(ReleaseLetterItem.parse("- **标题**，正文。") == [.init(title: "标题", body: "正文。")])
        precondition(ReleaseLetterItem.dateLabel("2027.0101.1") == "2027年1月1日")
        precondition(ReleaseLetterItem.dateLabel("0.6.23") == nil)
        precondition(ReleaseMetadata.matchesExpected("2027.0101.2", nil))
        precondition(ReleaseMetadata.matchesExpected("2027.0101.2", "2027.0101.2"))
        precondition(!ReleaseMetadata.matchesExpected("2027.0101.2", "2027.0101.3"))
        precondition(!ReleaseMetadata.matchesExpected(nil, "2027.0101.3"))
        print("PASS: menu input, deep backdrop-follow, bounded reversal at 60/120 Hz, platform-specific update and exact-tag notes")
    }
}

# 节日图案与 README 图的画稿

图案每层写成 `[颜色, 线宽, 路径]`，路径只用 `M L C Z` 和椭圆 `O`。改完 `festivals.js` 运行 `node build.js`，两端的 `windows/src/drawings.txt` 和 `macos/Drawings.swift` 会一起更新；`npm test` 会检查有没有漏跑。

- `festivals.js` 选中的 14 个节日；`candidates.js` 第一轮的全部方案。
- `node full.js ./festivals out.png` 看整圈，`node zoom.js ./festivals out.png` 放大看曲线，`node gate.js ./festivals` 量实际大小下的清晰度、细线和重心，`node page.js` 出 README 各图和 830、390 宽的整页预览。
- 出图要全彩，压到 256 色会有色带。
- 需要 Playwright；README 图另需 `npm i @fontsource-variable/noto-sans-sc @fontsource-variable/manrope`。
- `card.png` 是 v2026.1230.3 的 Windows 原生渲染，示例额度。

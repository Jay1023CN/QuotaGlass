# 节日图案与 README 图

## 节日图案

`festivals.js` 是 14 个节日的画稿。每层写成 `[颜色, 线宽, 路径]`，路径只用 `M L C Z` 和椭圆 `O`。

改完运行 `node build.js`，两端的 `windows/src/drawings.txt` 和 `macos/Drawings.swift` 会一起更新，`npm test` 检查有没有漏跑。

- `node full.js ./festivals out.png` 看整圈，`node zoom.js ./festivals out.png` 放大看曲线。
- `node gate.js ./festivals` 量实际大小下的清晰度、细线和重心。
- `candidates.js` 是第一轮的全部方案。

## Mac 图标

`node icon.js out && python3 icon.py out` 重出 `macos/icons/app.icns`（先建好 `out` 文件夹，另需 `imagequant`）。压到 256 色并加抖动，省体积；改完放大看渐变有没有色带。

## README 图

`node page.js && python3 encode.py` 重出中英文头图、章节标题、下载按钮和节日图。

- 卡片和表盘是应用自己的渲染，来自 Windows 工作流的 `gallery-large`：`card.webp` 是平时，`renders/` 是 12 个节日。界面改版后要换掉。
- 出图要全彩，压到 256 色会有色带。要读的字在手机上不小于 12 像素。

需要 Playwright、Pillow，以及 `npm i @fontsource-variable/noto-sans-sc @fontsource-variable/manrope`。

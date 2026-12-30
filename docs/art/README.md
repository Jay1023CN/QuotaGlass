# 节日图案与 README 图的画稿

还没有放进应用。图案每层写成 `[颜色, 线宽, 路径]`，路径只用 `M L C Z` 和椭圆 `O`，两端可以直接照抄。

- `festivals.js` 选中的 14 个节日；`candidates.js` 第一轮的全部方案。
- `node full.js ./festivals out.png` 看整圈，`node zoom.js ./festivals out.png` 放大看曲线，`node page.js 2` 出 README 整页。
- 需要 Playwright；README 图另需 `npm i @fontsource-variable/noto-sans-sc @fontsource-variable/manrope`。
- `card.png` 是 v2026.1230.3 的 Windows 原生渲染，示例额度。

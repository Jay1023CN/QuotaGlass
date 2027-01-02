<h1 align="center">QuotaGlass</h1>

<p align="center">
  <a href="https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-Windows-x64.exe"><img src="docs/readme/download-windows.webp" width="270" alt="下载 Windows 版"></a>
  <a href="https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-macOS-arm64.zip"><img src="docs/readme/download-macos.webp" width="270" alt="下载 macOS 版"></a>
</p>

<p align="center"><sub>macOS v2027.0102.2 · Windows v2027.0102.2</sub></p>

<p align="center">简体中文 · <a href="README.en.md">English</a> · <a href="https://github.com/Jay1023CN/QuotaGlass/releases">所有版本</a> · <a href="LICENSE">MIT</a></p>

<p align="center"><img src="docs/readme/poster.webp" width="720" alt="QuotaGlass 宣传图：点开的卡片，今天能用多少，撑不撑得到重置，Codex 重置有预告；Mac 安装包 0.4 MB，Windows 安装包 1.4 MB，Windows 内存占用 5 MB"><br><sub>v2026.1231.6 绘图代码渲染，示例额度；字体为宣传图专用</sub></p>

读取 Codex、Claude Code 和 Antigravity 的 5 小时与 7 天额度，双端也支持独立的 Gemini 额度。点开表盘看明细，用完收起，不必切换各家客户端。只显示实际读到的额度，预测用量与供应商给出的额度分开。

<a name="install"></a>

<p><img src="docs/readme/section-1.webp" width="100%" alt="1 下载安装"></p>

| 平台 | 安装包 | 运行条件 |
|---|---|---|
| macOS | [v2027.0102.2 · ZIP](https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-macOS-arm64.zip) | Apple 芯片，macOS 14+，[Node.js](https://nodejs.org/) 20+ |
| Windows | [v2027.0102.2 · EXE](https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-Windows-x64.exe) | Windows 10/11 x64；无须 Node.js 或 .NET |

**macOS：** 解压后将 `QuotaGlass.app` 放入“应用程序”并打开。应用未经过苹果公证，请先确认下载来源；首次打开如被拦截，可在“系统设置 → 隐私与安全性”选择“仍要打开”。

**Windows：** 无须安装，将 EXE 放在有写入权限的文件夹中并运行。应用未签名；遇到 SmartScreen 提示时，确认文件来自本仓库后选择“更多信息 → 仍要运行”。

**更新：** 默认每 12 小时检查新版，后台下载并校验，卡片空闲一分钟后替换；启动失败时回滚。右键菜单的“更多设置”里可以马上检查，也可以关掉自动更新。

<details>
<summary>Windows 卸载</summary>

 右键菜单“更多设置”里关掉“开机自动启动”，再点“退出 QuotaGlass”，然后删掉这个 exe 和 `%LOCALAPPDATA%\QuotaGlass` 文件夹。接上过 Claude Code 的话，再从 `%USERPROFILE%\.claude\settings.json` 里移除 QuotaGlass 的 `statusLine` 接入设置，不要删除其他自定义配置。

</details>

<a name="connect"></a>

<p><img src="docs/readme/section-2.webp" width="100%" alt="2 首次接入"></p>

| 服务 | 接入方式 |
|---|---|
| Codex | 使用本机会话日志；无新读数时保留官方桌面版运行（Windows 需 Microsoft Store 版） |
| Claude Code | macOS 运行 `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs`；Windows 右键进入“更多设置”连接状态栏 |
| Antigravity | 保持本机桌面版运行即可，也支持 CLI 或已有兼容快照 |
| Gemini | Mac：“更多设置”开启“读取 Gemini 额度”，授权辅助功能；Windows：直接打开中文版客户端的“设置 → 用量限额”，再刷新卡片（F5）。 |

表盘没有可靠额度时不会编造数值。[查看详细来源与限制](#sources)。

<a name="use"></a>

<p><img src="docs/readme/section-3.webp" width="100%" alt="3 日常使用"></p>

<p align="center"><img src="docs/readme/macos-detail.webp" width="680" alt="macOS 版点开表盘后的额度明细"><br><sub>macOS 真实截图，示例额度</sub></p>

每家一个表盘。亮着的刻度是剩余额度，外圈是 7 天，内圈是 5 小时；只有一个周期时只显示一圈。中间的大数字取最紧的额度，下面是重置倒计时。剩余不超过 10% 会变红。

- **下次重置：** 卡片底部最多显示两条可信的待恢复时间；空间不足时优先保留最近一条。没有有效时间时自动隐藏。
- **今日计划线：** 每日首次真实周额度按有效重置前剩余的 24 小时份数均分，通常固定当天计划；重置、读数更正或有效公告变化时可能重算。低于保留线会提示超计划。
- **重置时预计剩余：** 周额度按实际周期日均消耗估算，5 小时额度使用短期预测。预测不是供应商承诺。

卡片最多显示三家。四家都有有效读数时，右键选择“更多设置 → 四家同时连接时隐藏”可以选隐藏哪一家，默认隐藏 Claude。只剩三家或更少时，有读数的都会显示。Mac 的“查看隐藏额度”可临时在菜单栏卡片打开隐藏表盘，不改变桌面选择。

额度突然变多时，菜单栏图标（Windows 是任务栏旁的小胶囊）会展开一句话告诉你原因。7 天额度重置，刻度会飞出来撒花。

<details>
<summary>操作速查与布局</summary>

| 操作 | 效果 |
|---|---|
| 点击表盘 | 原地展开明细：重置倒计时、周期日均消耗、重置时预计剩余、今日可用量和已持有重置券 |
| 左右拖表盘 | 调整顺序；最左表盘可成为大表盘 |
| 拖下边缘或点底部圆点 | 切换整圆、半圆及其他可选布局 |
| 拖空白处 / 拖角 | 移动 / 缩放；Windows 靠屏幕右边时拖左下角 |
| Esc / 右键 | 取消拖动 / 打开设置、刷新及更新 |

Mac 可与系统小组件及屏幕边缘对齐；Windows 只在工作区边缘附近吸附。按住 Command（Windows 为 Ctrl）可跳过对齐。额度紧张时明细可能提示其他有新鲜且充足额度的提供者，不会自动切换。

只要屏幕放得下，右键菜单就弹在卡片旁边，不盖住它。排版、背景、大小、放在桌面上和不被挡住都在第一页，点一下马上生效；换样子时菜单不关，可以接着试。玻璃在“更多设置”（Windows 在“更多外观”，那里还有配色和字体）。

![半圆排版和一大两小排版](docs/layouts.webp)

整张卡片的颜色在右键菜单第一页的“背景”里选：紫色（Mac 默认）、蓝色（Windows 默认）、橙色、深蓝。Windows 另有樱雾主题。打开“点开哪家换哪家的颜色”，收起后颜色也留着。

![紫色背景和深蓝背景](docs/backgrounds.webp)

</details>

<details>
<summary>动态演示</summary>

![真实 macOS 录制：点开明细、切换三种排版、摇一摇卡片](docs/card.webp)

（示例额度，真实界面录制。）

</details>

<details>
<summary>Windows 外观、个人主题与透明表盘</summary>

![较早 Windows 版本的展开卡片（示例额度）](docs/windows.webp)

<p align="center"><img src="docs/readme/windows-v0619-menu.png" width="236" alt="Windows v0.6.19 圆角右键菜单"><br><sub>Windows v0.6.19 原生发布版菜单 · 演示状态</sub></p>

**个人主题（仅 Windows）**：右键打开“更多外观 → 配色方案”，可选 7 套预设。也可以单独调整各家表盘的颜色、更改数字字号和颜色，或在“更多外观”中打开“桌面只显示圆环和数字”让背景透明。在“更多外观 → 配色方案 → 保存当前外观到”里最多保存 3 套个人主题。点选已保存的主题即可恢复，卡片位置、大小和排列不变。

</details>

<a name="festivals"></a>

<p><img src="docs/readme/section-4.webp" width="100%" alt="4 节日表盘"></p>

到了这一天，表盘自己换装，一共 23 个。快速左右摇晃卡片，挂着的小东西会飞起来。

<p align="center"><img src="docs/readme/festivals.webp" width="100%" alt="春节、除夕、元宵、端午、中秋、国庆、冬至、元旦、儿童节、母亲节、父亲节、感恩节的表盘"><br><sub>Windows 原生渲染，示例额度</sub></p>

<a name="sources"></a>

<p><img src="docs/readme/section-5.webp" width="100%" alt="5 来源与隐私"></p>

| | 来源 |
|---|---|
| **Codex** | 最近 6 小时的本机会话日志。Mac 和 Windows 上若没有刚读取的本地额度，会通过正在运行的官方 ChatGPT/Codex 桌面版读取账户现有额度（Windows 需 Microsoft Store 版），每分钟最多查询一次，不发起模型任务；读取失败保留旧读数及时间。也可在数据目录提供含 `observedAt` 和 `rateLimits` 的 `codex-status.json`，其中的 `rateLimitResetCredits` 只用于提醒 |
| **Claude Code** | 本机桌面缓存和状态栏。Mac 上运行 `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs`，Windows 上在右键菜单“更多设置”点“接上 Claude Code 状态栏”。先备份设置，保留已有的自定义状态栏 |
| **Antigravity** | 正在运行的桌面版、本机 CLI 状态栏和 `~/.usage/agy_quota_cache.json` 共用一个表盘。只显示 **Gemini Models** 额度池的最新有效读数，缺组时不使用 Claude/GPT 池替代 |
| **重置公告** | 从 AIHOT 获取 [Codex](https://aihot.news/codex-reset)、[Claude](https://aihot.news/claude-reset)、[Antigravity](https://aihot.news/antigravity-reset) 公告。推算时段按设备本地时间显示。Codex 预告与 [Codex Reset](https://codex-reset.com/zh/) 的原帖一致时才可调整条件计划，余额以账户为准 |

<details>
<summary>CLI、快照与缓存设置</summary>

Antigravity 只用桌面版就够了。想接入 CLI 状态栏，Mac 上运行 `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs --antigravity`，Windows 在 EXE 所在目录的 PowerShell 运行 `.\QuotaGlass-Windows-x64.exe --connect-antigravity`。桌面版开着时，每次刷新都会问它，包括右键“刷新额度”。

Codex、Claude Code 和 Antigravity 都能读取已有的 `~/.usage/quota_snapshot.json`。旧读数变暗，到期后隐藏。Codex 最多读取 12 个近期日志，每个最多读取末尾 512 KiB。

</details>

### Gemini（macOS / Windows）

Gemini 的 5 小时和 7 天额度共用一个独立表盘，与 Antigravity 里的 Gemini 模型分开。

**Mac：** 在 QuotaGlass 右键 → 更多设置开启“读取 Gemini 额度”，点“打开辅助功能设置”，在系统设置中手动允许 QuotaGlass。保持 macOS 15+ 的中文版 Gemini 官方桌面客户端的“设置 → 用量限额”打开，在 Gemini 点“重新加载”以取得新数据，再刷新 QuotaGlass。只读取该独立设置窗，不打开聊天、不读取对话内容、不发模型请求、不操作 AI 点数，也不会自动弹出授权；关闭设置窗后只沿用未过期的本地读数并标记为旧数据。Gemini 用量页的更新时间决定数据新鲜度，重复读取不会刷新时间戳。

**Windows：** 请保持安装在 `%LOCALAPPDATA%\Google\Gemini\` 下的中文版 Gemini 桌面客户端运行。QuotaGlass 通过 PowerShell 和 Windows UI 自动化读取“用量周期”中的两项数据，浏览器和 CLI 不适用。

最稳妥的做法是先在 Gemini 打开“设置 → 用量限额”，再在 QuotaGlass 点“刷新额度”（F5）。启动或手动刷新时，QuotaGlass 也可能从空闲的聊天页打开用量页，再尝试返回。检测到草稿、附件、正在生成回复或找不到返回链接时，会跳过自动跳转。定时刷新和唤醒只沿用未过期的读数，保留原读取时间。

### 隐私

- 不发送提示词，不收集使用数据。Codex 账户额度查询只临时启动已运行的官方桌面版所带的 app-server，不发起聊天或模型任务；如不希望使用，可设置 `QUOTAGLASS_DISABLE_CODEX_RPC=1`。
- Antigravity 额度查询发送到正在运行的桌面版（`127.0.0.1`）；Codex 额度查询通过官方 app-server 的本地标准输入/输出接口。两者本身可能向供应商更新账户数据。
- 自己联网只做两件事：每 5 分钟左右从 AIHOT 和 Codex Reset 检查三家的重置公告，和到 GitHub 看新版。设置环境变量 `QUOTAGLASS_DISABLE_RESET_FEED=1` 可以关掉公告。
- 第三方公告不等于个人账号已重置；有效的 Codex 提前重置公告可影响计划与预计时间，不会修改余额；已持有的重置券不会提前计入或自动兑换。
- 额度记录留在本机：Mac 在 `~/Library/Application Support/QuotaGlass`，Windows 在 `%LOCALAPPDATA%\QuotaGlass`，历史只留半天。

## 资源占用

| | 安装包 | 内存 | 静止时的 CPU |
|---|---|---|---|
| **Mac** | 约 0.50 MB | 约 19 MB | 接近 0% |
| **Windows** | 约 1.47 MB | 3 到 6 MB | 0% |

安装包大小取当前发布文件（十进制 MB）；运行占用为历史测量值，Mac 来自一台 Mac mini，Windows 来自旧版在 Windows Server 2025 上的测试。动画时可能更高，不代表所有设备。

## 还没测过

- Intel 芯片的 Mac 没有安装包。
- macOS 26 以前的系统没有新的玻璃材质，会用普通毛玻璃，这个样子还没有在真机上看过。
- Windows 版在 GitHub 的 Windows Server 2025 上用示例额度测试过，并已在真实 Windows 和 Mac 桌面验证登录后的 Codex 账户额度读取。更多 Windows 10、11 配置、多块显示器及真实登录的 Antigravity 尚未完整验证。

遇到问题可[提交 Issue](https://github.com/Jay1023CN/QuotaGlass/issues)，请附系统版本和复现步骤，不要上传会话日志或账户凭证。

## 自己编译

<details>
<summary>编译指令与测试场景</summary>

```bash
./macos/build.sh                                         # Mac，需要 macOS 26 SDK
cd windows && cargo build --locked --release --bin QuotaGlass   # Windows
npm test                                                 # 额度规则的测试，没有依赖
```

`node tests/scenarios.mjs <文件夹>` 会写出每一种额度情况，用 `QuotaGlass --state <文件>` 打开，不碰真实数据。

开发前可查阅[产品范围](docs/PRODUCT.md)、[外观与动效规范](docs/DESIGN.md)和[设计决策记录](docs/decisions/)。各版本改动见[更新日志](CHANGELOG.md)。

</details>

## 参考与许可

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)、[Claude Code 状态栏](https://code.claude.com/docs/en/statusline)、[Antigravity 用量命令](https://antigravity.google/docs/cli/commands/usage/)、[usage 的 JSON 格式](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status)（独立的 AGPL 工具）
- 参考过思路、没有使用代码：[usage-planner](https://github.com/ItsOdeLeo/usage-planner)、[RunoutBar](https://github.com/RobinVivant/RunoutBar)、[Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor)

QuotaGlass 的代码用 MIT 许可。这是个人项目，和 OpenAI、Anthropic、Google 没有关系，各家标志归各自所有。标志的 SVG 来自 [Lobe Icons](https://github.com/lobehub/lobe-icons)（MIT）。

如果 QuotaGlass 对你有帮助，欢迎在 [爱发电](https://afdian.com/a/JAY1023) 自愿支持后续维护。软件保持免费开源，感谢每一位使用者和贡献者。
---

<p align="center">简体中文 · <a href="README.en.md">English</a> · <a href="https://github.com/Jay1023CN/QuotaGlass/releases">所有版本</a></p>

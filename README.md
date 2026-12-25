# QuotaGlass

**放在桌面上的一张玻璃卡片，告诉你 Codex、Claude Code 和 Antigravity 还剩多少额度、多久后重置、今天用多少合适。** 支持 Mac 和 Windows。[English](README.en.md)

![点开明细、切换三种排版、摇一摇卡片](docs/card.webp)

（真实 macOS 上录制，额度是示例数字。）

## 下载

到 [Releases](https://github.com/Jay1023CN/QuotaGlass/releases/latest) 下载最新版。

| | 文件 | 需要 |
|---|---|---|
| **Mac** | `QuotaGlass-macOS-arm64.zip` | Apple 芯片，macOS 14 以上，[Node.js](https://nodejs.org/) 20 以上 |
| **Windows** | `QuotaGlass-Windows-x64.exe` | Windows 10 或 11，64 位 |

**Mac 第一次打开：** 解压后把 QuotaGlass 拖进“应用程序”，双击打开。应用没有经过苹果公证，系统会拦一次：到“系统设置 → 隐私与安全性”，点“仍要打开”。

**Windows 第一次打开：** 双击就能运行，不用安装。不需要 Node.js 或 .NET。应用没有签名，如果出现蓝色的 SmartScreen 提示，点“更多信息 → 仍要运行”。放在一个你能写入的文件夹里，它才能自己更新。

之后不用管更新：每 12 小时看一次有没有新版，在后台下载并校验，等卡片空闲一分钟才换上。新版打不开会自动退回旧版。想马上更新，右键点“立即更新”。右键菜单也可以关掉自动更新。

**Windows 上卸载：** 右键菜单里关掉“开机自动启动”，再点“退出 QuotaGlass”，然后删掉这个 exe 和 `%LOCALAPPDATA%\QuotaGlass` 文件夹。接上过 Claude Code 的话，再从 `%USERPROFILE%\.claude\settings.json` 里删掉 `statusLine` 这一项。

## 怎么看

每家一个表盘。外圈是 7 天额度，内圈是 5 小时额度，亮着的刻度就是还剩的部分。中间的大数字是最紧的那一个，下面写着多久后重置。剩 10% 以下会变红。

## 怎么用

所有操作都在卡片上：

- **点表盘**，明细在原地展开：每个额度的倒计时、按现在的速度能用多久、够不够用到重置、今天建议最多再用多少、手里的重置券。
- **左右拖表盘**换顺序，拖到最左边让它变成最大的一个。
- **拖下边缘**在整圆和半圆之间切换，也可以点底部的三个小圆点。
- **拖右下角**改大小（Windows 上卡片靠屏幕右边时，拖左下角），**拖空白处**移动卡片。Mac 上靠近日历、天气这些系统小组件，会出现落点的轮廓，松手就滑进去，间距和系统的一样；Windows 上对齐屏幕边缘。按住 Command（Windows 是 Ctrl）就不对齐。
- **按 Esc**，拖到一半的操作会退回去。
- **右键**打开菜单：刷新、大小、背景、玻璃、更新，以及开机后自动打开。

![半圆排版和一大两小排版](docs/layouts.webp)

卡片平时就是蓝到紫的光。点开 Codex 或 Claude，整张换成那一家的颜色，收起就回来。背景有两种，暖色和深蓝，在右键菜单里换；深蓝不跟着变色：

![暖色背景和深蓝背景](docs/backgrounds.webp)

Windows 上是同一张卡片：

![Windows 上展开明细的卡片](docs/windows.webp)

额度突然变多时，菜单栏图标（Windows 是任务栏旁的小胶囊）会展开一句话告诉你原因。7 天额度重置，刻度会飞出来撒花。

## 彩蛋

有些日子，圆环会自己打扮一下。还有一个每天都能玩：拿住卡片，左右快速晃几下。

![圣诞、春节、万圣节和情人节的圆环](docs/festivals.webp)

## 额度从哪里来

| | 来源 |
|---|---|
| **Codex** | 本机已登录的 Codex 命令行。重置券只计数，不会替你使用 |
| **Claude Code** | 官方状态栏。Mac 上运行 `node src/connect-claude.mjs`，Windows 上在右键菜单点“接上 Claude Code 状态栏”。先备份设置，已有的状态栏不会被替换 |
| **Antigravity** | 本机已登录的 `agy usage --json` |
| **重置公告** | [codex-resets.com](https://codex-resets.com/)、[claude-reset.com](https://claude-reset.com/)、[antigravity-resets.com](https://antigravity-resets.com/)，都是第三方网站，只用来提醒 |

官方来源暂时没有回应时，用这台电脑上已有的记录：Codex 的会话日志、Claude 桌面版缓存的用量，以及另外安装的 [usage](https://github.com/aqua5230/usage) 工具。明细里会写这个数字是多久以前的，太旧的会变暗。读不到就显示一条横线，不会编一个数字。

## 隐私

- 不发送提示词，不收集使用数据，没有账号，也没有服务器。
- 自己联网只做两件事：看三个重置公告网站，和到 GitHub 看新版。设置环境变量 `QUOTAGLASS_DISABLE_RESET_FEED=1` 可以关掉公告。Codex 和 Antigravity 的额度由它们自己的命令行向官方查询。
- 额度记录留在本机：Mac 在 `~/Library/Application Support/QuotaGlass`，Windows 在 `%LOCALAPPDATA%\QuotaGlass`，历史只留半天。

## 占用

| | 安装包 | 内存 | 静止时的 CPU |
|---|---|---|---|
| **Mac** | 约 0.2 MB | 约 19 MB | 接近 0% |
| **Windows** | 约 1.5 MB | 3 到 6 MB | 0% |

Mac 的数字来自一台 Mac mini，Windows 的来自 GitHub 的 Windows Server 2025。动画播放时会高一些。

## 还没测过

- Intel 芯片的 Mac 没有安装包。
- macOS 26 以前的系统没有新的玻璃材质，会用普通毛玻璃，这个样子还没有在真机上看过。
- Windows 版在 GitHub 的 Windows Server 2025 上测过，用的是示例额度。普通的 Windows 10、11、多块显示器，以及真实登录的 Codex 和 Antigravity 还没有。

遇到问题欢迎[告诉我](https://github.com/Jay1023CN/QuotaGlass/issues)。

## 自己编译

```bash
./macos/build.sh                                         # Mac，需要 macOS 26 SDK
cd windows && cargo build --locked --release --bin QuotaGlass   # Windows
npm test                                                 # 额度规则的测试，没有依赖
```

`node tests/scenarios.mjs <文件夹>` 会写出每一种额度情况，用 `QuotaGlass --state <文件>` 打开，不碰真实数据。外观和动效的规则在 [DESIGN.md](DESIGN.md)，每一版改了什么在 [CHANGELOG.md](CHANGELOG.md)。

## 参考与许可

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)、[Claude Code 状态栏](https://code.claude.com/docs/en/statusline)、[Antigravity 用量命令](https://antigravity.google/docs/cli/commands/usage/)、[usage 的 JSON 格式](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status)（独立的 AGPL 工具）
- 参考过思路、没有使用代码：[usage-planner](https://github.com/ItsOdeLeo/usage-planner)、[RunoutBar](https://github.com/RobinVivant/RunoutBar)、[Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor)

QuotaGlass 的代码用 MIT 许可。这是个人项目，和 OpenAI、Anthropic、Google 没有关系，各家标志归各自所有。标志的 SVG 来自 [Lobe Icons](https://github.com/lobehub/lobe-icons)（MIT）。

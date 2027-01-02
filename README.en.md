<p align="center"><img src="docs/readme/hero.en.png" width="100%" alt="QuotaGlass, macOS / Windows. What is left, today's share and the next reset, on your desktop. Codex, Claude Code, Antigravity"></p>

<p align="center">
  <a href="https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-Windows-x64.exe"><img src="docs/readme/download-windows.en.webp" width="270" alt="Download for Windows"></a>
  <a href="https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-macOS-arm64.zip"><img src="docs/readme/download-macos.en.webp" width="270" alt="Download for macOS"></a>
</p>

<p align="center"><sub>macOS v2027.0102.2 · Windows v2027.0102.2 · Native Windows render, sample quotas</sub></p>

<p align="center"><a href="README.md">简体中文</a> · English · <a href="https://github.com/Jay1023CN/QuotaGlass/releases">All releases</a> · <a href="LICENSE">MIT</a></p>

QuotaGlass reads the 5-hour and 7-day limits of Codex, Claude Code and Antigravity, plus a separate Gemini dial on both platforms. Open a dial for detail, then close it when you are done. It shows reported limits and keeps usage estimates separate from provider readings. The interface is Chinese.

<a name="install"></a>

<p><img src="docs/readme/section-1.en.webp" width="100%" alt="1 Install"></p>

| Platform | Download | Requirements |
|---|---|---|
| macOS | [v2027.0102.2 · ZIP](https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-macOS-arm64.zip) | Apple silicon, macOS 14+, [Node.js](https://nodejs.org/) 20+ |
| Windows | [v2027.0102.2 · EXE](https://github.com/Jay1023CN/QuotaGlass/releases/download/v2027.0102.2/QuotaGlass-Windows-x64.exe) | Windows 10/11 x64; no Node.js or .NET |

**macOS:** Unzip, move `QuotaGlass.app` to Applications and open it. The app is not notarized. Verify where you downloaded it; if blocked on first launch, use Open Anyway under System Settings → Privacy & Security.

**Windows:** Keep the EXE in a writable folder and run it. No installation is needed. The app is unsigned; if SmartScreen appears, verify that the file came from this repository before choosing More info → Run anyway.

**Updates:** the app checks every 12 hours by default, downloads and verifies the release in the background, and replaces it after one minute of idle time. If the new version cannot start, it rolls back. More settings (更多设置) in the right-click menu checks at once or turns automatic updates off.

<details>
<summary>Uninstall on Windows</summary>

Disable startup under More settings (更多设置) in the right-click menu, exit QuotaGlass, and remove its EXE and `%LOCALAPPDATA%\QuotaGlass` folder. If you connected the Claude Code status line, remove that QuotaGlass statusLine entry from the Claude settings (do not remove an unrelated custom configuration).

</details>

<a name="connect"></a>

<p><img src="docs/readme/section-2.en.webp" width="100%" alt="2 Connect"></p>

| Service | First-time setup |
|---|---|
| Codex | Uses local session logs; keep the official desktop app running if no fresh reading is available (Microsoft Store version on Windows) |
| Claude Code | Run `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs` on macOS; connect the status line in Windows Preferences (偏好设置) |
| Antigravity | Keep the local desktop app running, or use its CLI or an existing compatible snapshot |
| Gemini | Mac: enable 读取 Gemini 额度 under 更多设置 and allow Accessibility; Windows: open 设置 → 用量限额 in the Chinese-language desktop app, then refresh QuotaGlass (F5) |

Unavailable readings are never filled in with invented values. [Source details and limitations](#sources).

<a name="use"></a>

<p><img src="docs/readme/section-3.en.webp" width="100%" alt="3 Everyday use"></p>

<p align="center"><img src="docs/readme/macos-detail.webp" width="680" alt="An open dial on macOS"><br><sub>Real macOS screenshot, sample quotas</sub></p>

Each provider has one dial. Lit ticks show what remains: the outer ring covers seven days and the inner ring covers five hours. A single-window plan has one ring. The center shows the tighter limit, with the reset countdown below. At 10% or below, the remaining allowance turns red.

- **Next reset:** the footer shows up to two reliable upcoming resets; on narrow cards the nearest takes priority. No valid time means no footer.
- **Daily reserve:** the first genuine weekly balance of the day is split into the remaining 24-hour shares until the effective reset. The day's reserve normally stays fixed, but may be recalculated after a reset, corrected reading or change in a valid announcement. Going below it triggers an over-plan warning.
- **Estimated balance at reset:** the weekly estimate uses cycle-average daily consumption, while the five-hour window uses a short-term forecast. Neither is a provider guarantee.

The card shows up to three providers. If all four have valid readings, choose which one to hide under 更多设置 → 四家同时连接时隐藏 (Claude is hidden by default). With three or fewer, every provider with readings is shown. On Mac, 查看隐藏额度 opens the hidden dial in the popup without changing the desktop choice.

When something changes, the menu bar or tray icon says what happened and why. A weekly reset gets confetti.

<details>
<summary>Controls and layouts</summary>

| Action | Result |
|---|---|
| Click a dial | Expand reset times, daily rate, estimated balance, today's allowance and held reset credits |
| Drag a dial left or right | Change order; the leftmost dial can become the large one |
| Pull the lower edge or click the dots | Change the ring and gauge layout |
| Drag empty space / a lower corner | Move / resize; on Windows use the lower left corner if the card is at the right edge |
| Escape / right-click | Cancel a drag / open settings, refresh and update |

Mac aligns with system widgets and screen edges; Windows only snaps near work-area edges. Hold Command (Ctrl on Windows) to bypass alignment. If the active provider is constrained, details may suggest another provider with sufficient fresh readings; nothing switches automatically.

The right-click menu opens beside the card, not on top of it, wherever the screen has room. Layout, background, size, keeping the card on the desktop and keeping it in front are all on its first page. A click takes effect at once, and the menu stays open while you try looks. Glass is under More settings (更多设置), or on Windows under More looks (更多外观) with color schemes and typography.

![Half-circle and large/small layouts](docs/layouts.webp)

![Purple and deep-blue themes](docs/backgrounds.webp)

</details>

<details>
<summary>See it move</summary>

![Actual macOS recording: opening details, changing layout and shaking the card](docs/card.webp)

Recorded with sample quotas.

</details>

<details>
<summary>Windows appearance, personal themes and transparent dials</summary>

![Earlier Windows card with expanded details and sample quotas](docs/windows.webp)

<p align="center"><img src="docs/readme/windows-v0619-menu.png" width="236" alt="Windows v0.6.19 rounded context menu"><br><sub>Windows v0.6.19 native release menu · demonstration state</sub></p>

**Personal themes (Windows)** — Right-click → 更多外观 → 配色方案 for seven presets. Customize each dial’s color, change the size and color of the numbers, or select 更多外观 → 桌面只显示圆环和数字 for a transparent background. Use 更多外观 → 配色方案 → 保存当前外观到 to save up to three themes. Select a saved theme to restore it without moving, resizing or rearranging the card.

</details>

<a name="festivals"></a>

<p><img src="docs/readme/section-4.en.webp" width="100%" alt="4 Festival dials"></p>

The dials dress up by themselves for 23 occasions a year. Shake the card and what hangs on them flies about.

<p align="center"><img src="docs/readme/festivals.en.webp" width="100%" alt="Dials for Spring Festival, New Year's Eve, Lantern Festival, Dragon Boat Festival, Mid-Autumn, National Day, Winter Solstice, New Year, Children's Day, Mother's Day, Father's Day and Thanksgiving"><br><sub>Native Windows render, sample quotas</sub></p>

<a name="sources"></a>

<p><img src="docs/readme/section-5.en.webp" width="100%" alt="5 Sources & privacy"></p>

- **Codex** reads up to 12 session logs from the last six hours, up to 512 KiB per file. On Mac and Windows, when a current local reading is missing, the running official ChatGPT/Codex desktop app (Microsoft Store Codex on Windows) can supply the account’s existing quota via its read-only interface, at most once per minute, without making a model request. Failures keep the original reading and age. A local `codex-status.json` can supply `observedAt`, `rateLimits` and optional `rateLimitResetCredits`. Credits are never redeemed.
- **Claude Code** uses its desktop cache and status line. Run `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs` on Mac or use the Windows tray menu’s More settings (更多设置) to connect an unused status line.
- **Antigravity** shows the newest valid desktop, CLI or cached reading for the **Gemini Models** pool on one dial. A missing or ambiguous pool is not replaced with Claude/GPT quota. The desktop app alone is enough. To connect the CLI status line, run `node /Applications/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs --antigravity` on Mac or `.\QuotaGlass-Windows-x64.exe --connect-antigravity` in PowerShell from the EXE’s folder on Windows.

<details>
<summary>Snapshots, query interfaces and refresh options</summary>

Codex, Claude Code and Antigravity can read an existing `~/.usage/quota_snapshot.json`. Old readings dim and expired windows disappear. The read-only Codex fallback briefly starts the app-server bundled with the official running desktop app, communicating over standard input/output; `QUOTAGLASS_DISABLE_CODEX_RPC=1` disables it. The Antigravity quota request still goes to its running desktop app on `127.0.0.1` on every refresh, including one you ask for. These programs may contact their providers for account data. About every five minutes QuotaGlass also reads AIHOT announcements for [Codex](https://aihot.news/codex-reset), [Claude](https://aihot.news/claude-reset) and [Antigravity](https://aihot.news/antigravity-reset). Estimated windows use device local time. A Codex announcement can adjust the conditional plan only if [Codex Reset](https://codex-reset.com/zh/) points to the same post. The account balance stays unchanged. `QUOTAGLASS_DISABLE_RESET_FEED=1` turns that off. GitHub software updates run separately. QuotaGlass collects no telemetry.

</details>

### Gemini (macOS / Windows)

Gemini has its own 5-hour and 7-day dial, separate from Antigravity’s Gemini models.

**Mac:** enable 读取 Gemini 额度 in More settings (更多设置); choose 打开辅助功能设置 and manually allow QuotaGlass in System Settings. Keep the Chinese-language official Gemini desktop app (macOS 15+) on Settings → Usage limits (设置 → 用量限额), reload that pane in Gemini, then refresh QuotaGlass. QuotaGlass only reads that open settings window; it does not open chats, read conversations, send prompts, or manipulate AI credits. Accessibility is never requested automatically. With the pane closed, unexpired local readings are marked stale; repeated reads do not fabricate a newer observation time.

**Windows:** Keep the Chinese-language Gemini desktop app running from `%LOCALAPPDATA%\Google\Gemini\`. QuotaGlass uses PowerShell and Windows UI Automation to read both cycles from 用量周期. A browser tab or CLI won’t work.

For the most reliable reading, open 设置 → 用量限额 in Gemini, then choose 刷新额度 (F5) in QuotaGlass. At startup or on manual refresh, QuotaGlass may open that page from an idle chat and try to return. It skips navigation if it detects a draft, attachment or reply in progress, or can’t find a link back. Timer and wake-up refreshes reuse unexpired readings with their original timestamps.

### Privacy

- No prompts are sent, and no telemetry is collected. Quota records remain on the device: macOS at `~/Library/Application Support/QuotaGlass`, Windows at `%LOCALAPPDATA%\QuotaGlass`. History is retained for approximately half a day.
- QuotaGlass itself contacts GitHub for updates and the three reset-announcement sites for reminders and estimated reset times (disable the latter with `QUOTAGLASS_DISABLE_RESET_FEED=1`). The local desktop query interfaces may update account data with providers; disable Codex RPC with `QUOTAGLASS_DISABLE_CODEX_RPC=1`.
- Third-party reset announcements are not confirmed individual account refreshes. A valid early Codex reset announcement may affect the plan and estimated reset time, not the account balance. No credit is redeemed or counted in advance.

## Resource use and known limitations

| Platform | Package | Memory | Idle CPU |
| --- | --- | --- | --- |
| macOS | Around 0.50 MB | Around 19 MB | Near 0% |
| Windows | Around 1.47 MB | 3–6 MB | 0% |

Package sizes are from the current releases (decimal MB). Runtime figures are historical measurements on a Mac mini and an older build on GitHub Windows Server 2025; they are not guarantees for every machine. Animation may use more resources. Intel Mac has no package. Pre-macOS 26 falls back to ordinary blur; its appearance on real hardware has not been verified. Windows Server 2025 was tested with sample quotas, and the signed-in Codex account read has been verified on real Windows and Mac desktops. More Windows 10/11 configurations, multi-monitor setups and signed-in Antigravity still need broader validation.

[Report a problem](https://github.com/Jay1023CN/QuotaGlass/issues) with your OS version and steps to reproduce. Do not attach session logs or account credentials.

## Development

<details>
<summary>Build and test instructions</summary>

`npm test` needs Node 20+ and no dependencies. `node tests/scenarios.mjs <folder>` writes every situation as a state file, and `QuotaGlass --state <file>` shows it without touching real data. `QUOTAGLASS_DATA_DIR` keeps test data apart. The workflows build both apps and photograph them on real desktops.

Build on macOS with `./macos/build.sh` (macOS 26 SDK); on Windows run `cargo build --locked --release --bin QuotaGlass` inside `windows/`.

See the [product scope](docs/PRODUCT.md), [design guidelines](docs/DESIGN.md), [design decisions](docs/decisions/) and [release notes in Chinese](CHANGELOG.md).

</details>

### References

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)
- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [Antigravity quota command](https://antigravity.google/docs/cli/commands/usage/)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

MIT for the original QuotaGlass code. Provider logos belong to their owners. The SVG files come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (MIT). Third-party tools retain their separate licenses.

If QuotaGlass is useful to you, you can voluntarily [support its maintenance on Afdian](https://afdian.com/a/JAY1023). QuotaGlass remains free and open source. Thank you to everyone who uses or contributes to it.
---

<p align="center"><a href="README.md">简体中文</a> · English · <a href="https://github.com/Jay1023CN/QuotaGlass/releases">All releases</a></p>

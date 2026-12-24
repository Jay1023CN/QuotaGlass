# QuotaGlass · AI 额度桌面组件

Private, local-first personal tool. A single clean desktop widget for Codex, Claude Code and Antigravity: remaining quota rings, estimated depletion, reset time and today's suggested allocation. No token or cost dashboard.

## Use on your own devices

- **macOS:** run `./macos/build.sh`, then double-click `build/QuotaGlass.app`. Click the ring in the menu bar to open the panel, and click a provider's ring for its details. Right-click the panel or the menu bar icon to refresh, pin the panel to the desktop, keep it in front, or quit. It is not a registered WidgetKit widget. A native WidgetKit extension requires full Xcode and separate registration; the current app is a buildable desktop-level equivalent.
- **Windows:** with Node.js 20+ installed, double-click `windows/Open-Light-Tray.cmd` for the minimal native .NET tray mode (no persistent PowerShell, WPF, Electron or webview). The tray refreshes with the same core; its menu can switch to the original desktop widget. For the original WPF desktop widget directly, use `windows/Open-QuotaGlass.cmd`. Right-click to quit. The Google CLI is an external official binary, not bundled in the project.
- Both refresh every five minutes; no persistent Node, Python or browser process. Windows checks the refresh process only while it is running. Recent Codex telemetry reads at most 12 recent files, at most 512 KiB each; the old archive is not walked. The `--demo` flag is visibly separate from live usage.

## Data sources

- Codex: official `account/rateLimits/read` from the signed-in installed CLI (including the app's bundled CLI). Only quota fields and confirmed banked-reset count/expiry are retained; no token or model calls, no reset redemption.
- Claude Code: optional configured official status-line command `node /absolute/path/to/src/claude-status.mjs`. Alternatively install the independent `usage-cli` package with `uv tool install usage-cli` and let QuotaGlass consume its documented `usage status --json` output. It is not vendored or linked; it remains an independently installed tool under its own AGPL license. Existing Claude statuslines are never replaced automatically. `node src/connect-claude.mjs` installs the official status-line bridge only if none is configured; it backs up the settings first. The native quota fields arrive after a normal Claude Code API response. QuotaGlass never sends a model prompt to refresh them.
- Antigravity: official `agy usage --json` (v1.5.22+), using current signed-in CLI session. Gemini and Claude/GPT pools stay separate; no fake second ring for absent windows. The most constrained available pool is shown. On Windows, an independently installed official `agy.exe` is detected in `%LOCALAPPDATA%/QuotaGlass/bin` or PATH. Optional existing Usage CLI cache can fill a missing source.
- Public announcements come from one small status page per provider, read with every refresh: [Codex Resets](https://codex-resets.com/), [Claude Code Resets](https://claude-reset.com/) (data under CC BY 4.0) and [Antigravity Resets](https://antigravity-resets.com/). Only entries that link to an official post count. All three also carry resets announced for later. Public announcements and banked-credit review times are reminders only. All spending recommendations use the latest provider-confirmed balance and reset deadline. A reset is reflected only after the account returns new quota values. Banked reset credit is never automatically redeemed or counted in advance.
- When an account's own numbers go up, `src/resets.mjs` compares them with the last real reading, works out the likely cause (on schedule, announced reset, reset credit, or unexplained early reset), and the menu bar icon opens into a short capsule that says why; the old and new plan are in the detail. An announcement alone is reported as an announcement.

## Development

Node 20+ (`npm test`). No dependencies installed by the app. Data lives in OS local app data, never the repo. Public reset feed receives no account information. Use `QUOTAGLASS_DISABLE_RESET_FEED=1` to disable it, or `QUOTAGLASS_DATA_DIR` for isolated tests. `npm run demo` writes a separate synthetic state. The app does not collect telemetry, cost, or upload conversation material.

### Implementation references

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)
- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [Antigravity quota command](https://antigravity.google/docs/cli/commands/usage/)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

Provider logos belong to their owners; the SVG files come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (MIT). MIT for the original QuotaGlass code. Third-party tools retain their separate licenses. This repository is private for personal use.

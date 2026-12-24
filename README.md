# QuotaGlass · AI 额度桌面组件

Private, local-first personal tool. A single clean desktop widget for Codex, Claude Code and Antigravity: remaining quota rings, estimated depletion, reset time and today's suggested allocation. No token or cost dashboard.

## Use on your own devices

- **macOS 14+:** run `./macos/build.sh`, move `build/QuotaGlass.app` to Applications and open it. Right-click the desktop, choose **Edit Widgets**, and add **QuotaGlass → 额度计划**. Medium shows three quota dials with separate countdowns for each window. Small stacks the dials, and large also shows today's suggestions and reset reminders. Keep the menu bar app running to fetch fresh data. Click the widget to refresh. WidgetKit controls when the desktop display updates.
- **Windows 10/11 (x64):** run `QuotaGlass.exe`. Click the notification area icon to open the quota dials. Right-click to refresh, pin the panel to the desktop, or change layouts. The standalone app needs neither Node.js nor .NET. To build it on Windows with Rust and the MSVC tools, run `cargo build --locked --release --bin QuotaGlass` in `windows/`.
- Both companion apps fetch quota every five minutes; no persistent Node, Python or browser process. Windows checks the refresh process only while it is running. Recent Codex telemetry reads at most 12 recent files, at most 512 KiB each; the old archive is not walked. Demo data is stored separately from live usage.

## Data sources

- Codex: official `account/rateLimits/read` from the signed-in installed CLI (including the app's bundled CLI). Only quota fields and confirmed banked-reset count/expiry are retained; no token or model calls, no reset redemption.
- Claude Code: optional configured official status-line command `node /absolute/path/to/src/claude-status.mjs`. Alternatively install the independent `usage-cli` package with `uv tool install usage-cli` and let QuotaGlass consume its documented `usage status --json` output. It is not vendored or linked; it remains an independently installed tool under its own AGPL license. Existing Claude statuslines are never replaced automatically. `node src/connect-claude.mjs` installs the official status-line bridge only if none is configured; it backs up the settings first. The native quota fields arrive after a normal Claude Code API response. QuotaGlass never sends a model prompt to refresh them.
- Antigravity: official `agy usage --json` (v1.5.22+), using current signed-in CLI session. Gemini and Claude/GPT pools stay separate; no fake second ring for absent windows. The most constrained available pool is shown. On Windows, an independently installed official `agy.exe` is detected in `%LOCALAPPDATA%/QuotaGlass/bin` or PATH. Optional existing Usage CLI cache can fill a missing source.
- Public announcements: [Codex Resets](https://codex-resets.com/) public status endpoint, with canonical source links. Public announcements and banked-credit review times are reminders only. All spending recommendations use the latest provider-confirmed balance and reset deadline. A reset is reflected only after the account returns new quota values. Banked reset credit is never automatically redeemed or counted in advance.

## Development

Node 20+ (`npm test`). No dependencies installed by the app. Data lives in OS local app data, never the repo. Public reset feed receives no account information. Use `QUOTAGLASS_DISABLE_RESET_FEED=1` to disable it, or `QUOTAGLASS_DATA_DIR` for isolated tests. `npm run demo` writes a separate synthetic state. The app does not collect telemetry, cost, or upload conversation material.

The Windows app uses native Rust data sources and the Windows notification area, with its own local state. The macOS widget reads the companion app's snapshot.

### Implementation references

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)
- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [Antigravity quota command](https://antigravity.google/docs/cli/commands/usage/)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

MIT for the original QuotaGlass code. Provider logos belong to their owners. The SVG files come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (MIT). Third-party tools retain their separate licenses. This repository is private for personal use.

# QuotaGlass · AI 额度桌面组件

Private, local-first personal tool. A single clean desktop widget for Codex, Claude Code and Antigravity: remaining quota rings, estimated depletion, reset time and today's suggested allocation. No token or cost dashboard.

## Use on your own devices

- **macOS:** run `./macos/build.sh`, then double-click `build/QuotaGlass.app`. The panel uses the desktop window level by default, so normal app windows cover it; use the menu-bar icon for show/hide, refresh, opt-in floating mode and quit. It is not a registered WidgetKit widget. A native WidgetKit extension requires full Xcode and separate registration; the current app is a buildable desktop-level equivalent.
- **Windows 10 and 11:** run `QuotaGlass.exe`, one native file that needs neither Node.js nor .NET. Click the ring in the notification area to open the panel, and a dial in it for details. Drag a dial to change the order, or to the far left to make it the large one. Pull the edge away from the taskbar to switch between half and full dials; the three dots and the right-click menu do the same. Right-click also for refresh, pinning to the desktop, starting with Windows, and connecting Claude Code. The file comes from the Windows workflow on GitHub; to build it yourself, run `cargo build --release` in `windows/`.
- Both refresh every five minutes; no persistent Node, Python or browser process. On Windows a second, short-lived copy of the program does the reading, and after half an hour away from the computer it looks only every half hour. Recent Codex telemetry reads at most 12 recent files, at most 512 KiB each; the old archive is not walked. The `--demo` flag is visibly separate from live usage.

## Data sources

- Codex: official `account/rateLimits/read` from the signed-in installed CLI (including the app's bundled CLI). Only quota fields and confirmed banked-reset count/expiry are retained; no token or model calls, no reset redemption.
- Claude Code: optional configured official status-line command `node /absolute/path/to/src/claude-status.mjs`. Alternatively install the independent `usage-cli` package with `uv tool install usage-cli` and let QuotaGlass consume its documented `usage status --json` output. It is not vendored or linked; it remains an independently installed tool under its own AGPL license. Existing Claude statuslines are never replaced automatically. `node src/connect-claude.mjs` installs the official status-line bridge only if none is configured; it backs up the settings first. The native quota fields arrive after a normal Claude Code API response. QuotaGlass never sends a model prompt to refresh them.
- Antigravity: official `agy usage --json` (v1.5.22+), using current signed-in CLI session. Gemini and Claude/GPT pools stay separate; no fake second ring for absent windows. The most constrained available pool is shown. On Windows, an independently installed official `agy.exe` is detected in `%LOCALAPPDATA%/QuotaGlass/bin` or PATH. Optional existing Usage CLI cache can fill a missing source.
- Public announcements: [Codex Resets](https://codex-resets.com/) public status endpoint, with canonical source links. Public announcements and banked-credit review times are reminders only. All spending recommendations use the latest provider-confirmed balance and reset deadline. A reset is reflected only after the account returns new quota values. Banked reset credit is never automatically redeemed or counted in advance.

## Development

Node 20+ (`npm test`). No dependencies installed by the app. Data lives in OS local app data, never the repo. Public reset feed receives no account information. Use `QUOTAGLASS_DISABLE_RESET_FEED=1` to disable it, or `QUOTAGLASS_DATA_DIR` for isolated tests. `npm run demo` writes a separate synthetic state. The app does not collect telemetry, cost, or upload conversation material.

The Windows version is Rust, in `windows/`, and has its own copy of the planning rules. `cargo test` there checks them against answers from `src/*.mjs`. After changing a rule, run `TZ=UTC node windows/tests/fixtures.mjs` to renew those answers and `node tests/scenarios.mjs windows/tests/situations` to renew the saved situations. Those answers currently come from the rules in PR 1.

### Implementation references

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)
- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [Antigravity quota command](https://antigravity.google/docs/cli/commands/usage/)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

MIT for the original QuotaGlass code. Third-party tools retain their separate licenses. This repository is private for personal use.

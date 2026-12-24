# QuotaGlass · AI 额度桌面组件

A local-first tool. A single clean desktop widget for Codex, Claude Code and Antigravity: remaining quota rings, estimated depletion, reset time and today's suggested allocation. No token or cost dashboard.

## Use on your own devices

- **macOS 14+:** run `./macos/build.sh`, move `build/QuotaGlass.app` to Applications and open it. Right-click the desktop, choose **Edit Widgets**, and add **QuotaGlass → 额度计划**. Click a dial to unfold its details below the dials and click it again to close them. Use the dots to change layouts. The menu bar panel also supports dragging to reorder, pulling the lower edge to switch between rings and gauges, Escape to cancel, and three glass presets. Option-click a panel dial to show the hidden clock.
- **Windows 10/11 (x64):** run `QuotaGlass.exe`. Click the notification area icon to open the quota dials. Right-click to refresh, pin the panel to the desktop, or change layouts. The standalone app needs neither Node.js nor .NET. To build it on Windows with Rust and the MSVC tools, run `cargo build --locked --release --bin QuotaGlass` in `windows/`.
- Both companion apps reread local files every five minutes and on manual refresh. There is no persistent Node, Python or browser process. Windows checks the refresh process only while it is running. Recent Codex telemetry reads at most 12 recent files, at most 512 KiB each; the old archive is not walked. Demo data is stored separately from live usage.

Download builds and read the [release notes](https://github.com/Jay1023CN/QuotaGlass/releases). Software updates are separate from quota refresh. The macOS and Windows updaters use their own GitHub release channels and verify the asset digest. Installations without a verified publisher require confirmation. Users of 0.5.0 and earlier should replace the application manually once to switch channels.

## Local data sources

QuotaGlass reads Codex and Claude from files. Antigravity can also use the running desktop app’s local service. QuotaGlass never launches a client to refresh, calls a cloud quota endpoint directly, or polls reset feeds. Readings become stale after 15 minutes for Codex and Claude or 30 minutes for Antigravity. Expired windows are hidden. The details timestamp refers to the source observation. A routine refill does not trigger confetti.

- **Codex** reads the latest quota event in local session logs under `$CODEX_HOME/sessions` (default `~/.codex/sessions`). A local `codex-status.json` with `observedAt` and `rateLimits` can also supply credits via `rateLimitResetCredits`. Old credit counts are labeled as cached and expire.
- **Claude** reads Claude Code's recorded status line and the active Claude Desktop organization's cached usage entries. Compressed desktop entries on Mac require Node.js with Zstandard support (22.15+ or a newer LTS). If the cache format changes, the status line still works. On Mac, `node src/connect-claude.mjs` connects an unused Claude Code status line. Windows offers this from the tray.
- **Antigravity** shows one dial for the newest valid snapshot from the desktop app, CLI status line or `~/.usage/agy_quota_cache.json`. The desktop app alone is sufficient. While it runs, QuotaGlass reads the hub descriptor from `~/.gemini/antigravity/daemon` and requests quota from its HTTP port on `127.0.0.1` only. No proxy or redirect is used. The desktop app may refresh its data with Google. A recent local reading skips this request. Attempts are spaced at least 30 minutes apart, including failures, manual refreshes and restarts. The saved desktop snapshot contains quota windows and the last attempt time.
- **Optional Antigravity CLI status line.** To opt in from an installed Mac app, run `node "/path/to/QuotaGlass.app/Contents/Resources/src/connect-claude.mjs" --antigravity`. On Windows run `QuotaGlass-windows-x64.exe --connect-antigravity`. Existing unrelated status lines are preserved. The bridge receives quota during normal CLI use and saves only the observation time and quota windows. It never starts a session.
- An existing Usage snapshot at `~/.usage/quota_snapshot.json` is supported on both platforms. No external quota tool is required or installed. Provider applications and third-party tools control their own network activity.

## Development

Node 20+ (`npm test`). No dependencies installed by the app. Data lives in OS local app data, never the repo. Use `QUOTAGLASS_DATA_DIR` for isolated tests. `npm run demo` writes a separate synthetic state. The app does not collect telemetry, cost, or upload conversation material.

The Windows app uses native Rust data sources and the Windows notification area, with its own local state. The macOS widget reads the companion app's snapshot.

### Implementation references

- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

MIT for the original QuotaGlass code. Provider logos belong to their owners. The SVG files come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (MIT). Third-party tools retain their separate licenses.

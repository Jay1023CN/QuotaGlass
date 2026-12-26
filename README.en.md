# QuotaGlass

[中文](README.md)

A glass card for the desktop that shows how much of your Codex, Claude Code and Antigravity allowance is left, when it resets, and how much to spend today. No token or cost dashboard. The card's own text is Chinese.

![Opening a detail, changing the layout and shaking the card](docs/card.webp)

Filmed on macOS with made-up numbers.

## Install

Download from [GitHub Releases](https://github.com/Jay1023CN/QuotaGlass/releases/latest).

- **macOS 14+ (Apple silicon):** move `QuotaGlass.app` to Applications and open it. It is not notarized, so the first time allow it under System Settings → Privacy & Security. It needs Node.js 20 or later. To build it yourself, run `./macos/build.sh`.
- **Windows 10/11 (x64):** run `QuotaGlass-Windows-x64.exe`. It needs neither Node.js nor .NET. To build it, run `cargo build --locked --release --bin QuotaGlass` in `windows/`.

Both look for a new release every 12 hours, download and check it in the background, and install it once the card has been idle for a minute. If the new version does not start, the old one comes back. The right-click menu switches this off.

## Use

Each provider has one dial. The outer ring is the seven-day window, the inner one the five-hour window.

- **Click a dial** to unfold its detail below. Click again to close it.
- **Drag a dial** to reorder. Drag it to the far left to make it the large one.
- **Pull the lower edge** to turn rings into gauges and back. The dots and the right-click menu do the same.
- **Drag the lower right corner** (on Windows the lower left one while the card is at the right of the screen) to resize the card, and any empty spot to move it. It lines up with system widgets and screen edges.
- **Escape** undoes whatever you are dragging.
- **Right-click** for the background (purple, blue, orange or deep blue, and whether opening a dial changes it), glass, size, refresh, updates and opening at login.

When something changes, the menu bar or tray icon says what happened and why. A weekly reset gets confetti. On some days the rings dress up, and on any day you can shake the card.

![Christmas, Spring Festival, Halloween and Valentine's Day](docs/festivals.webp)

## Where the numbers come from

- **Codex** reads up to 12 session logs from the last six hours, up to 512 KiB per file. A local `codex-status.json` can supply `observedAt`, `rateLimits` and optional `rateLimitResetCredits`. Credits are never redeemed.
- **Claude Code** uses its desktop cache and status line. Run `node src/connect-claude.mjs` on Mac or use the Windows tray menu to connect an unused status line.
- **Antigravity** shows the newest valid desktop, CLI or cached reading on one dial. The desktop app alone is enough. To connect the CLI status line, run `node src/connect-claude.mjs --antigravity` on Mac or `QuotaGlass-Windows-x64.exe --connect-antigravity` on Windows.

All three can read an existing `~/.usage/quota_snapshot.json`. Old readings dim and expired windows disappear. Quota refresh starts no provider tools. The only quota request goes to the running Antigravity app on `127.0.0.1`, on every refresh, including one you ask for. The app itself may contact Google. About every five minutes QuotaGlass also reads three third-party reset announcement pages, [codex-resets.com](https://codex-resets.com/), [claude-reset.com](https://claude-reset.com/) and [antigravity-resets.com](https://antigravity-resets.com/), only to remind you; `QUOTAGLASS_DISABLE_RESET_FEED=1` turns that off. GitHub software updates run separately. QuotaGlass collects no telemetry.

## Development

`npm test` needs Node 20+ and no dependencies. `node tests/scenarios.mjs <folder>` writes every situation as a state file, and `QuotaGlass --state <file>` shows it without touching real data. `QUOTAGLASS_DATA_DIR` keeps test data apart. The workflows build both apps and photograph them on real desktops.

[DESIGN.md](DESIGN.md) explains how it should look and move.

### References

- [Codex app-server](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)
- [Claude Code status line](https://code.claude.com/docs/en/statusline)
- [Antigravity quota command](https://antigravity.google/docs/cli/commands/usage/)
- [usage CLI JSON contract](https://github.com/aqua5230/usage/blob/main/docs/DEVELOPMENT.md#quota-status-for-other-tools-usage-status) (separate AGPL tool)
- [usage-planner](https://github.com/ItsOdeLeo/usage-planner), [RunoutBar](https://github.com/RobinVivant/RunoutBar), [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) (prior art; no source transplanted)

MIT for the original QuotaGlass code. Provider logos belong to their owners. The SVG files come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (MIT). Third-party tools retain their separate licenses.

# Direction contract
A small glass panel in the manner of the macOS Batteries widget, not a dashboard: three rings, one logo and one percentage each, nothing else. It drops from the menu bar and can be pinned to the desktop.

- Glass: as clear as the system allows (`NSGlassEffectView` in its clear style, no tint), so the wallpaper reads through and only the edge bends it. Legibility comes from white text with its own soft shadow, never from darkening the panel. Earlier systems use a thinned blur.
- Rings: seventy-two fine marks, like a watch dial, lit up to what is left, running from the provider's deep color to a lighter leading mark that reaches slightly further in. No grooves, bevels or tubes. 10% or less turns red. The detail bars and the menu bar icon use the same marks.
- A ring shows the window that runs out first, otherwise the lowest one.
- Detail opens in place under the rings: every real window, projected depletion, today's allowance and banked resets. No dialogs, no nested cards.
- When an allowance or its plan changes, one small glass bubble under the menu bar icon says why, with the numbers before and after. It leaves on its own after eight seconds; the same line stays in the detail for a day. A short window resetting on schedule stays quiet.
- Hidden extras: option-click a ring and the three dials show hours, minutes and seconds for ten seconds. On festivals, and when all three are full, the first opening of the day drops a few small symbols and shows a greeting bubble. The list is `Festival` in `macos/Quota.swift`.
- Light: plain AppKit drawing, no SwiftUI. The panel exists only while it is open, timers run only while something moves, and history keeps half a day.
- `tests/scenarios.mjs` writes every situation as a state file; `QuotaGlass --state <file>` shows it, and `--date <yyyy-mm-dd>` shows a festival.
- Commands live in the right-click menu and the detail's more button. Stale data is dimmed, and missing data is a dash, never a made-up percentage. Reduce motion is respected.

The desktop panel is a desktop-level window. WidgetKit registration is a separate target.

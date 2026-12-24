# Direction contract
A small glass panel in the manner of the macOS Batteries widget, not a dashboard: a row of rings, nothing else. It drops from the menu bar and can be pinned to the desktop.

- Glass: the system's standard frosted glass (`NSGlassEffectView` in its regular style, no tint of our own), so wallpaper colour comes through but its shapes don't compete with the numbers. The clear style was tried and let too much through. White text keeps its own soft shadow. Earlier systems use a slightly thinned blur.
- Rings: one for each provider and window length, so five hours and seven days sit side by side, with a little more space between providers. Seventy-two fine marks, like a watch dial, lit up to what is left, running from the provider's deep color to a lighter leading mark that reaches slightly further in. Under each: what is left, which window, and the countdown to its reset, so nothing needs a click. No grooves, bevels, tubes or dividers. 10% or less turns red. The menu bar icon uses the same marks.
- Two pools of the same length share a ring that follows the tighter one; the detail lists both.
- Detail opens in place under the rings: exact reset times on the left; projected depletion, today's allowance and banked resets on the right. No dialogs, no nested cards.
- When an allowance or its plan changes, one small glass bubble under the menu bar icon says why, with the numbers before and after. It leaves on its own after eight seconds; the same line stays in the detail for a day. A short window resetting on schedule stays quiet.
- Hidden extras: option-click a ring and three rings show hours, minutes and seconds for ten seconds. On festivals, when all three providers are full, and between two and five at night, the rings themselves dress up: new colors, a heart, a crescent, rays, marks as long as the digits of pi. They move for six seconds after opening and then rest. The lit share stays true, and low rings stay red. No greeting bubble. The list is `Festival` in `macos/Quota.swift`.
- Light: plain AppKit drawing, no SwiftUI. The panel exists only while it is open, timers run only while something moves, and history keeps half a day.
- `tests/scenarios.mjs` writes every situation as a state file; `QuotaGlass --state <file>` shows it, and `--date <yyyy-mm-dd>` shows a festival.
- Commands live in the right-click menu and the detail's more button. Stale data is dimmed, and missing data is a dash, never a made-up percentage. Reduce motion is respected.

The desktop panel is a desktop-level window. WidgetKit registration is a separate target.

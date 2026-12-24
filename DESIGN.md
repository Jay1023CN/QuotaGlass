# Direction contract
A small glass panel in the manner of the macOS Batteries widget, not a dashboard: three rings, one logo and one percentage each, nothing else. It drops from the menu bar and can be pinned to the desktop.

- Glass: clear, so the wallpaper stays recognizable behind it. White text and marks, with a trace of black tint and a soft shadow for legibility. macOS 26 uses `NSGlassEffectView` in its clear style; earlier versions use a thinned blur.
- Rings: the window that runs out first, otherwise the lowest one. Each is a lit tube in a groove cut into the glass: deep color at the start, bright at the leading edge, one highlight along the outer side. Each provider keeps its own color, and 10% or less turns red.
- Detail opens in place under the rings: every real window, projected depletion, today's allowance and banked resets. No dialogs, no nested cards.
- When an allowance or its plan changes, one small glass bubble under the menu bar icon says why, with the numbers before and after. It leaves on its own after eight seconds; the same line stays in the detail for a day. A short window resetting on schedule stays quiet.
- Commands live in the right-click menu and the detail's more button. Stale data is dimmed, and missing data is a dash, never a made-up percentage. Reduce motion is respected.

The desktop panel is a desktop-level window. WidgetKit registration is a separate target.

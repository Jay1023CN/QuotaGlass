# Direction contract
The macOS desktop widget uses WidgetKit for sizing and glass. The medium widget adapts the original panel's three tick dials. The outer ring represents weekly remaining and the inner ring represents the short window when both exist. Each ring has its own countdown. A single real window uses one ring. The menu bar app refreshes the local snapshot, which the widget reads with sandboxed, read-only access.

The widget switches between overview and provider details in place. Its medium and large sizes can switch dial layouts using the dots. The menu bar panel also provides the original drag interactions and adjustable glass. Layout and order are saved locally. Motion stops when settled and follows Reduce Motion.

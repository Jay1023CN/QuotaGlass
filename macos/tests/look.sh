#!/bin/bash
# Runs the built app on a real desktop with made-up numbers and takes pictures of it. Usage: look.sh <folder for the pictures> <touch|states|places>
set -uo pipefail
cd "$(dirname "$0")/../.."
out="$1"; mkdir -p "$out/states"
app="$PWD/build/QuotaGlass.app/Contents/MacOS/QuotaGlass"
node tests/scenarios.mjs "$out/states" >/dev/null
swiftc -O macos/tests/mouse.swift -o "$out/mouse"
left=120 top=130
height=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSScreen.screens.objectAtIndex(0).frame.size.height')
place() { defaults write com.quotaglass.desktop cardLeft -float $left; defaults write com.quotaglass.desktop cardTop -float $((height - top)); }
wallpaper() { osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.setDesktopImageURLForScreenOptionsError(\$.NSURL.fileURLWithPath('$1'), \$.NSScreen.mainScreen, \$(), null)" >/dev/null; sleep 2; }
start() { place; "$app" --state "$out/states/$1.json" "${@:2}" & pid=$!; sleep 2.5; }
stop() { kill $pid; wait $pid 2>/dev/null; }
shot() { screencapture -x -R"$((left - 80)),$((top - 80)),${2:-640},${3:-520}" "$out/$1.png"; }
mouse() { "$out/mouse" "$@"; }
at() { mouse "$1" $((left + $2)) $((top + $3)) ${4:+$((left + $4)) $((top + $5))}; }

# The machine starts with both switched on, which leaves no glass and no motion to look at.
for key in reduceTransparency reduceMotion; do
  defaults write com.apple.universalaccess $key -bool false || sudo defaults write "$HOME/Library/Preferences/com.apple.universalaccess" $key -bool false
done
sleep 2
screencapture -x "$out/desktop.png"
ls "/System/Library/Desktop Pictures" > "$out/wallpapers.txt"; find "/System/Library/Desktop Pictures" -name "*.heic" >> "$out/wallpapers.txt"
wallpaper "$(find /System/Library/Desktop\ Pictures -name '*Sunset*.heic' -o -name 'Big Sur*Horizon*.heic' -o -name 'iMac Orange.heic' | sort -r | head -1)"

if [ "$2" = touch ]; then
start 平时; sleep 5; shot rings
at click 172 55; sleep 1; shot detail
at click 172 55; sleep 1; shot closed
at click 172 152; sleep 1; shot gauges
at click 188 126; sleep 1; shot spotlight
at click 156 196; sleep 1
at hold 287 55 190 70; shot dragging; at drag 190 70 20 60; sleep 1; shot dragged
at click 156 196; sleep 1
at drag 172 160 172 130; sleep 1; shot pulled
at drag 333 126 480 230; sleep 1; shot enlarged
at drag 172 190 230 240; sleep 1; shot moved
ps -o rss=,%cpu= -p $pid > "$out/usage.txt"; footprint $pid 2>/dev/null | head -5 >> "$out/usage.txt"
stop
place; "$app" --state "$out/states/Tibo 突然全局重置.json" & pid=$!
for frame in 1 2 3 4 5 6 7 8 9; do sleep 0.3; shot "cheer$frame" 560 420; screencapture -x -R424,0,600,32 "$out/bar$frame.png"; done
stop
elif [ "$2" = places ]; then
for name in Sonoma "iMac Silver" "Radial Sky Blue" "Mac Purple" "iMac Green"; do
  wallpaper "$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name "$name.heic")"
  start 平时; at click 172 55; sleep 1; shot "w-$name" 500 460; stop
done
start 平时; at right 172 100; sleep 1.5; screencapture -x "$out/menu.png"; stop
top=$((height - 200)); start 平时; at click 172 55; sleep 1; screencapture -x "$out/low-open.png"; dock=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSScreen.screens.objectAtIndex(0).visibleFrame.origin.y')
mouse click $((left + 172)) $((height - dock - 227)); sleep 1; screencapture -x "$out/low-closed.png"; stop
else
for name in "$out"/states/*.json; do
  name=$(basename "$name" .json); start "$name"; sleep 1.5; shot "s-$name" 500 460; stop
done
for day in 2026-12-25 2027-02-14 2027-02-06; do start 平时 --date $day; shot "d-$day" 500 330; stop; done
fi
exit 0

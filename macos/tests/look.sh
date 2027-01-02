#!/bin/bash
# Runs the built app on a real desktop with made-up numbers and takes pictures of it. Usage: look.sh <folder for the pictures> <touch|states|places|widgets|sunset>
set -uo pipefail
cd "$(dirname "$0")/../.."
out="$1"; mkdir -p "$out/states"
app="$PWD/build/QuotaGlass.app/Contents/MacOS/QuotaGlass"
node tests/scenarios.mjs "$out/states" >/dev/null
swiftc -O macos/tests/mouse.swift -o "$out/mouse"
left=120 top=130
height=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSScreen.screens.objectAtIndex(0).frame.size.height')
place() { defaults write com.quotaglass.desktop cardX -float $left; defaults write com.quotaglass.desktop cardY -float $top; }
wallpaper() { osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.setDesktopImageURLForScreenOptionsError(\$.NSURL.fileURLWithPath('$1'), \$.NSScreen.mainScreen, \$(), null)" >/dev/null; sleep 2; }
start() {
  place
  # Only the ordinary scenario exercises the layout controls. Measure the exact
  # same app-rendered card instead of assuming the pre-agenda 164 point height.
  footer=0
  if [ "$1" = 平时 ]; then
    "$app" --state "$out/states/$1.json" "${@:2}" --render "$out/agenda-size.png"
    pixels=$(sips -g pixelHeight "$out/agenda-size.png" | awk '/pixelHeight:/{print $2}')
    if [ -n "$pixels" ]; then footer=$((pixels/2 - 164)); fi
  fi
  "$app" --state "$out/states/$1.json" "${@:2}" & pid=$!; sleep 2.5
}
stop() { kill $pid; wait $pid 2>/dev/null; }
shot() { screencapture -x -R"$((left - 80)),$((top - 80)),${2:-720},${3:-520}" "$out/$1.png"; }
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
at click 262 80; sleep 1; shot detail
at click 262 80; sleep 1; shot closed
at click 262 $((157 + footer)); sleep 1; shot gauges
at click 278 $((157 + footer)); sleep 1; shot spotlight
at click 246 $((157 + footer)); sleep 1
at hold 431 80 290 95; shot dragging; at drag 290 95 25 85; sleep 1; shot dragged
at click 246 $((157 + footer)); sleep 1
at drag 330 $((161 + footer)) 330 $((120 + footer)); sleep 1; shot pulled
at drag 516 $((156 + footer)) 640 $((200 + footer)); sleep 1; shot enlarged
at drag 215 12 260 60; sleep 1; shot moved
ps -o rss=,%cpu= -p $pid > "$out/usage.txt"; footprint $pid 2>/dev/null | head -5 >> "$out/usage.txt"
stop
place; "$app" --state "$out/states/Tibo 突然全局重置.json" & pid=$!
for frame in 1 2 3 4 5 6 7 8 9; do sleep 0.3; shot "cheer$frame" 720 460; screencapture -x -R424,0,600,32 "$out/bar$frame.png"; done
stop
elif [ "$2" = widgets ]; then
# Next to the system's own widgets, which this machine keeps switched off.
mouse screen 1 0; height=1080
wallpaper "$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name 'Sonoma.heic')"
agent=com.apple.notificationcenterui
launchctl enable "gui/$UID/$agent.agent"; launchctl bootstrap "gui/$UID" "/System/Library/LaunchAgents/$agent.plist"; launchctl kickstart -k "gui/$UID/$agent.agent"; sleep 8
screen() { screencapture -x -R0,0,1300,700 "$out/$1.png"; }
# The card's place is what the app remembers of it.
spot() { sleep 1.2; echo "$1 $(defaults read com.quotaglass.desktop cardX) $(defaults read com.quotaglass.desktop cardY)" | tee -a "$out/spots.txt"; left=$(defaults read com.quotaglass.desktop cardX); top=$(defaults read com.quotaglass.desktop cardY); left=${left%.*} top=${top%.*}; ((left < 0)) && left=$((left + 1920)); ((top < 0)) && top=$((top + 1080)); }
carry() { mouse hold $((left + 176)) $((top + 10)) $(($2 + 176)) $(($3 + 10)); sleep 0.6; screen "n-$1-held"; mouse up $(($2 + 176)) $(($3 + 10)); spot "$1"; screen "n-$1"; }
left=700 top=480; start 平时 --date 2027-03-02
carry beside 420 74; carry far 720 460; carry below 45 430; carry far 700 470; carry line 700 57; carry far 700 440; carry edge 760 20
mouse move 20 900; carry beside 400 60
at click 262 $((157 + footer)); sleep 1; screen n-gauges; at click 278 $((157 + footer)); sleep 1; screen n-spotlight; at click 84 80; sleep 1; screen n-open; at click 84 80; sleep 1; at click 246 $((157 + footer)); sleep 1
carry far 700 440
screencapture -x -V 7 -R0,0,1300,700 "$out/n-film.mov" & camera=$!; sleep 1.5; at drag 176 10 -140 -330; sleep 1; left=376 top=46; at drag 176 10 380 420; wait $camera; stop
# A card a little off comes into line when the app starts.
left=385 top=46; start 平时 --date 2027-03-02; screen n-start; stop
elif [ "$2" = sunset ]; then
# The card's color over a purple evening sky, closed and open.
cat > "$out/sky.swift" <<'SWIFT'
import AppKit
let rows = [0x424461, 0x6c535d, 0x8c6461, 0x675c6c, 0x807279, 0x805e62, 0x9d6e61, 0x996d61, 0xc7976d, 0x6e5453, 0x524655, 0x454762, 0x463f4f, 0x6a6371, 0x474760, 0x374362]
let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1920, pixelsHigh: 1080, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
NSGradient(colors: rows.map { NSColor(srgbRed: Double($0 >> 16) / 255, green: Double($0 >> 8 & 255) / 255, blue: Double($0 & 255) / 255, alpha: 1) })!.draw(in: NSRect(x: 0, y: 0, width: 1920, height: 1080), angle: -90)
try! bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
SWIFT
swiftc "$out/sky.swift" -o "$out/sky" && "$out/sky" "$out/sky.png"; wallpaper "$PWD/$out/sky.png"
sky() { name=$1; shift; start 平时 --date 2027-03-02 "$@"; at click 262 $((157 + footer)); sleep 1; at move 262 600; sleep 1; shot "y-$name" 684 374; at click 431 80; sleep 1; shot "y-$name-open" 684 480; at click 431 80; sleep 1; at click 246 $((157 + footer)); sleep 1; stop; }
sky now; sky shaded -glassStyle shaded
for color in blue orange; do sky $color -backdrop $color; done
elif [ "$2" = places ]; then
# The icon as the system shows it, not as the file has it.
osascript -l JavaScript -e "ObjC.import('AppKit'); for (const side of [32, 128, 512]) { const icon = \$.NSWorkspace.sharedWorkspace.iconForFile('$PWD/build/QuotaGlass.app'); const rep = \$.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, side, side, 8, 4, true, false, \$.NSCalibratedRGBColorSpace, 0, 0); \$.NSGraphicsContext.setCurrentContext(\$.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep)); icon.drawInRect(\$.NSMakeRect(0, 0, side, side)); rep.representationUsingTypeProperties(\$.NSBitmapImageFileTypePNG, \$({})).writeToFileAtomically('$PWD/$out/icon-' + side + '.png', true); }"
open -R "$PWD/build/QuotaGlass.app"; sleep 3; screencapture -x "$out/icon-finder.png"; osascript -e 'tell application "Finder" to close windows' || true
# For the README, half as large again so it stays sharp: an ordinary day, a few festivals and a short film.
wallpaper "$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name 'Sonoma.heic')"
mouse screen 1 0; height=1080 left=440 top=300
big() { at glide $(($2 * 3 / 2)) $(($3 * 3 / 2)); at "$1" $(($2 * 3 / 2)) $(($3 * 3 / 2)); }
film() { screencapture -x -V "$2" -R"$((left - 90)),$((top - 90)),966,700" "$out/$1.mov" & sleep 1.5; }
start 平时 --zoom 1.5 --date 2027-03-02; shot "r-rings" 946 482; big click 262 80; sleep 1; shot "r-detail" 946 624
big click 262 80; sleep 1; big click 262 $((157 + footer)); sleep 1; shot "r-gauges" 946 428; big click 278 $((157 + footer)); sleep 1; shot "r-spotlight" 946 518; big click 246 $((157 + footer)); sleep 1
mouse move 20 900; film "r-tour" 18; camera=$!
big click 262 80; sleep 1.8; big click 431 80; sleep 1.6; big click 431 80; sleep 1.2
big click 262 $((157 + footer)); sleep 1.4; big click 278 $((157 + footer)); sleep 1.6; big click 246 $((157 + footer)); sleep 1; big shake 176 10
wait $camera; stop
start 平时 --zoom 1.5 --date 2027-03-02 -backdrop deep; shot "r-deep-rings" 946 482; big click 262 80; sleep 1; shot "r-deep-detail" 946 624; at glide 704 348; sleep 1; shot "r-deep-button" 946 624; stop
for day in 2026-12-25 2027-02-06 2027-10-31 2027-02-14; do start 平时 --zoom 1.5 --date $day; mouse move 20 900; sleep 0.5; shot "r-$day" 946 482; stop; done
start 平时 --zoom 1.5 --date 2026-12-25; mouse move 20 900; film "r-shake" 8; camera=$!; big shake 176 10; wait $camera; stop
left=120 top=130
for shade in 24 128 248; do
  python3 -c "import struct,sys,zlib
c=lambda t,d:struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
sys.stdout.buffer.write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',64,64,8,2,0,0,0))+c(b'IDAT',zlib.compress((b'\0'+bytes([$shade]*192))*64))+c(b'IEND',b''))" > "$out/plain$shade.png"
  wallpaper "$PWD/$out/plain$shade.png"
  start 平时; shot "c-$shade" 684 374; at click 262 80; sleep 1; shot "w-$shade" 684 460; stop
  start 平时 -backdrop deep; at click 262 80; sleep 1; shot "b-$shade" 684 460; stop
done
for name in "Radial Sky Blue" Sonoma "iMac Silver" "Mac Purple"; do
  wallpaper "$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name "$name.heic")"
  start 平时; at click 262 80; sleep 1; shot "w-$name" 684 460; stop
  start 平时 -backdrop deep; shot "bc-$name" 684 374; at click 262 80; sleep 1; shot "b-$name" 684 460; stop
done
start 平时; at right 180 100; sleep 1.5; screencapture -x "$out/menu.png"
# Everything in the menu that keeps it open, one after the other. It opens from where the card was clicked.
menu() { mouse "$1" $((left + 180 + $2)) $((top + 100 + $3)); sleep 1; }
menu click 128 64; screencapture -x "$out/menu-gauges.png"
menu click 99 152; menu click 157 243; screencapture -x "$out/menu-chosen.png"
menu click 60 329; screencapture -x "$out/menu-floating.png"; menu click 99 243
menu click 60 368; screencapture -x "$out/menu-refresh.png"
menu down 60 396; screencapture -x "$out/menu-pressed.png"; menu up 60 396; screencapture -x "$out/menu-more.png"
menu click 60 19; screencapture -x "$out/menu-back.png"
menu click 157 243; mouse key 53 0; sleep 1; screencapture -x "$out/menu-closed.png"; stop
# One page giving way to the next, and turned back halfway, slow enough to be caught.
start 平时 -menuPace 0.03; at right 180 100; sleep 9; mouse click $((left + 180 + 60)) $((top + 100 + 396))
for frame in 1 2 3 4 5 6 7; do screencapture -x "$out/turn-$frame.png"; sleep 0.5; done
mouse click $((left + 180 + 60)) $((top + 100 + 19))
for frame in 1 2 3 4 5 6; do screencapture -x "$out/turn-back-$frame.png"; sleep 0.8; done; stop
# The same without a pointer.
start 平时; at right 180 100; sleep 1; for key in 125 124 124 49; do mouse key $key 0; sleep 0.3; done; screencapture -x "$out/menu-keys.png"
for key in 125 125 125 125 49; do mouse key $key 0; sleep 0.3; done; screencapture -x "$out/menu-keys-2.png"; stop
# The sheet about versions: each answer, the way from looking to the answer, and the last line of long notes.
for sheet in current new notes problem long; do
  start 平时 -sheet $sheet > "$out/sheet-$sheet.txt"; [ $sheet = notes ] || screencapture -x "$out/sheet-busy.png"; sleep 3.5; screencapture -x "$out/sheet-$sheet.png"; stop
done
grep "last line in sight: true" "$out/sheet-long.txt" || { echo "the end of long notes cannot be reached"; exit 1; }
for color in purple orange; do start 平时 -sheet current -backdrop $color; sleep 3; screencapture -x "$out/sheet-$color.png"; stop; done
start 平时 -sheet current -menuPace 0.12
for frame in 1 2 3 4 5 6 7 8; do screencapture -x "$out/sheet-turn-$frame.png"; sleep 0.5; done; stop
# In a corner there is only room beside the card.
defaults delete com.quotaglass.desktop floating 2>/dev/null
top=$((height - 330)); start 平时; at right 60 60; sleep 1.5; screencapture -x "$out/menu-corner.png"; stop; top=130
top=$((height - 200)); start 平时; at click 262 80; sleep 1; screencapture -x "$out/low-open.png"; dock=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSScreen.screens.objectAtIndex(0).visibleFrame.origin.y')
mouse click $((left + 262)) $((height - dock - 125)); sleep 1; screencapture -x "$out/low-closed.png"; stop
# The card has to stay in sight when the screen changes its size, near whichever edges it was.
mouse screen 1 0
for spot in "120 130" "-700 -330"; do
  read -r left top <<< "$spot"; start 平时; screencapture -x "$out/screen${left}-large.png"
  mouse screen 0 0; sleep 3; screencapture -x "$out/screen${left}-small.png"
  mouse screen 1 0; sleep 3; screencapture -x "$out/screen${left}-back.png"; stop
done
else
for name in "$out"/states/*.json; do
  name=$(basename "$name" .json); start "$name"; sleep 1.5; shot "s-$name" 684 420; stop
done
for name in 够用到重置 快用完了 两个独立额度池 重置券快到期; do
  start "$name" --date 2027-03-02; at click $([ "$name" = 两个独立额度池 ] && echo 431 || echo 92) 80; sleep 1; shot "o-$name" 684 480; stop
done
for day in 2026-12-25 2026-12-31 2027-01-01 2027-02-05 2027-02-06 2027-02-20 2027-02-14 2027-03-14 2027-04-01 2027-05-01 2027-06-01 2027-06-09 2027-08-08 2027-09-15 2027-10-01 2027-10-08 2027-10-24 2027-10-31 2027-03-28 2027-05-09 2027-06-20 2027-11-25 2027-12-22; do
  start 平时 --date $day; shot "d-$day" 684 374
  at shake 176 10; shot "e-$day" 684 374; stop
done
# The card's color stays the chosen one, open and closed, unless it is set to follow.
for color in purple blue orange; do start 平时 --date 2027-03-02 -backdrop $color; shot "k-$color" 684 374; at click 262 80; sleep 1; shot "k-$color-open" 684 480; stop; done
start 平时 --date 2027-03-02; at click 431 80; sleep 1; shot "k-purple-own" 684 480; stop
start 平时 --date 2027-03-02 -backdropFollows YES; at click 262 80; sleep 1; at click 262 80; sleep 1.2; shot "k-follows" 684 374; stop
# An open detail folds up by itself, with the pointer gone or lying still on the card.
start 平时 --date 2027-03-02; at click 262 80; sleep 0.5; at move 262 600; sleep 3; shot "f-open" 684 480; sleep 8; shot "f-left" 684 480; at click 262 80; sleep 15; shot "f-still-open" 684 480; sleep 9; shot "f-still" 684 480; stop
# Memory must not grow with use.
start 平时 --date 2027-03-02; footprint $pid | sed -n 2p > "$out/growth.txt"; for i in $(seq 12); do for x in 92 262 431; do at click $x 80; sleep 0.4; done; done; sleep 2; footprint $pid | sed -n 2p >> "$out/growth.txt"; heap -s $pid 2>/dev/null | head -14 >> "$out/growth.txt"; stop
start "Antigravity 官方重置" --date 2027-03-02; at click 431 80; sleep 1; shot "o-Antigravity 官方重置" 684 480; stop
start 平时 --date 2027-03-02; at shake 176 10; shot "e-ordinary" 684 374; sleep 1; shot "e-ordinary-2" 684 374; stop
fi
exit 0

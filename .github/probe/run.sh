set -x; mkdir -p probe; swiftc -O macos/tests/mouse.swift -o /tmp/mouse; swiftc -O .github/probe/tool.swift -o /tmp/tool
for key in reduceTransparency reduceMotion; do defaults write com.apple.universalaccess $key -bool false || sudo defaults write "$HOME/Library/Preferences/com.apple.universalaccess" $key -bool false; done
/tmp/mouse screen 1 0; sleep 1
osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.setDesktopImageURLForScreenOptionsError(\$.NSURL.fileURLWithPath('$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name Sonoma.heic)'), \$.NSScreen.mainScreen, \$(), null)"
launchctl enable gui/$(id -u)/com.apple.notificationcenterui.agent; launchctl bootstrap gui/$(id -u) /System/Library/LaunchAgents/com.apple.notificationcenterui.plist; launchctl kickstart -k gui/$(id -u)/com.apple.notificationcenterui.agent
sleep 8
w() { /tmp/tool windows $1 | grep -- '--\|Notification' >> probe/windows.txt; }
s() { screencapture -x -R0,0,1300,700 probe/$1.png; w $1; }
defaults read com.apple.widgets > probe/w1.txt
s 00start
x=278 y=128
go() { /tmp/mouse hold $x $y $2 $3; sleep 0.6; s $1-held; /tmp/mouse up $2 $3; sleep 1.2; w $1; }
now() { read -r x y <<< "$(/tmp/tool windows | awk '/Notification Center -2147483601/ && $8==180 && $6!=8 {print $6+90, $7+90; exit}')"; }
go 01far 900 500; now; screencapture -x -R0,0,1300,700 probe/01far-after.png
# Near the wide one's right side, less and less close. Lined up would be a middle of 458 x 308.
for d in "10 5" "30 20" "50 40" "80 60" "110 20" "140 10"; do read -r dx dy <<< "$d"; go "02side$dx-$dy" $((458 + dx)) $((308 + dy)); now; go away 900 500; now; done
go 03edge 960 940; now; go 04right 1840 500; now; go away 900 500; now
screencapture -x -V 5 -R0,0,1300,700 probe/film.mov & sleep 1.2; /tmp/mouse drag $x $y 490 330; sleep 1; now; /tmp/mouse drag $x $y 700 420; wait
open -a TextEdit; sleep 3; screencapture -x probe/05other.png
exit 0

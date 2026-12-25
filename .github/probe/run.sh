set -x; mkdir -p probe; swiftc -O macos/tests/mouse.swift -o /tmp/mouse; swiftc -O .github/probe/tool.swift -o /tmp/tool
for key in reduceTransparency reduceMotion; do defaults write com.apple.universalaccess $key -bool false || sudo defaults write "$HOME/Library/Preferences/com.apple.universalaccess" $key -bool false; done
/tmp/mouse screen 1 0; sleep 1
s() { screencapture -x probe/$1.png; /tmp/tool windows $1 >> probe/windows.txt; }
( ps aux | grep -i 'notif\|chronod\|widget'; launchctl print-disabled gui/$(id -u); launchctl print gui/$(id -u)/com.apple.notificationcenterui.agent | head -40; ls /System/Library/LaunchAgents | grep -i 'notif\|chron\|widget' ) > probe/ps.txt 2>&1
launchctl enable gui/$(id -u)/com.apple.notificationcenterui.agent; launchctl bootstrap gui/$(id -u) /System/Library/LaunchAgents/com.apple.notificationcenterui.plist; launchctl kickstart -k gui/$(id -u)/com.apple.notificationcenterui.agent
sleep 8; s 1start
/tmp/mouse right 960 500; sleep 1.5; /tmp/mouse click 1042 593; sleep 7; s 2gallery
/tmp/mouse click 1845 12; sleep 3; s 3centre
exit 0

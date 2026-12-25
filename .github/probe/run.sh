set -x; mkdir -p probe; swiftc -O macos/tests/mouse.swift -o /tmp/mouse; swiftc -O .github/probe/tool.swift -o /tmp/tool
for key in reduceTransparency reduceMotion; do defaults write com.apple.universalaccess $key -bool false || sudo defaults write "$HOME/Library/Preferences/com.apple.universalaccess" $key -bool false; done
sw_vers; /tmp/mouse screen 1 0; sleep 2
osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.setDesktopImageURLForScreenOptionsError(\$.NSURL.fileURLWithPath('$(find '/System/Library/Desktop Pictures' -maxdepth 1 -name Sonoma.heic)'), \$.NSScreen.mainScreen, \$(), null)"; sleep 2
s() { screencapture -x probe/$1.png; /tmp/tool windows $1 >> probe/windows.txt; }
/tmp/mouse right 960 500; sleep 1.5; s 1menu
/tmp/mouse click 1042 593; sleep 6; s 2gallery
defaults read com.apple.widgets > probe/w1.txt; defaults read com.apple.notificationcenterui > probe/w2.txt; defaults read com.apple.WindowManager > probe/w3.txt
sleep 6; s 3gallery
/tmp/mouse click 760 760; sleep 3; s 4clicked
/tmp/mouse click 1000 760; sleep 3; s 5clicked
/tmp/mouse click 1200 760; sleep 3; s 6clicked
/tmp/tool keys 53; sleep 2; s 7closed
exit 0
# 3

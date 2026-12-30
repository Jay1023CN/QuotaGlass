#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build/QuotaGlass.app/Contents/{MacOS,Resources/src}
app=build/QuotaGlass.app
swiftc -Osize -whole-module-optimization -Xfrontend -disable-reflection-metadata -Xlinker -dead_strip -target "$(uname -m)-apple-macosx14.0" -framework AppKit macos/*.swift -o "$app/Contents/MacOS/QuotaGlass"
strip -rSTx "$app/Contents/MacOS/QuotaGlass"
cp src/*.mjs "$app/Contents/Resources/src/"
cp macos/icons/*.svg "$app/Contents/Resources/"
cp LICENSE "$app/Contents/Resources/LICENSE"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleExecutable</key><string>QuotaGlass</string><key>CFBundleIdentifier</key><string>com.quotaglass.desktop</string><key>CFBundleName</key><string>QuotaGlass</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>2026.1230.10</string><key>CFBundleVersion</key><string>37</string><key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key><array><string>quotaglass</string></array></dict></array><key>LSUIElement</key><true/><key>LSMinimumSystemVersion</key><string>14.0</string><key>NSHighResolutionCapable</key><true/></dict></plist>
PLIST
codesign --force --sign - "$app"
echo "$PWD/$app"

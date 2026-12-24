#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
app=build/QuotaGlass.app
widget="$app/Contents/PlugIns/QuotaGlassWidget.appex"
target="$(uname -m)-apple-macosx14.0"
mkdir -p "$app/Contents/"{MacOS,Resources/src} "$widget/Contents/"{MacOS,Resources}
swiftc -Osize -target "$target" macos/{main,App,Model,Layout,Motion,Views,DialArtwork,Snapshot,WidgetPage,UpdatePolicy,Updates}.swift -o "$app/Contents/MacOS/QuotaGlass"
swiftc -O -target "$target" -application-extension -Xlinker -e -Xlinker _NSExtensionMain \
  macos/{Snapshot,DialArtwork,Layout,Motion,QuotaWidget,WidgetPage}.swift -o "$widget/Contents/MacOS/QuotaGlassWidget"
cp macos/icons/*.svg "$app/Contents/Resources/"
cp macos/icons/*.svg "$widget/Contents/Resources/"
cp src/*.mjs "$app/Contents/Resources/src/"
cp LICENSE "$app/Contents/Resources/LICENSE"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>QuotaGlass</string>
<key>CFBundleIdentifier</key><string>com.quotaglass.desktop</string>
<key>CFBundleName</key><string>QuotaGlass</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.5.1</string>
<key>CFBundleVersion</key><string>11</string>
<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key><array><string>quotaglass</string></array></dict></array>
<key>LSUIElement</key><true/>
<key>LSMinimumSystemVersion</key><string>14.0</string>
</dict></plist>
PLIST
cat > "$widget/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>QuotaGlassWidget</string>
<key>CFBundleIdentifier</key><string>com.quotaglass.desktop.widget</string>
<key>CFBundleName</key><string>QuotaGlass</string>
<key>CFBundlePackageType</key><string>XPC!</string>
<key>CFBundleShortVersionString</key><string>0.5.1</string>
<key>CFBundleVersion</key><string>11</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string></dict>
</dict></plist>
PLIST
codesign --force --sign - --entitlements macos/Widget.entitlements "$widget"
codesign --force --sign - "$app"
echo "$PWD/$app"

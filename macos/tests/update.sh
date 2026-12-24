#!/bin/bash
# Updates a real copy of the app twice, once to a version that works and once to one that does not.
set -euo pipefail
cd "$(dirname "$0")/../.."
place=$(mktemp -d); app="$place/QuotaGlass.app"
cp -R build/QuotaGlass.app "$app"
version() { plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist"; }
running() { pgrep -f "^$app/Contents/MacOS/QuotaGlass" || true; }
pack() {
  rm -rf "$place/new"; mkdir "$place/new"; cp -R build/QuotaGlass.app "$place/new/"
  plutil -replace CFBundleShortVersionString -string "$1" "$place/new/QuotaGlass.app/Contents/Info.plist"
  if [ -n "${2:-}" ]; then printf '#!/bin/sh\nexit 1\n' > "$place/new/QuotaGlass.app/Contents/MacOS/QuotaGlass"; fi
  codesign --force --sign - "$place/new/QuotaGlass.app" 2>/dev/null
  ditto -c -k --keepParent "$place/new/QuotaGlass.app" "$place/$1.zip"
}
update() { "$app/Contents/MacOS/QuotaGlass" --update "$place/$1.zip" "$1" & sleep "$2"; }

pack 9.0.0; update 9.0.0 15
echo "after a good update: $(version), running: $(running)"
[ "$(version)" = 9.0.0 ] && [ -n "$(running)" ]
[ ! -e "$HOME/Library/Application Support/QuotaGlass/update/previous.app" ]
pkill -f "^$app/Contents/MacOS/QuotaGlass"; sleep 1

pack 9.1.0 broken; update 9.1.0 35
echo "after a broken one: $(version), running: $(running), refused: $(defaults read com.quotaglass.desktop refusedUpdate)"
[ "$(version)" = 9.0.0 ] && [ -n "$(running)" ] && [ "$(defaults read com.quotaglass.desktop refusedUpdate)" = 9.1.0 ]
pkill -f "^$app/Contents/MacOS/QuotaGlass"

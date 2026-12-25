#!/bin/bash
set -uo pipefail
cd "$(dirname "$0")/../.."
mkdir -p out/states; node tests/scenarios.mjs out/states > /dev/null
app=$PWD/build/QuotaGlass.app/Contents/MacOS/QuotaGlass
report() { echo "== $1"; sudo footprint -p $pid | head -20; sudo heap -s -H $pid 2>/dev/null | head -40; sudo malloc_history $pid -allBySize 2>/dev/null | grep -v '^$' | cut -c1-1800 | head -14; }
MallocStackLogging=lite "$app" --state "out/states/平时.json" & pid=$!; sleep 8; report still; kill $pid
MallocStackLogging=lite "$app" & pid=$!; sleep 25; report real; sudo leaks $pid | tail -5; kill $pid
"$app" & pid=$!; sleep 20; footprint -p $pid | head -16; kill $pid; exit 0

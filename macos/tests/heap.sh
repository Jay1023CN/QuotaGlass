#!/bin/bash
set -uo pipefail
cd "$(dirname "$0")/../.."
mkdir -p out/states; node tests/scenarios.mjs out/states > /dev/null
app=$PWD/build/QuotaGlass.app/Contents/MacOS/QuotaGlass
report() { echo "== $1"; sudo footprint -p $pid | head -20; sudo heap -s -H $pid 2>/dev/null | head -40; sudo malloc_history $pid -allBySize 2>/dev/null | grep -v '^$' | cut -c1-1800 | head -14; }
for relief in 0 1; do
  QUOTAGLASS_KEEP=$relief "$app" & pid=$!
  for t in 3 10 12; do sleep $t; echo "keep=$relief +$t: $(footprint -p $pid | grep -E 'Footprint|MALLOC_' | tr -s ' ' | tr '\n' ';')"; done; kill $pid; sleep 1
done; exit 0

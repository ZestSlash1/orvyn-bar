#!/bin/bash
# Starts the packaged app, lets it settle and prints what it costs. Ends it again. Given a file name, it also saves a
# picture of the display there.
set -euo pipefail
cd "$(dirname "$0")/../.."
"target/mac/Orvyn Bar.app/Contents/MacOS/orvyn-bar" &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
seconds() { ps -o time= -p "$pid" | awk -F'[:.]' '{ print ($1 * 60) + $2 + $3 / 100 }'; }

sleep 12
if [ -n "${1:-}" ]; then screencapture -x -m "$1"; fi
before=$(seconds)
sleep 20
after=$(seconds)
sw_vers
uname -m
# The figure that Activity Monitor calls "Memory".
/usr/bin/footprint -p "$pid" | grep -i "footprint" || true
ps -o rss=,pid= -p "$pid" | awk '{ printf "Resident: %.1f MB\n", $1 / 1024 }'
awk -v a="$before" -v b="$after" 'BEGIN { printf "Processor: %.2f%% of one core over 20 seconds\n", (b - a) / 20 * 100 }'

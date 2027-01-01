#!/bin/bash
# Takes the packed app, puts it into Applications the way a person does, opens it, and removes it again. It fails if
# anything is missing or left behind. It is for GitHub's Macs: on your own it would replace the bar you use.
#   packaging/mac/check.sh <Orvyn-Bar-macOS.zip> [file for a picture]
set -euo pipefail
app="/Applications/Orvyn Bar.app"
program="$app/Contents/MacOS/orvyn-bar"
agent="$HOME/Library/LaunchAgents/com.orvyn.bar.plist"
ok() { echo "ok    $1"; }
fail() { echo "Not so: $1"; exit 1; }
bars() { pgrep -f "$program" | wc -l | tr -d ' '; }

ditto -x -k "$1" /Applications
codesign --verify --strict "$app" && ok "its signature holds"
[ "$(lipo -archs "$program" | tr ' ' '\n' | sort | xargs)" = "arm64 x86_64" ] && ok "it is for Intel and Apple Silicon" || fail "it is for both processors"

open "$app"
sleep 12
[ "$(bars)" = 1 ] && ok "it runs, once, on $(uname -m) with macOS $(sw_vers -productVersion)" || fail "it runs"
[ -f "$agent" ] && plutil -lint "$agent" > /dev/null && ok "it opens at login" || fail "it opens at login"
if [ -n "${2:-}" ]; then
    screencapture -x -m "$2"
    swift "$(dirname "$0")/keys.swift" "${2%.png}-writing.png"
    written=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["servers"])' "$HOME/Library/Application Support/Orvyn Bar/config.json")
    [ "$written" = "[{'name': 'Website', 'host': 'example.com', 'port': 8443, 'url': 'https://example.com:8443/status'}]" ] &&
        ok "a server written into the settings is in the file" || fail "a server written into the settings is in the file: $written"
fi
pid=$(pgrep -f "$program")
"$program" &
sleep 2
[ "$(pgrep -f "$program")" = "$pid" ] && ok "a second start changes nothing" || fail "a second start changes nothing"
"$program" --quit
[ "$(bars)" = 0 ] && ok "it quits when asked" || fail "it quits when asked"

rm "$agent"
open "$app"
sleep 5
[ "$(bars)" = 1 ] && ok "it starts again" || fail "it starts again"
[ ! -e "$agent" ] && ok "switched off, it stays off at login" || fail "switched off, it stays off at login"
"$program" --uninstall
[ "$(bars)" = 0 ] && [ ! -e "$agent" ] && ok "removing ends it and leaves nothing at login" || fail "removing it"
rm -rf "$app"

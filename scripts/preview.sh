#!/bin/zsh
# Build and launch Pulse Preview beside a running Pulse without reading or writing the real app or its folder.
# Usage: ./scripts/preview.sh
set -euo pipefail
cd "$(dirname "$0")/.."

if (( $# > 0 )); then
    print -u2 -- "Usage: $0"
    exit 2
fi

PREVIEW_APP="$PWD/.build/preview/Pulse Preview.app"

./package.sh --preview
# Quit any running Pulse Preview by exact bundle ID only (never pkill Pulse) and wait for it to exit.
swift -e '
import AppKit
let id = "io.github.tommyent.pulse.preview"
let running = NSRunningApplication.runningApplications(withBundleIdentifier: id)
for app in running { app.terminate() }
let deadline = Date().addingTimeInterval(5)
while Date() < deadline {
    if NSRunningApplication.runningApplications(withBundleIdentifier: id).isEmpty { break }
    Thread.sleep(forTimeInterval: 0.1)
}
for app in NSRunningApplication.runningApplications(withBundleIdentifier: id) {
    app.forceTerminate()
}
let forceDeadline = Date().addingTimeInterval(2)
while Date() < forceDeadline {
    if NSRunningApplication.runningApplications(withBundleIdentifier: id).isEmpty { break }
    Thread.sleep(forTimeInterval: 0.05)
}
'

open -g "$PREVIEW_APP"
echo "opened in background: $PREVIEW_APP"

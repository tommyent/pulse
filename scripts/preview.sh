#!/bin/zsh
# Build and launch Pulse Preview beside a running Pulse without touching the real app or its folder.
# Usage: ./scripts/preview.sh [--reseed]
set -euo pipefail
cd "$(dirname "$0")/.."

PREVIEW_BUNDLE_ID="io.github.tommyent.pulse.preview"
PREVIEW_APP="$PWD/.build/preview/Pulse Preview.app"
REAL_DIR="$HOME/Library/Application Support/Pulse"
PREVIEW_DIR="$HOME/Library/Application Support/Pulse Preview"

RESEED=0
for arg in "$@"; do
    case "$arg" in
        --reseed) RESEED=1 ;;
        *) print -u2 -- "Usage: $0 [--reseed]"; exit 2 ;;
    esac
done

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

# First run only (or with --reseed): seed themes, wallpapers, and state.json read-only from Pulse,
# turn breaks and battery alerts off, and place the preview rail on the opposite screen edge.
if [[ ! -f "$PREVIEW_DIR/state.json" ]] || (( RESEED )); then
    mkdir -p "$PREVIEW_DIR/Themes"
    if [[ -d "$REAL_DIR/Themes" ]]; then
        for f in "$REAL_DIR/Themes"/*.json(N); do
            cp "$f" "$PREVIEW_DIR/Themes/$(basename "$f")"
        done
    fi
    if [[ -d "$REAL_DIR/Wallpapers" ]]; then
        mkdir -p "$PREVIEW_DIR/Wallpapers"
        for f in "$REAL_DIR/Wallpapers"/*(N); do
            [[ -f "$f" ]] && cp "$f" "$PREVIEW_DIR/Wallpapers/$(basename "$f")"
        done
    fi

    python3 "$PWD/scripts/seed-preview-state.py" "$REAL_DIR/state.json" "$PREVIEW_DIR/state.json"

    # Clear saved preview window frame / railAnchor so the rail docks cleanly on the opposite edge.
    defaults delete "$PREVIEW_BUNDLE_ID" "NSWindow Frame PulseOverlay" 2>/dev/null || true
    defaults delete "$PREVIEW_BUNDLE_ID" "railAnchor" 2>/dev/null || true
    echo "seeded: $PREVIEW_DIR (opposite edge from real Pulse)"
fi

open -g "$PREVIEW_APP"
echo "opened in background: $PREVIEW_APP"

#!/bin/zsh
# Compile the app's Grok adapter standalone (no SwiftPM, no macros needed) and run it.
# Live runs (without --offline) hit real xAI endpoints and may refresh ~/.grok/auth.json — requires the owner's OK before running.
# Fresh output dir each run: overwriting the same binary inode trips macOS's stale-signature SIGKILL.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR="$(mktemp -d)"
trap 'trash "$DIR" >/dev/null 2>&1 || true' EXIT
OUT="$DIR/grok-check"
export CLANG_MODULE_CACHE_PATH="$PWD/.build/module-cache"
LIVE_FLAGS=("-D" "PULSE_LIVE_GROK_DIAGNOSTIC")
for arg in "$@"; do
    if [[ "$arg" == "--offline" ]]; then LIVE_FLAGS=(); break; fi
done
swiftc -O "${LIVE_FLAGS[@]}" -o "$OUT" Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift scripts/grok-check/main.swift
codesign -s - "$OUT" 2>/dev/null || true
"$OUT" "$@"

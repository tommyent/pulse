#!/bin/zsh
# Compile the app's Grok adapter standalone (no SwiftPM, no macros needed) and run it live.
# Fresh output dir each run: overwriting the same binary inode trips macOS's stale-signature SIGKILL.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR="$(mktemp -d)"
trap 'rm -rf "$DIR"' EXIT
OUT="$DIR/grok-check"
export CLANG_MODULE_CACHE_PATH="$PWD/.build/module-cache"
swiftc -O -o "$OUT" Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift scripts/grok-check/main.swift
codesign -s - "$OUT" 2>/dev/null || true
"$OUT" "$@"

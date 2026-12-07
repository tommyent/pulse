#!/bin/zsh
# Compile the pet's Codex client standalone and run it live against the signed-in Codex CLI.
# Live run against the signed-in Codex CLI — requires the owner's OK before running.
# Fresh output dir each run: overwriting the same binary inode trips macOS's stale-signature SIGKILL.
set -euo pipefail
cd "$(dirname "$0")/.."
DIR="$(mktemp -d)"
trap 'trash "$DIR" >/dev/null 2>&1 || true' EXIT
OUT="$DIR/codex-chat-check"
export CLANG_MODULE_CACHE_PATH="$PWD/.build/module-cache"
swiftc -O -D PULSE_LIVE_CODEX_DIAGNOSTIC -o "$OUT" Sources/PulseCore/Models.swift Sources/Pulse/CodexChat.swift Sources/Pulse/VoiceBridge.swift Sources/Pulse/PetApprovals.swift scripts/codex-chat/main.swift
codesign -s - "$OUT" 2>/dev/null || true
"$OUT"

#!/bin/zsh
# Offline checks only: no sign-ins, account requests, or microphone capture.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
export CLANG_MODULE_CACHE_PATH="$PWD/.build/module-cache"   # shared across runs, rebuilt only when sources change
./Checks/SDKStampChecks.sh
swiftc Sources/Pulse/DockGeometry.swift Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Checks/OverlayChecks.swift -o "$OUT/overlay"
"$OUT/overlay"
swiftc Sources/Pulse/OverlayPanel.swift Checks/KeyboardChecks.swift -o "$OUT/keyboard"
"$OUT/keyboard"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Checks/RefreshChecks.swift -o "$OUT/refresh"
"$OUT/refresh"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Checks/LimitAlertChecks.swift -o "$OUT/limit"
"$OUT/limit"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Checks/ForecastChecks.swift -o "$OUT/forecast"
"$OUT/forecast" -AppleLocale en_US
TZ=Asia/Kolkata "$OUT/forecast" -AppleLocale en_GB   # a 24-hour clock, in a zone whose hours fall on UTC's half hours
swiftc Sources/PulseCore/*.swift Checks/UsageCLIChecks.swift -o "$OUT/usage-cli"
"$OUT/usage-cli" -AppleLocale en_US
TZ=Asia/Kolkata "$OUT/usage-cli" -AppleLocale en_GB
swiftc Sources/PulseCore/*.swift Sources/PulseCLI/main.swift -o "$OUT/pulse"
[[ "$("$OUT/pulse" --help)" == *"Usage: pulse"* ]]
[[ "$("$OUT/pulse" usage --help)" == *"Usage: pulse usage"* ]]
[[ "$("$OUT/pulse" --version)" == pulse\ * ]]
if "$OUT/pulse" bogus >/dev/null 2>&1; then echo "pulse should reject unknown subcommands"; exit 1; fi
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Battery.swift Checks/BatteryChecks.swift -o "$OUT/battery"
"$OUT/battery"
swiftc Sources/Pulse/CodexPetSprite.swift Checks/CodexPetChecks.swift -o "$OUT/pet"
"$OUT/pet"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Breaks.swift Sources/Pulse/BreakTricks.swift Sources/Pulse/RexAgents.swift Checks/BreakChecks.swift -o "$OUT/break"
"$OUT/break"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Breaks.swift Sources/Pulse/RexAgents.swift Sources/Pulse/Agents.swift Sources/Pulse/AgentContext.swift Sources/Pulse/MicrophoneWatch.swift Checks/AgentChecks.swift -o "$OUT/agents"
"$OUT/agents"
swiftc Sources/Pulse/Inbox.swift Sources/Pulse/Arrivals.swift Sources/Pulse/InboxLaunch.swift Checks/InboxChecks.swift -o "$OUT/inbox"
"$OUT/inbox"
swiftc Sources/Pulse/BreakHats.swift Sources/Pulse/BreakTricks.swift Sources/Pulse/CodexPetSprite.swift Checks/BreakHatChecks.swift -o "$OUT/hats"
"$OUT/hats"
SPARKLE="$PWD/.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-arm64_x86_64"
[[ -d "$SPARKLE" ]] || swift package resolve   # the views link Sparkle
swiftc -F "$SPARKLE" -Xlinker -rpath -Xlinker "$SPARKLE" \
    Sources/PulseCore/*.swift $(find Sources/Pulse -name "*.swift" ! -name PulseApp.swift) Checks/SettingsStateChecks.swift Checks/ThemeChecks.swift -o "$OUT/state"
"$OUT/state"
swiftc -F "$SPARKLE" -Xlinker -rpath -Xlinker "$SPARKLE" \
    Sources/PulseCore/*.swift $(find Sources/Pulse -name "*.swift" ! -name PulseApp.swift) Checks/PreviewChecks.swift -o "$OUT/preview"
"$OUT/preview"
./Checks/ClassicRenderChecks.sh   # Glass and Gloss draw byte for byte as before skins
swiftc Sources/PulseCore/Models.swift Sources/Pulse/HotKey.swift Checks/VoiceShortcutChecks.swift -o "$OUT/voice-shortcut"
"$OUT/voice-shortcut"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift Sources/Pulse/HotKey.swift Checks/SecurityChecks.swift -o "$OUT/security"
"$OUT/security"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift Sources/Pulse/HotKey.swift Checks/PlanLabelChecks.swift -o "$OUT/plan-labels"
"$OUT/plan-labels"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift Sources/Pulse/HotKey.swift Checks/SignInChecks.swift -o "$OUT/sign-in"
"$OUT/sign-in"
swiftc Sources/PulseCore/Models.swift Sources/Pulse/Skin.swift Sources/Pulse/Adapters.swift Sources/Pulse/GrokLogin.swift Sources/Pulse/HotKey.swift Checks/UsageParserChecks.swift -o "$OUT/usage-parsers"
"$OUT/usage-parsers"
./scripts/grok-check.sh --offline
swiftc Sources/PulseCore/Models.swift Sources/Pulse/CodexChat.swift Sources/Pulse/VoiceBridge.swift Sources/Pulse/PetApprovals.swift Checks/CodexSessionChecks.swift -o "$OUT/codex-session"
"$OUT/codex-session"

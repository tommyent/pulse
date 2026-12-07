#!/bin/zsh
# Gloss and Glass (ids classic-solid and classic-glass) draw byte for byte as they did before skins: ClassicRender.swift's
# fixture, rendered with the sources at BASE (the last commit before skins) and with today's, must give identical RGBA bytes
# at 1x and 2x. Their colours changed since, on purpose (0.5.0: surface, track, gloss, Codex and Antigravity), so BASE gets
# ClassicColours.patch first: the same colours in the code before skins. A later colour change goes into that patch too. So
# did the usage bar, once flat themes stopped drawing it with a native ProgressView (grey in a window that isn't key): BASE draws today's capsule.
# Usage: Checks/ClassicRenderChecks.sh [base-revision]. Needs the repository's history.
set -euo pipefail
cd "$(dirname "$0")/.."
BASE=${1:-f7e5f5c}
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
git cat-file -e "$BASE^{commit}" || { echo "Classic render check: $BASE is not in this checkout's history"; exit 1; }
mkdir -p "$OUT/base" "$OUT/head-out" "$OUT/base-out"
git archive "$BASE" Sources | tar -x -C "$OUT/base"
(cd "$OUT/base" && git apply "$OLDPWD/Checks/ClassicColours.patch")
SPARKLE="$PWD/.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-arm64_x86_64"
build() {   # output binary, sources folder(s)
    local out="$1"; shift
    swiftc -F "$SPARKLE" -Xlinker -rpath -Xlinker "$SPARKLE" \
        $(find "$@" -name "*.swift" ! -name PulseApp.swift) Checks/ClassicRender.swift -o "$out"
}
build "$OUT/base-render" "$OUT/base/Sources/Pulse"
build "$OUT/head-render" Sources/PulseCore Sources/Pulse
"$OUT/base-render" "$PWD/Sources/Pulse" "$OUT/base-out" >/dev/null
"$OUT/head-render" "$PWD/Sources/Pulse" "$OUT/head-out" >/dev/null
for look in classic classic-glass; do
    for scale in 1x 2x; do
        cmp -s "$OUT/base-out/$look-$scale.rgba" "$OUT/head-out/$look-$scale.rgba" \
            || { echo "Classic render check FAILED for $look at $scale: pixels differ from $BASE with ClassicColours.patch"; exit 1; }
    done
done
echo "Classic render check passed: identical bytes to $BASE with its colour patch at 1x and 2x, Solid and Glass"

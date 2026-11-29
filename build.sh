#!/bin/zsh
# Ad-hoc signing works on any Mac; optionally set CODE_SIGN_IDENTITY to your own identity.
set -euo pipefail
cd "$(dirname "$0")"
swift build "$@"
BIN_DIR="$(swift build "$@" --show-bin-path)"
./scripts/stamp-sdk.sh "$BIN_DIR/Pulse"
./scripts/stamp-sdk.sh "$BIN_DIR/PulseCLI"
codesign -f -s "${CODE_SIGN_IDENTITY:--}" --identifier io.github.tommyent.pulse "$BIN_DIR/Pulse"
codesign -f -s "${CODE_SIGN_IDENTITY:--}" --identifier io.github.tommyent.pulse.cli "$BIN_DIR/PulseCLI"
echo "signed: io.github.tommyent.pulse, io.github.tommyent.pulse.cli"

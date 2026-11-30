#!/bin/zsh
# SPM stamps its deployment target as the SDK; record the SDK actually used before signing.
set -euo pipefail
SDK="$(xcrun --sdk macosx --show-sdk-version)"
MINOS="$(xcrun vtool -show-build "$1" | awk '
    $1 == "minos" { if (minos && $2 != minos) bad = 1; minos = $2 }
    END { if (bad || !minos) exit 1; print minos }
')"
xcrun vtool -set-build-version macos "$MINOS" "$SDK" -replace -output "$1" "$1"
BUILD="$(xcrun vtool -show-build "$1")"
if ! print -r -- "$BUILD" | awk -v sdk="$SDK" -v minos="$MINOS" '
    $1 == "sdk" { sdks++; if ($2 != sdk) bad = 1 }
    $1 == "minos" { targets++; if ($2 != minos) bad = 1 }
    END { exit bad || !targets || sdks != targets }
'; then
    print -u2 -- "Incorrect build version: expected macOS $MINOS and SDK $SDK"
    exit 1
fi
print -r -- "$BUILD"

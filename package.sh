#!/bin/zsh
# Build Pulse.app into .build; `./package.sh --install` also puts it in /Applications.
# `./package.sh --preview` builds `.build/preview/Pulse Preview.app` (never installs or touches Pulse).
# Local builds can set CODE_SIGN_IDENTITY. Release staging is ad-hoc until release.sh signs it.
set -euo pipefail
cd "$(dirname "$0")"
[[ -f .env ]] && source .env
SIGN_IDENTITY="${CODE_SIGN_IDENTITY:--}"
[[ -z "${PULSE_RELEASE:-}" ]] || SIGN_IDENTITY=-
INSTALL=0
FORCE=0
PREVIEW=0
ARGS=()
for a in "$@"; do
    case "$a" in
        --install) INSTALL=1 ;;
        --force) FORCE=1 ;;   # with --install: allow replacing a newer installed build
        --preview) PREVIEW=1 ;;
        *) ARGS+=("$a") ;;
    esac
done
if (( PREVIEW && INSTALL )); then
    print -u2 -- "error: --preview cannot be combined with --install"
    exit 1
fi
set -- "${ARGS[@]}"

swift build -c release "$@"
BIN_DIR="$(swift build -c release "$@" --show-bin-path)"
if (( PREVIEW )); then
    mkdir -p .build/preview
    STAGE="$(mktemp -d .build/preview/stage.XXXXXX)"
    APP_NAME="Pulse Preview"
    BUNDLE_ID="io.github.tommyent.pulse.preview"
    EXEC_NAME="Pulse Preview"
    APP="$STAGE/Pulse Preview.app"
    mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
else
    STAGE="$(mktemp -d .build/package.XXXXXX)"
    APP_NAME="Pulse"
    BUNDLE_ID="io.github.tommyent.pulse"
    EXEC_NAME="Pulse"
    APP="$STAGE/Pulse.app"
    mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Helpers" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
fi
cat > "$APP/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleIdentifier</key><string>__BUNDLE_ID__</string>
    <key>CFBundleName</key><string>__APP_NAME__</string>
    <key>CFBundleDisplayName</key><string>__APP_NAME__</string>
    <key>CFBundleExecutable</key><string>__EXEC_NAME__</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.10.0</string>
    <key>CFBundleVersion</key><string>19</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSUIElement</key><true/>
</dict></plist>
EOF
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $BUNDLE_ID" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleName $APP_NAME" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName $APP_NAME" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleExecutable $EXEC_NAME" "$APP/Contents/Info.plist"
if (( ! PREVIEW )); then
    /usr/libexec/PlistBuddy -c "Add :NSMicrophoneUsageDescription string Live voice with the Codex pet uses your microphone." "$APP/Contents/Info.plist"
    /usr/libexec/PlistBuddy -c "Add :SUFeedURL string https://tommyent.github.io/pulse/appcast.xml" "$APP/Contents/Info.plist"
    /usr/libexec/PlistBuddy -c "Add :SUPublicEDKey string b+88Zfi9JKSrvlROjgKWtc55KNWhZp5Pa/XkLT+2EQ4=" "$APP/Contents/Info.plist"
fi
# A build that isn't a release names its commit (About Pulse, the foot of Settings), so test builds of one version
# can be told apart; release.sh sets PULSE_RELEASE.
if [[ -z "${PULSE_RELEASE:-}" ]]; then
    COMMIT="$(git rev-parse --short=7 HEAD 2>/dev/null || echo unknown)"
    git diff --quiet HEAD -- . ':(exclude)windows' 2>/dev/null || COMMIT+="-dirty"   # windows/ is not part of this app
    /usr/libexec/PlistBuddy -c "Add :PulseCommit string $COMMIT" "$APP/Contents/Info.plist"
fi

cp "$BIN_DIR/Pulse" "$APP/Contents/MacOS/$EXEC_NAME"
if (( ! PREVIEW )); then
    cp "$BIN_DIR/PulseCLI" "$APP/Contents/Helpers/pulse"
    chmod 755 "$APP/Contents/Helpers/pulse"
fi
cp -R "$BIN_DIR/Pulse_Pulse.bundle" "$APP/Contents/Resources/"
if (( PREVIEW )); then
    swift scripts/preview-icon.swift Sources/Pulse/Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
else
    cp Sources/Pulse/Resources/AppIcon.icns "$APP/Contents/Resources/"
fi
# Sparkle with its symlinks and permissions; its XPC services are for sandboxed apps, so they stay out
rsync -a --exclude XPCServices "$BIN_DIR/Sparkle.framework" "$APP/Contents/Frameworks/"
# A private build umask also applies to copied resources. Other accounts need to open the installed app.
umask 022
chmod -R a+rX,go-w "$APP"
codesign -f -s "$SIGN_IDENTITY" "$APP/Contents/Frameworks/Sparkle.framework"   # resealed without them

./scripts/stamp-sdk.sh "$APP/Contents/MacOS/$EXEC_NAME"
if (( ! PREVIEW )); then
    ./scripts/stamp-sdk.sh "$APP/Contents/Helpers/pulse"
    codesign -f -s "$SIGN_IDENTITY" --identifier io.github.tommyent.pulse.cli "$APP/Contents/Helpers/pulse"
fi
codesign -f -s "$SIGN_IDENTITY" "$APP"   # the identifier comes from Info.plist
codesign --verify --deep --strict "$APP"

if (( PREVIEW )); then
    DEST=".build/preview/Pulse Preview.app"
    if [[ -e "$DEST" ]]; then
        trash "$DEST"
    fi
    mv "$APP" "$DEST"
    rmdir "$STAGE"
    echo "built: $DEST"
    exit 0
fi

# Preserve previous builds for rollback; the stage folder is gone once the bundle is in place.
if [[ -e .build/Pulse.app ]]; then
    PREVIOUS="$(mktemp -d .build/previous.XXXXXX)"
    mv .build/Pulse.app "$PREVIOUS/Pulse.app"
fi
mv "$APP" .build/Pulse.app
rmdir "$STAGE"
echo "built: .build/Pulse.app"
if (( INSTALL )); then
    # A checkout on an older branch would otherwise silently drop whatever the installed build has since.
    if [[ -e /Applications/Pulse.app ]] && (( ! FORCE )); then
        INSTALLED="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' /Applications/Pulse.app/Contents/Info.plist)"
        BUILT="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' .build/Pulse.app/Contents/Info.plist)"
        if (( BUILT < INSTALLED )); then
            print -u2 -- "not installed: this is build $BUILT and /Applications has build $INSTALLED. Use --force to replace it anyway."
            exit 1
        fi
    fi
    pkill -x Pulse 2>/dev/null || true
    # an installed copy is never deleted: it goes to the Trash
    if [[ -e /Applications/Pulse.app ]]; then
        mv /Applications/Pulse.app ~/.Trash/"Pulse $(date +%Y%m%d-%H%M%S).app"
    fi
    cp -R .build/Pulse.app /Applications/Pulse.app
    echo "installed: /Applications/Pulse.app"
else
    echo "add --install to put it in /Applications"
fi

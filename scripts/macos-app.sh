#!/usr/bin/env bash
# Makes ORB-338X.app from the UI binary (and optionally the CLI binary) (task-110).
#
#   scripts/macos-app.sh OUT_DIR UI_BINARY [CLI_BINARY]
#
# OUT_DIR/ORB-338X.app gets:
#   Contents/MacOS/ORB-338X      the UI (CFBundleExecutable)
#   Contents/MacOS/orb             the CLI, if given
#   Contents/Resources/ORB-338X.icns   the app_icon part, rendered by `ui-art iconset`
#   Contents/Info.plist
# and is signed ad hoc (`codesign -s -`; orb first, then the bundle, whose seal covers both):
# Apple silicon refuses an unsigned bundle, and there is no Developer ID signing or
# notarization (docs/building.md). The bundle is what gives the Dock
# and Activity Monitor the name and the icon: an unbundled binary has no CFBundleIconFile.
#
# The version is the build time (SOURCE_DATE_EPOCH, default now; the number the About box
# shows): CFBundleShortVersionString and CFBundleVersion are YYYY.MMDD.HHMM (e.g. 2026.1028.1930;
# at most three integers; scripts/version.sh), and OpenRBBuildTime is the full
# `2026-10-28 19:30:00 UTC`. Both bundle keys are the time and not a commit count: it orders
# builds across checkouts and branches, and the file name of the .dmg carries the same version.
# The binary got its own SOURCE_DATE_EPOCH when it was built: a bundle made with another one
# (scripts/macos-dev-app.sh after a plain cargo build) can differ from its About box.
#
# Environment: SOURCE_DATE_EPOCH, ICNS (an existing .icns: skips rendering one), BUNDLE_ID
# (default net.emphased.openrb338), APP_NAME (default ORB-338X: the bundle's and the shown
# name), APP_ENV (lines NAME=VALUE: the app's environment when it is opened, LSEnvironment).
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?usage: scripts/macos-app.sh OUT_DIR UI_BINARY [CLI_BINARY]}
ui=${2:?usage: scripts/macos-app.sh OUT_DIR UI_BINARY [CLI_BINARY]}
cli=${3:-}
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(date +%s)}
version=$("$root/scripts/version.sh")   # 2026.1028.1930
build=$version
built="$("$root/scripts/version.sh" --time) UTC"   # 2026-10-28 19:30:00 UTC
bundle_id=${BUNDLE_ID:-net.emphased.openrb338}

[ "$(uname -s)" = Darwin ] || { echo "macOS only (iconutil, codesign)" >&2; exit 1; }

name=${APP_NAME:-ORB-338X}
app=$out/$name.app
environment=""
if [ -n "${APP_ENV:-}" ]; then
    xml() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }
    environment=$(printf '%s\n' "$APP_ENV" | xml |
        sed -E 's|^([^=]+)=(.*)$|        <key>\1</key><string>\2</string>|')
    environment=$(printf '    <key>LSEnvironment</key>\n    <dict>\n%s\n    </dict>\n' \
        "$environment")
fi
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp -p "$ui" "$app/Contents/MacOS/ORB-338X"
chmod 755 "$app/Contents/MacOS/ORB-338X"
if [ -n "$cli" ]; then
    cp -p "$cli" "$app/Contents/MacOS/orb"
    chmod 755 "$app/Contents/MacOS/orb"
fi

# The icon: the committed app_icon part at the iconset sizes (16 to 1024), then iconutil.
if [ -n "${ICNS:-}" ]; then
    cp "$ICNS" "$app/Contents/Resources/ORB-338X.icns"
else
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    cargo run --manifest-path "$root/Cargo.toml" --release --locked -q -p orb-ui-art --bin ui-art \
        -- iconset "$tmp/ORB-338X.iconset" >/dev/null
    iconutil -c icns "$tmp/ORB-338X.iconset" -o "$app/Contents/Resources/ORB-338X.icns"
fi

# The oldest macOS the binaries run on: the highest minos of the Mach-O headers.
minos=$(otool -l "$app/Contents/MacOS/ORB-338X" | awk '
    $1 == "minos" { print $2 }
    $1 == "cmd" && $2 == "LC_VERSION_MIN_MACOSX" { want = 1 }
    want && $1 == "version" { print $2; want = 0 }' | sort -V | tail -1)
[ -n "$minos" ] || { echo "no minos in the Mach-O headers of $ui" >&2; exit 1; }

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>ORB-338X</string>
    <key>CFBundleIconFile</key>
    <string>ORB-338X</string>
    <key>CFBundleIdentifier</key>
    <string>$bundle_id</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>$name</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$build</string>
    <key>OpenRBBuildTime</key>
    <string>$built</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.music</string>
    <key>LSMinimumSystemVersion</key>
    <string>$minos</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright (C) 2026 the ORB-338X authors. GPL-3.0-only.</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>ORB-338X Song</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Owner</string>
            <key>CFBundleTypeIconFile</key>
            <string>ORB-338X</string>
            <key>LSItemContentTypes</key>
            <array><string>net.emphased.openrb338.rbsx</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key>
            <string>ReBirth Song</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Default</string>
            <key>CFBundleTypeIconFile</key>
            <string>ORB-338X</string>
            <key>LSItemContentTypes</key>
            <array><string>com.propellerheads.rebirth.rbs</string></array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key>
            <string>net.emphased.openrb338.rbsx</string>
            <key>UTTypeDescription</key>
            <string>ORB-338X Song</string>
            <key>UTTypeConformsTo</key>
            <array><string>public.data</string></array>
            <key>UTTypeIconFile</key>
            <string>ORB-338X</string>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key>
                <array><string>rbsx</string></array>
            </dict>
        </dict>
    </array>
    <key>UTImportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key>
            <string>com.propellerheads.rebirth.rbs</string>
            <key>UTTypeDescription</key>
            <string>ReBirth Song</string>
            <key>UTTypeConformsTo</key>
            <array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key>
                <array><string>rbs</string></array>
            </dict>
        </dict>
    </array>
$environment
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist" >/dev/null

# Ad hoc: the CLI first (explicitly: the linker only signed it on its own), then the bundle,
# whose seal covers both executables. No --deep.
if [ -n "$cli" ]; then
    codesign --force --sign - "$app/Contents/MacOS/orb"
fi
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

# Fixed times (SOURCE_DATE_EPOCH, default now) so two builds of one input have equal files.
stamp=$(TZ=UTC date -r "${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m%d%H%M.%S)
find "$app" -exec touch -h -t "$stamp" {} +
echo "made $app (version $version, build $build, macOS $minos or newer)"

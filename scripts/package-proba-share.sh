#!/usr/bin/env bash
# Builds the trial version's images to give to others (this fork), for both Macs, and the
# source code they are made from (GPL-3.0: it goes with them), into dist/PROBA/share/:
#
#   ORB-338X-PROBA-<YYYY.MMDD.HHMM>-AppleSilicon.dmg
#   ORB-338X-PROBA-<YYYY.MMDD.HHMM>-Intel.dmg
#   ORB-338X-PROBA-<YYYY.MMDD.HHMM>-source.tar.gz
#
# Unlike package-proba-dmg.sh's, these have nothing of the machine that built them: the app
# keeps its settings in its user's `ORB-338X PROBA` folder (settings.rs), and the binaries are
# scripts/build.sh's. Everything must be committed, as the source is the commit's.
#
#   scripts/package-proba-share.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
[ -z "$(git status --porcelain -uno)" ] || { echo "commit the changes first" >&2; exit 1; }
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(date +%s)}
version=$(scripts/version.sh)
out=$root/dist/PROBA/share
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export APP_NAME="ORB-338X PROBA"
export BUNDLE_ID=net.emphased.openrb338.proba
export APP_ENV="ORB_UI_EDITION=PROBA"

git archive --format=tar.gz --prefix="ORB-338X-PROBA-$version/" \
    -o "$out/ORB-338X-PROBA-$version-source.tar.gz" HEAD -- . ':!.claude'

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    case $target in
        aarch64-*) arch=arm64 name=AppleSilicon desc="Macs with Apple silicon (M1 and newer)" ;;
        *) arch=x86_64 name=Intel desc="Intel Macs" ;;
    esac
    # not dist/<target>/, where a release's files are
    DIST=$work/dist scripts/build.sh "$target"
    bin=$work/dist/$target/bin/ORB-338X
    archs=$(lipo -archs "$bin")
    [ "$archs" = "$arch" ] || { echo "not $arch only: $archs" >&2; exit 1; }
    if strings "$bin" | grep -F "$HOME" >/dev/null; then
        echo "the binary names the home folder" >&2
        exit 1
    fi
    stage=$work/$target
    mkdir -p "$stage"
    scripts/macos-app.sh "$stage" "$bin"
    ln -s /Applications "$stage/Applications"
    cp LICENSE "$stage/LICENSE"
    cat > "$stage/README.txt" <<EOF
ORB-338X PROBA $version: a trial version, for $desc.

Install: drag "ORB-338X PROBA" onto Applications. It lives beside an installed ORB-338X and has
its own settings. Keep copies of your songs: songs saved with it may not play the same in
other versions.

The app is not notarized by Apple, so macOS blocks it the first time:
  - macOS 15 and newer: open it once (it is refused), then System Settings > Privacy & Security,
    scroll to Security and click "Open Anyway".
  - macOS 14 and older: right-click the app, choose Open, then Open.

Free software under the GNU General Public License, version 3 only (LICENSE). Its source code
is ORB-338X-PROBA-$version-source.tar.gz, which comes with this image: pass both on.
Based on OpenRB-338, https://github.com/pingw33n/openrb-338
EOF
    dmg=$out/ORB-338X-PROBA-$version-$name.dmg
    # hdiutil sometimes reports "Resource busy" right after the files were written; retry.
    for attempt in 1 2 3; do
        hdiutil create -quiet -volname "ORB-338X PROBA" -srcfolder "$stage" -fs HFS+ \
            -format UDZO -ov "$dmg" && break
        [ "$attempt" -lt 3 ] || { echo "hdiutil create failed" >&2; exit 1; }
        sleep 5
    done
done
ls -l "$out"

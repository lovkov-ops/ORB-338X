#!/usr/bin/env bash
# Builds dist/PROBA/ORB-338X-PROBA-<YYYY.MMDD.HHMM>.dmg, the trial version's install image for
# this Mac (this fork): ORB-338X PROBA.app (scripts/macos-proba-app.sh) and an /Applications
# link. It installs beside ORB-338X. The app's settings and songs are in the home folder of
# whoever builds it, so the image is for this account only.
#
#   scripts/package-proba-dmg.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(date +%s)}
version=$("$root/scripts/version.sh")
out=$root/dist/PROBA
dmg=$out/ORB-338X-PROBA-$version.dmg

cargo build --manifest-path "$root/Cargo.toml" --release --locked -q -p orb-ui
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$out"
# not into target/: an app that runs from there is not replaced
OUT=$stage "$root/scripts/macos-proba-app.sh"
ln -s /Applications "$stage/Applications"
cp "$root/LICENSE" "$stage/LICENSE"
# hdiutil sometimes reports "Resource busy" right after the files were written; retry.
for attempt in 1 2 3; do
    hdiutil create -quiet -volname "ORB-338X PROBA" -srcfolder "$stage" -fs HFS+ \
        -format UDZO -ov "$dmg" && break
    [ "$attempt" -lt 3 ] || { echo "hdiutil create failed" >&2; exit 1; }
    sleep 5
done
ls -l "$dmg"

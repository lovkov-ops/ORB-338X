#!/usr/bin/env bash
# Wraps the UI you just built into target/ORB-338X PROBA.app, the trial version that lives
# beside the installed ORB-338X (this fork): its own name and bundle id, its own settings and
# crash reports, its own folder of songs, and no update check. The installed app is not touched.
#
#   cargo build --release -p orb-ui && scripts/macos-proba-app.sh
#   open "target/ORB-338X PROBA.app"
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
ui=${1:-$target/release/ORB-338X}
[ -f "$ui" ] || { echo "no $ui: cargo build --release -p orb-ui" >&2; exit 1; }

home="$HOME/Library/Application Support/ORB-338X PROBA"
songs="$HOME/Documents/ORB-338X PROBA"
mkdir -p "$home" "$songs"
if [ ! -f "$home/settings.toml" ]; then
    printf 'songs_dir = "%s"\ncheck_updates = false\n' "$songs" > "$home/settings.toml"
fi

export APP_NAME="ORB-338X PROBA"
export BUNDLE_ID=net.emphased.openrb338.proba
# the time in the title tells one build's window from another's
export APP_ENV="ORB_UI_EDITION=PROBA $(date +%H:%M)
ORB_UI_CONFIG=$home/settings.toml
ORB_UI_LOG_DIR=$home"
# OUT: another folder for the bundle (scripts/package-proba-dmg.sh)
exec "$root/scripts/macos-app.sh" "${OUT:-$target}" "$ui"

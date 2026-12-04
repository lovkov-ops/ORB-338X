#!/usr/bin/env bash
# Builds the web app (this fork: crates/orb-ui on a page, crates/orb-ui/web) with trunk into
# target/web-app and packs it as dist/web/ORB-338X-web.zip, the release asset the website
# (lovkov-ops.github.io/orb-338x/web) takes:
#
#   scripts/web-app.sh
#
# Needs the wasm32-unknown-unknown target and trunk (`cargo install --locked trunk`, or its
# release binary); trunk fetches wasm-bindgen and wasm-opt itself. SOURCE_DATE_EPOCH and
# ORB_BUILD_BRANCH set the build in About as for the other packages.
set -euo pipefail
cd "$(dirname "$0")/.."
rustup target add wasm32-unknown-unknown >/dev/null
(cd crates/orb-ui/web && trunk build --release)
out=dist/web
rm -rf "$out"
mkdir -p "$out"
zip="$PWD/$out/ORB-338X-web.zip"
(cd target/web-app && rm -f .trunk-lock && zip -qr -X "$zip" .)
echo "$zip"

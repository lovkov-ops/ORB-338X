#!/usr/bin/env bash
# Builds the web app's sound test (this fork, crates/orb-web) into target/web: the engine as
# WebAssembly, the page, its audio worklet and the shipped songs to try.
#
#   scripts/web-build.sh && python3 -m http.server -d target/web 8338
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q --release --target wasm32-unknown-unknown -p orb-web
out=target/web
rm -rf "$out"
mkdir -p "$out/songs"
cp target/wasm32-unknown-unknown/release/orb_web.wasm crates/orb-web/www/worklet.js "$out/"
cp tests/songs/shipped/*.rbs "$out/songs/"
list=$(cd "$out/songs" && ls *.rbs | python3 -I -c 'import json,sys; print(json.dumps(sys.stdin.read().split("\n")[:-1]))')
python3 -I -c 'import sys; s=open(sys.argv[1]).read().replace("SONG_LIST", sys.argv[2]); open(sys.argv[3],"w").write(s)' \
    crates/orb-web/www/index.html "$list" "$out/index.html"
echo "$out"

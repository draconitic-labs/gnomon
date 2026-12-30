#!/usr/bin/env bash
# Build gnomon.wasm next to the page. Paths of this machine are kept out of the file.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$root=gnomon${sep}--remap-path-prefix=$HOME=.${sep}-Ctarget-feature=+bulk-memory,+nontrapping-fptoint,+sign-ext"
cd "$root"
cargo build --profile web --target wasm32-unknown-unknown -p gnomon-web
out=target/wasm32-unknown-unknown/web/gnomon_web.wasm
if grep -aqE "/home/|/run/media/" "$out"; then echo "a path from this machine is in $out" >&2; exit 1; fi
cp "$out" "${1:-crates/gnomon-web/page}/gnomon.wasm"

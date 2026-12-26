#!/usr/bin/env bash
# `mise run build:find`: compiles crates/find-wasm for the browser and writes the file, its JavaScript
# and its types to web/src/lib/title-index/wasm/, which git ignores. Everything that compiles web/
# depends on that task. The Dockerfile runs this script too.
set -euo pipefail
cd "$(dirname "$0")/../.."

package=zettel-find-wasm
target=wasm32-unknown-unknown
out=web/src/lib/title-index/wasm
built=${CARGO_TARGET_DIR:-target}

# What the file may be made of. People wait for its download, and a crate that expects an operating
# system compiles for the browser and fails there. Crates that only run at compile time do not count.
allowed=(
  cfg-if
  once_cell
  rust-stemmers
  serde
  serde_core
  tinyvec
  tinyvec_macros
  unicode-ident
  unicode-normalization
  unicode-segmentation
  wasm-bindgen
  wasm-bindgen-shared
  zettel-find
  zettel-find-wasm
  zettel-text
)
# On a line of its own, so that a failure of cargo stops here.
tree=$(cargo tree --locked --package "$package" --target "$target" --edges normal,no-proc-macro --prefix none)
unexpected=$(comm -23 \
  <(cut -d' ' -f1 <<<"$tree" | LC_ALL=C sort -u) \
  <(printf '%s\n' "${allowed[@]}" | LC_ALL=C sort))
if [[ -n "$unexpected" ]]; then
  echo "find: the browser build would contain crates that are not in the list of this script:" >&2
  echo "$unexpected" >&2
  exit 1
fi

# Panic messages name source files. Without this they would hold the home directory of whoever built
# the file, and every machine would write a different one.
flags=("--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" "--remap-path-prefix=$PWD=/zettel")
encoded_flags=$(
  IFS=$'\x1f'
  echo "${flags[*]}"
)

# mise remembers the sources as they are when this script ends. If somebody saved one while cargo was
# running, it is compiled again, or mise would take the older file for the newest.
sources_now() {
  find crates/text crates/find crates/find-wasm Cargo.toml Cargo.lock -type f -print0 |
    LC_ALL=C sort -z | xargs -0 sha256sum
}
compiled=
until [[ "$compiled" == "$(sources_now)" ]]; do
  compiled=$(sources_now)
  CARGO_ENCODED_RUSTFLAGS=$encoded_flags \
    cargo build --locked --package "$package" --target "$target" --profile browser
done

# Written elsewhere and moved into place, so that nobody reads half a file.
new=$(mktemp -d "${built}/find-wasm.XXXXXX")
trap 'rm -rf "$new"' EXIT
cargo run --locked --package "$package" --features bindgen --bin find-bindgen -- \
  "${built}/${target}/browser/zettel_find_wasm.wasm" "$new"
chmod 755 "$new"
mkdir -p "$(dirname "$out")"
rm -rf "$out"
mv "$new" "$out"

#!/usr/bin/env bash
# CI only (`mise run ci:crates`, after `ci:tools`): puts every crate Cargo.lock names into CARGO_HOME
# before anything compiles, from one tarball in the cache.
#
# The object (prefix `crates/`) holds CARGO_HOME's registry/index and registry/cache (the .crate
# files), not the unpacked sources. Its key hashes Cargo.lock, CARGO_HOME, and CARGO_HOME's
# config.toml when there is one: a crates.io mirror there changes the directory cargo keeps the
# crates in. On a miss, `cargo fetch --locked` downloads the crates for every platform, which is the
# same set in whichever job gets there first.
#
# cargo checks each .crate it unpacks against the sha256 in Cargo.lock, so this cache cannot change
# what is compiled.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if ! cache_ready; then
  echo "cargo downloads the crates it needs as it goes"
  exit 0
fi

cargo_home="${CARGO_HOME:-$HOME/.cargo}"
key=$({
  echo "crates-v1"
  cat Cargo.lock
  echo "cargo_home=${cargo_home}"
  if [[ -f "${cargo_home}/config.toml" ]]; then
    cat "${cargo_home}/config.toml"
  fi
} | sha256sum | cut -c1-64)
object=$(cache_object "crates/${key}.tar.zst")

SECONDS=0
status=0
cache_restore "$object" "$cargo_home" || status=$?
case "$status" in
  0)
    annotate notice "crates restored in ${SECONDS}s"
    exit 0
    ;;
  2)
    # cargo reports a torn .crate as a checksum failure; it does not fetch it again.
    annotate warning "could not unpack ${object##*/}: fetching every crate again"
    rm -rf "${cargo_home:?}/registry/cache" "${cargo_home:?}/registry/index"
    ;;
esac

cargo fetch --locked
echo "fetched every crate in Cargo.lock in ${SECONDS}s"
cache_save "$object" "$cargo_home" registry/index registry/cache

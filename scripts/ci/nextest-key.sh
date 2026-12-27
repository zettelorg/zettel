#!/usr/bin/env bash
# Prints the content key of the prebuilt test binaries: a sha256 over everything that can change
# what scripts/ci/nextest-archive.sh builds. The same key means the same binaries, so this fails, and
# prints nothing, when one of its inputs cannot be read.
#
#   - the checkout's path: tests hold `env!("CARGO_MANIFEST_DIR")` from compile time
#   - the compiler, and the platform whose libc and linker the binaries were made with
#   - the environment cargo builds with (not the number of jobs)
#   - manifests, the lockfile, .cargo/, sources, migrations (`sqlx::migrate!`)
#   - what sources read when they are compiled (`include_str!`): api/, docs/, README.md, and what the settings
#     are compared with: compose.yaml, the Dockerfile and the chart's values
#   - the tool pins, the nextest configuration, and the scripts that build and unpack the archives
#
# Not web/: a debug build of rust-embed reads web/dist when it runs.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

files=$(cache_tmp)
trap 'rm -f "$files"' EXIT
git ls-files -z -- Cargo.lock Cargo.toml .cargo .config crates migrations rust-toolchain.toml \
  README.md api docs compose.yaml Dockerfile deploy/helm/zettel/values.yaml .mise/config.toml .mise/mise.lock scripts/ci >"$files"
if [[ ! -s "$files" ]]; then
  echo "nextest-key: git lists no source files" >&2
  exit 1
fi

key=$({
  echo "nextest-v2 root=$(pwd -P)"
  rustc -vV
  platform_id
  env | LC_ALL=C sort |
    grep -E '^(RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_PROFILE_[A-Z0-9_]+|CARGO_BUILD_[A-Z0-9_]+|CARGO_INCREMENTAL)=' |
    grep -v '^CARGO_BUILD_JOBS=' || true
  LC_ALL=C sort -z "$files" | xargs -0 sha256sum
} | sha256sum | cut -c1-64)
# Only now: when anything above failed, nothing is printed.
echo "$key"

#!/usr/bin/env bash
# CI only (`mise run ci:tests:build`, the `build` job): compiles what `test:rust` runs, once, and puts
# it in the cache for the `test` job. When the cache already has it for this content
# (scripts/ci/nextest-key.sh), nothing is compiled.
#
# One object (prefix `artifacts/nextest/`) with three files:
#
#   workspace.tar.zst   the nextest archive of the workspace with every feature
#   server.tar.zst      the nextest archive of the server without features
#   nextest-postgres    the setup script's binary (.config/nextest.toml)
#
# Without a cache there is nowhere to put them, so this does nothing and `test:rust` compiles.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if ! cache_ready; then
  echo "not building the tests here: the test job compiles them itself"
  exit 0
fi
# On a line of its own, so that a failure stops here: a wrong key would mean the wrong binaries.
key=$(bash scripts/ci/nextest-key.sh)
object=$(cache_object "artifacts/nextest/${key}.tar.zst")
if s3 head "$object" >/dev/null 2>&1; then
  annotate notice "the tests for this content are already built"
  exit 0
fi

nextest() {
  mise x aqua:nextest-rs/nextest/cargo-nextest -- cargo-nextest nextest "$@"
}

out=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/zettel-tests.XXXXXX")
trap 'rm -rf "$out"' EXIT
# The same selections as scripts/ci/nextest-run.sh compiles.
nextest archive --workspace --all-features --locked --exclude xtask \
  --archive-file "${out}/workspace.tar.zst"
cargo build --workspace --all-features --locked --bin nextest-postgres
cp "${CARGO_TARGET_DIR:-target}/debug/nextest-postgres" "$out/"
nextest archive --workspace --locked --exclude xtask -E 'package(zettel-server)' \
  --archive-file "${out}/server.tar.zst"
cache_save "$object" "$out" workspace.tar.zst server.tar.zst nextest-postgres

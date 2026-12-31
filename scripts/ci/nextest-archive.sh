#!/usr/bin/env bash
# CI only (`mise run ci:tests:build`, the `build` job): compiles what `test:rust` runs, once, for all the
# jobs that run it. They get the folder that ZETTEL_TEST_ARCHIVES names:
#
#   workspace.tar.zst   the nextest archive of the workspace with every feature
#   server.tar.zst      the nextest archive of the server without features
#   nextest-postgres    the setup script's binary (.config/nextest.toml)
set -euo pipefail
cd "$(dirname "$0")/../.."

nextest() {
  mise x aqua:nextest-rs/nextest/cargo-nextest -- cargo-nextest nextest "$@"
}

out=${ZETTEL_TEST_ARCHIVES:?}
mkdir -p "$out"
# The same selections as scripts/ci/nextest-run.sh compiles.
nextest archive --workspace --all-features --locked --exclude xtask \
  --archive-file "${out}/workspace.tar.zst"
# With --tests, so that cargo chooses the same features again and has nothing else to compile.
cargo build --workspace --all-features --locked --exclude xtask --tests --bin nextest-postgres
cp "${CARGO_TARGET_DIR:-target}/debug/nextest-postgres" "$out/"
nextest archive --workspace --locked --exclude xtask -E 'package(zettel-server)' \
  --archive-file "${out}/server.tar.zst"

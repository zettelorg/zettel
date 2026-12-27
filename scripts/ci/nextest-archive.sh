#!/usr/bin/env bash
# CI only (`mise run ci:tests:build`, the `build` job): compiles what `test:rust` runs, once, for all the
# jobs that run it. They get the folder that ZETTEL_TEST_ARCHIVES names:
#
#   workspace.tar.zst   the nextest archive of the workspace with every feature
#   server.tar.zst      the nextest archive of the server without features
#   nextest-postgres    the setup script's binary (.config/nextest.toml)
set -euo pipefail
cd "$(dirname "$0")/../.."

# The tests take longer to run than to compile. With what they depend on optimized a little, and their own code
# as it is on a developer's machine, they are done sooner, and a change compiles as fast as before.
optimized=(--config 'profile.dev.package."*".opt-level=1')

nextest() {
  mise x aqua:nextest-rs/nextest/cargo-nextest -- cargo-nextest nextest "$@"
}

out=${ZETTEL_TEST_ARCHIVES:?}
mkdir -p "$out"
# The same selections as scripts/ci/nextest-run.sh compiles.
nextest archive "${optimized[@]}" --workspace --all-features --locked --exclude xtask \
  --archive-file "${out}/workspace.tar.zst"
# With --tests, so that cargo chooses the same features again and has nothing else to compile.
cargo build "${optimized[@]}" --workspace --all-features --locked --exclude xtask --tests --bin nextest-postgres
cp "${CARGO_TARGET_DIR:-target}/debug/nextest-postgres" "$out/"
nextest archive "${optimized[@]}" --workspace --locked --exclude xtask -E 'package(zettel-server)' \
  --archive-file "${out}/server.tar.zst"

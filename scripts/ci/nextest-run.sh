#!/usr/bin/env bash
# `mise run test:rust`: the Rust tests through nextest, in two runs.
#
#   1. The workspace with every feature. xtask is left out because `ratchet:test` is its gate.
#   2. The server alone without features, for the tests that `embed-ui` compiles out. `--workspace`
#      plus a filter, not `-p`: cargo then resolves the same dependency features and rebuilds only
#      the server.
#
# With `journeys` as its argument (`mise run test:rust:e2e`), only the end-to-end tests of crates/e2e, which
# are in the first run as well.
#
# In CI the binaries come from the `build` job, in the folder that ZETTEL_TEST_ARCHIVES names
# (scripts/ci/nextest-archive.sh), and several jobs share the tests: ZETTEL_SHARD=1/3 runs the second third of
# each run. Everywhere else they are compiled here, from the same selections.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

# Named, not `cargo nextest`: a copy in ~/.cargo/bin would shadow the pinned one.
nextest() {
  mise x aqua:nextest-rs/nextest/cargo-nextest -- cargo-nextest nextest "$@"
}

# The profile that gives a test the time it needs on a runner. nextest does not choose it by itself.
if [[ -n "${CI:-}" ]]; then
  export NEXTEST_PROFILE=ci
fi

if [[ "${1:-}" == journeys ]]; then
  nextest run --workspace --all-features --locked --exclude xtask --profile journeys -E 'package(zettel-e2e)'
  exit 0
fi
partition=()
if [[ -n "${ZETTEL_SHARD:-}" ]]; then
  # On a line of its own, so that a failure stops here.
  shard=$(shard_of_nextest)
  partition=(--partition "slice:${shard}")
fi
if [[ -n "${ZETTEL_TEST_ARCHIVES:-}" ]]; then
  # An artifact of GitHub forgets that a file is a program.
  chmod +x "${ZETTEL_TEST_ARCHIVES}/nextest-postgres"
  # Unpacked into the checkout, as target/: a test that starts a binary has its path from compile time
  # (`env!("CARGO_BIN_EXE_zettel")`), and the checkout is in the same place in every job.
  for archive in workspace server; do
    nextest run --archive-file "${ZETTEL_TEST_ARCHIVES}/${archive}.tar.zst" \
      --workspace-remap . --extract-to . --extract-overwrite "${partition[@]}"
  done
  exit 0
fi
nextest run --workspace --all-features --locked --exclude xtask "${partition[@]}"
nextest run --workspace --locked --exclude xtask -E 'package(zettel-server)' "${partition[@]}"

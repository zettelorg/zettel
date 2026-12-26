#!/usr/bin/env bash
# `mise run test:rust`: the Rust tests through nextest, in two runs.
#
#   1. The workspace with every feature. xtask is left out because `ratchet:test` is its gate.
#   2. The server alone without features, for the tests that `embed-ui` compiles out. `--workspace`
#      plus a filter, not `-p`: cargo then resolves the same dependency features and rebuilds only
#      the server.
#
# In CI the binaries come from the `build` job when ZETTEL_TEST_ARCHIVES names a directory
# (scripts/ci/nextest-fetch.sh). Everywhere else they are compiled here, from the same selections.
set -euo pipefail
cd "$(dirname "$0")/../.."

# Named, not `cargo nextest`: a copy in ~/.cargo/bin would shadow the pinned one.
nextest() {
  mise x aqua:nextest-rs/nextest/cargo-nextest -- cargo-nextest nextest "$@"
}

if [[ -n "${ZETTEL_TEST_ARCHIVES:-}" ]]; then
  for archive in workspace server; do
    nextest run --archive-file "${ZETTEL_TEST_ARCHIVES}/${archive}.tar.zst" --workspace-remap .
  done
  exit 0
fi
nextest run --workspace --all-features --locked --exclude xtask
nextest run --workspace --locked --exclude xtask -E 'package(zettel-server)'

#!/usr/bin/env bash
# The nextest setup script (`[scripts.setup.postgres]` in .config/nextest.toml): runs the
# `nextest-postgres` binary of crates/test-support, the one the `build` job compiled when CI fetched
# it, and otherwise through cargo.
#
# `exec` in both cases: the binary watches its parent process, which has to be nextest.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ -n "${ZETTEL_TEST_ARCHIVES:-}" ]]; then
  exec "${ZETTEL_TEST_ARCHIVES}/nextest-postgres"
fi
exec cargo run --quiet --locked -p zettel-test-support --bin nextest-postgres

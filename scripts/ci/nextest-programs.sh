#!/usr/bin/env bash
# The nextest setup script `programs` (.config/nextest.toml): builds the programs that crates/e2e starts,
# `zettel` and `ztl`, and tells its tests where they are. Nextest itself builds them only when it runs the
# tests of the crates they are in, so without this a test could start an old one.
#
# The same selection as scripts/ci/nextest-run.sh, so after `mise run test:rust` has compiled there is
# nothing left to do. In CI they came with the tests.
#
# Whoever sets ZETTEL_E2E_PROGRAMS has built others, such as a release.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ -n "${ZETTEL_E2E_PROGRAMS:-}" ]]; then
  echo "ZETTEL_E2E_PROGRAMS=${ZETTEL_E2E_PROGRAMS}" >>"$NEXTEST_ENV"
  exit 0
fi
if [[ -z "${ZETTEL_TEST_ARCHIVES:-}" ]]; then
  cargo test --quiet --workspace --all-features --locked --exclude xtask --no-run
fi
target=$(realpath "${CARGO_TARGET_DIR:-target}")
echo "ZETTEL_E2E_PROGRAMS=${target}/debug" >>"$NEXTEST_ENV"

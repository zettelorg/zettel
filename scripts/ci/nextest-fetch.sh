#!/usr/bin/env bash
# CI only (`mise run ci:tests:fetch`, the `test` job): downloads what the `build` job compiled and
# points `test:rust` at it through ZETTEL_TEST_ARCHIVES. On any miss that stays unset, and
# `test:rust` compiles as it does locally.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if ! cache_ready; then
  exit 0
fi
# On a line of its own, so that a failure stops here: a wrong key would mean the wrong binaries.
key=$(bash scripts/ci/nextest-key.sh)
object=$(cache_object "artifacts/nextest/${key}.tar.zst")
dir=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/zettel-tests.XXXXXX")
if cache_restore "$object" "$dir"; then
  export_env ZETTEL_TEST_ARCHIVES "$dir"
  annotate notice "running the tests the build job compiled"
else
  rm -rf "$dir"
  annotate warning "no prebuilt tests for this content: compiling them here"
fi

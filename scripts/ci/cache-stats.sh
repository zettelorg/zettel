#!/usr/bin/env bash
# CI only (`mise run ci:cache:stats`, the last step of every job that runs cargo): prints sccache's
# hit rate, so that a build that stopped being cacheable shows in the log.
set -euo pipefail
if [[ "${RUSTC_WRAPPER:-}" != sccache ]]; then
  echo "sccache was not in use in this job"
  exit 0
fi
sccache --show-stats || echo "sccache has no statistics: its server is gone"

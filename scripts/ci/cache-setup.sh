#!/usr/bin/env bash
# CI only (`mise run ci:cache:setup`, before the first compile of every job that runs cargo): sends
# every later rustc of the job through sccache, with its objects in the cache bucket (prefix
# `sccache/`).
#
# sccache is switched on only once it has started on the S3 backend. Anything else (no credentials,
# an unreachable server, a refusal, a silent fall-back to a local disk cache that would always
# miss) warns and leaves cargo as it is.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if ! cache_ready || ! cache_bucket_ready; then
  exit 0
fi

use_ssl=true
if [[ "$ZETTEL_CACHE_S3_URL" == http://* ]]; then
  use_ssl=false
fi
settings=(
  "SCCACHE_BUCKET=${ZETTEL_CACHE_BUCKET}"
  "SCCACHE_ENDPOINT=${ZETTEL_CACHE_S3_URL}"
  "SCCACHE_REGION=us-east-1"
  "SCCACHE_S3_KEY_PREFIX=sccache"
  "SCCACHE_S3_USE_SSL=${use_ssl}"
  "SCCACHE_S3_ENABLE_VIRTUAL_HOST_STYLE=false"
  "SCCACHE_IDLE_TIMEOUT=0"
  # A server that dies during the job means plain rustc from then on, not a failed compile.
  "SCCACHE_IGNORE_SERVER_IO_ERROR=1"
  "SCCACHE_ERROR_LOG=${RUNNER_TEMP:-/tmp}/sccache.log"
  "SCCACHE_LOG=warn"
)
export "${settings[@]}"

# A server that is already running would keep the settings it started with.
sccache --stop-server >/dev/null 2>&1 || true
if ! output=$(sccache --start-server 2>&1) || ! stats=$(sccache --show-stats 2>&1); then
  annotate warning "sccache did not start on the cache bucket: compiling without it"
  echo "${output}"
  exit 0
fi
location=$(awk -F'  +' '/^Cache location/ { print $2 }' <<<"$stats")
if [[ "${location,,}" != s3* ]]; then
  annotate warning "sccache is not on S3 (${location:-no cache location}): compiling without it"
  sccache --stop-server >/dev/null 2>&1 || true
  exit 0
fi

# The credentials stay in the job's `env:`, so a server that is started again finds them there.
for setting in "${settings[@]}"; do
  export_env "${setting%%=*}" "${setting#*=}"
done
export_env ZETTEL_CACHE_S3_URL "$ZETTEL_CACHE_S3_URL"
export_env RUSTC_WRAPPER sccache
echo "sccache backend: ${location}"

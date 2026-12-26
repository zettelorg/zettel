#!/usr/bin/env bash
# The first half of `mise run build:image`: builds the image the Dockerfile describes into docker
# (never pushed), as ZETTEL_IMAGE (default zettel:dev).
#
# In CI, with the cache credentials, the build also reads and writes BuildKit's layer cache in the
# bucket (prefix `buildx/`, mode=max, so the build stages are kept too). A change that leaves a
# stage's inputs alone reuses it: the compiled dependencies as long as no manifest changed, the
# whole server binary for a change outside the image. Each branch writes a cache of its own and
# also reads main's; only a run on main writes main's. BuildKit takes the credentials from the
# environment, and nothing inside the build sees them.
#
# This image is built, smoke-tested and thrown away. One that is published must be built without
# this cache: docs/ci.md, "Trust".
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
args=(--load --tag "$image")

# The name of a ref's layer cache. No other branch can produce main's.
cache_name() {
  if [[ "${GITHUB_REF:-}" == refs/heads/main ]]; then
    echo main
  else
    echo "branch-$(tr -c 'a-zA-Z0-9\n' - <<<"${GITHUB_HEAD_REF:-${GITHUB_REF_NAME:-local}}")"
  fi
}

# Adds the layer cache to `args`. The docker driver, buildx's default, has no s3 backend.
use_layer_cache() {
  local driver name s3
  driver=$(docker buildx inspect | awk '/^Driver:/ { print $2 }')
  if [[ "$driver" != docker-container ]]; then
    annotate warning "the buildx driver is '${driver}', which has no S3 layer cache: building without it"
    return
  fi
  name=$(cache_name)
  s3="type=s3,region=us-east-1,bucket=${ZETTEL_CACHE_BUCKET},endpoint_url=${ZETTEL_CACHE_S3_URL},use_path_style=true,prefix=buildx/"
  args+=(--cache-from "${s3},name=${name}")
  if [[ "$name" != main ]]; then
    args+=(--cache-from "${s3},name=main")
  fi
  # ignore-error: a failed export costs the next build its head start, not this job.
  args+=(--cache-to "${s3},name=${name},mode=max,ignore-error=true")
  echo "layer cache: ${ZETTEL_CACHE_BUCKET}/buildx/ as ${name}"
}

if [[ -n "${GITHUB_ACTIONS:-}" ]] && cache_ready; then
  use_layer_cache
fi

# The crates.io mirror, when `ci:cargo-mirror` found one: the cargo stages get its configuration and
# token as secret mounts, which are in no layer and in no cache.
mirror=${ZETTEL_CARGO_MIRROR_DIR:-}
if [[ -n "$mirror" ]]; then
  args+=(
    --secret "id=cargo-config,src=${mirror}/config.toml"
    --secret "id=cargo-credentials,src=${mirror}/credentials.toml"
  )
fi

docker buildx build "${args[@]}" .
echo "built ${image}"

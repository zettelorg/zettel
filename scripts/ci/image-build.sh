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
# An image that gets published (a push to main, or the tag of a release) is built without any of this:
# from nothing, in a step that has no credentials (docs/ci.md, "Trust"). It is kept as an OCI image layout
# in target/image, the tests run what was loaded from there, and image-push.sh pushes that.
#
# `image-build.sh cache` comes after that push, and gives main's layer cache what was built, for the
# branches.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
args=()
# Set by use_layer_cache: where BuildKit reads the layer cache, and where it writes it.
cache_from=()
cache_to=()

# The name of a ref's layer cache. No other branch can produce main's.
cache_name() {
  if [[ "${GITHUB_REF:-}" == refs/heads/main ]]; then
    echo main
  else
    echo "branch-$(tr -c 'a-zA-Z0-9\n' - <<<"${GITHUB_HEAD_REF:-${GITHUB_REF_NAME:-local}}")"
  fi
}

# Fills cache_from and cache_to. The docker driver, buildx's default, has no s3 backend.
use_layer_cache() {
  local driver name s3
  driver=$(docker buildx inspect | awk '/^Driver:/ { print $2 }')
  if [[ "$driver" != docker-container ]]; then
    annotate warning "the buildx driver is '${driver}', which has no S3 layer cache: building without it"
    return
  fi
  name=$(cache_name)
  s3="type=s3,region=us-east-1,bucket=${ZETTEL_CACHE_BUCKET},endpoint_url=${ZETTEL_CACHE_S3_URL},use_path_style=true,prefix=buildx/"
  cache_from=(--cache-from "${s3},name=${name}")
  if [[ "$name" != main ]]; then
    cache_from+=(--cache-from "${s3},name=main")
  fi
  cache_to=(--cache-to "${s3},name=${name},mode=max")
  echo "layer cache: ${ZETTEL_CACHE_BUCKET}/buildx/ as ${name}"
}

# The export is a run of its own, so that it can fail or be cut off without the build. Everything is
# built by now. It names cache_from again because the steps that came from there are not all here.
export_layer_cache() {
  if [[ ${#cache_to[@]} -gt 0 && -z "${ZETTEL_CACHE_OFF:-}" ]] &&
    ! timeout --kill-after=30 "${ZETTEL_CACHE_EXPORT_LIMIT:-300}" \
      docker buildx build "${args[@]}" --output type=cacheonly "${cache_from[@]}" "${cache_to[@]}" .; then
    annotate warning "could not write the layer cache: the next image build starts from an older one"
  fi
}

# Builds the image that gets published, once in a job, and loads it into docker. The runners build for
# their own platform. Another one goes in the same --platform: the layout then holds both, and
# image-push.sh pushes it as it is. Only what is loaded here has to be picked out then.
build_to_publish() {
  local manifest
  if [[ ! -e "${image_layout}/index.json" ]]; then
    docker buildx build "${args[@]}" --no-cache --pull --provenance=false --platform linux/amd64 \
      --output "type=oci,tar=false,dest=${image_layout}" .
  fi
  need_tools aqua:mikefarah/yq
  manifest=$(layout_digest)
  # A docker that keeps its images the older way reads this file, and not the layout.
  image=$image yq --input-format json --output-format json '[{
    "Config": "blobs/" + (.config.digest | sub(":", "/")),
    "RepoTags": [strenv(image)],
    "Layers": [.layers[].digest | "blobs/" + sub(":", "/")]
  }]' "${image_layout}/blobs/${manifest/://}" >"${image_layout}/manifest.json"
  tar -C "$image_layout" -cf - . | docker load
}

args+=(--tag "$image")

if publishes; then
  # They change with every commit, and the last step of the build with them, so only here.
  version=$(image_version)
  args+=(
    --build-arg "ZETTEL_VERSION=${version}"
    --label "org.opencontainers.image.title=Zettel"
    --label "org.opencontainers.image.source=${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}"
    --label "org.opencontainers.image.revision=${GITHUB_SHA}"
    --label "org.opencontainers.image.version=${version}"
  )
  if [[ "${1:-}" != cache ]]; then
    build_to_publish
    echo "built ${image}, which is ${version}"
  elif [[ "$GITHUB_REF" == refs/heads/main ]] && cache_ready; then
    use_layer_cache
    export_layer_cache
  fi
  exit 0
fi
if [[ "${1:-}" == cache ]]; then
  echo "the build has written the layer cache of this branch already"
  exit 0
fi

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

# The version is the tag of exactly this commit (cliff.toml says what tags look like). Without one the
# Dockerfile's own default stays.
if version=$(git describe --tags --exact-match --match '[0-9]*.[0-9]*.[0-9]*' 2>/dev/null); then
  args+=(--build-arg "ZETTEL_VERSION=${version}")
fi

# BuildKit has no time limit of its own for a cache that stalls. With one to read from, the build gets
# 15 minutes. After that it starts again without, from the steps the builder has already done. The
# builder is stopped in between (the next build starts it): it would still wait for the stalled cache,
# and the new build with it.
status=0
if [[ ${#cache_from[@]} -gt 0 ]]; then
  timeout --kill-after=30 "${ZETTEL_CACHE_BUILD_LIMIT:-900}" \
    docker buildx build "${args[@]}" --load "${cache_from[@]}" . || status=$?
  if s3_timed_out "$status"; then
    cache_off "the image build took too long with the layer cache"
    docker buildx stop
  elif [[ $status -ne 0 ]]; then
    exit "$status"
  fi
fi
if [[ ${#cache_from[@]} -eq 0 || -n "${ZETTEL_CACHE_OFF:-}" ]]; then
  docker buildx build "${args[@]}" --load .
fi
echo "built ${image}"
export_layer_cache

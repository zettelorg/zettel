#!/usr/bin/env bash
# The first half of `mise run build:image`: builds the image the Dockerfile describes into docker (never
# pushed), as ZETTEL_IMAGE (default zettel:dev).
#
# In CI the image is also kept as an OCI image layout, in target/image. The other jobs get that folder and
# load it (ZETTEL_IMAGE_DIGEST names what has to be in there), so the image that they test is, byte for byte,
# the one that is published.
#
# There the builder also starts from the layers that the last build of main has left in GitHub's cache
# (ZETTEL_LAYER_CACHE=read), and main itself writes them (docs/ci.md, "Caches").
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}

# The version, what a published image says about itself, and what it is made from.
args=(--tag "$image")
if publishes; then
  version=$(image_version)
  args+=(
    --build-arg "ZETTEL_VERSION=${version}"
    --label "org.opencontainers.image.title=Zettel"
    --label "org.opencontainers.image.source=${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}"
    --label "org.opencontainers.image.revision=${GITHUB_SHA}"
    --label "org.opencontainers.image.version=${version}"
  )
elif version=$(git describe --tags --exact-match --match '[0-9]*.[0-9]*.[0-9]*' 2>/dev/null); then
  # The tag of exactly this commit (release-please-config.json says what tags look like). Without one the Dockerfile's own
  # default stays.
  args+=(--build-arg "ZETTEL_VERSION=${version}")
fi

# From nothing, or from the layers of an earlier build. What gets published never starts from a cache.
layers() {
  if publishes; then
    echo --no-cache
    echo --pull
  elif [[ "${ZETTEL_LAYER_CACHE:-}" == read ]]; then
    echo --cache-from=type=gha
  fi
}

# The model behind search by meaning, if `mise run fetch:model` or the cache of CI has brought it: then the build asks
# nobody for it. It compares the checksums either way.
model=models/bekko-embedding-v1-a25m
with_model=()
if [[ -f "${model}/onnx/model.onnx" && -f "${model}/tokenizer.json" ]]; then
  with_model=(--build-context "model-files=${model}")
fi

# Builds into the layout. For another platform, add it to --platform, and give the builder a machine or an
# emulator for it: the layout then holds both, and publish-image.sh pushes it as it is.
build_layout() {
  local -a from
  mapfile -t from < <(layers)
  rm -rf "$image_layout"
  docker buildx build "${args[@]}" "${with_model[@]}" "${from[@]}" --provenance=false --platform linux/amd64 \
    --output "type=oci,tar=false,dest=${image_layout}" .
}

# Gives docker what is in the layout.
load_layout() {
  local manifest
  manifest=$(layout_digest)
  # A docker that keeps its images the older way reads this file, and not the layout.
  image=$image yq --input-format json --output-format json '[{
    "Config": "blobs/" + (.config.digest | sub(":", "/")),
    "RepoTags": [strenv(image)],
    "Layers": [.layers[].digest | "blobs/" + sub(":", "/")]
  }]' "${image_layout}/blobs/${manifest/://}" >"${image_layout}/manifest.json"
  tar -C "$image_layout" -cf - . | docker load
}

if [[ "${1:-}" == cache ]]; then
  # Main gives the branches its layers. The labels are not for them.
  docker buildx build "${with_model[@]}" --platform linux/amd64 --output type=cacheonly \
    --cache-from type=gha --cache-to type=gha,mode=max .
elif [[ -n "${ZETTEL_IMAGE_DIGEST:-}" ]]; then
  check_layout "$ZETTEL_IMAGE_DIGEST"
  load_layout
  echo "loaded ${image}, which an earlier job has built"
elif [[ -n "${GITHUB_ACTIONS:-}" ]]; then
  build_layout
  load_layout
  digest=$(layout_digest)
  echo "digest=${digest}" >>"$GITHUB_OUTPUT"
  echo "built ${image}, ${digest}"
else
  docker buildx build "${args[@]}" "${with_model[@]}" --load .
  echo "built ${image}"
fi

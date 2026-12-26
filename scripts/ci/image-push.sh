#!/usr/bin/env bash
# CI only (`mise run ci:image:push`, after the browser tests): puts the image that they ran into the
# registry, under its digest alone. It has no name yet that anybody could install by accident: that comes
# from publish-image.sh, when every other job has succeeded too.
#
# A run that publishes nothing (every pull request) ends here at once, and has no credentials either.
#
# It gives the later job the digest, as the output `digest` of the step.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

if ! publishes; then
  echo "this run publishes nothing"
  exit 0
fi

need_tools aqua:google/go-containerregistry aqua:mikefarah/yq

digest=$(layout_digest)
config=$(yq --input-format json --output-format yaml '.config.digest // "none"' "${image_layout}/blobs/${digest/://}")
# Docker calls an image by one or the other, depending on how it stores them.
tested=$(docker image inspect --format '{{.Id}}' "${ZETTEL_IMAGE:-zettel:dev}")
if [[ "$tested" != "$digest" && "$tested" != "$config" ]]; then
  annotate error "the tests ran the image ${tested}, and ${image_layout} has ${digest}"
  exit 1
fi

registry_login
crane push "$image_layout" "$(image_name)@${digest}"
echo "digest=${digest}" >>"$GITHUB_OUTPUT"

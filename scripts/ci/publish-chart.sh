#!/usr/bin/env bash
# CI only (`mise run publish:chart`, after publish:image): packages the Helm chart for the image that this
# run has published, and pushes it. Its default image is that one, by its digest.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

if ! publishes; then
  annotate error "only a push to main or of a release's tag publishes"
  exit 1
fi
image=$(image_name)
version=$(image_version)
chart=$(chart_version)
registry_login

published=$(crane digest "${image}:${version}")
if [[ "$published" != "$ZETTEL_IMAGE_DIGEST" ]]; then
  annotate error "${image}:${version} is ${published}, and not the tested ${ZETTEL_IMAGE_DIGEST}: no chart without its image"
  exit 1
fi

rm -rf target/chart
stage_chart target/chart/zettel "$image" "${version}@${ZETTEL_IMAGE_DIGEST}"
helm package target/chart/zettel --version "$chart" --app-version "$version" --destination target/chart
# As crane does by itself for a registry on this machine.
insecure=()
if [[ "$(registry_host)" == localhost:* ]]; then
  insecure=(--plain-http)
fi
helm push "target/chart/zettel-${chart}.tgz" "oci://$(charts_name)" "${insecure[@]}" \
  --registry-config "${DOCKER_CONFIG}/config.json"
echo "published $(charts_name)/zettel ${chart}, with ${image}:${version}@${ZETTEL_IMAGE_DIGEST}"

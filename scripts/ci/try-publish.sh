#!/usr/bin/env bash
# `mise run test:publish`: publishes the image and the chart as a push to main does, and then a release, to an
# empty registry on this machine that ends with this script. Nothing leaves the machine, so every branch finds
# out here what would only fail on main otherwise.
#
# It takes the image that `mise run build:image` built (ZETTEL_IMAGE, default zettel:dev).
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

work=$(mktemp -d)
registry=
cleanup() {
  [[ -z "$registry" ]] || kill "$registry" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

fail() {
  annotate error "test:publish: $1"
  cat "$work/registry.log" >&2 || true
  exit 1
}

# In CI the layout is what the job `image` has built. Here docker writes one.
if [[ -z "${ZETTEL_IMAGE_DIGEST:-}" ]]; then
  rm -rf "$image_layout"
  mkdir -p "$image_layout"
  docker save "${ZETTEL_IMAGE:-zettel:dev}" | tar -xf - -C "$image_layout"
  ZETTEL_IMAGE_DIGEST=$(layout_digest)
fi

crane registry serve --address localhost:0 >"$work/registry.log" 2>&1 &
registry=$!
port_of() {
  sed -n 's/.*serving on port \([0-9]*\).*/\1/p' "$work/registry.log" | grep .
}
retry port_of || fail "the registry did not start"

# What GitHub says about a run, and who may push. Nobody is asked for this password.
export REGISTRY REGISTRY_PASSWORD=made-up ZETTEL_IMAGE_DIGEST GITHUB_REPOSITORY=Example/Zettel
export GITHUB_EVENT_NAME=push GITHUB_RUN_NUMBER=57 GITHUB_REF=refs/heads/main
REGISTRY=localhost:$(port_of)
GITHUB_SHA=$(git rev-parse HEAD)
export GITHUB_SHA

# published NAME CHART-VERSION: this name leads to the image, and this chart installs exactly it.
published() {
  local found wanted
  found=$(crane digest "$(image_name):$1")
  [[ "$found" == "$ZETTEL_IMAGE_DIGEST" ]] || fail "$1 is ${found}, and not ${ZETTEL_IMAGE_DIGEST}"
  wanted="$(image_name):$(image_version)@${ZETTEL_IMAGE_DIGEST}"
  rm -rf "$work/zettel"
  helm pull "oci://$(charts_name)/zettel" --version "$2" --plain-http --untar --untardir "$work"
  found=$(yq '.controllers.zettel.containers.app.image | .repository + ":" + .tag' "$work/zettel/values.yaml")
  [[ "$found" == "$wanted" ]] || fail "the chart installs ${found}, and not ${wanted}"
}

for script in publish-image publish-chart; do
  if GITHUB_REF=refs/heads/feature bash "scripts/ci/${script}.sh" || GITHUB_EVENT_NAME=pull_request bash "scripts/ci/${script}.sh"; then
    fail "${script} publishes from a branch, or for a pull request"
  fi
done
[[ -z "$(crane catalog "$REGISTRY")" ]] || fail "something was published from a branch"

bash scripts/ci/publish-image.sh
bash scripts/ci/publish-chart.sh
published main "$(chart_version)"
published "main-${GITHUB_SHA:0:7}" "$(chart_version)"

# Later than every release there is.
newest=$(newest_release)
export GITHUB_REF="refs/tags/$((${newest%%.*} + 1)).0.0"
bash scripts/ci/publish-chart.sh && fail "a chart without its image"
bash scripts/ci/publish-image.sh
bash scripts/ci/publish-chart.sh
published "$(release_version)" "$(release_version)"
echo "main and a release reach a registry, and nothing else does"

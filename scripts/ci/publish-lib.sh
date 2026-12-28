# shellcheck shell=bash
# What a CI run publishes, and where to. Sourced after lib.sh. docs/ci.md, "What is published", explains it.
#
# It goes by what the runner says about the run (GITHUB_…), by REGISTRY (a host, which only a test sets;
# default: ghcr.io), and by the tags of releases, which are bare versions (release-please-config.json). So a script that asks
# for a version of the chart needs the tags of the repository.

# The image as an OCI image layout: what the tests ran, byte for byte.
# shellcheck disable=SC2034 # The scripts that source this use it.
image_layout=target/image

layout_digest() {
  yq --input-format json --output-format yaml '.manifests[0].digest' "${image_layout}/index.json"
}

# check_layout DIGEST: fails unless this is the image in the layout.
check_layout() {
  local found
  found=$(layout_digest)
  if [[ "$found" != "$1" ]]; then
    annotate error "${image_layout} has the image ${found}, and not ${1}"
    return 1
  fi
}

# The version, when the run is for the tag of a release.
release_version() {
  [[ "${GITHUB_REF:-}" =~ ^refs/tags/([0-9]+\.[0-9]+\.[0-9]+)$ ]] && echo "${BASH_REMATCH[1]}"
}

# Whether this run publishes: for a push to main or of such a tag, and for nothing else. A pull request
# never does, and neither does a run that somebody starts by hand.
publishes() {
  [[ "${GITHUB_EVENT_NAME:-}" == push ]] &&
    { [[ "${GITHUB_REF:-}" == refs/heads/main ]] || release_version >/dev/null; }
}

# What the server says its version is, and the tag of the image that stays with it: 1.2.3, or main-1a2b3c4.
image_version() {
  release_version || echo "main-${GITHUB_SHA:0:7}"
}

# The highest version that was ever released, or nothing.
newest_release() {
  git tag --list | { grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' || true; } | sort -V | tail -n 1
}

# The version of the chart. For main it lies between the newest release and whatever comes after it, and
# grows with every run: 1.2.4-main.57 after the release 1.2.3.
chart_version() {
  local newest
  release_version && return
  newest=$(newest_release)
  if [[ -z "$newest" ]]; then
    echo "0.1.0-main.${GITHUB_RUN_NUMBER}"
  else
    echo "${newest%.*}.$((${newest##*.} + 1))-main.${GITHUB_RUN_NUMBER}"
  fi
}

registry_host() {
  echo "${REGISTRY:-ghcr.io}"
}

# Where the image goes, without a tag.
image_name() {
  echo "$(registry_host)/${GITHUB_REPOSITORY,,}"
}

# The folder of the charts of this repository's owner.
charts_name() {
  local owner=${GITHUB_REPOSITORY%%/*}
  echo "$(registry_host)/${owner,,}/charts"
}

# Signs in to the registry with REGISTRY_USERNAME (default: the repository's owner) and REGISTRY_PASSWORD,
# for this script alone: the file with the password goes when the script ends.
registry_login() {
  if [[ -z "${REGISTRY_PASSWORD:-}" ]]; then
    annotate error "REGISTRY_PASSWORD is missing: the job has to pass its GITHUB_TOKEN"
    return 1
  fi
  DOCKER_CONFIG=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/zettel-registry.XXXXXX")
  export DOCKER_CONFIG
  trap 'rm -f "${DOCKER_CONFIG:?}/config.json" && rmdir "$DOCKER_CONFIG"' EXIT
  crane auth login "$(registry_host)" --username "${REGISTRY_USERNAME:-${GITHUB_REPOSITORY%%/*}}" \
    --password-stdin <<<"$REGISTRY_PASSWORD"
}

# stage_chart DIR IMAGE TAG: a copy of the chart in the new folder DIR, with this image as its default and
# with the schema of the library's values, which is not in the repository a second time.
stage_chart() {
  local dir=$1 library
  mkdir -p "$(dirname "$dir")"
  cp -R deploy/helm/zettel "$dir"
  library=$(echo "$dir"/charts/common-*.tgz)
  tar -xzOf "$library" common/values.schema.json >"${dir}/values.schema.json"
  image=$2 tag=$3 yq --inplace '
    .controllers.zettel.containers.app.image.repository = strenv(image) |
    .controllers.zettel.containers.app.image.tag = strenv(tag)' "${dir}/values.yaml"
}

#!/usr/bin/env bash
# `mise run lint:helm`: the Helm chart in deploy/helm/zettel and the files in deploy/examples. It needs no
# cluster. It gets the schemas of Kubernetes from the internet, once: they stay in target/schemas.
#
#   - the library is in charts/, and is the version that Chart.yaml, Chart.lock and the example with
#     app-template name;
#   - the settings that the image has too are the same in both, and Postgres is the one of the tests;
#   - the chart that gets published, with a made-up image, passes `helm lint` with the values of every
#     example, and Kubernetes knows everything in what it makes;
#   - the search indexes have a volume that the server can write to;
#   - without an address it says what is missing;
#   - app-template makes the same out of its example as the chart does;
#   - the versions of what is published sort as they should.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh
# shellcheck source=scripts/ci/publish-lib.sh
source scripts/ci/publish-lib.sh

chart=deploy/helm/zettel
examples=deploy/examples
out=target/lint-helm
# Schemas change for a version that is out already, so each comes from one commit. The Kubernetes version is
# the oldest that the library supports: what it knows, newer ones know too.
kubernetes=1.31.0
schemas=https://raw.githubusercontent.com/yannh/kubernetes-json-schema/d1c4696e4196b30341bd6831f1eaead0585ce936
others=https://raw.githubusercontent.com/datreeio/CRDs-catalog/6e41066928e40c53fca051e347546547ec96bb43

fail() {
  annotate error "lint:helm: $1"
  exit 1
}

# same WHAT A B: fails unless A and B are the same text.
same() {
  [[ "$2" == "$3" ]] || fail "$1: '$2' and '$3' are not the same"
}

# known FILE...: fails if Kubernetes, or one of the extensions in use, does not know something in there. The
# server of the schemas refuses somebody who asks often, for a while. What has arrived stays, so asking again
# asks for less.
known() {
  local said pause
  for pause in 5 10 20 40 0; do
    if said=$(compare "$@" 2>&1); then
      echo "$said"
      return
    fi
    [[ "$said" == *"failed downloading schema"* ]] || break
    sleep "$pause"
  done
  echo "$said" >&2
  return 1
}

compare() {
  mkdir -p target/schemas
  kubeconform -strict -summary -cache target/schemas -kubernetes-version "$kubernetes" \
    -schema-location "${schemas}/{{ .NormalizedKubernetesVersion }}-standalone{{ .StrictSuffix }}/{{ .ResourceKind }}{{ .KindSuffix }}.json" \
    -schema-location "${others}/{{ .Group }}/{{ .ResourceKind }}_{{ .ResourceAPIVersion }}.json" "$@"
}

check_library() {
  local version archives
  version=$(yq '.dependencies[] | select(.name == "common") | .version' "$chart/Chart.yaml")
  archives=$(ls "$chart/charts")
  same "the library in charts/ and in Chart.yaml" "$archives" "common-${version}.tgz"
  same "the library itself and its file name" \
    "$(tar -xzOf "$chart/charts/$archives" common/Chart.yaml | yq '.version')" "$version"
  same "the library in Chart.lock and in Chart.yaml" "$(yq '.dependencies[0].version' "$chart/Chart.lock")" "$version"
  same "app-template in the example and the library" \
    "$(yq 'select(.kind == "OCIRepository") | .spec.ref.tag' "$examples/flux-app-template.yaml")" "$version"
}

# What is written down twice: the chart shows the settings that the image has anyway.
check_settings() {
  local name postgres
  postgres=$(postgres_tag)
  same "Postgres of the backup and of the tests" \
    "$(yq 'select(.kind == "CronJob") | .spec.jobTemplate.spec.template.spec | [.initContainers[0].image, .containers[0].image] | unique | .[]' "$examples/backup-cronjob.yaml")" \
    "postgres:${postgres}"
  same "Postgres of the restore and of the tests" \
    "$(yq '.spec.template.spec | [.initContainers[0].image, .containers[0].image] | unique | .[]' "$examples/restore-job.yaml")" "postgres:${postgres}"
  same "Postgres of the example and of the tests" \
    "$(yq '.spec.imageName' "$examples/postgres-cloudnative-pg.yaml")" "ghcr.io/cloudnative-pg/postgresql:${postgres%%-*}"
  for name in ZETTEL_BIND ZETTEL_CACHE_DIR MALLOC_ARENA_MAX MALLOC_MMAP_THRESHOLD_; do
    same "${name} in the Dockerfile and in the chart" "$(sed -n "s/^ENV ${name}=//p" Dockerfile)" \
      "$(name=$name yq '.controllers.zettel.containers.app.env[strenv(name)]' "$chart/values.yaml")"
  done
}

# render CHART ARG...: what a cluster with the Gateway API gets. The library asks which version of it there is.
render() {
  helm template zettel "$1" --api-versions gateway.networking.k8s.io/v1/HTTPRoute "${@:2}"
}

# try_values NAME FILE...: lints and renders the chart with these values, into $out/NAME.yaml.
try_values() {
  local name=$1 file
  local -a values=()
  shift
  for file in "$@"; do
    values+=(--values "$examples/$file")
  done
  helm lint "$out/zettel" --strict --quiet "${values[@]}" || fail "helm lint, with $*"
  render "$out/zettel" "${values[@]}" >"$out/${name}.yaml"
  known "$out/${name}.yaml"
}

# The root of the container cannot be written, so without this volume the indexes would live in memory.
check_cache() {
  local pod folder volume
  pod=$(yq 'select(.kind == "Deployment") | .spec.template.spec' "$1")
  folder=$(yq '.containers[0].env[] | select(.name == "ZETTEL_CACHE_DIR") | .value' <<<"$pod")
  volume=$(folder=$folder yq '.containers[0].volumeMounts[] | select(.mountPath == strenv(folder)) | .name' <<<"$pod")
  [[ -n "$folder" && -n "$volume" ]] || fail "$1 has no volume for ZETTEL_CACHE_DIR"
  same "the volume for ZETTEL_CACHE_DIR in $1" \
    "$(volume=$volume yq '.volumes[] | select(.name == strenv(volume)) | has("emptyDir")' <<<"$pod")" true
  same "the group of the volume and the user of the server in $1" \
    "$(yq '.securityContext.fsGroup' <<<"$pod")" "$(yq '.securityContext.runAsUser' <<<"$pod")"
}

check_missing_address() {
  local said
  if said=$(helm template zettel "$out/zettel" 2>&1); then
    fail "the chart takes values without ZETTEL_PUBLIC_URL"
  fi
  [[ "$said" == *"ZETTEL_PUBLIC_URL is missing"* ]] || fail "without ZETTEL_PUBLIC_URL it says: ${said}"
}

# What a workload, a Service and a route are, without the labels that name the chart.
essence() {
  yq --prettyPrint 'select(.kind != "ServiceAccount") | [.kind, .metadata.name, .spec] | sort_keys(..)' "$1"
}

# app-template is nothing but the library with its own name on it, so the chart without its values is as good.
check_app_template() {
  cp -R "$out/zettel" "$out/app-template"
  echo '{}' >"$out/app-template/values.yaml"
  yq 'select(.kind == "HelmRelease") | .spec.values' "$examples/flux-app-template.yaml" >"$out/app-template-values.yaml"
  render "$out/app-template" --values "$out/app-template-values.yaml" \
    --set-string "controllers.zettel.containers.app.image.repository=${image}" \
    --set-string "controllers.zettel.containers.app.image.tag=${tag}" >"$out/app-template.yaml"
  known "$out/app-template.yaml"
  diff <(essence "$out/gateway.yaml") <(essence "$out/app-template.yaml") ||
    fail "${examples}/flux-app-template.yaml is not the same as the chart with values-gateway.yaml"
}

# names REF NEWEST-RELEASE: the versions of the image and of the chart in run 57 for this ref.
names() (
  # shellcheck disable=SC2329 # chart_version calls it.
  newest_release() { echo "$released"; }
  released=$2
  export GITHUB_EVENT_NAME=push GITHUB_REF=$1 GITHUB_RUN_NUMBER=57
  export GITHUB_SHA=1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d
  if publishes; then
    echo "$(image_version) $(chart_version)"
  else
    echo nothing
  fi
)

check_names() {
  same "main before the first release" "$(names refs/heads/main "")" "main-1a2b3c4 0.1.0-main.57"
  same "main after a release" "$(names refs/heads/main 1.2.9)" "main-1a2b3c4 1.2.10-main.57"
  same "a release" "$(names refs/tags/1.3.0 1.3.0)" "1.3.0 1.3.0"
  same "a correction to an older release" "$(names refs/tags/1.2.10 1.3.0)" "1.2.10 1.2.10"
  same "another branch" "$(names refs/heads/feature "")" nothing
  same "another tag" "$(names refs/tags/v1.3.0 "")" nothing
  same "a pull request" "$(GITHUB_REF=refs/heads/main GITHUB_EVENT_NAME=pull_request && publishes || echo nothing)" nothing
}

rm -rf target/lint-helm
check_library
check_settings
check_names
image=registry.example.org/ana/zettel
tag="main-1a2b3c4@sha256:$(printf '0%.0s' {1..64})"
stage_chart "$out/zettel" "$image" "$tag"
check_missing_address
try_values ingress values-ingress.yaml
try_values gateway values-gateway.yaml
check_cache "$out/ingress.yaml"
try_values authentik values-ingress.yaml values-authentik.yaml
check_app_template
known "$examples"/{postgres-cloudnative-pg,backup-cronjob,restore-job,move-issuer-job,flux-chart,flux-app-template}.yaml

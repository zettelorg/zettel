#!/usr/bin/env bash
# CI only (`mise run ci:docker-config`, before docker/setup-buildx-action in a job that builds an
# image): gives the rest of the job a writable DOCKER_CONFIG.
#
# The runner pods mount the registry credentials read-only at DOCKER_CONFIG, and buildx's first act
# is to create a directory there. This copies them under RUNNER_TEMP and points the later steps at
# the copy.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

if [[ -z "${GITHUB_ENV:-}" ]]; then
  echo "docker-config: not in a CI job, nothing to do"
  exit 0
fi

source_dir="${DOCKER_CONFIG:-$HOME/.docker}"
dest="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/docker-config"
if [[ "$source_dir" == "$dest" ]]; then
  echo "docker-config: DOCKER_CONFIG is already the copy"
  exit 0
fi

(umask 077 && mkdir -p "$dest")
if [[ -d "$source_dir" ]]; then
  # -L: a Kubernetes secret mount is a directory of symlinks.
  cp -RL "$source_dir/." "$dest/"
  chmod -R u+w "$dest"
else
  annotate notice "no docker config to copy: image pulls in this job are anonymous"
fi
export_env DOCKER_CONFIG "$dest"

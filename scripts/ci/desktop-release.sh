#!/usr/bin/env bash
# CI only (.github/workflows/desktop-release.yaml): the packages of the desktop app for a release.
#
#   desktop-release.sh verify        whether $TAG is a release that may be built: prints what it found, and
#                                    writes `tag` and `sha` for the jobs that build it
#   desktop-release.sh attach DIR    puts the packages in DIR on the release $TAG
#
# The job that signs for macOS has Apple's secrets. `verify` is what stands between them and a tag that
# somebody pushes: it runs from main, and lets a tag through only if its commit is in the history of main,
# so that nothing is ever built with the secrets but code that was merged.
#
# It reads the repository in the folder it is started in, which is the checkout of the job.
set -euo pipefail
# shellcheck source=scripts/ci/lib.sh
source "$(dirname "$0")/lib.sh"

refuse() {
  annotate error "$*"
  exit 1
}

tag=${TAG:-}
# A release is three numbers, as release-please writes them (release-please-config.json) and as ci.yaml
# reads them. The tag goes into names of files and into commands, so it is nothing else.
if [[ ! "$tag" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  refuse "\"${tag}\" is not the tag of a release, which is three numbers such as 1.2.3"
fi

# verify: needs the whole history and every tag, a token that reads the runs of Actions (GH_TOKEN), and
# GITHUB_REPOSITORY. TESTED_SHA is the commit that the run of CI which started this was for, if one did.
verify() {
  local sha passed
  sha=$(git rev-parse --verify --quiet "refs/tags/${tag}^{commit}") ||
    refuse "there is no tag ${tag}"
  if [[ -n "${TESTED_SHA:-}" && "$TESTED_SHA" != "$sha" ]]; then
    refuse "the tag ${tag} is at ${sha} now, and CI has tested ${TESTED_SHA}: somebody has moved it"
  fi
  if ! git merge-base --is-ancestor "$sha" refs/remotes/origin/main; then
    refuse "the commit ${sha} of the tag ${tag} is not in the history of main: nothing is built or signed from it"
  fi
  # The gates of this very tag. A run for main, or for a pull request, of the same commit is not that.
  passed=$(gh api --method GET "repos/${GITHUB_REPOSITORY}/actions/workflows/ci.yaml/runs" \
    -f "head_sha=${sha}" -f event=push -f status=success -f per_page=100 \
    --jq "[.workflow_runs[] | select(.head_branch == \"${tag}\" and .conclusion == \"success\")] | length")
  if [[ "$passed" -lt 1 ]]; then
    refuse "CI has not passed for the tag ${tag} at ${sha}"
  fi
  gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json tagName >/dev/null ||
    refuse "there is no release ${tag} to put the packages on"

  echo "${tag} is a release: its commit ${sha} is in main, and CI has passed for it"
  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
    {
      echo "tag=${tag}"
      echo "sha=${sha}"
    } >>"$GITHUB_OUTPUT"
  fi
}

# attach DIR: every package in DIR is of this release and is what its checksum says, or nothing is put
# anywhere. A package that the release has already, with its checksum, is left as it is, so that a second
# run completes a first one and never changes what somebody may have downloaded and could check. A package
# of which the release has only one of the two is put there anew with the other: what was built this time
# need not be the bytes of the last time, and the two belong together.
attach() {
  local dir=$1 path name there
  local -a packages=() put=()
  shopt -s nullglob
  for path in "$dir"/*; do
    name=$(basename "$path")
    if [[ "$name" != "zettel-desktop-${tag}-"* ]]; then
      refuse "${name} is not a package of ${tag}"
    fi
    if [[ "$name" != *.sha256 ]]; then
      packages+=("$path")
    elif [[ ! -f "${path%.sha256}" ]]; then
      refuse "${name} is the checksum of a package that is not there"
    fi
  done
  shopt -u nullglob
  if [[ ${#packages[@]} -eq 0 ]]; then
    refuse "there are no packages in ${dir}"
  fi
  for path in "${packages[@]}"; do
    name=$(basename "$path")
    [[ -f "${path}.sha256" ]] || refuse "${name} has no checksum beside it"
    (cd "$dir" && sha256sum --check --strict --quiet "${name}.sha256") ||
      refuse "${name} is not what its checksum says"
  done

  there=$(gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json assets --jq '.assets[].name')
  for path in "${packages[@]}"; do
    name=$(basename "$path")
    if has "$there" "$name" && has "$there" "${name}.sha256"; then
      echo "the release has ${name} and its checksum already"
    else
      put+=("$path" "${path}.sha256")
    fi
  done
  if [[ ${#put[@]} -gt 0 ]]; then
    gh release upload "$tag" --repo "$GITHUB_REPOSITORY" --clobber "${put[@]}"
  fi
  echo "the release ${tag} has the ${#packages[@]} packages of the desktop app, each with its checksum"
}

# has LINES NAME: whether one of the lines is this name.
has() {
  grep --fixed-strings --line-regexp --quiet -- "$2" <<<"$1"
}

case "${1:-}" in
  verify) verify ;;
  attach) attach "${2:?desktop-release.sh attach DIR}" ;;
  *)
    echo "usage: TAG=1.2.3 desktop-release.sh verify | attach DIR" >&2
    exit 2
    ;;
esac

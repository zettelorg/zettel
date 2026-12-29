#!/usr/bin/env bash
# CI only (.github/workflows/desktop-release.yaml and cli-release.yaml): what is built for a release and put
# on it, which is the desktop app and the command line `ztl`. Both go through the same door.
#
#   desktop-release.sh verify        whether there is a release that may be built: prints what it found, and
#                                    writes `tag` and `sha` for the jobs that build it, or nothing
#   desktop-release.sh attach desktop DIR    puts the packages of the desktop app in DIR on the release $TAG
#   desktop-release.sh attach ztl DIR        the same for the packages of `ztl`
#
# The job that signs for macOS has Apple's secrets. `verify` is what stands between them and whatever
# somebody with write access can push: it runs from main, and lets through only the commit that the pull
# request of a release became on main, with the gates of main passed. docs/ci.md, "Trust", says what that
# leaves.
#
# It reads the repository in the folder it is started in, which is the checkout of the job.
set -euo pipefail
# shellcheck source=scripts/ci/lib.sh
source "$(dirname "$0")/lib.sh"

refuse() {
  annotate error "$*"
  exit 1
}

# A version as release-please writes it (release-please-config.json): three numbers, none with a zero in
# front of it, so that one release has one name. It goes into names of refs and of files, so it is nothing else.
number='(0|[1-9][0-9]*)'
a_version="^${number}\.${number}\.${number}\$"
a_commit='^[0-9a-f]{40}$'
is_version() {
  [[ "$1" =~ $a_version ]]
}

# has LINES LINE: whether one of the lines is exactly this one. An answer that is anything else, or nothing,
# has no such line: whoever asks goes on only for what is there.
has() {
  grep --fixed-strings --line-regexp --quiet -- "$2" <<<"$1"
}

# Where release-please writes the version of the last release, in the commit that makes the release, and
# the other file that it writes there (release-please-config.json).
manifest=.release-please-manifest.json
changelog=CHANGELOG.md
no_version='^[[:space:]]*\{[[:space:]]*\}[[:space:]]*$'
one_version='^[[:space:]]*\{[[:space:]]*"\."[[:space:]]*:[[:space:]]*"([^"\\[:space:]]*)"[[:space:]]*\}[[:space:]]*$'

# said_at COMMIT: prints the version that the manifest names at this commit, or nothing where it names
# none yet. Fails if the file is there and is not what release-please writes: nobody guesses what it means.
said_at() {
  local text
  if ! git cat-file -e "$1:${manifest}" 2>/dev/null; then
    return 0
  fi
  text=$(git show "$1:${manifest}")
  if [[ "$text" =~ $no_version ]]; then
    return 0
  fi
  [[ "$text" =~ $one_version ]] || return 1
  printf '%s\n' "${BASH_REMATCH[1]}"
}

# verify: needs the whole history of main and every tag, a token that reads the repository and the runs of
# Actions (GH_TOKEN), and GITHUB_REPOSITORY. It is started in one of two ways:
#
#   TESTED_SHA   by the end of a run of CI for main, with the commit of that run. Most commits of main are
#                no release, and then this says so and hands on nothing.
#   TAG          by hand, for a release that is out already.
#
# A release may be built if all of this is true of its commit, and each line is a refusal of its own:
#
#   1. It is on the line of main's own commits (the first parents). A commit that came to main inside a
#      merged branch is in its history too, and main never was that commit.
#   2. It is a commit that made this release: the manifest names the version there, and something else in
#      the commit before. So a commit that only follows a release is not built as it, and no commit as a
#      version that it does not name. A manifest that goes back to a version, as with a revert, names it
#      anew in that commit: only the tag says then which of the two is the release, and 6 what either can be.
#   3. main was at this commit once, by GitHub's own record of what was pushed. A commit that came with a
#      rebase is on the line of 1, and main never stood there.
#   4. The gates have passed for main at this commit. The run of CI for the tag is not asked: for a tag
#      GitHub takes the workflow from the tagged commit, which says what its author wants.
#   5. The tag of the version is at this commit, and the release is there to put the packages on.
#   6. It changes nothing but the manifest and the changelog, against the commit before it on main. Those
#      are the two files that release-please writes. So what is built is the code of a commit that main
#      was before, and no change of code comes in with a version, where nobody looks for one.
verify() {
  local tag=${TAG:-} tested=${TESTED_SHA:-} sha at said before parent line pushes runs changed name
  local -a others=()
  if [[ -n "$tag" ]]; then
    is_version "$tag" ||
      refuse "\"${tag}\" is not the tag of a release, which is three numbers such as 1.2.3"
    sha=$(git rev-parse --verify --quiet "refs/tags/${tag}^{commit}") ||
      refuse "there is no tag ${tag}"
  else
    [[ "$tested" =~ $a_commit ]] ||
      refuse "neither the tag of a release nor the commit of a run of CI was given"
    git cat-file -e "${tested}^{commit}" 2>/dev/null ||
      refuse "the commit ${tested}, which CI has tested, is not in this repository"
    sha=$tested
  fi

  said=$(said_at "$sha") ||
    refuse "${manifest} at ${sha} is not what release-please writes: no version is read from it"
  before=""
  # The first commit of all has no commit before it, and changes everything that it has.
  parent=$(git hash-object -t tree /dev/null)
  if git rev-parse --verify --quiet "${sha}^1" >/dev/null; then
    parent="${sha}^1"
    before=$(said_at "$parent") ||
      refuse "${manifest} in the commit before ${sha} is not what release-please writes: no version is read from it"
  fi

  if [[ -z "$tag" ]]; then
    if [[ "$said" == "$before" ]]; then
      echo "${sha} is no release: the version is ${said:-not named}, as in the commit before"
      return 0
    fi
    tag=$said
    is_version "$tag" ||
      refuse "${manifest} at ${sha} names \"${tag}\", which is no version such as 1.2.3"
  fi

  line=$(git rev-list --first-parent refs/remotes/origin/main)
  has "$line" "$sha" ||
    refuse "the commit ${sha} of ${tag} is not one of main's own commits: main never was this commit, and nothing is built or signed from it"

  [[ "$said" == "$tag" ]] ||
    refuse "at ${sha}, ${manifest} names \"${said}\" and not ${tag}: it is not the commit of the release ${tag}"
  [[ "$before" != "$tag" ]] ||
    refuse "the commit before ${sha} names ${tag} already: the release ${tag} was made earlier, and this commit is not it"

  # One line for each file that differs. A file that was moved is two, the one that is gone and the one that
  # is new, and git writes a name with a letter of its own in quotes, which is neither of the two names. A
  # submodule is named like a file, also where the repository tells git to say nothing of it.
  changed=$(git diff --name-only --no-renames --ignore-submodules=none "$parent" "$sha")
  while IFS= read -r name; do
    if [[ -n "$name" && "$name" != "$manifest" && "$name" != "$changelog" ]]; then
      others+=("$name")
    fi
  done <<<"$changed"
  [[ ${#others[@]} -eq 0 ]] ||
    refuse "the commit ${sha} of ${tag} changes more than ${manifest} and ${changelog}: ${others[*]}. The commit of a release changes nothing else, and nothing is built or signed from this one"

  at=$(git rev-parse --verify --quiet "refs/tags/${tag}^{commit}") ||
    refuse "${sha} is the commit of the release ${tag}, and there is no tag ${tag}"
  [[ "$at" == "$sha" ]] ||
    refuse "the tag ${tag} is at ${at}, and the commit of the release ${tag} is ${sha}: somebody has moved it"

  # One line for each time that a ref was moved, with the ref and where it went.
  pushes=$(gh api --method GET --paginate "repos/${GITHUB_REPOSITORY}/activity" \
    -f ref=refs/heads/main -f per_page=100 --jq '.[] | "\(.ref) \(.after)"')
  has "$pushes" "refs/heads/main ${sha}" ||
    refuse "main was never at ${sha}, by what GitHub has written down of its pushes: nothing is built or signed from it"

  # One line for each run of CI at this commit. A run for a tag says the tag where this wants `main`.
  runs=$(gh api --method GET "repos/${GITHUB_REPOSITORY}/actions/workflows/ci.yaml/runs" \
    -f "head_sha=${sha}" -f branch=main -f event=push -f status=success -f per_page=100 \
    --jq '.workflow_runs[] | "\(.head_branch) \(.event) \(.conclusion) \(.head_sha)"')
  has "$runs" "main push success ${sha}" ||
    refuse "CI has not passed for main at ${sha}, the commit of ${tag}"

  gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json tagName >/dev/null ||
    refuse "there is no release ${tag} to put the packages on"

  echo "${tag} is a release: ${sha} made it on main, and CI has passed for main there"
  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
    {
      echo "tag=${tag}"
      echo "sha=${sha}"
    } >>"$GITHUB_OUTPUT"
  fi
}

# sum_of FILE: its SHA-256, as 64 letters and digits.
sum_of() {
  local sum
  sum=$(sha256sum -- "$1")
  printf '%s\n' "${sum%% *}"
}

# digest_on LINES NAME: prints what GitHub says the file of this name on the release is, or nothing.
digest_on() {
  local digest name
  while read -r digest name; do
    if [[ "$name" == "$2" ]]; then
      printf '%s\n' "$digest"
    fi
  done <<<"$1"
}

# attach OF DIR: every file in DIR is a package of OF for this release or the checksum of one, and each checksum is
# one line, the SHA-256 of the package beside it and its name. Otherwise nothing is put anywhere.
#
# What the release has is what this run built, or the run fails: a package that is there with its checksum
# is left if both are these very bytes, and is a refusal if either is anything else, whoever put it there. A
# package of which the release has only one of the two gets both anew. So a run completes itself when it is
# run again, and the packages of two builds are never side by side.
attach() {
  local of=$1 dir=$2 tag=${TAG:-} begins what path name rest sum built told there package checksum
  local -a packages=() new=() again=() other=() strange=()
  case "$of" in
    desktop) begins=zettel-desktop- what="the desktop app" ;;
    ztl) begins=ztl- what="ztl" ;;
    *) refuse "\"${of}\" is nothing that is put on a release: desktop or ztl" ;;
  esac
  is_version "$tag" ||
    refuse "\"${tag}\" is not the tag of a release, which is three numbers such as 1.2.3"
  shopt -s nullglob
  for path in "$dir"/*; do
    name=$(basename "$path")
    rest=${name#"${begins}${tag}-"}
    if [[ "$rest" == "$name" || ! "$rest" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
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
    sum=$(sum_of "$path")
    # The file is read here, and not by a tool that looks for the names written in it.
    [[ "$(<"${path}.sha256")" == "${sum}  ${name}" ]] ||
      refuse "${name}.sha256 is not the checksum of ${name}: it has to be the one line \"${sum}  ${name}\""
  done

  # One line for each file of the release: what it is, and its name.
  there=$(gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json assets \
    --jq '.assets[] | "\(.digest) \(.name)"')
  for path in "${packages[@]}"; do
    name=$(basename "$path")
    built=$(sum_of "$path")
    told=$(sum_of "${path}.sha256")
    package=$(digest_on "$there" "$name")
    checksum=$(digest_on "$there" "${name}.sha256")
    if [[ -z "$package" && -z "$checksum" ]]; then
      new+=("$path" "${path}.sha256")
    elif [[ -z "$package" || -z "$checksum" ]]; then
      again+=("$path" "${path}.sha256")
    elif [[ "$package" == "sha256:${built}" && "$checksum" == "sha256:${told}" ]]; then
      echo "the release has ${name} and its checksum already, as this run built them"
    else
      other+=("$name")
    fi
  done
  if [[ ${#other[@]} -gt 0 ]]; then
    refuse "the release ${tag} has other bytes than this run built of: ${other[*]}. Somebody put them there, or another run built them. Nothing was changed. If the packages of this run are the ones wanted, delete every package of ${what} from the release, and run this once more."
  fi
  # Without --clobber GitHub takes no file of a name that is there, whatever this has read above.
  if [[ ${#new[@]} -gt 0 ]]; then
    gh release upload "$tag" --repo "$GITHUB_REPOSITORY" "${new[@]}"
  fi
  if [[ ${#again[@]} -gt 0 ]]; then
    gh release upload "$tag" --repo "$GITHUB_REPOSITORY" --clobber "${again[@]}"
  fi
  echo "the release ${tag} has the ${#packages[@]} packages of ${what} that this run built, each with its checksum"
  # What else is there under the name of such a package. Nobody takes it away here: whoever
  # can write to the repository can put a file on a release at any time, and this run has seen only now.
  while read -r _ name; do
    if [[ "$name" == "$begins"* && ! -f "$dir/$name" ]]; then
      strange+=("$name")
    fi
  done <<<"$there"
  if [[ ${#strange[@]} -gt 0 ]]; then
    annotate warning "the release ${tag} also has ${strange[*]}, which this run did not build: no run of this workflow makes a file of that name for ${tag}. Somebody put it there. Look at it, and delete it from the release if it is not meant to be there."
  fi
}

case "${1:-}" in
  verify) verify ;;
  attach) attach "${2:?desktop-release.sh attach desktop|ztl DIR}" "${3:?desktop-release.sh attach desktop|ztl DIR}" ;;
  *)
    echo "usage: TESTED_SHA=<commit> desktop-release.sh verify | TAG=1.2.3 desktop-release.sh verify | attach desktop|ztl DIR" >&2
    exit 2
    ;;
esac

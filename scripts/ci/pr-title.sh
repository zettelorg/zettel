#!/usr/bin/env bash
# `mise run pr:title`: checks that a pull request title is a Conventional Commit. The title comes
# from the argument (`mise run pr:title "feat(api): ..."`) or, in CI, from $TITLE.
#
# The title becomes the subject of the squash-merge commit, and release-please builds CHANGELOG.md
# and the next version from those subjects: one that does not parse is in neither.
set -euo pipefail

title=${1:-${TITLE:-}}
if [[ -z "$title" ]]; then
  echo "usage: pr-title.sh TITLE (or TITLE in the environment)" >&2
  exit 2
fi

# The types that have a section in the changelog. There is one list of them, in release-please-config.json,
# and it is read from there: a type that is allowed here and unknown there would be in no changelog.
config="$(dirname "$0")/../../release-please-config.json"
types=$(sed -n 's/^ *"type": "\([a-z]*\)",\{0,1\}$/\1/p' "$config" | paste -sd '|' -)
if [[ -z "$types" ]]; then
  echo "pr-title.sh: no types in $config" >&2
  exit 2
fi

# The scope is optional and free (`fix(ui,api):` is fine); `!` marks a breaking change. The pattern
# has to go through a variable: bash would parse its parentheses as shell syntax.
re="^(${types})(\([^)]+\))?!?:[[:space:]].+"
if [[ "$title" =~ $re ]]; then
  echo "OK: $title"
  exit 0
fi

# What `git revert` writes. Accepted, so that an urgent revert never waits for a new title.
if [[ "$title" =~ ^Revert\ \".+\"$ ]]; then
  echo "OK (git revert): $title"
  exit 0
fi

cat >&2 <<MSG
The pull request title is not a Conventional Commit:

    $title

Expected:  <type>[(scope)][!]: <description>
Types:     ${types//|/, }
Examples:  feat(api): add /api/version
           fix(ui): stop refetching info on window focus
           refactor(server)!: rename ZETTEL_BIND to ZETTEL_LISTEN
MSG
exit 1

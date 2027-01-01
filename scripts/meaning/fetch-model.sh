#!/usr/bin/env bash
# `mise run fetch:model`: gets the model behind search by meaning, 230 MB, into models/, which git ignores.
#
# Which files, of which revision and with which checksums is written in crates/embed/src/files.rs and only there: the
# server compares the same checksums when it opens them. The files are the ones that the author of the model has
# published. A file that is there and is the right one is left alone, so a second run asks nobody.
set -euo pipefail
cd "$(dirname "$0")/../.."

source=crates/embed/src/files.rs
folder=${1:-models/bekko-embedding-v1-a25m}

repository=$(sed -n 's/^pub(crate) const REPOSITORY: &str = "\(.*\)";$/\1/p' "$source")
revision=$(sed -n 's/^pub(crate) const REVISION: &str = "\([0-9a-f]\{40\}\)";$/\1/p' "$source")
mapfile -t paths < <(sed -n 's/^    path: "\([a-z./]*\)",$/\1/p' "$source")
mapfile -t sums < <(sed -n 's/^    sha256: "\([0-9a-f]\{64\}\)",$/\1/p' "$source")
if [[ -z "$repository" || -z "$revision" || ${#paths[@]} -ne 2 || ${#sums[@]} -ne 2 ]]; then
  echo "model: ${source} does not say which files to get" >&2
  exit 1
fi

is_right() {
  echo "$2  $1" | sha256sum --check --status
}

for at in "${!paths[@]}"; do
  path=${paths[$at]}
  file=${folder}/${path}
  if [[ -f "$file" ]] && is_right "$file" "${sums[$at]}"; then
    echo "model: ${path} is there"
    continue
  fi
  mkdir -p "$(dirname "$file")"
  # Written beside it and moved into place, so that nobody reads half a file.
  new=$(mktemp "${file}.XXXXXX")
  trap 'rm -f "$new"' EXIT
  echo "model: getting ${path}"
  curl --fail --location --proto '=https' --retry 5 --retry-all-errors --no-progress-meter --output "$new" \
    "https://huggingface.co/${repository}/resolve/${revision}/${path}"
  if ! is_right "$new" "${sums[$at]}"; then
    echo "model: what came for ${path} is another file" >&2
    exit 1
  fi
  chmod 644 "$new"
  mv "$new" "$file"
done
echo "model: ${folder}"

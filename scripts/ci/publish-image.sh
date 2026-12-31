#!/usr/bin/env bash
# CI only (`mise run publish:image`, in the job that needs all others): puts the tested image into the registry
# and gives it its names. It is the one in target/image, and has to be ZETTEL_IMAGE_DIGEST, which the tests ran.
# Nothing is built or changed.
#
#   a push to main      main-<commit>, and main
#   the tag 1.2.3       1.2.3, and latest
#
# main and latest never go back: not when an older run ends after a newer one, and not for a correction to
# an older release.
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
check_layout "$ZETTEL_IMAGE_DIGEST"
registry_login

# Whether the image that is called main now was made from a commit that comes after this one.
main_is_newer() {
  local tags published
  tags=$(crane ls "$image")
  grep --quiet --line-regexp main <<<"$tags" || return 1
  published=$(crane config "${image}:main" |
    yq --input-format json --output-format yaml '.config.Labels["org.opencontainers.image.revision"] // ""')
  [[ "$published" != "$GITHUB_SHA" ]] &&
    git merge-base --is-ancestor "$GITHUB_SHA" "$published" 2>/dev/null
}

crane push "$image_layout" "${image}@${ZETTEL_IMAGE_DIGEST}"
# A registry can take a moment to know what it has just taken. If it never does, the next line says so.
retry crane digest "${image}@${ZETTEL_IMAGE_DIGEST}" || true
crane tag "${image}@${ZETTEL_IMAGE_DIGEST}" "$version"
echo "published ${image}:${version}@${ZETTEL_IMAGE_DIGEST}"

if [[ "$GITHUB_REF" == refs/heads/main ]]; then
  if main_is_newer; then
    annotate notice "main stays where it is: a later commit is published already"
  else
    crane tag "${image}@${ZETTEL_IMAGE_DIGEST}" main
  fi
elif [[ "$(newest_release)" == "$version" ]]; then
  crane tag "${image}@${ZETTEL_IMAGE_DIGEST}" latest
else
  annotate notice "latest stays where it is: $(newest_release) is a later release"
fi

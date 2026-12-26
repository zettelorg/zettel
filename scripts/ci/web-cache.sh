#!/usr/bin/env bash
# CI only: web/node_modules in the cache.
#
#   web-cache.sh restore   (`mise run ci:web:restore`, before `web:install`)
#   web-cache.sh save      (`mise run ci:web:save`, right after it)
#
# The object (prefix `web/node_modules/`) is the tree as `pnpm install --frozen-lockfile` left it.
# With it in place that install has nothing to do. The key hashes the lockfile, the manifest, the
# workspace settings, the pnpm and node versions, the platform (pnpm installs one platform's native
# packages) and the path of web/ (pnpm's .bin scripts hold it).
#
# Two steps, so that the bucket credentials reach these two alone and never the install between
# them, which runs code from npm.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

mode=${1:-}
if [[ "$mode" != restore && "$mode" != save ]]; then
  echo "usage: $0 restore|save" >&2
  exit 2
fi
if ! cache_ready; then
  exit 0
fi

pnpm_version=$(cd web && pnpm --version)
node_version=$(node --version)
key=$({
  echo "node_modules-v1"
  cat web/pnpm-lock.yaml web/package.json web/pnpm-workspace.yaml
  echo "pnpm=${pnpm_version} node=${node_version}"
  platform_id
  echo "web=$(cd web && pwd -P)"
} | sha256sum | cut -c1-64)
object=$(cache_object "web/node_modules/${key}.tar.zst")

if [[ "$mode" == save ]]; then
  # pnpm writes this file last.
  if [[ -f web/node_modules/.modules.yaml ]]; then
    cache_save "$object" web node_modules
  fi
  exit 0
fi

SECONDS=0
status=0
cache_restore "$object" web || status=$?
case "$status" in
  0) annotate notice "web/node_modules restored in ${SECONDS}s" ;;
  1 | 3) echo "no cached web/node_modules: pnpm installs it" ;;
  2)
    annotate warning "could not unpack ${object##*/}: pnpm installs web/node_modules from scratch"
    rm -rf web/node_modules
    ;;
esac

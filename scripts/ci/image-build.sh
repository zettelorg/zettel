#!/usr/bin/env bash
# `mise run build:image`: build the container image exactly as the Dockerfile describes it, into
# the local docker (never pushed), and smoke-test it.
#
# ZETTEL_IMAGE names the result (default zettel:dev).
#
# The smoke test starts a throwaway Postgres and the image on a private docker network, then asks
# the running container for /api/health (the binary started, reached the database and migrated
# it), for / (the web UI was embedded at compile time) and for the UI's script in brotli (the
# embedded files are compressed too). The runtime image is distroless and has no shell, so the
# requests come from the Postgres container, whose Alpine base has wget. Nothing is published on a
# host port and nothing is mounted, so it also works against a remote (Docker-in-Docker) daemon, as
# CI runners provide.
set -euo pipefail
cd "$(dirname "$0")/../.."

image=${ZETTEL_IMAGE:-zettel:dev}

# The Postgres the tests run against: one copy of the tag, in the test harness.
tag_source=crates/test-support/src/container.rs
pg_tag=$(sed -n 's/^pub const POSTGRES_TAG: &str = "\(.*\)";$/\1/p' "$tag_source")
if [[ -z "$pg_tag" ]]; then
  echo "image-build: no POSTGRES_TAG in ${tag_source}" >&2
  exit 2
fi

run="zettel-image-smoke-$$"
docker_config=""
cleanup() {
  docker rm --force "${run}-server" "${run}-pg" >/dev/null 2>&1 || true
  docker network rm "$run" >/dev/null 2>&1 || true
  if [[ -n "$docker_config" ]]; then
    rm -rf "$docker_config"
  fi
}
trap cleanup EXIT

# Some CI runners mount the docker config (the registry credentials) read-only, and buildx's
# first act is to create a directory under it. Work from a private copy, removed on exit.
config=${DOCKER_CONFIG:-$HOME/.docker}
if [[ -d "$config" && ! -w "$config" ]]; then
  docker_config=$(mktemp -d)
  cp -a "$config/." "$docker_config/"
  chmod -R u+w "$docker_config"
  export DOCKER_CONFIG=$docker_config
  echo "image-build: ${config} is read-only; using a copy of it"
fi

docker buildx build --load --tag "$image" .

# Prints both containers' logs and fails.
fail() {
  echo "image-build: $1" >&2
  docker logs "${run}-pg" >&2 || true
  docker logs "${run}-server" >&2 || true
  exit 1
}

# Runs a command up to 60 times, a second apart, until it succeeds.
retry() {
  local _
  for _ in $(seq 1 60); do
    if "$@" >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  return 1
}

docker network create "$run" >/dev/null
docker run --detach --name "${run}-pg" --network "$run" \
  -e POSTGRES_USER=zettel -e POSTGRES_PASSWORD=zettel -e POSTGRES_DB=zettel \
  "postgres:${pg_tag}" >/dev/null
# Over TCP: the server the image's init scripts run on listens on the socket alone, so this
# succeeds only once the real one is up.
retry docker exec "${run}-pg" pg_isready --host 127.0.0.1 --username zettel --dbname zettel ||
  fail "Postgres did not become ready"

docker run --detach --name "${run}-server" --network "$run" \
  -e "DATABASE_URL=postgres://zettel:zettel@${run}-pg:5432/zettel" "$image" >/dev/null

fetch() {
  docker exec "${run}-pg" wget --quiet --output-document - "http://${run}-server:8080$1"
}
retry fetch /api/health || fail "the image did not answer /api/health"
health=$(fetch /api/health)
[[ "$health" == *'"status":"ok"'* ]] || fail "/api/health answered ${health}"
index=$(fetch /)
grep --quiet --ignore-case '<!doctype html' <<<"$index" || fail "/ did not serve the embedded web UI"

script=$(grep --only-matching --max-count=1 '/assets/[^"]*\.js' <<<"$index") ||
  fail "/ names no script under /assets/"
headers=$(docker exec "${run}-pg" wget --server-response --output-document /dev/null \
  --header 'Accept-Encoding: br' "http://${run}-server:8080${script}" 2>&1)
grep --quiet --ignore-case 'content-encoding: br' <<<"$headers" ||
  fail "${script} was not compressed: ${headers}"

echo "built ${image}; it migrated a postgres:${pg_tag} database and serves the API and the web UI"

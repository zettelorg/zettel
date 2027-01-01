#!/usr/bin/env bash
# The second half of `mise run build:image`: smoke-tests the image scripts/ci/image-build.sh built, as
# ZETTEL_IMAGE (default zettel:dev).
#
# It starts a throwaway Postgres and the image on a private docker network, then asks
# the running container for /api/health (the binary started, reached the database and migrated
# it), for / (the web UI was embedded at compile time) and for the UI's script in brotli (the
# embedded files are compressed too). It also asks the log where the search indexes are, in the three
# places that a container can give the server. The runtime image is distroless and has no shell, so the
# requests come from the Postgres container, whose Alpine base has wget. Nothing is published on a
# host port and nothing is mounted, so it also works against a remote (Docker-in-Docker) daemon.
set -euo pipefail
cd "$(dirname "$0")/../.."

# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
if [[ -n "${ZETTEL_IMAGE_DIGEST:-}" ]]; then
  echo "the job that built ${image} has tried it"
  exit 0
fi
pg_tag=$(postgres_tag)
run="zettel-image-smoke-$$"
server="${run}-server"
cleanup() {
  docker rm --force --volumes "$server" "${run}-volume" "${run}-nowhere" "${run}-files" "${run}-pg" >/dev/null 2>&1 || true
  docker network rm "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
  echo "image-smoke: $1" >&2
  container_logs "${run}-pg" "${2:-$server}"
  exit 1
}

# What the image has of its base, which the Dockerfile lays on top of the model: who the server is, whom it trusts and
# what time it is elsewhere. And the model, with its licence.
[[ "$(docker inspect --format '{{.Config.User}}' "$image")" == 65532:65532 ]] || fail "the image runs as somebody else"
docker create --name "${run}-files" "$image" >/dev/null
files=$(docker export "${run}-files" | tar --list --verbose --numeric-owner)
has() {
  grep --quiet --extended-regexp "$1" <<<"$files" || fail "the image does not have it as it should be: $1"
}
has '^-r..r..r.. 0/0 .* etc/passwd$'
has '^-r..r..r.. 0/0 .* etc/ssl/certs/ca-certificates\.crt$'
has '^drwx------ 65532/65532 .* home/nonroot/$'
has '^drwxrwxrwt 0/0 .* tmp/$'
has ' usr/share/zoneinfo/Europe/Berlin'
has '^-r..r..r.. 0/0 .* model/onnx/model\.onnx$'
has '^-r..r..r.. 0/0 .* model/LICENSE$'

docker network create "$run" >/dev/null
start_postgres "$run" "$pg_tag" || fail "Postgres did not become ready"
start_server "$run" "$server" zettel "$image" || fail "the image did not answer /api/health"

health=$(fetch "$run" "http://${server}:8080/api/health")
[[ "$health" == *'"status":"ok"'* ]] || fail "/api/health answered ${health}"
index=$(fetch "$run" "http://${server}:8080/")
grep --quiet --ignore-case '<!doctype html' <<<"$index" || fail "/ did not serve the embedded web UI"

# The page names its entry, which is a few bytes that import the rest, and the file with the rest. What is
# smaller than a packet is sent as it is, so one of them has to come compressed, and not each.
scripts=$(grep --only-matching '/assets/[^"]*\.js' <<<"$index") ||
  fail "/ names no script under /assets/"
compressed=""
for script in $scripts; do
  headers=$(docker exec "${run}-pg" wget --server-response --output-document /dev/null \
    --header 'Accept-Encoding: br' "http://${server}:8080${script}" 2>&1) ||
    fail "${script} was not served: ${headers}"
  if grep --quiet --ignore-case 'content-encoding: br' <<<"$headers"; then compressed=$script; fi
done
[[ -n "$compressed" ]] || fail "no script of / was compressed: ${scripts//$'\n'/ }"

# says NAME TEXT: the log of this server says so, in one line and not again and again.
says() {
  local count
  count=$(docker logs "$1" 2>&1 | grep --count --fixed-strings "$2") || true
  [[ "$count" == 1 ]] || fail "$1 says ${count} times: $2" "$1"
}

says "$server" "the search indexes are kept in a folder place=/var/cache/zettel"
docker stop "$server" >/dev/null
# A volume of Kubernetes: it belongs to root, and the group of the server can write to it. No other place can be written.
start_server "$run" "${run}-volume" zettel "$image" --read-only \
  --tmpfs /var/cache/zettel:uid=0,gid=65532,mode=2777 || fail "it does not start with a volume" "${run}-volume"
says "${run}-volume" "the search indexes are kept in a folder place=/var/cache/zettel"
docker stop "${run}-volume" >/dev/null
start_server "$run" "${run}-nowhere" zettel "$image" --read-only ||
  fail "it does not start where it can write nothing" "${run}-nowhere"
says "${run}-nowhere" "the search indexes live in memory"
says "${run}-nowhere" "Read-only file system"

echo "${image} works: it migrated a postgres:${pg_tag} database and serves the API and the web UI"

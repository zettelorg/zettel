#!/usr/bin/env bash
# `mise run test:e2e`: runs the browser tests of web/e2e against the image that `mise run build:image`
# built (ZETTEL_IMAGE, default zettel:dev).
#
#   bash scripts/ci/e2e.sh              every web/e2e/*.spec.ts
#   bash scripts/ci/e2e.sh smoke auth   these only, with the image as it was last built
#
# Every spec file gets a server and an empty database of its own, so each can set the server up from
# the start. The browser runs in a container (web/e2e/Dockerfile) in the network namespace of the
# server: the page is at http://localhost:8080, which browsers treat as a secure origin. Nothing is
# published on a host port and nothing is mounted, so it also works against a remote
# (Docker-in-Docker) daemon, as CI runners provide.
#
# When a spec fails, this prints the logs of its server and of Postgres, and leaves its screenshots
# and traces in web/test-results/<spec>/. The other specs still run.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
# The id, so that every spec runs against the same image even if the name moves to another meanwhile.
if ! image_id=$(docker image inspect --format '{{.Id}}' "$image"); then
  echo "e2e: there is no image ${image}; \`mise run build:image\` builds it" >&2
  exit 2
fi

specs=("$@")
if [[ ${#specs[@]} -eq 0 ]]; then
  for file in web/e2e/*.spec.ts; do
    specs+=("$(basename "$file" .spec.ts)")
  done
fi
for spec in "${specs[@]}"; do
  if [[ ! -f "web/e2e/${spec}.spec.ts" ]]; then
    echo "e2e: there is no web/e2e/${spec}.spec.ts" >&2
    exit 2
  fi
done

pg_tag=$(postgres_tag)
run="zettel-e2e-$$"
containers=("${run}-pg")
cleanup() {
  docker rm --force --volumes "${containers[@]}" >/dev/null 2>&1 || true
  docker network rm "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT
# Without this an interrupt ends the browser of one spec, and the next spec starts.
trap 'exit 130' INT

# Says why a spec failed, with the logs of its server and of Postgres.
report() {
  echo "e2e: $1" >&2
  container_logs "${run}-pg" "$server"
}

# The builder of the daemon itself: any other one has to send it the whole image, browsers included.
echo "building the image with the browser"
browser_image=$(docker buildx build --builder "$(docker context show)" --load --quiet \
  --tag zettel-e2e:dev --file web/e2e/Dockerfile .)

docker network create "$run" >/dev/null
if ! start_postgres "$run" "$pg_tag"; then
  echo "e2e: Postgres did not become ready" >&2
  container_logs "${run}-pg"
  exit 1
fi

# settings SPEC: the docker arguments for what a spec wants its server started with, one a line.
# They are in web/e2e/SPEC.env, and in the file of every name SPEC begins with up to a hyphen, so
# `sso-redirect` adds to `sso`. The browser's container gets them too: a spec that brings something
# for the server to talk to, as `sso` brings a provider, reads there who that has to be.
settings() {
  local name="" part
  local -a parts
  IFS=- read -ra parts <<<"$1"
  for part in "${parts[@]}"; do
    name="${name:+${name}-}${part}"
    if [[ -f "web/e2e/${name}.env" ]]; then
      printf '%s\n' --env-file "web/e2e/${name}.env"
    fi
  done
}

# Runs one spec file on a new server and database.
run_spec() {
  local spec=$1 browser="${run}-browser-$1" setup_token
  local -a wanted
  mapfile -t wanted < <(settings "$spec")
  server="${run}-server-${spec}"
  containers+=("$server" "$browser")

  # `set -e` does nothing in here, because the caller checks what this returns.
  if ! docker exec "${run}-pg" createdb --username zettel "$spec" ||
    ! start_server "$run" "$server" "$spec" "$image_id" -e ZETTEL_PUBLIC_URL=http://localhost:8080 \
      "${wanted[@]}"; then
    report "the server for ${spec} did not answer /api/health"
    return 1
  fi

  # The link a new server prints for its first visitor: `Set up Zettel: <url>/setup#<token>`.
  setup_token=$(docker logs "$server" 2>&1 | sed -n 's|^Set up Zettel: .*/setup#\([^[:space:]]*\).*$|\1|p' | tail -n 1)
  if docker run --init --name "$browser" --network "container:${server}" \
    -e "SETUP_TOKEN=${setup_token}" "${wanted[@]}" "$browser_image" "e2e/${spec}.spec.ts"; then
    return 0
  fi
  report "${spec} failed"
  mkdir -p web/test-results
  docker cp "${browser}:/web/test-results" "web/test-results/${spec}" || true
  return 1
}

rm -rf web/test-results
failed=()
for spec in "${specs[@]}"; do
  echo "== ${spec}"
  run_spec "$spec" || failed+=("$spec")
  # Its server would keep its connections, and Postgres allows 100 in all.
  docker rm --force --volumes "${run}-browser-${spec}" "${run}-server-${spec}" >/dev/null 2>&1 || true
done

if [[ ${#failed[@]} -gt 0 ]]; then
  echo "e2e: failed: ${failed[*]} (screenshots and traces are in web/test-results/)" >&2
  exit 1
fi
echo "${#specs[@]} spec file(s) passed against ${image} and postgres:${pg_tag}"

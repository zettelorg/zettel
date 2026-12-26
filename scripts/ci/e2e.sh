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

# The Postgres the tests run against: one copy of the tag, in the test harness.
tag_source=crates/test-support/src/container.rs
pg_tag=$(sed -n 's/^pub const POSTGRES_TAG: &str = "\(.*\)";$/\1/p' "$tag_source")
if [[ -z "$pg_tag" ]]; then
  echo "e2e: no POSTGRES_TAG in ${tag_source}" >&2
  exit 2
fi

run="zettel-e2e-$$"
containers=("${run}-pg")
cleanup() {
  docker rm --force --volumes "${containers[@]}" >/dev/null 2>&1 || true
  docker network rm "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT
# Without these an interrupt ends the browser of one spec, and the next spec starts.
trap 'exit 130' INT
trap 'exit 143' TERM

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

# Says why a spec failed, with the logs of the server and of Postgres.
report() {
  echo "e2e: $1" >&2
  echo "--- server" >&2
  docker logs "$server" >&2 || true
  echo "--- postgres" >&2
  docker logs "${run}-pg" >&2 || true
}

# The builder of the daemon itself: any other one has to send it the whole image, browsers included.
echo "building the image with the browser"
browser_image=$(docker buildx build --builder "$(docker context show)" --load --quiet \
  --tag zettel-e2e:dev --file web/e2e/Dockerfile .)

docker network create "$run" >/dev/null
docker run --detach --name "${run}-pg" --network "$run" \
  -e POSTGRES_USER=zettel -e POSTGRES_PASSWORD=zettel -e POSTGRES_DB=zettel \
  "postgres:${pg_tag}" >/dev/null
# Over TCP: the server the image's init scripts run on listens on the socket alone, so this
# succeeds only once the real one is up.
if ! retry docker exec "${run}-pg" pg_isready --host 127.0.0.1 --username zettel --dbname zettel; then
  echo "e2e: Postgres did not become ready" >&2
  docker logs "${run}-pg" >&2 || true
  exit 1
fi

# Runs one spec file on a new server and database.
run_spec() {
  local spec=$1 browser="${run}-browser-$1" setup_token
  server="${run}-server-${spec}"
  containers+=("$server" "$browser")

  # `set -e` does nothing in here, because the caller checks what this returns.
  if ! docker exec "${run}-pg" createdb --username zettel "$spec" ||
    ! docker run --detach --name "$server" --network "$run" \
      -e "DATABASE_URL=postgres://zettel:zettel@${run}-pg:5432/${spec}" \
      -e ZETTEL_PUBLIC_URL=http://localhost:8080 "$image_id" >/dev/null; then
    report "the server for ${spec} did not start"
    return 1
  fi
  if ! retry docker exec "${run}-pg" wget --quiet --output-document - "http://${server}:8080/api/health"; then
    report "the server for ${spec} did not answer /api/health"
    return 1
  fi

  # The link a new server prints for its first visitor: `Set up Zettel: <url>/setup#<token>`.
  setup_token=$(docker logs "$server" 2>&1 | sed -n 's|^Set up Zettel: .*/setup#\([^[:space:]]*\).*$|\1|p' | tail -n 1)
  if docker run --init --name "$browser" --network "container:${server}" \
    -e "SETUP_TOKEN=${setup_token}" "$browser_image" "e2e/${spec}.spec.ts"; then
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

#!/usr/bin/env bash
# `mise run test:desktop:server`: drives the desktop app against the image that `mise run build:image` built
# (ZETTEL_IMAGE, default zettel:dev), with the tests of desktop/e2e/server: quick capture as the server has
# it, written and saved in the window that the app opens for it, and signing in with a passkey in a browser
# beside the app, at a provider that the tests bring.
#
# The app runs in a container (desktop/e2e/Dockerfile), on a screen that exists in memory only, in the network
# namespace of the server: its page is at http://localhost:8080, as for the browser tests. Nothing is
# published on a host port and nothing is mounted, so it also works against a remote (Docker-in-Docker) daemon.
#
# When it fails, this prints the logs of the server and of Postgres, and leaves what the tests kept in
# desktop/test-results/server/.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
# The id, so that the server is this image even if the name moves to another meanwhile.
if ! image_id=$(docker image inspect --format '{{.Id}}' "$image"); then
  echo "desktop: there is no image ${image}; \`mise run build:image\` builds it" >&2
  exit 2
fi

run="zettel-desktop-$$"
server="${run}-server"
app="${run}-app"
cleanup() {
  docker rm --force --volumes "$app" "$server" "${run}-pg" >/dev/null 2>&1 || true
  docker network rm "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT
trap 'exit 130' INT

# Says why it failed, with the logs of the server and of Postgres.
fail() {
  echo "desktop: $1" >&2
  container_logs "${run}-pg" "$server"
  exit 1
}

echo "building the image with the app"
app_image=$(docker build --quiet --file desktop/e2e/Dockerfile --target app .)

pg_tag=$(postgres_tag)
docker network create "$run" >/dev/null
start_postgres "$run" "$pg_tag" || fail "Postgres did not become ready"
# Who the provider is that desktop/e2e/server/browser-sign-in.spec.ts brings. The server reaches it because the
# two share a network, and works without it until then.
sso=(
  -e ZETTEL_OIDC_ISSUER=http://localhost:9400
  -e ZETTEL_OIDC_CLIENT_ID=zettel
  -e ZETTEL_OIDC_CLIENT_SECRET=desktop-tests-only
  -e ZETTEL_OIDC_NAME=authentik
)
start_server "$run" "$server" zettel "$image_id" "${sso[@]}" || fail "the server did not answer /api/health"

# The server is claimed as Ana, who has the workspace Family, with the link that it prints for its first
# visitor: `Set up Zettel: <url>/setup#<token>`. The app signs in as her.
email=ana@example.org
password="only for the desktop tests"
setup_token=$(docker logs "$server" 2>&1 | sed -n 's|^Set up Zettel: .*/setup#\([^[:space:]]*\).*$|\1|p' | tail -n 1)
account="\"email\":\"${email}\",\"password\":\"${password}\",\"display_name\":\"Ana\""
docker exec "${run}-pg" wget --quiet --output-document /dev/null \
  --header 'Content-Type: application/json' --header 'Origin: http://localhost:8080' \
  --post-data "{\"token\":\"${setup_token}\",${account},\"workspace_name\":\"Family\"}" \
  "http://${server}:8080/api/setup" || fail "the server could not be claimed"

# The sandbox of Chromium makes namespaces of its own, which a container may not do without SYS_ADMIN.
if ! docker run --init --cap-add=SYS_ADMIN --shm-size=1g --name "$app" --network "container:${server}" \
  "${sso[@]}" -e ZETTEL_DESKTOP_SERVER=http://localhost:8080 -e "SEEDED_EMAIL=${email}" -e "SEEDED_PASSWORD=${password}" \
  "$app_image" node scripts/run.ts server --here; then
  # `docker cp` would put a second copy inside the first.
  rm -rf desktop/test-results/server
  mkdir -p desktop/test-results
  docker cp "${app}:/repo/desktop/test-results" desktop/test-results/server || true
  fail "the app did not pass against ${image}"
fi
echo "the desktop app passed against ${image} and postgres:${pg_tag}"

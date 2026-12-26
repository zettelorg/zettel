#!/usr/bin/env bash
# `mise run test:restore`: uses Zettel as docs/install.md and docs/backup.md say, with compose.yaml and the
# image that `mise run build:image` built (ZETTEL_IMAGE, default zettel:dev), and proves that a backup can be
# put back.
#
#  1. An empty folder with compose.yaml and a .env: `up`, and the setup link in the log.
#  2. Somebody sets the server up in a browser (web/e2e/drill/restored.spec.ts) and types on a page while
#     pg_dump makes the backup. Afterwards they type on, and delete a page for good.
#  3. The backup is tried out in a database of its own, beside the running server: `zettel verify` finds
#     nothing wrong there. Then a byte of a file is changed, and the text of a page, and it does.
#  4. The backup takes the place of the database. The browser is told, still has every line that was typed
#     since, and offers it for copying. The deleted page is back, with its file.
#  5. `down` and `up`: all of it is still there.
#
# Nothing is mounted, and the one published port is any that is free, so it works against a remote
# (Docker-in-Docker) daemon too. Compose is a tool of mise here, the same one
# everywhere, and not the plugin that docker may have.
#
# The search index is not in a backup, and the server makes it anew. ZETTEL_DRILL_SEARCH=1 looks for the
# deleted page by its text; it is off while the server has no search.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
search=${ZETTEL_DRILL_SEARCH:-0}
# Looked up here: in the folder below, mise knows no tools of this repository.
if ! compose_program=$(mise which docker-cli-plugin-docker-compose); then
  echo "drill: Compose is not installed; \`mise run ci:compose\` does it" >&2
  exit 2
fi
if ! docker image inspect "$image" >/dev/null; then
  echo "drill: there is no image ${image}; \`mise run build:image\` builds it" >&2
  exit 2
fi

echo "building the image with the browser"
browser_image=$(build_browser_image)

run="zettel-drill-$$"
browser="${run}-browser"
folder=$(mktemp -d)
cp compose.yaml "$folder/"
# What a password may have in it. Quoted for Compose, which would read a `$` as the name of a variable.
cat >"$folder/.env" <<ENV
POSTGRES_PASSWORD='a@b:/#%\$x y'
ZETTEL_PUBLIC_URL=http://localhost:8080
ZETTEL_LISTEN=127.0.0.1:
ZETTEL_IMAGE=${image}
ENV
repo=$PWD
cd "$folder"
export COMPOSE_PROJECT_NAME=$run

# What `docker compose` is on a machine with the plugin, in the version of .mise/config.toml.
compose() {
  "$compose_program" "$@"
}

cleanup() {
  docker rm --force --volumes "$browser" >/dev/null 2>&1 || true
  compose down --volumes >/dev/null 2>&1 || true
  rm -rf "$folder"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

fail() {
  echo "drill: $1" >&2
  compose ps >&2 || true
  compose logs >&2 || true
  docker logs "$browser" >&2 || true
  exit 1
}

began=$SECONDS
step() {
  echo "== $1 (after $((SECONDS - began)) s)"
}

in_db() {
  compose exec -T db "$@"
}

# told STEP: waits until the browser says how far it is.
told() {
  while ! docker exec "$browser" test -e "/tmp/drill-$1" 2>/dev/null; do
    [[ "$(docker inspect --format '{{.State.Running}}' "$browser")" == true ]] ||
      fail "the browser ended before it was ${1}"
    sleep 1
  done
}

tell() {
  docker exec "$browser" touch "/tmp/drill-$1"
}

# verify EXPECTED DATABASE: runs `zettel verify` in a container of its own, which has to end with this status.
# What it says is in $said.
verify() {
  local status=0
  said=$(compose --progress quiet run --rm --no-deps -T -e "DATABASE_URL=postgres://zettel@db:5432/$2" zettel verify 2>&1) ||
    status=$?
  echo "$said"
  [[ $status -eq $1 ]] || fail "zettel verify ended with ${status} and not with ${1}"
}

# What tells people that their backups have stopped: a new one, an old one, and one that never got finished.
check_age() {
  local age="$repo/scripts/backup-age.sh"
  mkdir backups
  ! sh "$age" backups || fail "an empty folder has a backup"
  cp zettel.dump backups/new.dump
  ! sh "$age" backups || fail "a backup that is not finished counts"
  cp zettel.dump backups/Monday.dump
  touch -d '49 hours ago' backups/Monday.dump
  ! sh "$age" backups || fail "an old backup is new enough"
  cp zettel.dump backups/Tuesday.dump
  touch -d '47 hours ago' backups/Tuesday.dump
  [[ "$(sh "$age" backups)" == *"Tuesday.dump, 47 hours old." ]] || fail "a new backup is too old"
}

step "a new server"
compose up --detach --wait --no-build || fail "it did not start"
link=$(compose logs zettel | grep "Set up Zettel" | tail -n 1)
setup_token=${link##*/setup#}
[[ "$setup_token" =~ ^[0-9a-f]{64}$ ]] || fail "there is no setup link in the log"

step "somebody types while the backup is made"
docker run --detach --init --name "$browser" --network "${run}_default" \
  -e "SETUP_TOKEN=${setup_token}" -e "DRILL_SEARCH=${search}" \
  "$browser_image" e2e/drill/restored.spec.ts >/dev/null
told ready
in_db pg_dump --username zettel --format custom zettel >zettel.dump || fail "pg_dump failed"
tell dumped
echo "the backup has $(wc -c <zettel.dump) bytes"
check_age
told typed

step "the backup is tried out beside the running server"
in_db createdb --username zettel zettel_check
in_db pg_restore --username zettel --dbname zettel_check --exit-on-error --single-transaction <zettel.dump ||
  fail "the backup could not be restored"
verify 0 zettel_check
[[ "$said" == *"Files: 1, "* ]] || fail "the file is not in the backup"

step "damage is noticed"
in_db psql --quiet --username zettel --dbname zettel_check --command \
  "UPDATE blob_chunks SET data = set_byte(data, 7, 255 - get_byte(data, 7)) WHERE seq = 1"
verify 1 zettel_check
[[ "$said" == *"its content is not what was stored"* ]] || fail "nothing was said about the file"
in_db psql --quiet --username zettel --dbname zettel_check --command \
  "UPDATE page_doc SET snapshot = 'no document' WHERE page_id = (SELECT page_id FROM files)"
verify 1 zettel_check
[[ "$said" == *"its text cannot be read"* ]] || fail "nothing was said about the page"
verify 2 zettel_nowhere
in_db dropdb --username zettel zettel_check

step "the backup takes the place of the database"
compose stop zettel
in_db psql --quiet --username zettel --dbname postgres --command "ALTER DATABASE zettel RENAME TO zettel_before"
in_db createdb --username zettel zettel
in_db pg_restore --username zettel --dbname zettel --exit-on-error --single-transaction <zettel.dump ||
  fail "the backup could not be put back"
# A new container, so nothing is left of what the old one had in its memory or its temporary files.
compose rm --force zettel
compose up --detach --wait --no-build || fail "it did not start on the restored database"
tell restored
if [[ "$search" != 1 ]]; then
  echo "NOT TESTED: whether search finds the restored pages, because the server has no search yet (ZETTEL_DRILL_SEARCH=1)"
fi
status=$(docker wait "$browser")
[[ "$status" == 0 ]] || fail "the browser was not told what it had to be"
docker logs "$browser" | tail -n 3
docker rm "$browser" >/dev/null
verify 0 zettel
before=$(head -n 2 <<<"$said")

step "down and up"
compose down
compose up --detach --wait --no-build || fail "it did not start again"
verify 0 zettel
# The pages and the files. How much the server has left to do can be something else.
[[ "$(head -n 2 <<<"$said")" == "$before" ]] || fail "it is not the same as before"

echo "the backup was restored: $((SECONDS - began)) s without building"

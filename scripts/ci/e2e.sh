#!/usr/bin/env bash
# `mise run test:e2e`: runs the browser tests of web/e2e against the image that `mise run build:image`
# built (ZETTEL_IMAGE, default zettel:dev).
#
#   bash scripts/ci/e2e.sh              every web/e2e/*.spec.ts, and the seeding tool (scripts/dev/seed.sql)
#   bash scripts/ci/e2e.sh smoke auth   these only, with the image as it was last built
#
# In CI several jobs share the first of the two: ZETTEL_SHARD=1/3 runs every third of them, from the second.
#
# Every spec file gets a server and an empty database of its own, so each can set the server up from
# the start. The browser runs in a container (web/e2e/Dockerfile) in the network namespace of the
# server: the page is at http://localhost:8080, which browsers treat as a secure origin. Nothing is
# published on a host port and nothing is mounted, so it also works against a remote
# (Docker-in-Docker) daemon.
#
# A spec with a web/e2e/<spec>.seed gets a server that Ana has claimed, with that many pages in it.
# One with a web/e2e/<spec>.sql gets a claimed server too, and that file is run in its database before
# the spec: for what no screen and no route can make, such as a page that is damaged on the disk.
# `perf` compares times with budgets: ZETTEL_E2E_FACTOR=1 allows no more than the budget itself, where a
# run without it allows three times as much.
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
with_seed=
if [[ ${#specs[@]} -eq 0 ]]; then
  check_shard
  position=0
  # The seeding tool has the first place.
  if in_shard "$position"; then
    with_seed=1
  fi
  for file in web/e2e/*.spec.ts; do
    position=$((position + 1))
    if in_shard "$position"; then
      specs+=("$(basename "$file" .spec.ts)")
    fi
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

echo "building the image with the browser"
browser_image=$(build_browser_image)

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

# fill SPEC SETUP_TOKEN: claims the server as Ana, who has the workspace Family. If there is a
# web/e2e/SPEC.seed, puts the pages into it that this file asks scripts/dev/seed.sql for (its `-v` settings,
# one a line); ZETTEL_E2E_PAGES asks for another number of pages. If there is a web/e2e/SPEC.sql, runs it
# after that, with `slug` set to the workspace.
fill() {
  local account setting
  local -a sets=(--set slug=family)
  account="\"email\":\"${seeded_email}\",\"password\":\"${seeded_password}\",\"display_name\":\"Ana\""
  docker exec "${run}-pg" wget --quiet --output-document /dev/null \
    --header 'Content-Type: application/json' --header 'Origin: http://localhost:8080' \
    --post-data "{\"token\":\"$2\",${account},\"workspace_name\":\"Family\"}" \
    "http://${server}:8080/api/setup" || return 1
  if [[ -f "web/e2e/$1.seed" ]]; then
    while read -r setting; do
      sets+=(--set "$setting")
    done <"web/e2e/$1.seed"
    if [[ -n "${ZETTEL_E2E_PAGES:-}" ]]; then
      sets+=(--set "pages=${ZETTEL_E2E_PAGES}")
    fi
    docker exec -i "${run}-pg" psql --quiet --username zettel --dbname "$1" "${sets[@]}" \
      <scripts/dev/seed.sql || return 1
  fi
  if [[ -f "web/e2e/$1.sql" ]]; then
    docker exec -i "${run}-pg" psql --quiet --username zettel --dbname "$1" --set ON_ERROR_STOP=1 \
      --set slug=family <"web/e2e/$1.sql" || return 1
  fi
}
# The account that `fill` makes. The browser's container gets it too.
seeded_email=ana@example.org
seeded_password="only for the browser tests"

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
  if [[ -f "web/e2e/${spec}.seed" || -f "web/e2e/${spec}.sql" ]] && ! fill "$spec" "$setup_token"; then
    report "the database for ${spec} could not be filled"
    return 1
  fi
  if docker run --init --name "$browser" --network "container:${server}" \
    -e "SETUP_TOKEN=${setup_token}" -e "SEEDED_EMAIL=${seeded_email}" \
    -e "SEEDED_PASSWORD=${seeded_password}" -e "BUDGET_FACTOR=${ZETTEL_E2E_FACTOR:-3}" \
    "${wanted[@]}" "$browser_image" "e2e/${spec}.spec.ts"; then
    return 0
  fi
  report "${spec} failed"
  mkdir -p web/test-results
  docker cp "${browser}:/web/test-results" "web/test-results/${spec}" || true
  return 1
}

# Fills a database with scripts/dev/seed.sql, and asks a server for some of it.
check_seed() {
  local workspace=00000000-0000-7000-8000-000000000001 token counts recent
  token=$(printf '%064d' 7)
  server="${run}-server-seed"
  containers+=("$server")
  if ! docker exec "${run}-pg" createdb --username zettel seed ||
    ! start_server "$run" "$server" seed "$image_id" -e ZETTEL_PUBLIC_URL=http://localhost:8080; then
    report "the server for the seeded database did not answer /api/health"
    return 1
  fi
  # Somebody who is signed in, with a workspace to fill.
  docker exec -i "${run}-pg" psql --quiet --username zettel --dbname seed \
    --set ON_ERROR_STOP=1 --set "workspace=${workspace}" --set "token=${token}" <<'SQL' || return 1
INSERT INTO users (id, email, display_name) VALUES (:'workspace', 'ana@example.org', 'Ana');
INSERT INTO sessions (id, user_id, token_sha256, expires_at)
VALUES (:'workspace', :'workspace', sha256(:'token'), now() + interval '1 hour');
INSERT INTO workspaces (id, name, slug) VALUES (:'workspace', 'Family', 'family');
INSERT INTO memberships (workspace_id, user_id, role) VALUES (:'workspace', :'workspace', 'owner');
SQL
  docker exec -i "${run}-pg" psql --quiet --username zettel --dbname seed \
    --set slug=family --set pages=1000 --set restricted=20 --set members=5 <scripts/dev/seed.sql ||
    return 1
  counts=$(docker exec "${run}-pg" psql --username zettel --dbname seed --tuples-only --no-align \
    --command "SELECT (SELECT count(*) FROM pages), (SELECT count(*) FROM access_lists WHERE page_id IS NOT NULL),
                      (SELECT count(*) FROM memberships), (SELECT count(*) FROM spaces)")
  if [[ "$counts" != '1000|20|6|5' ]]; then
    report "seed.sql made ${counts} instead of 1000 pages, 20 restricted ones, 6 members and 5 spaces"
    return 1
  fi
  # 200 visits, of which two are to restricted pages that Ana is not on the list of.
  recent=$(docker exec "${run}-pg" wget --quiet --output-document - \
    --header "Cookie: zettel_session=${token}" \
    "http://${server}:8080/api/workspaces/${workspace}/recent" | grep --only-matching page_id | wc --lines)
  if [[ "$recent" -ne 198 ]]; then
    report "of the seeded pages, ${recent} are recent and not 198"
    return 1
  fi
}

rm -rf web/test-results
failed=()
if [[ -n "$with_seed" ]]; then
  echo "== seed"
  check_seed || failed+=("seed")
  docker rm --force --volumes "${run}-server-seed" >/dev/null 2>&1 || true
fi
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

#!/usr/bin/env bash
# Keeps what an upgrade from the version of today starts from, for crates/e2e/tests/journeys/upgrade.rs.
#
#   bash scripts/dev/ship-migrations.sh release   once a release is out: its migrations never change again, and what
#                                                 programs use of its API does not go without a reason
#   bash scripts/dev/ship-migrations.sh data      only a new crates/e2e/shipped/<version>.sql
#
# `release` fails if a migration was edited that is on the list already. It writes the checksum of every
# migration to crates/e2e/shipped/migrations.sha384, and the data of a small server with their schema. Needs
# Docker on this machine.
#
# It also keeps the document of the API as the tag of the release has it, crates/e2e/shipped/openapi.json, which
# crates/ops/tests/since_release compares with the one of today.
#
# The data file has the name of the newest migration, and one that has shipped is never written again: after a
# release without a new migration there is nothing to do, and the script says so.
set -euo pipefail
cd "$(dirname "$0")/../.."
shipped=crates/e2e/shipped

case "${1:-}" in
  release | data) ;;
  *)
    echo "usage: ship-migrations.sh release|data" >&2
    exit 2
    ;;
esac

if [[ "$1" == release ]]; then
  version=$(sed -n 's/.*"\.": *"\([^"]*\)".*/\1/p' .release-please-manifest.json)
  git show "${version:?}:api/openapi.json" >"${shipped}/openapi.json.new"
  mv "${shipped}/openapi.json.new" "${shipped}/openapi.json"
  echo "${shipped}/openapi.json is that of ${version}: empty the list in crates/ops/tests/since_release/accepted.rs"
fi

newest=$(basename "$(printf '%s\n' migrations/*.sql | tail -n 1)")
data="${shipped}/${newest%%_*}.sql"
if [[ -s "$data" ]] && grep --quiet --fixed-strings "  migrations/${newest}" "${shipped}/migrations.sha384"; then
  sha384sum --check --quiet "${shipped}/migrations.sha384"
  echo "${newest} has shipped already, and ${data} stays as it is: there is nothing to do"
  exit 0
fi

if [[ "$1" == release ]]; then
  if [[ -s "${shipped}/migrations.sha384" ]]; then
    sha384sum --check --quiet "${shipped}/migrations.sha384"
  fi
  sha384sum migrations/*.sql >"${shipped}/migrations.sha384"
fi

# Prints ZETTEL_TEST_DATABASE_URL=…, and the container is there until this script ends.
url=$(cargo run --quiet --locked -p zettel-test-support --bin nextest-postgres)
export "${url?}"
# The programs that fill it: the server as it is now, a sign-in provider, and the one that has people use them.
cargo build --quiet --locked -p zettel-server -p zettel-e2e --bins
programs=$(realpath "${CARGO_TARGET_DIR:-target}")/debug
if [[ "$1" == release ]]; then
  # The server is the one that people have: that of the published image, and not one that was built here.
  released=${programs}/released
  mkdir -p "$released"
  cp "${programs}/oidc-provider" "${programs}/shipped-data" "$released"
  image=$(docker create "ghcr.io/zettelorg/zettel:${version}")
  docker cp --quiet "${image}:/usr/local/bin/zettel" "${released}/zettel"
  docker rm "$image" >/dev/null
  programs=$released
fi
# What the model makes of a page is stored, so it is the real one: 230 MB, if it is not there yet.
bash scripts/meaning/fetch-model.sh >&2
rows=$(ZETTEL_E2E_PROGRAMS="$programs" "${programs}/shipped-data" "$(realpath models/bekko-embedding-v1-a25m)")
{
  # Some migrations put a row in a table, which is in the dump as well.
  tables=$(sed -n 's/^ALTER TABLE \(.*\) DISABLE TRIGGER ALL;$/\1/p' <<<"$rows" | paste -sd ,)
  echo "TRUNCATE ${tables};"
  # psql's own commands, such as `\restrict`, are not SQL.
  grep -Ev '^(\\(un)?restrict |--|$)' <<<"$rows"
} >"$data"
echo "wrote ${data}: give it a variant of Shipped in crates/e2e/tests/journeys/upgrade/small.rs"

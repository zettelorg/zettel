#!/usr/bin/env bash
# Keeps what an upgrade from the version of today starts from, for crates/e2e/tests/journeys/upgrade.rs.
#
#   bash scripts/dev/ship-migrations.sh release   once a release is out: its migrations never change again
#   bash scripts/dev/ship-migrations.sh data      only a new crates/e2e/shipped/<version>.sql
#
# `release` fails if a migration was edited that is on the list already. It writes the checksum of every
# migration to crates/e2e/shipped/migrations.sha384, and the data of a small server with their schema. Needs
# Docker on this machine.
set -euo pipefail
cd "$(dirname "$0")/../.."
shipped=crates/e2e/shipped

case "${1:-}" in
  release)
    if [[ -s "${shipped}/migrations.sha384" ]]; then
      sha384sum --check --quiet "${shipped}/migrations.sha384"
    fi
    sha384sum migrations/*.sql >"${shipped}/migrations.sha384"
    ;;
  data) ;;
  *)
    echo "usage: ship-migrations.sh release|data" >&2
    exit 2
    ;;
esac

newest=$(basename "$(printf '%s\n' migrations/*.sql | tail -n 1)")
data="${shipped}/${newest%%_*}.sql"
# Prints ZETTEL_TEST_DATABASE_URL=…, and the container is there until this script ends.
url=$(cargo run --quiet --locked -p zettel-test-support --bin nextest-postgres)
export "${url?}"
# The programs that fill it: the server as it is now, a sign-in provider, and the one that has people use them.
cargo build --quiet --locked -p zettel-server -p zettel-e2e --bins
programs=$(realpath "${CARGO_TARGET_DIR:-target}")/debug
rows=$(ZETTEL_E2E_PROGRAMS="$programs" "${programs}/shipped-data")
{
  # Some migrations put a row in a table, which is in the dump as well.
  tables=$(sed -n 's/^ALTER TABLE \(.*\) DISABLE TRIGGER ALL;$/\1/p' <<<"$rows" | paste -sd ,)
  echo "TRUNCATE ${tables};"
  # psql's own commands, such as `\restrict`, are not SQL.
  grep -Ev '^(\\(un)?restrict |--|$)' <<<"$rows"
} >"$data"
echo "wrote ${data}: give it a variant of Shipped in crates/e2e/tests/journeys/upgrade.rs"

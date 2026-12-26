#!/bin/sh
# Puts a backup in the place of what is in Zettel now.
#
#   docker compose stop zettel
#   sh scripts/restore.sh backups/zettel-2026-12-26-031500.dump
#
# The file is read to its end before anything is touched. What is there now stays, in a database with another
# name. Zettel starts only on a database in which every page opens and every file is whole. If anything goes wrong
# before that, the old database is put back.
#
# `--even-if-damaged` before the file takes a backup in which some pages or files are damaged, for somebody who has no
# better one. Zettel names them.
set -eu

accept=whole
if [ "${1:-}" = --even-if-damaged ]; then
  accept=damaged
  shift
fi
file=${1:?which backup? sh scripts/restore.sh backups/zettel-....dump}
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/backup-lib.sh
. "$scripts/backup-lib.sh"
file=$(whole_path "$file")
cd "$scripts/.."

refuse() {
  echo "Nothing was changed: $1" >&2
  exit 1
}

[ -r "$file" ] || refuse "there is no file $file."
for state in running restarting paused; do
  if docker compose ps --status "$state" --services | grep -qx zettel; then
    refuse "Zettel is running. Stop it first: docker compose stop zettel"
  fi
done
docker compose --progress quiet up --detach --wait db || refuse "the database does not start."
counts=$(read_backup "$file") || refuse "this backup is not whole. Take another one."
accounts=${counts% *}
[ "$accounts" -gt 0 ] || refuse "there is no account in this backup. Take another one."
echo "The backup is whole. It has $(in_words "$accounts" "${counts#* }")."

old=zettel_before_$(date +%Y%m%d_%H%M%S)
# On a new machine the database has nothing in it yet.
tables=$(in_db psql --username zettel --dbname zettel --tuples-only --no-align \
  --command "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'") ||
  refuse "the database does not answer."
rename_database zettel "$old" || refuse "the database is in use by something else."

put_back() {
  trap - EXIT INT TERM
  if drop_database zettel && rename_database "$old" zettel; then
    echo "The backup was not put in: $1. The old database is back in its place, and nothing is lost." >&2
    echo "Zettel is still stopped. To start it: docker compose up --detach --wait" >&2
  else
    echo "The backup was not put in: $1. The old database is there, but could not be put back in its place." >&2
    echo "It is called $old. docs/backup.md says how to do it: \"The way back\"." >&2
  fi
  exit 1
}
trap 'put_back "it was interrupted"' EXIT INT TERM

load_backup "$file" zettel || put_back "it could not be restored"
status=0
run_zettel zettel verify || status=$?
if [ "$status" -eq 1 ] && [ "$accept" = whole ]; then
  echo "Take an older backup. If there is none: sh scripts/restore.sh --even-if-damaged ..." >&2
  put_back "something in it is damaged"
elif [ "$status" -gt 1 ]; then
  put_back "nobody could look at what is in it"
fi
trap - EXIT INT TERM

if [ "$tables" -eq 0 ]; then
  drop_database "$old"
fi
if ! docker compose --progress quiet up --detach --wait; then
  echo "The backup is in its place, but Zettel does not start: docker compose logs --tail 20 zettel" >&2
  exit 1
fi
echo "The backup is in its place, and Zettel runs."
if [ "$tables" -gt 0 ]; then
  echo "What was there before is kept as $old. When all is well, this deletes it:"
  echo "  docker compose exec db dropdb --username zettel $old"
fi

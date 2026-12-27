#!/bin/sh
# Puts a backup in the place of what is in Zettel now.
#
#   docker compose stop zettel
#   sh scripts/restore.sh backups/zettel-2026-12-26-031500.dump
#
# The file is read to its end first. Then it goes into a database of its own, `zettel_new`, and Zettel opens every
# page and reads every file in there. Only when all is whole do the two databases change their names, at one moment.
# So whenever this is stopped, even by a power cut, either the old Zettel is in its place or the whole backup. The
# old database stays, as `zettel_before_` and the date.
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
# shellcheck source=scripts/compose-lib.sh
. "$scripts/compose-lib.sh"
file=$(whole_path "$file")
cd "$scripts/.."

start="docker compose up --detach --wait"

refuse() {
  trap - EXIT HUP INT TERM
  # If this fails, the next run does it.
  drop_database zettel_new "WITH (FORCE)" || true
  echo "Nothing was changed: $1" >&2
  echo "The old Zettel is in its place. If it is stopped, this starts it: $start" >&2
  exit 1
}

# Asks how far it is, because nobody knows whether the last command was done.
stopped() {
  trap '' HUP INT TERM
  case $(has_database "$old") in
    f) refuse "this was stopped before the backup was in its place." ;;
    t)
      trap - EXIT
      echo "This was stopped, but the backup is in its place. What was there before is kept as $old." >&2
      echo "This starts Zettel: $start" >&2
      ;;
    *)
      trap - EXIT
      echo "This was stopped, and the database does not answer. Either the old Zettel is in its place or the whole" >&2
      echo "backup. This shows it: docker compose exec db psql --username zettel --list" >&2
      echo "If there is $old, it is the backup." >&2
      ;;
  esac
  exit 1
}

[ -r "$file" ] || { echo "Nothing was changed: there is no file $file." >&2; exit 1; }
for state in running restarting paused; do
  if docker compose ps --status "$state" --services | grep -qx zettel; then
    echo "Nothing was changed: Zettel is running. Stop it first: docker compose stop zettel" >&2
    exit 1
  fi
done
old=zettel_before_$(date +%Y%m%d_%H%M%S)
trap stopped EXIT HUP INT TERM
docker compose --progress quiet up --detach --wait db || refuse "the database does not start."
check_backup "$file" || refuse "$fault. Take another one."
echo "The backup is whole. It has $contents."
# On a new machine the database has nothing in it yet.
tables=$(ask zettel "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'") ||
  refuse "the database does not answer."

# Of a run that was killed.
drop_database zettel_new "WITH (FORCE)" || refuse "the database does not answer."
load_backup "$file" zettel_new || refuse "the backup could not be restored."
status=0
run_zettel zettel_new verify || status=$?
if [ "$status" -eq 1 ] && [ "$accept" = whole ]; then
  echo "Take an older backup. If there is none: sh scripts/restore.sh --even-if-damaged ..." >&2
  refuse "something in the backup is damaged."
elif [ "$status" -gt 1 ]; then
  refuse "nobody could look at what is in the backup."
fi
ask postgres "ALTER DATABASE zettel RENAME TO $old" "ALTER DATABASE zettel_new RENAME TO zettel" ||
  refuse "the database is in use by something else. Was Zettel started meanwhile?"
trap - EXIT HUP INT TERM

if [ "$tables" -eq 0 ]; then
  drop_database "$old"
fi
if ! docker compose --progress quiet up --detach --wait; then
  echo "The backup is in its place, but Zettel does not start: docker compose logs --tail 20 zettel" >&2
  exit 1
fi
echo "The backup is in its place, and Zettel runs: ${file##*/}"
if [ "$tables" -gt 0 ]; then
  echo "What was there before is kept as $old. When all is well, this deletes it:"
  echo "  docker compose exec db dropdb --username zettel $old"
fi

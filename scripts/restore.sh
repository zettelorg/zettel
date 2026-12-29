#!/bin/sh
# Puts a backup in the place of what is in Zettel now.
#
#   docker compose stop zettel
#   sh scripts/restore.sh backups/zettel-2026-12-26-031500.dump
#
# The file is read to its end first. Then it goes into a database of its own, `zettel_new_` and the time, and Zettel opens every
# page and reads every file in there. Only when all is whole do the two databases change their names, at one moment.
# So whenever this is stopped, even by a power cut, either the old Zettel is in its place or the whole backup. The
# old database stays, as `zettel_before_` and the date. If two of these run at once, the second one that is done
# changes nothing.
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
  echo "Nothing was changed: $1" >&2
  # If this fails, a later run does it.
  if drop_database "$new" "WITH (FORCE)"; then
    echo "The old Zettel is in its place. If it is stopped, this starts it: $start" >&2
  else
    echo "The old Zettel is in its place, but Postgres does not answer. It does not even start while the disk is full." >&2
    echo "Make room first, and then: $start" >&2
  fi
  exit 1
}

# Asks how far it is, because nobody knows whether the last command was done.
stopped() {
  trap '' HUP INT TERM
  case $(ask postgres "SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = '$old')
                          AND NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = '$new')") in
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

# Also after that, while Zettel starts.
stopped_late() {
  trap - HUP INT TERM
  echo "This was stopped, but the backup is in its place: ${file##*/}. What was there before is kept as $old." >&2
  echo "This starts Zettel, if it does not run yet: $start" >&2
  exit 1
}

[ -r "$file" ] || { echo "Nothing was changed: there is no file $file." >&2; exit 1; }
# Each container of Zettel is asked itself. The list of them can still call one running for a moment after
# `docker compose stop` has returned: Docker before 28.3 answers first, and writes down afterwards.
for container in $(docker compose ps --all --quiet zettel); do
  case $(docker inspect --format '{{.State.Status}}' "$container") in
    running | restarting | paused)
      echo "Nothing was changed: Zettel is running. Stop it first: docker compose stop zettel" >&2
      exit 1
      ;;
  esac
done
now=$(date +%Y%m%d_%H%M%S)
old=zettel_before_$now
# Of this run alone.
new=zettel_new_${now}_$$
trap stopped EXIT HUP INT TERM
docker compose --progress quiet up --detach --wait db || refuse "the database does not start."
check_backup "$file" || refuse "$fault. Take another one."
echo "The backup is whole. It has $contents."
# On a new machine the database has nothing in it yet.
tables=$(ask zettel "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'") ||
  refuse "the database does not answer."

# To know it again at the end.
place=$(ask postgres "SELECT oid FROM pg_database WHERE datname = 'zettel'") || refuse "the database does not answer."

# Of other runs. One that was killed a day ago does not go on.
for other in $(ask postgres "SELECT datname FROM pg_database WHERE datname ~ '^zettel_new_[0-9]{8}_[0-9]{6}_[0-9]+$'
    AND to_timestamp(substr(datname, 12, 15), 'YYYYMMDD_HH24MISS') < now() - interval '1 day'"); do
  drop_database "$other" || refuse "the database does not answer."
done
for other in $(ask postgres "SELECT datname FROM pg_database WHERE datname LIKE 'zettel\_new\_%'"); do
  echo "There is $other, of another restore. If that does not go on any more, this deletes it:"
  echo "  docker compose exec db dropdb --username zettel $other"
done

load_backup "$file" "$new" || refuse "the backup could not be restored."
status=0
run_zettel "$new" verify || status=$?
if [ "$status" -eq 1 ] && [ "$accept" = whole ]; then
  echo "Take an older backup. If there is none: sh scripts/restore.sh --even-if-damaged ..." >&2
  refuse "something in the backup is damaged."
elif [ "$status" -gt 1 ]; then
  refuse "nobody could look at what is in the backup."
fi
# One after the other, and only in the place of what was there when this began.
ask postgres "SELECT pg_advisory_xact_lock(hashtext('restore.sh'))" "DO \$\$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'zettel' AND oid = $place) THEN
      RAISE 'another restore has put something else in its place meanwhile';
    END IF;
  END \$\$" "ALTER DATABASE zettel RENAME TO $old" "ALTER DATABASE $new RENAME TO zettel" >/dev/null ||
  refuse "another restore was done meanwhile, or Zettel was started."
trap - EXIT
trap stopped_late HUP INT TERM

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

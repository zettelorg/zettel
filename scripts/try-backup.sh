#!/bin/sh
# Tries a backup out: puts it into a database of its own, next to the real one, and has Zettel open every page and
# read every file in there. People can go on working.
#
#   sh scripts/try-backup.sh backups/zettel-2026-12-26-031500.dump
#   sh scripts/try-backup.sh --keep backups/zettel-2026-12-26-031500.dump     and leaves it there, to look into
#
# It needs as much room on the disk as the real database.
set -eu

wanted=drop
if [ "${1:-}" = --keep ]; then
  wanted=keep
  shift
fi
file=${1:?which backup? sh scripts/try-backup.sh backups/zettel-....dump}
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/compose-lib.sh
. "$scripts/compose-lib.sh"
file=$(whole_path "$file")
cd "$scripts/.."
if [ ! -r "$file" ]; then
  echo "There is no file $file." >&2
  exit 1
fi

# Of the last time.
drop_database zettel_check || {
  echo "The database does not answer, or somebody still looks into zettel_check." >&2
  exit 1
}
trap 'drop_database zettel_check' EXIT
trap 'exit 130' HUP INT TERM
if ! load_backup "$file" zettel_check || ! run_zettel zettel_check verify; then
  echo "This backup is not good. Take another one, and find out why." >&2
  exit 1
fi
echo "This backup is good."
if [ "$wanted" = keep ]; then
  trap - EXIT
  echo "It is in the database zettel_check."
fi

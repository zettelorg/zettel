#!/bin/sh
# Makes a backup of everything in Zettel, while people use it, and reads all of it back.
#
#   sh scripts/backup.sh backups        into the folder `backups`, as zettel-<date>-<time>.dump. Deletes nothing
#   sh scripts/backup.sh backups 14     for every night: also keeps only the newest 14 of these, if Zettel finds
#                                       that everything in the database is whole
#
# A file gets its name only when it was read back from beginning to end and has accounts in it. So whatever goes
# wrong, the backups that are there stay as they are, and none of them is half of one. It ends with 1 then, and
# says why. The rules are in backup-lib.sh.
set -eu

folder=${1:?which folder? sh scripts/backup.sh backups}
keep=${2:-all}
case $keep in
  all) ;;
  *[!0-9]* | 0 | '') echo "How many to keep has to be a number, such as 14." >&2; exit 1 ;;
esac
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/compose-lib.sh
. "$scripts/compose-lib.sh"
mkdir -p "$folder"
folder=$(cd "$folder" && pwd)
cd "$scripts/.."

make_backup "$folder" --username zettel zettel
[ "$keep" != all ] || exit 0

if report=$(run_zettel zettel verify 2>&1); then
  prune_backups "$folder" "$keep" "$made"
else
  # For backup-age.sh, which would otherwise be content.
  echo "$report" >"$folder/$made.not-whole"
  echo "$report" >&2
  echo "The new backup is made, but Zettel has not found everything whole. So no old backup was deleted." >&2
  echo "docs/backup.md says what to do: \"Is everything whole?\"." >&2
  exit 1
fi

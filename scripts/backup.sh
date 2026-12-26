#!/bin/sh
# Makes a backup of everything in Zettel, while people use it, and reads all of it back.
#
#   sh scripts/backup.sh backups        into the folder `backups`, as zettel-<date>-<time>.dump
#   sh scripts/backup.sh backups 14     the same, and keeps only the newest 14 of these
#
# A file gets its name only when it was read back from beginning to end and has accounts in it. So whatever goes
# wrong, the backups that are there stay as they are, and none of them is half of one. It ends with 1 then, and
# says why.
set -eu

folder=${1:?which folder? sh scripts/backup.sh backups}
keep=${2:-all}
case $keep in
  all) ;;
  *[!0-9]* | 0 | '') echo "How many to keep has to be a number, such as 14." >&2; exit 1 ;;
esac
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/backup-lib.sh
. "$scripts/backup-lib.sh"
mkdir -p "$folder"
shown=$folder
folder=$(cd "$folder" && pwd)
cd "$scripts/.."

name=zettel-$(date +%Y-%m-%d-%H%M%S).dump
part=$folder/$name.part

give_up() {
  echo "There is no new backup: $1. Those that were there are as they were." >&2
  exit 1
}
trap 'rm -f "$part"' EXIT
trap 'exit 130' INT TERM
# Of one that was killed. A backup does not take a day.
find "$folder" -name 'zettel-*.dump.part' -mtime +0 -exec rm -f {} +

in_db pg_dump --username zettel --format custom zettel >"$part" ||
  give_up "it broke off while it was made"
counts=$(read_backup "$part") || give_up "it could not be read back"
accounts=${counts% *}
pages=${counts#* }
[ "$accounts" -gt 0 ] ||
  give_up "there is no account in this database, so it is not the one with your notes"
# On the disk before it has its name: a power cut must not leave an empty file with a good one.
sync "$part" 2>/dev/null || sync
mv "$part" "$folder/$name"

if [ "$keep" != all ]; then
  # The names are made here, and their order is that of their dates.
  find "$folder" -name 'zettel-[0-9]*.dump' | sort -r | tail -n "+$((keep + 1))" |
    while IFS= read -r old; do
      rm -f "$old"
    done
fi
size=$(du -h "$folder/$name" | cut -f 1)
echo "The backup is made and was read back: $shown/$name, $size, $(in_words "$accounts" "$pages")."

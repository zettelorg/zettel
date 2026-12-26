#!/bin/sh
# Says how old the newest backup in a folder is, and ends with 1 if that is more than two days, or if there is
# none. For whatever watches over the machine. docs/backup.md says how the backups get there.
#
#   sh scripts/backup-age.sh backups
#
# `new.dump` does not count: it is a backup that is being made, or one that went wrong.
set -eu

folder=${1:?which folder? sh scripts/backup-age.sh backups}
newest=
for file in "$folder"/*.dump; do
  if [ ! -s "$file" ] || [ "${file##*/}" = new.dump ]; then
    continue
  fi
  if [ -z "$newest" ] || [ "$file" -nt "$newest" ]; then
    newest=$file
  fi
done
if [ -z "$newest" ]; then
  echo "There is no backup in ${folder}."
  exit 1
fi

minutes=$((($(date +%s) - $(date -r "$newest" +%s)) / 60))
echo "The newest backup is ${newest}, $((minutes / 60)) hours old."
if [ "$minutes" -gt $((2 * 24 * 60)) ]; then
  echo "That is more than two days."
  exit 1
fi

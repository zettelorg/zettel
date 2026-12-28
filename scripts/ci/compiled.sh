#!/usr/bin/env bash
# CI only (.github/actions/setup, after a job got the target/ of an earlier run from the cache): gives every
# file of the repository the time at which its content came into that target/.
#
# Cargo compiles a crate again when one of its files is newer than what was made of it, and a checkout makes
# every file new. With the times from before, only what has changed since is compiled, as in a working copy
# that stays where it is.
#
# target/.sources is the memory of it: one line for each file and folder, with its content (git's own name
# for it) and its time. Content that is not in there is new. A file that goes back to what it was once is
# new too, because only the last content of each path is remembered.
set -euo pipefail
cd "$(dirname "$0")/../.."

mkdir -p target
known=target/.sources
touch "$known"
# TIME, CONTENT and PATH, with a tab between them.
awk -F '\t' -v OFS='\t' -v now="$(date +%s)" '
  FILENAME == ARGV[1] { time[$2 FS $3] = $1; next }
  { split($1, object, " "); print ((object[3] FS $2) in time ? time[object[3] FS $2] : now), object[3], $2 }
' "$known" <(git -c core.quotePath=false ls-tree -r -t HEAD) >"${known}.new"
mv "${known}.new" "$known"
cut -f 1 "$known" | sort -u | while read -r time; do
  awk -F '\t' -v ORS='\0' -v time="$time" '$1 == time { print $3 }' "$known" |
    xargs -0 touch --no-create --no-dereference --date "@${time}"
done
echo "$(wc -l <"$known") files and folders, with $(cut -f 1 "$known" | sort -u | wc -l) different times"

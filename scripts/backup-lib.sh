# shellcheck shell=sh
# The rules for backups: what is one, how it is made and checked, and which old ones are deleted. Sourced, never
# executed, by backup.sh, restore.sh and try-backup.sh, and by the Jobs in deploy/examples, which get this file as a
# ConfigMap. So there is one copy of them. For any POSIX shell.
#
# Whoever sources it says how to reach Postgres, with a function
#
#   in_db COMMAND...    runs a program of Postgres next to the database
#
# A backup is what `pg_dump --format custom` writes. docs/backup.md has the plain commands.

# Nobody else on this machine reads what is made here.
umask 077

# is_backup NAME: whether a file has the name of a backup that was checked. Nothing else is ever deleted.
is_backup() {
  case $1 in
    zettel-[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9][0-9][0-9][0-9][0-9].dump) return 0 ;;
  esac
  return 1
}

# list_backups FOLDER: their names, the newest first.
list_backups() {
  for listed in "$1"/zettel-*.dump; do
    if [ -f "$listed" ] && is_backup "${listed##*/}"; then
      echo "${listed##*/}"
    fi
  done | sort -r
}

# read_backup FILE: reads it from the first byte to the last, and prints how many accounts and pages it has, as
# "3 1204". Fails if a part is missing. Nothing is changed.
read_backup() {
  in_db pg_restore --file /dev/null <"$1" || return 1
  # The rows of both tables come as text, between the line that names the table and `\.`.
  in_db pg_restore --data-only --table users --table pages --file - <"$1" | awk '
    /^COPY public\.users / { of = "users"; next }
    /^COPY public\.pages / { of = "pages"; next }
    /^\\\.$/ { of = "" }
    of != "" { rows[of]++ }
    END { print rows["users"] + 0, rows["pages"] + 0 }'
}

# in_words ACCOUNTS PAGES
in_words() {
  accounts_word=accounts
  pages_word=pages
  [ "$1" -ne 1 ] || accounts_word=account
  [ "$2" -ne 1 ] || pages_word=page
  echo "$1 $accounts_word and $2 $pages_word"
}

# check_backup FILE: says in $contents what is in it, or in $fault why it is not to be used.
check_backup() {
  if ! contents=$(read_backup "$1"); then
    fault="this backup is not whole"
  elif [ "${contents% *}" -eq 0 ]; then
    fault="there is no account in it, so it is not a backup of a Zettel that somebody has used"
  else
    contents=$(in_words "${contents% *}" "${contents#* }")
    return 0
  fi
  return 1
}

# zettel_runs PSQL-ARG...: whether a server uses this database, or `zettel migrate` is at work in it. Both hold the same
# lock: a server for as long as it runs, the other one while it brings the tables up to date, as a restore has it do.
# Also true if nobody can say.
zettel_runs() {
  # The number is that of `ServerLock` in crates/db.
  locks=$(in_db psql "$@" --tuples-only --no-align --command "SELECT count(*) FROM pg_locks
    WHERE locktype = 'advisory' AND (classid::bigint << 32) + objid::bigint = 99253814052172
      AND database = (SELECT oid FROM pg_database WHERE datname = current_database())") ||
    return 0
  [ "$locks" -ne 0 ]
}

no_backup() {
  echo "There is no new backup: $1. Those that were there are as they were." >&2
  exit 1
}

# make_backup FOLDER PG_DUMP-ARG...: makes one and leaves its name in $made. The arguments say which database. The
# file gets its name only when it was read back from beginning to end and has accounts in it. Otherwise this ends the
# script, and says why.
make_backup() {
  backups=$1
  shift
  # Of a run that was killed. One that still works has written to its file, or reads it, since.
  find "$backups" -maxdepth 1 -type f -mmin +360 \
    -name 'zettel-[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-[0-9][0-9][0-9][0-9][0-9][0-9].dump.part' |
    while IFS= read -r left; do
      rm -f "$left"
      echo "Deleted what was left of a backup that broke off: ${left##*/}"
    done
  made=zettel-$(date +%Y-%m-%d-%H%M%S).dump
  part=$backups/$made.part
  if [ -e "$backups/$made" ] || [ -e "$part" ]; then
    no_backup "somebody else makes one at this moment"
  fi
  trap 'rm -f "$part"' EXIT
  trap 'exit 130' HUP INT TERM
  # On Kubernetes the database can also have what a restore has kept, or is putting in.
  in_db pg_dump --format custom --exclude-schema zettel_new --exclude-schema 'zettel_before_*' "$@" >"$part" ||
    no_backup "it broke off while it was made"
  check_backup "$part" || no_backup "$fault"
  # On the disk before it has its name: a power cut must not leave an empty file with a good one.
  sync "$part" 2>/dev/null || sync
  mv "$part" "$backups/$made"
  trap - EXIT HUP INT TERM
  echo "The backup is made and was read back: $backups/$made, $(du -h "$backups/$made" | cut -f 1), $contents."
}

# is_nightly JOB: whether the schedule of a CronJob has made a Job with this name. It ends with the minute for which it
# was made, counted since 1970, whatever stands before that. A date is no such number, nor is one of another day.
is_nightly() {
  minute=${1##*-}
  case $minute in
    [1-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]) ;;
    *) return 1 ;;
  esac
  since=$(($(date +%s) / 60 - minute))
  [ "$since" -ge -10 ] && [ "$since" -le 1440 ]
}

# prune_backups FOLDER HOW-MANY NEW: keeps so many, and among them NEW, whatever date it has. Only for a run that
# nobody has asked for by hand, and only once `zettel verify` has found everything whole: otherwise damaged ones push
# out the good ones, one a day.
prune_backups() {
  kept=1
  list_backups "$1" | while IFS= read -r past; do
    if [ "$past" = "$3" ]; then
      continue
    fi
    kept=$((kept + 1))
    if [ "$kept" -gt "$2" ]; then
      rm -f "$1/$past" "$1/$past.not-whole"
      echo "Deleted an old backup: $past"
    fi
  done
}

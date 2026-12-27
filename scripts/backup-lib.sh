# shellcheck shell=sh
# What backup.sh, restore.sh and try-backup.sh have in common. Sourced, never executed. For any POSIX shell, and
# run in the folder with compose.yaml.
#
# A backup is what `pg_dump --format custom` writes. docs/backup.md has the plain commands.

# Nobody else on this machine reads what is made here.
umask 077

# The whole path of a file that whoever calls a script has named from where they are.
whole_path() {
  case $1 in
    /*) echo "$1" ;;
    *) echo "$PWD/$1" ;;
  esac
}

# in_db COMMAND...: in the container of the database.
in_db() {
  docker compose exec -T db "$@"
}

# run_zettel DATABASE COMMAND: a command of Zettel's own program, on this database, in a container that is gone
# afterwards.
run_zettel() {
  docker compose --progress quiet run --rm --no-deps -T \
    -e "DATABASE_URL=postgres://zettel@db:5432/$1" zettel "$2"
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

# load_backup FILE DATABASE: makes the database and puts the backup into it, all of it or nothing. One from an older
# version of Zettel is brought up to date, and one from Kubernetes may name accounts that Postgres has not here. `run_zettel DATABASE verify` then looks at everything in it.
load_backup() {
  in_db createdb --username zettel "$2" &&
    in_db pg_restore --username zettel --dbname "$2" --no-owner --no-privileges --exit-on-error \
      --single-transaction <"$1" &&
    run_zettel "$2" migrate
}

drop_database() {
  in_db psql --quiet --username zettel --dbname postgres --command "SET client_min_messages = warning" \
    --command "DROP DATABASE IF EXISTS $1"
}

# rename_database FROM TO
rename_database() {
  in_db psql --quiet --username zettel --dbname postgres --command "ALTER DATABASE $1 RENAME TO $2"
}

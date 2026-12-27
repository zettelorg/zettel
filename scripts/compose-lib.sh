# shellcheck shell=sh
# What backup.sh, restore.sh and try-backup.sh have in common: the rules of backup-lib.sh for the Postgres and the
# Zettel of compose.yaml. Sourced, never executed, with $scripts set, and used in the folder with compose.yaml.

# shellcheck source=scripts/backup-lib.sh
. "${scripts:?}/backup-lib.sh"

# The whole path of a file that whoever calls a script has named from where they are.
whole_path() {
  case $1 in
    /*) echo "$1" ;;
    *) echo "$PWD/$1" ;;
  esac
}

in_db() {
  docker compose exec -T db "$@"
}

# run_zettel DATABASE COMMAND: a command of Zettel's own program, on this database, in a container that is gone
# afterwards.
run_zettel() {
  docker compose --progress quiet run --rm --no-deps -T \
    -e "DATABASE_URL=postgres://zettel@db:5432/$1" zettel "$2"
}

# ask DATABASE SQL...: all of the statements or none.
ask() {
  asked=$1
  shift
  for statement in "$@"; do
    set -- "$@" --command "$statement"
    shift
  done
  in_db psql --quiet --username zettel --dbname "$asked" --tuples-only --no-align --single-transaction \
    --set ON_ERROR_STOP=1 "$@"
}

# has_database NAME: prints t or f.
has_database() {
  ask postgres "SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = '$1')"
}

# drop_database NAME [WITH (FORCE)]: also if somebody uses it, with that.
drop_database() {
  in_db psql --quiet --username zettel --dbname postgres --command "SET client_min_messages = warning" \
    --command "DROP DATABASE IF EXISTS $1 ${2:-}"
}

# load_backup FILE DATABASE: makes the database and puts the backup into it, all of it or nothing. One from an older
# version of Zettel is brought up to date, and one from Kubernetes may name accounts that Postgres has not here.
# `run_zettel DATABASE verify` then looks at everything in it.
load_backup() {
  in_db createdb --username zettel "$2" &&
    in_db pg_restore --username zettel --dbname "$2" --no-owner --no-privileges --exit-on-error \
      --single-transaction <"$1" &&
    run_zettel "$2" migrate
}

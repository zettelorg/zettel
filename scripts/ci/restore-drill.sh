#!/usr/bin/env bash
# `mise run test:restore`: uses Zettel as docs/install.md and docs/backup.md say, with compose.yaml, the scripts
# for people in scripts/, and the image that `mise run build:image` built (ZETTEL_IMAGE, default zettel:dev). It
# proves that a backup can be put back, and that whatever goes wrong with one leaves the good things alone.
#
#  1. An empty folder with compose.yaml, scripts/ and a .env: `up`, and the setup link in the log.
#  2. Somebody sets the server up in a browser (web/e2e/drill/restored.spec.ts) and types on a page while
#     backup.sh works. Afterwards they type on, and delete a page for good.
#  3. Backups that go wrong: of a server that nobody has set up, cut off without a word, on a full disk. Each says
#     so and leaves the good ones. Then what backup-age.sh and try-backup.sh say about good, old and damaged ones.
#  4. Restoring: refused while Zettel runs, from a cut file and from one that is not of Zettel. After a damaged
#     backup, a connection that breaks and a kill in the middle, the old database is in its place. Then the good
#     one. The browser is told, still has every line that was typed since, and offers it for copying. The
#     deleted page is back, with its file.
#  5. A backup of the stopped server has every row of every table, whichever tables there are. `down` and `up`:
#     all of it is still there. While something in the database is damaged, no old backup is deleted.
#  6. The scripts in deploy/examples, which people run on Kubernetes, take the files of backup.sh, and it takes
#     theirs, also where Postgres has other accounts.
#
# Nothing of this machine is mounted, and the one published port is any that is free, so it works against a remote
# (Docker-in-Docker) daemon too. Compose is a tool of mise here, the same one everywhere, and not the plugin that
# docker may have.
#
# The search index is not in a backup. It stays where it is while the database under it is another one, and has to
# follow: the deleted page is found again by its text, and what was typed since is not.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

image=${ZETTEL_IMAGE:-zettel:dev}
# Looked up here: in the folder below, mise knows no tools of this repository.
if ! compose_program=$(mise which docker-cli-plugin-docker-compose) || ! yq_program=$(mise which yq); then
  echo "drill: Compose or yq is not installed; \`mise run ci:compose\` does it" >&2
  exit 2
fi
if ! docker image inspect "$image" >/dev/null; then
  echo "drill: there is no image ${image}; \`mise run build:image\` builds it" >&2
  exit 2
fi

echo "building the image with the browser"
browser_image=$(build_browser_image)

run="zettel-drill-$$"
browser="${run}-browser"
folder=$(mktemp -d)
mkdir "$folder/bin" "$folder/scripts"
cp compose.yaml "$folder/"
cp scripts/*.sh "$folder/scripts/"
cp deploy/examples/{backup-cronjob,restore-job}.yaml "$folder/"
postgres=postgres:$(postgres_tag)
# `docker compose`, as people call it, with the program of mise. With DRILL_CUT, a dump ends after so many bytes,
# and nobody is told: so it is when a container is killed. With DRILL_MEANWHILE, another
# restore is done while one loads. With DRILL_SIGNAL, whoever restores gets this signal
# while the backup is loaded, of which only the beginning arrives. With DRILL_BEHIND, the list of containers is
# behind, as that of Docker before 28.3 is for a moment after a stop: asked which services are in a state, it
# still has Zettel among those that run. A container that is asked itself says what is true.
cat >"$folder/bin/docker" <<DOCKER
#!/bin/sh
if [ "\$1" != compose ]; then
  exec "$(command -v docker)" "\$@"
fi
shift
case " \$* " in
  *" ps --status "* | *" ps "*" --status "*)
    if [ -n "\${DRILL_BEHIND:-}" ]; then
      "$compose_program" "\$@" | grep -vx zettel
      case " \$* " in *" --status running "*) echo zettel ;; esac
      exit 0
    fi ;;
esac
case " \$* " in
  *" pg_dump "*) [ -z "\${DRILL_CUT:-}" ] || { "$compose_program" "\$@" | head -c "\$DRILL_CUT"; exit 0; } ;;
esac
case " \$* " in
  *" pg_restore "*" --single-transaction "*)
    if [ -n "\${DRILL_MEANWHILE:-}" ]; then
      "$compose_program" exec -T db psql --quiet --username zettel --dbname postgres \\
        --command "ALTER DATABASE zettel RENAME TO zettel_before_other" --command "CREATE DATABASE zettel" </dev/null
      "$compose_program" exec -T db psql --quiet --username zettel --dbname zettel \\
        --command "CREATE TABLE of_the_other (id INT)" </dev/null
    fi ;;
esac
case " \$* " in
  *" --single-transaction "*)
    if [ -n "\${DRILL_SIGNAL:-}" ] && [ "\${3:-}" = db ] && [ "\${4:-}" = pg_restore ]; then
      kill -s "\$DRILL_SIGNAL" "\$PPID"
      head -c 60000 | "$compose_program" "\$@"
      exit
    fi ;;
esac
exec "$compose_program" "\$@"
DOCKER
chmod +x "$folder/bin/docker"
# What a password may have in it. Quoted for Compose, which would read a `$` as the name of a variable.
cat >"$folder/.env" <<ENV
POSTGRES_PASSWORD='a@b:/#%\$x y'
ZETTEL_PUBLIC_URL=http://localhost:8080
ZETTEL_LISTEN=127.0.0.1:
ZETTEL_IMAGE=${image}
ENV
cd "$folder"
PATH="$folder/bin:$PATH"
export PATH COMPOSE_PROJECT_NAME=$run COMPOSE_PROGRESS=quiet

cleanup() {
  docker rm --force --volumes "$browser" >/dev/null 2>&1 || true
  docker compose down --volumes >/dev/null 2>&1 || true
  docker volume rm "${run}_backups" "${run}_rules" "${run}_work" >/dev/null 2>&1 || true
  rm -rf "$folder"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

fail() {
  echo "drill: $1" >&2
  docker compose ps >&2 || true
  docker compose logs >&2 || true
  docker logs "$browser" >&2 || true
  exit 1
}

began=$SECONDS
step() {
  echo "== $1 (after $((SECONDS - began)) s)"
}

sql() {
  local statement
  for statement in "${@:2}"; do
    docker compose exec -T db psql --quiet --username zettel --dbname "$1" --tuples-only --no-align --command "$statement"
  done
}

# told STEP: waits until the browser says how far it is.
told() {
  while ! docker exec "$browser" test -e "/tmp/drill-$1" 2>/dev/null; do
    [[ "$(docker inspect --format '{{.State.Running}}' "$browser")" == true ]] ||
      fail "the browser ended before it was ${1}"
    sleep 1
  done
}

tell() {
  docker exec "$browser" touch "/tmp/drill-$1"
}

# expect STATUS WORDS COMMAND...: the command ends so, and says this. All that it says is in $said.
expect() {
  local wanted=$1 words=$2 status=0
  shift 2
  said=$("$@" 2>&1) || status=$?
  echo "$said"
  [[ $status -eq $wanted ]] || fail "\`$*\` ended with ${status} and not with ${wanted}"
  [[ "$said" == *"$words"* ]] || fail "\`$*\` did not say: ${words}"
}

verify() {
  docker compose run --rm --no-deps -T -e "DATABASE_URL=postgres://zettel@db:5432/$1" zettel verify
}

databases() {
  sql postgres "SELECT datname FROM pg_database WHERE datname LIKE 'zettel%' ORDER BY 1"
}

count_files() {
  find "$1" -type f | wc -l
}

# picture DATABASE: every table with the number of its rows and a sum over what is in them.
picture() {
  sql "$1" "SELECT relname, query_to_xml(format('SELECT count(*) AS rows, sum(hashtextextended(t::text, 0)) AS sum
              FROM %s t', oid::regclass), true, true, '')
             FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' ORDER BY relname"
}

step "a new server"
docker compose up --detach --wait --no-build || fail "it did not start"
link=$(docker compose logs zettel | grep "Set up Zettel" | tail -n 1)
setup_token=${link##*/setup#}
[[ "$setup_token" =~ ^[0-9a-f]{64}$ ]] || fail "there is no setup link in the log"
expect 1 "no account in it" sh scripts/backup.sh backups

step "somebody types while the backup is made"
docker run --detach --init --name "$browser" --network "${run}_default" \
  -e "SETUP_TOKEN=${setup_token}" \
  "$browser_image" e2e/drill/restored.spec.ts >/dev/null
told ready
expect 0 "was read back" sh scripts/backup.sh backups
good=$(echo backups/*.dump)
[[ "$good" == backups/zettel-*.dump && "$said" == *"$good"* ]] || fail "there is not one backup: ${good}"
[[ "$(stat -c %a "$good") $(stat -c %a backups)" == "600 700" ]] || fail "others can read the backup"
tell dumped
told typed

step "backups that go wrong"
expect 1 "this backup is not whole" env DRILL_CUT=60000 sh scripts/backup.sh backups
expect 1 "no new backup" bash -c 'ulimit -f 40 && sh scripts/backup.sh backups'
[[ "$(ls -A backups)" == "${good#*/}" ]] || fail "something is left of them: $(ls -A backups)"

step "how old they are, and how many are kept"
mkdir old
expect 1 "There is no backup" sh scripts/backup-age.sh old
cp "$good" old/new.dump
expect 1 "There is no backup" sh scripts/backup-age.sh old
cp "$good" old/zettel-2020-01-01-000000.dump
touch -d '49 hours ago' old/zettel-2020-01-01-000000.dump
expect 1 "more than two days" sh scripts/backup-age.sh old
cp "$good" old/zettel-2020-01-02-000000.dump
touch -d '47 hours ago' old/zettel-2020-01-02-000000.dump
expect 0 "47 hours old." sh scripts/backup-age.sh old
for left in zettel-2020-01-03-000000 zettel-2020-01-04-000000 other; do
  echo "a part" >"old/$left.dump.part"
done
touch -d '7 hours ago' old/zettel-2020-01-03-000000.dump.part old/other.dump.part
# By hand, it takes away what an older run has left, and no backup.
expect 0 "what was left of a backup that broke off: zettel-2020-01-03-000000.dump.part" sh scripts/backup.sh old
[[ "$(ls -A old)" == *"new.dump"*"other.dump.part"*"zettel-2020-01-01-000000.dump"*"zettel-2020-01-02-000000.dump"*"zettel-2020-01-04-000000.dump.part"* ]] ||
  fail "it has deleted something else: $(ls -A old)"
sleep 1
expect 0 "Deleted an old backup: zettel-2020-01-01-000000.dump" sh scripts/backup.sh old 2
[[ "$(count_files old)" == 5 && -e old/new.dump ]] || fail "not the newest two are kept: $(ls -A old)"
# The clock was wrong for a while.
mkdir clock
for year in 2097 2098 2099; do cp "$good" "clock/zettel-${year}-01-01-000000.dump"; done
expect 0 "Deleted an old backup: zettel-2097-01-01-000000.dump" sh scripts/backup.sh clock 3
made=$(sed -n 's/^The backup is made and was read back: \([^,]*\),.*/\1/p' <<<"$said")
[[ -s "$made" && "$(count_files clock)" == 3 ]] || fail "not the new one and two others: $(ls -A clock)"

step "the backup is tried out beside the running server"
expect 0 "This backup is good." sh scripts/try-backup.sh "$good"
[[ "$said" == *"Files: 1, "* ]] || fail "the file is not in the backup"
expect 0 "zettel_check" sh scripts/try-backup.sh --keep "$good"
sql zettel_check "UPDATE blob_chunks SET data = set_byte(data, 7, 255 - get_byte(data, 7)) WHERE seq = 1"
expect 1 "its content is not what was stored" verify zettel_check
sql zettel_check "UPDATE page_doc SET snapshot = 'no document' WHERE page_id = (SELECT page_id FROM files)"
expect 1 "its text cannot be read" verify zettel_check
expect 2 "zettel_nowhere" verify zettel_nowhere
docker compose exec -T db pg_dump --username zettel --format custom zettel_check >damaged.dump
expect 1 "This backup is not good" sh scripts/try-backup.sh damaged.dump
[[ "$(databases)" == zettel ]] || fail "a database is left"

step "restoring goes wrong"
expect 1 "Zettel is running" sh scripts/restore.sh "$good"
docker compose pause zettel
expect 1 "Zettel is running" sh scripts/restore.sh "$good"
docker compose unpause zettel
docker compose stop zettel
before=$(picture zettel)
head -c 60000 "$good" >cut.dump
docker compose exec -T db pg_dump --username zettel --format custom postgres >other.dump
# as_it_was DATABASES: the old Zettel is in its place, and stopped.
as_it_was() {
  [[ "$(databases)" == "$1" && "$(picture zettel)" == "$before" ]] || fail "the old database is not as it was"
  [[ "$(docker compose ps --status running --services)" == db ]] || fail "Zettel was started"
}
# Just after the stop. The list of containers may still call Zettel running then, and Zettel itself does not.
expect 1 "Nothing was changed: this backup is not whole" env DRILL_BEHIND=1 sh scripts/restore.sh cut.dump
expect 1 "Nothing was changed: there is no account in it" sh scripts/restore.sh other.dump
expect 1 "Nothing was changed: something in the backup is damaged" sh scripts/restore.sh damaged.dump
as_it_was zettel
# Whoever runs this may ignore the signal, as `nohup` does, and a shell cannot change that.
expect 1 "The old Zettel is in its place" env --default-signal=HUP DRILL_SIGNAL=HUP sh scripts/restore.sh "$good"
[[ "$said" == *"Nothing was changed: this was stopped"* ]] || fail "it did not say that it was stopped"
as_it_was zettel
# Nobody can say anything then. The next run takes away what is left.
expect 137 "" env DRILL_SIGNAL=KILL sh scripts/restore.sh "$good"
new=$(databases | tail -n 1)
as_it_was "zettel"$'\n'"$new"
[[ "$new" == zettel_new_* ]] || fail "it had not begun: $new"
# Two at once. The second one takes the place of the old database while the first one loads.
expect 1 "another restore was done meanwhile" env DRILL_MEANWHILE=1 sh scripts/restore.sh "$good"
[[ "$said" == *"There is $new, of another restore"* ]] || fail "it did not name what the other has left"
[[ "$(sql zettel "SELECT to_regclass('of_the_other') IS NOT NULL")" == t ]] || fail "it took the place of the other"
# Of one that was killed a day ago.
sql postgres "DROP DATABASE zettel" "ALTER DATABASE zettel_before_other RENAME TO zettel" \
  "ALTER DATABASE $new RENAME TO zettel_new_20200101_000000_7"
expect 1 "something in the backup is damaged" sh scripts/restore.sh damaged.dump
as_it_was zettel

step "the backup takes the place of the database"
# So that nothing is left of what the old container had in its memory.
docker compose rm --force zettel
expect 0 "and Zettel runs" sh scripts/restore.sh "$good"
[[ "$(databases)" == zettel*zettel_before_* && "$(databases)" != *zettel_new* ]] || fail "the old database is gone"
tell restored
status=$(docker wait "$browser")
[[ "$status" == 0 ]] || fail "the browser was not told what it had to be"
docker logs "$browser" | tail -n 3
docker rm "$browser" >/dev/null

step "every row is in a backup"
# The server makes a version of a page a while after somebody has edited it.
has_versions() {
  [[ "$(sql zettel "SELECT count(*) FROM page_revision")" -gt 0 ]]
}
retry has_versions || fail "no page has an older version"
# Nothing changes any more, so no table has to be left out, and a new one is compared like the others.
docker compose stop zettel
expect 0 "was read back" sh scripts/backup.sh backups
newest=$(find backups -name '*.dump' | sort | tail -n 1)
expect 0 "zettel_check" sh scripts/try-backup.sh --keep "$newest"
before=$(picture zettel)
for table in users audit_log instance_settings page_doc page_doc_update page_revision page_favorites blob_chunks; do
  grep -A1 "^${table}|" <<<"$before" | grep -q '<rows>[1-9]' || fail "there is nothing in ${table} to compare"
done
after=$(picture zettel_check)
diff <(echo "$before") <(echo "$after") || fail "the backup is not the same as the database"
echo "$(grep -c '<rows>' <<<"$before") tables are the same, $(grep -c '<rows>[1-9]' <<<"$before") of them with rows"

step "down and up"
docker compose down
docker compose up --detach --wait --no-build || fail "it did not start again"
expect 0 "Files: 1, " verify zettel
[[ "$said" == *"Pages: 2. All of them open."* ]] || fail "a page is gone"

step "damaged backups do not push out the good ones"
flip="UPDATE blob_chunks SET data = set_byte(data, 7, 255 - get_byte(data, 7)) WHERE seq = 1"
files=$(ls -A clock)
sql zettel "$flip"
expect 1 "no old backup was deleted" sh scripts/backup.sh clock 3
[[ "$said" == *"its content is not what was stored"* ]] || fail "it did not say what is damaged"
expect 1 "has not found everything whole" sh scripts/backup-age.sh clock
[[ "$(ls -A clock)" == *"zettel-2098-01-01"* && "$(count_files clock)" == 5 && "$(ls -A clock)" != "$files" ]] ||
  fail "there is no new backup, or an old one is gone: $(ls -A clock)"
sql zettel "$flip"
sleep 1
expect 0 "was read back" sh scripts/backup.sh clock
expect 0 "0 hours old" sh scripts/backup-age.sh clock

step "the examples for Kubernetes"
# of_job FILE PATH: something of the pod of a Job.
of_job() {
  "$yq_program" "explode(.) | select(.kind == \"CronJob\" or .kind == \"Job\") |
    (.spec.jobTemplate.spec.template.spec // .spec.template.spec) | $2" "$1"
}
backup_job=$(of_job backup-cronjob.yaml '.initContainers[0].args[0]')
prune_job=$(of_job backup-cronjob.yaml '.containers[0].args[0]')
load_job=$(of_job restore-job.yaml '.initContainers[0].args[0]')
swap_job=$(of_job restore-job.yaml '.containers[0].args[0]')
# What Kubernetes puts in the place of $(POD).
pod=0a1b2c3d-0000-4000-8000-00000000000a
new_options=$(of_job restore-job.yaml '.initContainers[2].env[] | select(.name == "PGOPTIONS") | .value')
new_options=${new_options//\$(POD)/$pod}
new_schema=$(of_job restore-job.yaml '.containers[0].env[] | select(.name == "NEW") | .value')
new_schema=${new_schema//\$(POD)/$pod}
[[ "$(of_job restore-job.yaml '.initContainers[1:3] | map(.args[0]) | join(" ")')" == "migrate verify" ]] ||
  fail "the restore Job has other steps"
# An account that may do nothing but in its own database, as CloudNativePG makes one.
sql postgres "CREATE ROLE cluster LOGIN PASSWORD 'cluster'"
sql postgres "CREATE DATABASE zettel_cluster OWNER cluster"
cluster=postgres://cluster:cluster@db:5432/zettel_cluster
# as_job SCRIPT [DOCKER-ARG...]: what a container of a Job runs, with its volumes.
as_job() {
  docker run --rm --init --interactive --user 70:70 --network "${run}_default" --volume "${run}_backups:/backups" \
    --volume "${run}_rules:/rules" --volume "${run}_work:/work" -e PGOPTIONS=--client-min-messages=warning \
    -e "NEW=${new_schema}" -e "DATABASE_URL=${cluster}" "${@:2}" "$postgres" sh -euc "$1"
}
# in_new COMMAND: Zettel's own program, on the backup that is not in its place yet.
in_new() {
  docker run --rm --network "${run}_default" -e "DATABASE_URL=${cluster}" -e "PGOPTIONS=${new_options}" "$image" "$1"
}
schemas() {
  sql zettel_cluster "SELECT string_agg(nspname, ' ' ORDER BY nspname) FROM pg_namespace
                       WHERE nspname = 'public' OR nspname LIKE 'zettel%'"
}
docker run --rm --volume "${run}_backups:/backups" --volume "${run}_rules:/rules" --volume "${run}_work:/work" \
  "$postgres" chown 70:70 /backups /rules /work
as_job 'cat > /rules/backup-lib.sh' <scripts/backup-lib.sh
as_job 'cat > /backups/zettel-2020-01-01-000000.dump' <"$newest"
as_job 'cat > /backups/zettel-2020-01-02-000000.dump' <cut.dump
as_job 'cat > /backups/zettel-2020-01-03-000000.dump' <other.dump
sql zettel_cluster "CREATE TABLE before (id INT)"
expect 1 "Nothing was changed: this backup is not whole" as_job "$load_job" -e BACKUP=zettel-2020-01-02-000000.dump
expect 1 "Nothing was changed: there is no account in it" as_job "$load_job" -e BACKUP=zettel-2020-01-03-000000.dump
expect 1 "Nothing was changed: there is no backup" as_job "$load_job" -e BACKUP=zettel-2020-01-04-000000.dump
# It is killed when Postgres has got a part.
dying='pg_restore() {
  case "$*" in
    *--no-owner*) command pg_restore "$@" | head -c 60000; kill -s KILL $$; exit 1 ;;
    *) command pg_restore "$@" ;;
  esac
}
'
expect 137 "" as_job "${dying}${load_job}" -e BACKUP=zettel-2020-01-01-000000.dump
[[ "$(schemas)" == public && "$(sql zettel_cluster "SELECT to_regclass('public.before') IS NOT NULL")" == t ]] ||
  fail "a restore that was killed has changed something: $(schemas)"
expect 0 "is whole" as_job "$load_job" -e BACKUP=zettel-2020-01-01-000000.dump
[[ "$(schemas)" == "public ${new_schema}" ]] || fail "the backup is not beside the old Zettel: $(schemas)"
expect 0 "up to date" in_new migrate
expect 0 "Pages: 2. All of them open." in_new verify
[[ "$(sql zettel_cluster "SELECT to_regclass('public.before') IS NOT NULL")" == t ]] || fail "it is there too early"
# Another one is done first.
sql zettel_cluster "ALTER SCHEMA public RENAME TO zettel_before_other" "CREATE SCHEMA public"
expect 1 "Nothing was changed by this restore" as_job "$swap_job" -e BACKUP=zettel-2020-01-01-000000.dump
[[ "$(schemas)" == "public zettel_before_other ${new_schema}" ]] || fail "it took the place of the other: $(schemas)"
sql zettel_cluster "DROP SCHEMA public" "ALTER SCHEMA zettel_before_other RENAME TO public"
expect 0 "in its place: zettel-2020-01-01-000000.dump" as_job "$swap_job" -e BACKUP=zettel-2020-01-01-000000.dump
[[ "$(schemas)" == "public zettel_before_"* && "$(schemas)" != *zettel_new* ]] || fail "the old one is not kept"
expect 0 "Pages: 2. All of them open." verify zettel_cluster
[[ "$(sql zettel_cluster "SELECT to_regclass('public.before') IS NULL")" == t ]] || fail "the backup is not in its place"

for day in $(seq 11 30); do
  as_job "cp /backups/zettel-2020-01-03-000000.dump /backups/zettel-2020-06-${day}-000000.dump"
done
count_backups() {
  as_job 'ls /backups | wc -l'
}
expect 0 "was read back" as_job "$backup_job"
count=$(count_backups)
expect 0 "NO OLD BACKUP WAS DELETED" as_job "$prune_job" -e JOB_NAME=zettel-backup-now
minute=$(($(date +%s) / 60))
for name in "zettel-backup-$(date +%Y%m%d)" "zettel-backup-$(date +%d%m%Y)" "zettel-backup-$((minute - 2000))" \
  "zettel-backup-$((minute + 60))" "$minute-now"; do
  expect 0 "NO OLD BACKUP WAS DELETED: $name" as_job "$prune_job" -e "JOB_NAME=$name"
done
[[ "$(count_backups)" == "$count" ]] || fail "a Job by hand has deleted a backup"
made=$(as_job 'cat /work/made')
expect 0 "Deleted an old backup: zettel-2020-01-01-000000.dump" as_job "$prune_job" -e "JOB_NAME=home-zettel-backup-$((minute - 3))"
[[ "$(count_backups)" == 14 ]] || fail "not 14 are kept"
as_job "cat '/backups/$made'" >cluster.dump
expect 0 "This backup is good." sh scripts/try-backup.sh cluster.dump
for script in "$load_job" "$swap_job"; do
  expect 1 "Nothing was changed: Zettel" as_job "$script" -e "BACKUP=$made" \
    -e "DATABASE_URL=postgres://zettel@db:5432/zettel" -e "PGPASSWORD=$(docker compose exec -T db printenv POSTGRES_PASSWORD)"
done

step "somebody who has no better backup than a damaged one"
docker compose stop zettel
expect 0 "and Zettel runs" sh scripts/restore.sh --even-if-damaged damaged.dump

echo "the backup was restored: $((SECONDS - began)) s without building"

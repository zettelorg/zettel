# shellcheck shell=bash
# Shared helpers for scripts/ci/*.sh. Sourced, never executed.

# `x=$(...)` stops at the first command that fails in it, as the script itself does.
shopt -s inherit_errexit

# A workflow annotation in CI, a plain stderr line elsewhere.
annotate() {
  local level=$1
  shift
  if [[ -n "${GITHUB_ACTIONS:-}" ]]; then
    echo "::${level}::$*"
  else
    echo "${level}: $*" >&2
  fi
}

# Several jobs of CI can share the tests of one gate. ZETTEL_SHARD says which of how many this is, from 0, as
# GitHub counts: `1/3` is the second of three. Fails when it says anything else.
check_shard() {
  local shard=${ZETTEL_SHARD:-0/1}
  if [[ ! "$shard" =~ ^[0-9]+/[1-9][0-9]*$ || "${shard%/*}" -ge "${shard#*/}" ]]; then
    echo "ZETTEL_SHARD=${shard} is not one of the jobs 0/3, 1/3 and 2/3, or the like" >&2
    return 2
  fi
}

# The same as nextest wants it, from 1.
shard_of_nextest() {
  check_shard
  echo "$((${ZETTEL_SHARD%/*} + 1))/${ZETTEL_SHARD#*/}"
}

# in_shard POSITION: whether the test at this position, from 0, is one for this job. After check_shard.
in_shard() {
  local shard=${ZETTEL_SHARD:-0/1}
  (($1 % ${shard#*/} == ${shard%/*}))
}

# ── Containers ────────────────────────────────────────────────────────────────────────────────
# A script that runs the image picks a prefix RUN of its own, creates the docker network RUN and
# removes everything when it ends. Nothing is published or mounted: the daemon may be a remote one.
# The start_* functions return 1 on failure, and the caller prints what it needs with container_logs.

# Runs a command up to 60 times, a second apart, until it succeeds.
retry() {
  local _
  for _ in $(seq 1 60); do
    if "$@" >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  return 1
}

# The tag of the Postgres the Rust tests run against: one copy, in the test harness.
postgres_tag() {
  local source=crates/test-support/src/container.rs tag
  tag=$(sed -n 's/^pub const POSTGRES_TAG: &str = "\(.*\)";$/\1/p' "$source")
  if [[ -z "$tag" ]]; then
    echo "no POSTGRES_TAG in ${source}" >&2
    return 2
  fi
  echo "$tag"
}

# start_postgres RUN TAG: a new Postgres, RUN-pg, with the account, password and database `zettel`.
# Returns once it accepts connections. That is asked over TCP: the server that its init scripts
# run on listens on the socket alone.
start_postgres() {
  docker run --detach --name "$1-pg" --network "$1" \
    -e POSTGRES_USER=zettel -e POSTGRES_PASSWORD=zettel -e POSTGRES_DB=zettel \
    "postgres:$2" >/dev/null &&
    retry docker exec "$1-pg" pg_isready --host 127.0.0.1 --username zettel --dbname zettel
}

# fetch RUN URL: a request from RUN-pg, since the image has no shell and no client.
fetch() {
  docker exec "$1-pg" wget --quiet --output-document - "$2"
}

# start_server RUN NAME DATABASE IMAGE [DOCKER-ARG...]: the server, on a database of RUN-pg. Returns
# once it answers /api/health, so it has migrated the database.
start_server() {
  docker run --detach --name "$2" --network "$1" \
    -e "DATABASE_URL=postgres://zettel:zettel@$1-pg:5432/$3" -e ZETTEL_PUBLIC_URL=http://localhost:8080 \
    "${@:5}" "$4" >/dev/null &&
    retry fetch "$1" "http://$2:8080/api/health"
}

# The logs of these containers, to stderr.
container_logs() {
  local name
  for name in "$@"; do
    echo "--- ${name}" >&2
    docker logs "$name" >&2 || true
  done
}

# Builds the image with the browser of the browser tests, and prints its id. The builder is that of the
# daemon itself: any other one has to send it the whole image, browsers included.
build_browser_image() {
  docker buildx build --builder "$(docker context show)" --load --quiet \
    --tag zettel-e2e:dev --file web/e2e/Dockerfile .
}

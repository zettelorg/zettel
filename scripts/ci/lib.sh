# shellcheck shell=bash
# Shared helpers for scripts/ci/*.sh. Sourced, never executed. docs/ci.md describes the cache.
#
# First the CI cache, then the containers of the scripts that run the image.
#
# The workflow turns the cache on by handing a step three repository secrets:
#
#   ZETTEL_CACHE_S3_ENDPOINT   the S3 server, as a URL or a bare host[:port] (path-style buckets)
#   AWS_ACCESS_KEY_ID          access key for the cache bucket
#   AWS_SECRET_ACCESS_KEY      secret key for the cache bucket
#
# The rule for everything here: the cache may make a job faster, and is not to make one fail.
# Without the secrets (a fork's pull request, a local run), with a server that does not answer or
# with credentials it refuses, every step does its work the plain way. Nothing prints their values.

# `x=$(...)` stops at the first command that fails in it, as the script itself does. Without this a
# cache key could be made from half of its inputs.
shopt -s inherit_errexit

# One bucket for this repository. Prefixes: `sccache/`, `artifacts/nextest/`, `tools/mise/`,
# `tools/rustup/`, `crates/`, `web/node_modules/`, `buildx/`. A new one needs a line in the bucket's
# clean-up policy too (docs/ci.md, "Retention").
ZETTEL_CACHE_BUCKET="zettel-ci-cache"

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

# Sets NAME=VALUE for the rest of this script and, in CI, for every later step of the job.
export_env() {
  export "$1=$2"
  if [[ -n "${GITHUB_ENV:-}" ]]; then
    printf '%s=%s\n' "$1" "$2" >>"$GITHUB_ENV"
  fi
}

# Turns the cache off for the rest of the job, so that later steps do not wait for it again.
cache_off() {
  annotate warning "$1: this job runs without the CI cache"
  export_env ZETTEL_CACHE_OFF 1
}

# Whether this step has a cache to use: the credentials are there and the server answers. Sets
# ZETTEL_CACHE_S3_URL. A bare host is tried over https, then over http.
cache_ready() {
  if [[ -z "${ZETTEL_CACHE_S3_ENDPOINT:-}" || -z "${AWS_ACCESS_KEY_ID:-}" || -z "${AWS_SECRET_ACCESS_KEY:-}" ]]; then
    echo "no CI cache credentials in this step: running without the cache" >&2
    return 1
  fi
  if [[ -n "${ZETTEL_CACHE_OFF:-}" ]]; then
    echo "an earlier step turned the CI cache off" >&2
    return 1
  fi
  if [[ -n "${ZETTEL_CACHE_S3_URL:-}" ]]; then
    return 0
  fi
  local endpoint=${ZETTEL_CACHE_S3_ENDPOINT%/} url
  local candidates=("https://${endpoint}" "http://${endpoint}")
  if [[ "$endpoint" == http://* || "$endpoint" == https://* ]]; then
    candidates=("$endpoint")
  fi
  for url in "${candidates[@]}"; do
    # Any HTTP answer will do; an anonymous request is normally refused with a 403.
    if curl --silent --connect-timeout 5 --max-time 10 --output /dev/null "${url}/"; then
      ZETTEL_CACHE_S3_URL=$url
      return 0
    fi
  done
  cache_off "the S3 server in S3_CACHE_ENDPOINT does not answer"
  return 1
}

# s5cmd against the cache server, after cache_ready. The time limits are for a server that stalls or
# is slower than doing the work again: the largest objects are about 250 MB. A command that runs into
# one fails with a status that s3_timed_out knows, and whoever called it turns the cache off, so that
# a job waits for such a server once and not in every step.
s3() {
  local limit=15
  if [[ "$1" == cp ]]; then
    limit=90
  fi
  AWS_REGION="${AWS_REGION:-us-east-1}" timeout --kill-after=5 "$limit" \
    s5cmd --retry-count 2 --endpoint-url "$ZETTEL_CACHE_S3_URL" "$@"
}

# Whether this exit status of s3 means that it ran into its time limit (137: it had to be killed).
s3_timed_out() {
  [[ "$1" == 124 || "$1" == 137 ]]
}

# Whether the bucket can be used, creating it when it does not exist. Needs s5cmd.
cache_bucket_ready() {
  local error
  if error=$(s3 head "s3://${ZETTEL_CACHE_BUCKET}" 2>&1 >/dev/null); then
    return 0
  fi
  case "$error" in
    *NotFound* | *NoSuchBucket* | *"status code: 404"*)
      if s3 mb "s3://${ZETTEL_CACHE_BUCKET}"; then
        annotate notice "created the bucket ${ZETTEL_CACHE_BUCKET}"
        return 0
      fi
      cache_off "the bucket ${ZETTEL_CACHE_BUCKET} does not exist and these credentials cannot create it"
      ;;
    *) cache_off "the bucket ${ZETTEL_CACHE_BUCKET} refused these credentials or is unavailable" ;;
  esac
  return 1
}

# A scratch file under the runner's temp directory.
cache_tmp() {
  mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/zettel-cache.XXXXXX"
}

# The full name of a cache object, from its path in the bucket.
cache_object() {
  echo "s3://${ZETTEL_CACHE_BUCKET}/$1"
}

# cache_restore OBJECT DIR: unpacks the zstd tarball OBJECT into DIR (created if missing).
# Returns 0 on a hit, 1 on a miss (nothing written), and 2 when the download succeeded but the
# extraction did not: DIR may then hold a torn tree, and the caller must remove what it unpacks.
# Such an object is deleted, because cache_save would otherwise keep it for good. Returns 3 when the
# server was too slow, which is a miss and turns the cache off. A caller that runs this in the
# background has to do that again in its own shell.
cache_restore() {
  local object=$1 dir=$2 tarball status=0
  tarball=$(cache_tmp)
  s3 cp "$object" "$tarball" >/dev/null 2>&1 || status=$?
  if [[ $status -ne 0 ]]; then
    rm -f "$tarball"
    if s3_timed_out "$status"; then
      cache_off "the S3 server took too long over a download"
      return 3
    fi
    return 1
  fi
  mkdir -p "$dir"
  tar --use-compress-program=unzstd -xf "$tarball" -C "$dir" || {
    status=2
    s3 rm "$object" >/dev/null 2>&1 || true
  }
  rm -f "$tarball"
  return "$status"
}

# cache_save OBJECT DIR TAR-ARG...: packs TAR-ARG... (paths relative to DIR, and tar options such
# as --exclude) into the zstd tarball OBJECT, unless OBJECT exists: a key names content, so another
# job's upload of the same key is as good. A failure only warns: the next job loses its head start.
# Does nothing once the cache is off.
cache_save() {
  local object=$1 dir=$2 name tarball found=0 status=0
  shift 2
  if [[ -n "${ZETTEL_CACHE_OFF:-}" ]]; then
    return 0
  fi
  name=${object#s3://"${ZETTEL_CACHE_BUCKET}"/}
  s3 head "$object" >/dev/null 2>&1 || found=$?
  if [[ $found -eq 0 ]]; then
    return 0
  fi
  if s3_timed_out "$found"; then
    cache_off "the S3 server did not answer in time"
    return 0
  fi
  tarball=$(cache_tmp)
  if tar -C "$dir" -cf - "$@" | zstd -q -T0 -3 --force -o "$tarball"; then
    s3 cp "$tarball" "$object" >/dev/null || status=$?
  else
    status=1
  fi
  if [[ $status -eq 0 ]]; then
    annotate notice "uploaded ${name} ($(du -h "$tarball" | cut -f1))"
  elif s3_timed_out "$status"; then
    cache_off "the S3 server took too long over the upload of ${name}"
  else
    annotate warning "could not upload ${name}"
  fi
  rm -f "$tarball"
}

# The OS release and architecture, for cache keys: installed trees hold binaries built for them.
platform_id() {
  uname -sm
  grep -E '^(ID|VERSION_ID)=' /etc/os-release || true
}

# ── Containers ────────────────────────────────────────────────────────────────────────────────
# A script that runs the image picks a prefix RUN of its own, creates the docker network RUN and
# removes everything when it ends. Nothing is published or mounted: the daemon may be remote.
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
    -e "DATABASE_URL=postgres://zettel:zettel@$1-pg:5432/$3" "${@:5}" "$4" >/dev/null &&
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

#!/usr/bin/env bash
# `mise run test:retry`: tries scripts/ci/retry-lost.sh with a GitHub that exists only as long as this runs: a
# program called `gh` that answers from files, and writes down what it was told to start.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/retry-lost.sh

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
cat >"$work/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
case "$3 $4" in
  "GET repos/example/zettel/actions/runs/7") cat "$GH_STATE/run" ;;
  "GET repos/example/zettel/actions/runs/7/attempts/"*"/jobs") cat "$GH_STATE/jobs" ;;
  "GET repos/example/zettel/check-runs/"*"/annotations") cat "$GH_STATE/said" ;;
  "POST repos/example/zettel/actions/runs/7/rerun-failed-jobs") echo again >>"$GH_STATE/started" ;;
  *) echo "gh: not expected: $*" >&2; exit 2 ;;
esac
GH
chmod +x "$work/bin/gh"

failed=0
no_mac='The job was not acquired by Runner of type hosted even after multiple attempts'
mac='3 cancelled 0 0 Desktop app (macOS)'
green='1 success 11 9 Clippy'
verdict='4 failure 12 1 CI'
left='5 skipped 0 0 Publish the image and the Helm chart'

# expect WHAT STARTED WORDS RUN SAID JOB…: for this run and these jobs, the script starts the run again or
# does not (yes, no), and says WORDS.
expect() {
  local what=$1 wanted=$2 words=$3 said started=no got=0
  printf '%s\n' "$4" >"$work/run"
  printf '%s\n' "$5" >"$work/said"
  shift 5
  printf '%s\n' "$@" >"$work/jobs"
  rm -f "$work/started"
  said=$(PATH="$work/bin:$PATH" GH_STATE="$work" GH_TOKEN=none GITHUB_REPOSITORY=example/zettel RUN_ID=7 \
    bash "$script" 2>&1) || got=$?
  if [[ -e "$work/started" ]]; then
    started=yes
  fi
  if [[ "$got" -ne 0 || "$started" != "$wanted" || "$said" != *"$words"* ]]; then
    echo "FAIL: ${what}: ended with ${got}, started: ${started} (wanted ${wanted}), and said: ${said}" >&2
    failed=1
  else
    echo "ok: ${what}"
  fi
}

red='push main completed failure 1'
expect "a job without a machine" yes "started attempt 2 of 8" "$red" "$no_mac" "$green" "$mac" "$verdict" "$left"
expect "the same once more" yes "started attempt 8 of 8" "push main completed failure 7" "$no_mac" "$mac" "$verdict"
expect "the last attempt" no "Attempt 8 was the last" "push main completed failure 8" "$no_mac" "$mac" "$verdict"
expect "a test that failed" no "Clippy ended as failure" "$red" "$no_mac" "1 failure 11 9 Clippy" "$verdict"
expect "one of each" no "Clippy ended as failure" "$red" "$no_mac" "$mac" "1 failure 11 9 Clippy" "$verdict"
expect "a job that somebody ended" no "not for want of a machine" "$red" "The operation was canceled." "$mac" "$verdict"
expect "a job that had a machine" no "not for want of a machine" "$red" "$no_mac" "3 cancelled 9 0 Desktop app (macOS)" "$verdict"
expect "a job that had begun" no "not for want of a machine" "$red" "$no_mac" "3 cancelled 0 2 Desktop app (macOS)" "$verdict"
expect "the verdict alone" no "no job was without a machine" "$red" "$no_mac" "$green" "$verdict"
for run in "push main completed success 1" "push main completed cancelled 1" "push main queued null 2" \
  "push 1.2.3 completed failure 1" "pull_request main completed failure 1" "workflow_dispatch main completed failure 1"; do
  expect "a run that is ${run}" no "and not a push to main that failed" "$run" "$no_mac" "$mac" "$verdict"
done
for id in "" "7/../8" "x"; do
  if RUN_ID="$id" bash "$script" >/dev/null 2>&1; then
    echo "FAIL: \"${id}\" was taken for the number of a run" >&2
    failed=1
  fi
done
exit "$failed"

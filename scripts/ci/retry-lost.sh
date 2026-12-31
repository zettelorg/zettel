#!/usr/bin/env bash
# CI only (.github/workflows/retry.yaml): runs the failed jobs of a run of CI for main once more, if GitHub had
# no machine for them and nothing else went wrong.
#
#   retry-lost.sh        looks at the run $RUN_ID of $GITHUB_REPOSITORY, with the token $GH_TOKEN
#
# GitHub has few Macs at times. It ends a job that waits a quarter of an hour for one, and the run is red
# though no test has failed. Such a job is known by all of this: it was cancelled, it had no machine, it began
# no step, and GitHub says so in an annotation. One job that failed in any other way, and nothing is done: a
# fault is for a person. The job `CI` does not count, since it fails because of the others.
set -euo pipefail

# The last attempt. Each waits about a quarter of an hour, so this is about two hours.
last_attempt=8
verdict=CI
no_machine='The job was not acquired by Runner of type hosted'

ask() {
  gh api --method GET "repos/${GITHUB_REPOSITORY}/$1" "${@:2}"
}

[[ "${RUN_ID:-}" =~ ^[0-9]+$ ]] || {
  echo "RUN_ID is not the number of a run" >&2
  exit 2
}

# Asked anew, and not taken from the event: somebody may have started the run again meanwhile.
run=$(ask "actions/runs/${RUN_ID}" --jq '"\(.event) \(.head_branch) \(.status) \(.conclusion) \(.run_attempt)"')
read -r event branch status conclusion attempt <<<"$run"
if [[ "$event $branch $status $conclusion" != "push main completed failure" ]]; then
  echo "nothing to do: the run is ${run}, and not a push to main that failed"
  exit 0
fi
if [[ "$attempt" -ge "$last_attempt" ]]; then
  echo "::warning title=No machine from GitHub::Attempt ${attempt} was the last. \"Re-run failed jobs\" starts another."
  exit 0
fi

jobs=$(ask "actions/runs/${RUN_ID}/attempts/${attempt}/jobs" --paginate -F per_page=100 \
  --jq '.jobs[] | "\(.id) \(.conclusion) \(.runner_id // 0) \(.steps | length) \(.name)"')
lost=0
while read -r id ended machine steps name; do
  if [[ "$ended" == success || "$ended" == skipped || "$name" == "$verdict" ]]; then
    continue
  fi
  said=""
  if [[ "$ended $machine $steps" == "cancelled 0 0" ]]; then
    said=$(ask "check-runs/${id}/annotations" --jq '.[].message')
  fi
  if [[ "$said" != *"$no_machine"* ]]; then
    echo "nothing to do: ${name} ended as ${ended}, and not for want of a machine"
    exit 0
  fi
  echo "GitHub had no machine for ${name}"
  lost=$((lost + 1))
done <<<"$jobs"
if [[ "$lost" -eq 0 ]]; then
  echo "nothing to do: no job was without a machine"
  exit 0
fi

gh api --method POST "repos/${GITHUB_REPOSITORY}/actions/runs/${RUN_ID}/rerun-failed-jobs" --silent
echo "started attempt $((attempt + 1)) of ${last_attempt}"

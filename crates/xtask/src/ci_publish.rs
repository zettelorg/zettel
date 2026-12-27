//! What is published is published last. A job that runs a publishing task comes after the `ci` job, the one
//! that fails unless every other job has succeeded. So it cannot be in that job's `needs`, where
//! `ci_parity` wants every other job, and has rules of its own instead:
//!
//! - it needs the `ci` job;
//! - it has the condition [`ONLY_ON_A_PUSH`], so that it does not run for a pull request, and one that
//!   edits a script publishes nothing;
//! - it runs no gate, which would fail after the verdict.
//!
//! And there has to be a job for each of those tasks.

use std::collections::BTreeSet;

use crate::ci_jobs::{self, CI_JOB};
use crate::ci_parity::workflow_tasks;

/// The condition of a publishing job, as it has to be written.
const ONLY_ON_A_PUSH: &str = "    if: github.event_name == 'push'";

/// The publishing jobs of a workflow.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Publishing {
    /// Every job that runs a publishing task.
    pub(crate) jobs: BTreeSet<String>,
    /// What is wrong with them, as `<job>: <what>`.
    pub(crate) wrong: Vec<String>,
}

pub(crate) fn read(text: &str, publish: &BTreeSet<String>, setup: &BTreeSet<String>) -> Publishing {
    let mut found = Publishing::default();
    let all = workflow_tasks(text);
    let unused = publish.difference(&all);
    found
        .wrong
        .extend(unused.map(|task| format!("{task}: no job runs it")));
    for (id, body) in ci_jobs::job_bodies(text) {
        let tasks = workflow_tasks(&body.join("\n"));
        if tasks.is_disjoint(publish) {
            continue;
        }
        let needs = ci_jobs::needs_of(body.iter().copied()).unwrap_or_default();
        if !needs.contains(CI_JOB) {
            found.wrong.push(format!("{id}: does not need `{CI_JOB}`"));
        }
        if !body.contains(&ONLY_ON_A_PUSH) {
            found
                .wrong
                .push(format!("{id}: has no `{}`", ONLY_ON_A_PUSH.trim()));
        }
        let gates = tasks
            .iter()
            .filter(|task| !publish.contains(*task) && !setup.contains(*task));
        found
            .wrong
            .extend(gates.map(|gate| format!("{id}: runs the gate {gate}")));
        found.jobs.insert(id.to_owned());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn found(job: &str) -> Publishing {
        let text = format!("jobs:\n  a:\n    steps:\n      - run: mise run gate\n{job}");
        read(&text, &set(&["push"]), &set(&["prepare"]))
    }

    const GOOD: &str = "  last:\n    needs: [ci, a]\n    if: github.event_name == 'push'\n    steps:\n\
                        \x20     - run: mise run prepare\n      - run: mise run push\n";

    #[test]
    fn a_job_that_publishes_after_ci_and_on_a_push_is_fine() {
        assert_eq!(
            found(GOOD),
            Publishing {
                jobs: set(&["last"]),
                wrong: Vec::new()
            }
        );
        assert_eq!(found("").wrong, ["push: no job runs it"]);
    }

    #[test]
    fn a_job_that_publishes_too_early_or_for_anybody_is_not() {
        for (good, bad, said) in [
            ("[ci, a]", "[a]", "last: does not need `ci`"),
            ("    needs: [ci, a]\n", "", "last: does not need `ci`"),
            (
                "== 'push'",
                "== 'push' || true",
                "last: has no `if: github.event_name == 'push'`",
            ),
            (
                "    if: github",
                "    # if: github",
                "last: has no `if: github.event_name == 'push'`",
            ),
            ("run prepare", "run gate", "last: runs the gate gate"),
        ] {
            assert_eq!(found(&GOOD.replace(good, bad)).wrong, [said], "{bad}");
        }
    }
}

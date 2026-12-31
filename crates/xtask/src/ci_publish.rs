//! What is published is published last. A job that runs a publishing task comes after the `ci` job, the one
//! that fails unless every other job has succeeded. So it cannot be in that job's `needs`, where
//! `ci_parity` wants every other job, and has rules of its own instead:
//!
//! - it needs the `ci` job;
//! - it has the condition [`ONLY_FROM_MAIN`], so that it does not run for a pull request or another branch. That one asks how
//!   `ci` ended: a condition that says nothing of it means `success()`, which is false as soon as any job further back was
//!   left out, as the desktop app is for the tag of a release (`ci_left_out`). The release 0.3.0 got no image that way;
//! - it runs no gate, which would fail after the verdict.
//!
//! And there has to be a job for each of those tasks, and no other job may write anything to GitHub.

use std::collections::BTreeSet;

use crate::ci_jobs::{self, CI_JOB};
use crate::ci_parity::workflow_tasks;

/// The condition of a publishing job, as it has to be written.
pub(crate) const ONLY_FROM_MAIN: &str = "    if: ${{ !cancelled() && needs.ci.result == 'success' && needs.image.result == 'success' && \
     github.event_name == 'push' && (github.ref == 'refs/heads/main' || github.ref_type == 'tag') }}";

/// The publishing jobs of a workflow.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Publishing {
    /// Every job that runs a publishing task.
    pub(crate) jobs: BTreeSet<String>,
    /// What is wrong with them, as `<job>: <what>`.
    pub(crate) wrong: Vec<String>,
}

/// The permissions to write in these lines, as `<name>: write`.
fn written<'a>(lines: impl Iterator<Item = &'a str>) -> impl Iterator<Item = &'a str> {
    lines
        .filter(|line| !ci_jobs::is_comment(line))
        .map(|line| line.split(" #").next().unwrap_or_default().trim())
        .filter(|line| line.contains(": write"))
}

pub(crate) fn read(text: &str, publish: &BTreeSet<String>, setup: &BTreeSet<String>) -> Publishing {
    let mut found = Publishing::default();
    let all = workflow_tasks(text);
    let unused = publish.difference(&all);
    found
        .wrong
        .extend(unused.map(|task| format!("{task}: no job runs it")));
    let everywhere = text.lines().take_while(|line| line.trim_end() != "jobs:");
    found
        .wrong
        .extend(written(everywhere).map(|what| format!("every job: has `{what}`")));
    for (id, body) in ci_jobs::job_bodies(text) {
        let tasks = workflow_tasks(&body.join("\n"));
        if tasks.is_disjoint(publish) {
            let written = written(body.iter().copied());
            found
                .wrong
                .extend(written.map(|what| format!("{id}: has `{what}`")));
            continue;
        }
        let needs = ci_jobs::needs_of(body.iter().copied()).unwrap_or_default();
        if !needs.contains(CI_JOB) {
            found.wrong.push(format!("{id}: does not need `{CI_JOB}`"));
        }
        if !body.contains(&ONLY_FROM_MAIN) {
            found
                .wrong
                .push(format!("{id}: has no `{}`", ONLY_FROM_MAIN.trim()));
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

    fn good() -> String {
        format!(
            "  last:\n    needs: [ci, a]\n{ONLY_FROM_MAIN}\n    permissions:\n      packages: write\n    steps:\n\
             \x20     - run: mise run prepare\n      - run: mise run push\n"
        )
    }

    #[test]
    fn a_job_that_publishes_after_ci_and_from_main_is_fine() {
        assert_eq!(
            found(&good()),
            Publishing {
                jobs: set(&["last"]),
                wrong: Vec::new()
            }
        );
        assert_eq!(found("").wrong, ["push: no job runs it"]);
    }

    #[test]
    fn a_job_that_publishes_too_early_or_for_anybody_is_not() {
        let condition = format!("last: has no `{}`", ONLY_FROM_MAIN.trim());
        for (good_part, bad, said) in [
            ("[ci, a]", "[a]", "last: does not need `ci`"),
            ("    needs: [ci, a]\n", "", "last: does not need `ci`"),
            ("== 'tag')", "== 'tag' || true)", &condition),
            ("!cancelled() && ", "", &condition),
            ("needs.ci.result == 'success' && ", "", &condition),
            ("    if: ${{", "    # if: ${{", &condition),
            ("run prepare", "run gate", "last: runs the gate gate"),
        ] {
            assert_eq!(
                found(&good().replace(good_part, bad)).wrong,
                [said],
                "{bad}"
            );
        }
    }

    #[test]
    fn nobody_else_may_write() {
        let other = format!(
            "{}  b:\n    permissions:\n      contents: read\n      packages: write # why\n    steps:\n",
            good()
        );
        assert_eq!(found(&other).wrong, ["b: has `packages: write`"]);
        let all = format!("permissions: write-all\njobs:\n{}", good());
        assert_eq!(
            read(&all, &set(&["push"]), &set(&["prepare"])).wrong,
            ["every job: has `permissions: write-all`"]
        );
    }
}

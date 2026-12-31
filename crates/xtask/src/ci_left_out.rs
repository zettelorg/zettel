//! A job with a gate that does not run for every commit. A pull request that changes nothing of what a job
//! tests can leave the job out, and so can the tag of a release, whose commit is tested by the run for main.
//! The `ci` job then has to take "skipped" for passed: for that reason, and for no other. So the workflow
//! says it in one form, and any other condition on such a job is refused:
//!
//! - one job, [`DECIDER`], says of each such job whether it has something to test, in an output that is
//!   named as the job is: `yes` or `no`. It has no condition itself, and all of it is held to the letter
//!   (`ci_decider`): a workflow that wrote the answer itself would turn the job off, and nothing that
//!   still runs would say so;
//! - the job needs [`DECIDER`], and its condition is [`condition`];
//! - the `ci` job needs [`DECIDER`], and reads the result of the job as [`excuse`] writes it: "success" if
//!   the run is for a pull request or for a tag, [`DECIDER`] has succeeded, has said `no`, and the job was
//!   skipped, and whatever the job ended with otherwise. A job that should have run and did not is "skipped" there, and
//!   so is one that nothing was said about, which fails the loop like any other result. And so is a job
//!   that was left out of any other run: whatever is merged is tested whole, by the run for main.
//!
//! Whether the task says the right thing is not for this file: the script that it runs has the list of
//! what the jobs test, and tests of its own (desktop/scripts/tested.ts). Those tests are in the jobs that
//! it can leave out, which is why a wrong `no` counts for nothing but a pull request, and why the decider
//! itself doubts a `no` about a change to what makes it (`ci_decider`).

use std::collections::BTreeSet;

use crate::ci_decider::{self, Asked};
use crate::ci_jobs::{self, CI_JOB, Jobs};

/// The job that says which jobs have something to test.
pub(crate) const DECIDER: &str = "changes";

/// The condition of a job that may be left out, as its line in the workflow.
pub(crate) fn condition(job: &str) -> String {
    format!("    if: needs.{DECIDER}.outputs.{job} == 'yes'")
}

/// The two kinds of run for which a job may be left out.
const LEFT_OUT_FOR: &str = "(github.event_name == 'pull_request' || github.event_name == 'push' && \
     github.ref_type == 'tag')";

/// What the `ci` job takes for the result of such a job, as it is written between `${{` and `}}`.
pub(crate) fn excuse(job: &str) -> String {
    format!(
        "{LEFT_OUT_FOR} && needs.{DECIDER}.result == 'success' && \
         needs.{DECIDER}.outputs.{job} == 'no' && needs.{job}.result == 'skipped' && 'success' || \
         needs.{job}.result"
    )
}

/// The job that `expression` is the [`excuse`] of. Anything that is not that text to the letter is none.
pub(crate) fn excused(expression: &str) -> Option<&str> {
    let (_, last) = expression.rsplit_once("|| needs.")?;
    let job = last.strip_suffix(".result")?;
    (expression == excuse(job)).then_some(job)
}

/// The conditions of a job: its own `if:` lines, not those of its steps.
fn conditions<'a>(body: &[&'a str]) -> Vec<&'a str> {
    body.iter()
        .copied()
        .filter(|line| line.starts_with("    if:"))
        .collect()
}

/// What is wrong with one job, if anything.
fn wrong_job(id: &str, body: &[&str], jobs: &Jobs, publishing: &BTreeSet<String>) -> Vec<String> {
    let found = conditions(body);
    let mut wrong = Vec::new();
    if jobs.left_out.contains(id) {
        let wanted = condition(id);
        if found != [wanted.as_str()] {
            wrong.push(format!(
                "{id}: `{CI_JOB}` lets it be left out, so its one condition is `{}`",
                wanted.trim()
            ));
        }
        let needs = ci_jobs::needs_of(body.iter().copied()).unwrap_or_default();
        if !needs.contains(DECIDER) {
            wrong.push(format!("{id}: does not need `{DECIDER}`"));
        }
    } else if jobs.gated.contains(id) && !publishing.contains(id) {
        wrong.extend(found.iter().map(|line| {
            format!(
                "{id}: has `{}`, and `{CI_JOB}` fails whenever it does not run",
                line.trim()
            )
        }));
    }
    wrong
}

/// What is wrong with the jobs that may be left out, and with every other condition on a job with a gate,
/// as `<job>: <what>`. `publishing` has the jobs that come after the verdict, whose condition is theirs,
/// and `asked` says how each job that may be left out is asked.
pub(crate) fn wrong(
    text: &str,
    jobs: &Jobs,
    publishing: &BTreeSet<String>,
    asked: &[Asked],
) -> Vec<String> {
    let bodies = ci_jobs::job_bodies(text);
    let mut wrong: Vec<String> = bodies
        .iter()
        .filter(|(id, _)| *id != CI_JOB)
        .flat_map(|(id, body)| wrong_job(id, body, jobs, publishing))
        .collect();
    if jobs.left_out.is_empty() {
        return wrong;
    }
    match bodies.iter().find(|(id, _)| *id == DECIDER) {
        Some((_, body)) => wrong.extend(ci_decider::wrong(body, &jobs.left_out, asked)),
        None => wrong.push(format!("{DECIDER}: there is no such job")),
    }
    let needed = jobs
        .needs
        .as_ref()
        .is_some_and(|needs| needs.contains(DECIDER));
    if !needed {
        wrong.push(format!("{CI_JOB}: does not need `{DECIDER}`"));
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// How the job `app` of these tests is asked.
    const ASKED: Asked = Asked {
        job: "app",
        dir: "app",
        run: "node changed.ts",
        tools: "node",
        decides: "app/scripts",
    };

    /// A workflow with a job `app` that may be left out. `app` and `ci` are given as their lines.
    fn workflow(app: &str, ci_needs: &str, read: &str) -> String {
        format!(
            "jobs:\n{decider}  app:\n{app}    steps:\n\
             \x20     - run: mise run test\n  ci:\n    needs: {ci_needs}\n    if: always()\n    steps:\n\
             \x20     - env:\n          CHANGES: ${{{{ needs.changes.result }}}}\n\
             \x20         APP: ${{{{ {read} }}}}\n        run: |\n\
             \x20         for result in \"$CHANGES\" \"$APP\"; do\n\
             \x20           if [ \"$result\" != \"success\" ]; then\n              exit 1\n            fi\n\
             \x20         done\n",
            decider = ci_decider::written(&[ASKED]),
        )
    }

    const APP: &str = "    needs: changes\n    if: needs.changes.outputs.app == 'yes'\n";
    /// The tasks that check nothing: what a step prepares with, and what the decider asks with.
    const SETUP: [&str; 2] = ["prepare", "ci:app:changed"];
    const NEEDS: &str = "[changes, app]";

    fn found(text: &str) -> Vec<String> {
        let jobs = ci_jobs::read(text, &set(&SETUP));
        wrong(text, &jobs, &BTreeSet::new(), &[ASKED])
    }

    #[test]
    fn the_excuse_is_one_text_to_the_letter() {
        let text = excuse("desktop-app");
        assert_eq!(excused(&text), Some("desktop-app"));
        for other in [
            text.replace("== 'no'", "!= 'yes'"),
            text.replace("== 'skipped'", "!= 'failure'"),
            text.replace("needs.changes.result == 'success' && ", ""),
            text.replace(&format!("{LEFT_OUT_FOR} && "), ""),
            text.replace(LEFT_OUT_FOR, "github.event_name == 'pull_request'"),
            text.replace(" && github.ref_type == 'tag'", ""),
            text.replace("== 'tag'", "!= 'tag'"),
            text.replace("== 'push'", "== 'workflow_dispatch'"),
            text.replace("== 'pull_request'", "!= 'schedule'"),
            text.replace("github.event_name", "github.base_ref"),
            text.replace(
                "needs.changes.outputs.desktop-app",
                "needs.changes.outputs.web",
            ),
            text.replace(
                "needs.desktop-app.result == 'skipped'",
                "needs.web.result == 'skipped'",
            ),
            text.replace("&& 'success' ||", "||"),
            text.replace("needs.changes.", "needs.other."),
            format!("{text} || 'success'"),
            format!("always() || {text}"),
            "needs.desktop-app.result".to_owned(),
            "'success'".to_owned(),
        ] {
            assert_ne!(other, text);
            assert_eq!(excused(&other), None, "{other}");
        }
    }

    #[test]
    fn a_job_that_is_left_out_in_the_one_form_passes() {
        let text = workflow(APP, NEEDS, &excuse("app"));
        let jobs = ci_jobs::read(&text, &set(&SETUP));
        assert_eq!(jobs.left_out, set(&["app"]));
        assert_eq!(jobs.checked, set(&["app", "changes"]));
        assert_eq!(found(&text), Vec::<String>::new());
    }

    #[test]
    fn an_excuse_in_other_words_checks_nothing() {
        let loose = excuse("app").replace("== 'no'", "!= 'yes'");
        let text = workflow(APP, NEEDS, &loose);
        let jobs = ci_jobs::read(&text, &set(&SETUP));
        assert!(jobs.left_out.is_empty());
        assert_eq!(
            jobs.checked,
            set(&["changes"]),
            "`app` counts as not checked"
        );
    }

    #[test]
    fn the_job_has_the_one_condition_and_needs_the_decider() {
        let other = "    needs: changes\n    if: github.event_name == 'push'\n";
        let text = workflow(other, NEEDS, &excuse("app"));
        assert_eq!(
            found(&text),
            [
                "app: `ci` lets it be left out, so its one condition is `if: needs.changes.outputs.app == 'yes'`"
            ]
        );

        let none = workflow("    needs: changes\n", NEEDS, &excuse("app"));
        assert_eq!(found(&none).len(), 1, "{none}");

        let two = format!("{APP}    if: always()\n");
        assert_eq!(found(&workflow(&two, NEEDS, &excuse("app"))).len(), 1);

        let of_another = "    needs: changes\n    if: needs.changes.outputs.web == 'yes'\n";
        assert_eq!(found(&workflow(of_another, NEEDS, &excuse("app"))).len(), 1);

        let alone = "    if: needs.changes.outputs.app == 'yes'\n";
        assert_eq!(
            found(&workflow(alone, NEEDS, &excuse("app"))),
            ["app: does not need `changes`"]
        );
    }

    #[test]
    fn a_condition_without_the_excuse_is_refused() {
        let text = workflow(APP, NEEDS, "needs.app.result");
        assert_eq!(
            found(&text),
            [
                "app: has `if: needs.changes.outputs.app == 'yes'`, and `ci` fails whenever it does not run"
            ]
        );
        // The condition of a step is not one of the job.
        let step = "    steps:\n      - run: mise run prepare\n        if: failure()\n";
        assert_eq!(
            found(&workflow(step, NEEDS, "needs.app.result")),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_publishing_job_and_a_job_without_a_gate_keep_their_condition() {
        let text = "jobs:\n  layers:\n    if: github.event_name == 'push'\n    steps:\n\
                    \x20     - run: mise run prepare\n  publish:\n    if: github.event_name == 'push'\n\
                    \x20   steps:\n      - run: mise run publish\n  ci:\n    needs: [a]\n";
        let jobs = ci_jobs::read(text, &set(&["prepare"]));
        assert_eq!(
            wrong(text, &jobs, &set(&["publish"]), &[]),
            Vec::<String>::new()
        );
        assert_eq!(wrong(text, &jobs, &BTreeSet::new(), &[]).len(), 1);
    }

    #[test]
    fn the_decider_always_runs_and_ci_needs_it() {
        let text = workflow(APP, NEEDS, &excuse("app"));
        let conditional = text.replace(
            "  changes:\n",
            "  changes:\n    if: github.event_name == 'pull_request'\n",
        );
        assert_eq!(found(&conditional).len(), 1, "{conditional}");
        assert!(found(&conditional)[0].starts_with("changes: has `if:`, and its keys are"));

        let unneeded = workflow(APP, "[app]", &excuse("app"));
        assert_eq!(found(&unneeded), ["ci: does not need `changes`"]);

        let missing = text.replace("  changes:\n", "  other:\n");
        assert_eq!(found(&missing), ["changes: there is no such job"]);
    }
}

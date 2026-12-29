//! A job with a gate that does not run for every commit. A pull request that changes nothing of what a job
//! tests can leave the job out, and the `ci` job then has to take "skipped" for passed: for that reason, and
//! for no other. So the workflow says it in one form, and any other condition on such a job is refused:
//!
//! - one job, [`DECIDER`], says of each such job whether it has something to test, in an output that is
//!   named as the job is: `yes` or `no`. It has no condition itself. That output is what one step says, the
//!   step is one task ([`asking`]) and nothing else, and no other step has its name ([`wrong_answer`]): a
//!   workflow that wrote the answer itself would turn the job off, and nothing that still runs would say so;
//! - the job needs [`DECIDER`], and its condition is [`condition`];
//! - the `ci` job needs [`DECIDER`], and reads the result of the job as [`excuse`] writes it: "success" if
//!   the run is for a pull request, [`DECIDER`] has succeeded, has said `no`, and the job was skipped, and
//!   whatever the job ended with otherwise. A job that should have run and did not is "skipped" there, and
//!   so is one that nothing was said about, which fails the loop like any other result. And so is a job
//!   that was left out of any other run than one for a pull request: whatever is merged is tested whole.
//!
//! Whether the task says the right thing is not for this file: the script that it runs has the list of
//! what the jobs test, and tests of its own (desktop/scripts/tested.ts). Those tests are in the jobs that
//! it can leave out, which is why a wrong `no` counts for nothing but a pull request.

use std::collections::BTreeSet;

use crate::ci_jobs::{self, CI_JOB, Jobs};

/// The job that says which jobs have something to test.
pub(crate) const DECIDER: &str = "changes";

/// The condition of a job that may be left out, as its line in the workflow.
pub(crate) fn condition(job: &str) -> String {
    format!("    if: needs.{DECIDER}.outputs.{job} == 'yes'")
}

/// The one event for which a job may be left out.
const LEFT_OUT_FOR: &str = "pull_request";

/// What the `ci` job takes for the result of such a job, as it is written between `${{` and `}}`.
pub(crate) fn excuse(job: &str) -> String {
    format!(
        "github.event_name == '{LEFT_OUT_FOR}' && needs.{DECIDER}.result == 'success' && \
         needs.{DECIDER}.outputs.{job} == 'no' && needs.{job}.result == 'skipped' && 'success' || \
         needs.{job}.result"
    )
}

/// The task by which [`DECIDER`] finds out whether a job has something to test.
pub(crate) fn asking(job: &str) -> String {
    format!("ci:{job}:changed")
}

/// The line by which [`DECIDER`] hands on what its step said of a job.
fn output(job: &str) -> String {
    format!("      {job}: ${{{{ steps.{job}.outputs.{job} }}}}")
}

/// The lines of the `outputs:` of a job.
fn outputs<'a>(body: &[&'a str]) -> Vec<&'a str> {
    body.iter()
        .copied()
        .skip_while(|line| line.trim_end() != "    outputs:")
        .skip(1)
        .take_while(|line| line.starts_with("      "))
        .collect()
}

/// Whether the lines from the one that names a step are that step alone, with the one task for `job`.
fn is_the_step(from: &[&str], job: &str) -> bool {
    let run = format!("        run: mise run {}", asking(job));
    let mut rest = from
        .iter()
        .skip(1)
        .filter(|line| !line.trim().is_empty() && !ci_jobs::is_comment(line));
    // Whatever is further in than the name of the step is of the step: a second command, a setting of it.
    rest.next().copied() == Some(run.as_str())
        && rest.next().is_none_or(|line| !line.starts_with("        "))
}

/// What is wrong with how [`DECIDER`] says whether `job` has something to test.
fn wrong_answer(job: &str, body: &[&str]) -> Vec<String> {
    let mut wrong = Vec::new();
    let wanted = output(job);
    let said: Vec<&str> = outputs(body)
        .into_iter()
        .filter(|line| line.trim_start().starts_with(&format!("{job}:")))
        .collect();
    if said != [wanted.as_str()] {
        wrong.push(format!(
            "{DECIDER}: its output for `{job}` is the one line `{}`",
            wanted.trim()
        ));
    }
    let named = format!("id: {job}");
    let steps: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim_start().trim_start_matches("- ") == named)
        .map(|(at, _)| at)
        .collect();
    let alone = match steps.as_slice() {
        [at] => {
            body.get(*at) == Some(&format!("      - {named}").as_str())
                && is_the_step(body.get(*at..).unwrap_or_default(), job)
        }
        _ => false,
    };
    if !alone {
        wrong.push(format!(
            "{DECIDER}: one step is `- {named}`, and it is `run: mise run {}` and nothing else",
            asking(job)
        ));
    }
    wrong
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
    } else if id == DECIDER || (jobs.gated.contains(id) && !publishing.contains(id)) {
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
/// as `<job>: <what>`. `publishing` has the jobs that come after the verdict, whose condition is theirs.
pub(crate) fn wrong(text: &str, jobs: &Jobs, publishing: &BTreeSet<String>) -> Vec<String> {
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
        Some((_, body)) => {
            wrong.extend(jobs.left_out.iter().flat_map(|job| wrong_answer(job, body)))
        }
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

    /// A workflow with a job `app` that may be left out. `app` and `ci` are given as their lines.
    fn workflow(app: &str, ci_needs: &str, read: &str) -> String {
        format!(
            "jobs:\n  changes:\n    outputs:\n      app: ${{{{ steps.app.outputs.app }}}}\n    steps:\n\
             \x20     - id: app\n        run: mise run ci:app:changed\n  app:\n{app}    steps:\n\
             \x20     - run: mise run test\n  ci:\n    needs: {ci_needs}\n    if: always()\n    steps:\n\
             \x20     - env:\n          CHANGES: ${{{{ needs.changes.result }}}}\n\
             \x20         APP: ${{{{ {read} }}}}\n        run: |\n\
             \x20         for result in \"$CHANGES\" \"$APP\"; do\n\
             \x20           if [ \"$result\" != \"success\" ]; then\n              exit 1\n            fi\n\
             \x20         done\n"
        )
    }

    const APP: &str = "    needs: changes\n    if: needs.changes.outputs.app == 'yes'\n";
    /// The tasks that check nothing: what a step prepares with, and what the decider asks with.
    const SETUP: [&str; 2] = ["prepare", "ci:app:changed"];
    const NEEDS: &str = "[changes, app]";

    fn found(text: &str) -> Vec<String> {
        let jobs = ci_jobs::read(text, &set(&SETUP));
        wrong(text, &jobs, &BTreeSet::new())
    }

    #[test]
    fn the_excuse_is_one_text_to_the_letter() {
        let text = excuse("desktop-app");
        assert_eq!(excused(&text), Some("desktop-app"));
        for other in [
            text.replace("== 'no'", "!= 'yes'"),
            text.replace("== 'skipped'", "!= 'failure'"),
            text.replace("needs.changes.result == 'success' && ", ""),
            text.replace("github.event_name == 'pull_request' && ", ""),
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
        assert_eq!(wrong(text, &jobs, &set(&["publish"])), Vec::<String>::new());
        assert_eq!(wrong(text, &jobs, &BTreeSet::new()).len(), 1);
    }

    #[test]
    fn the_decider_always_runs_and_ci_needs_it() {
        let text = workflow(APP, NEEDS, &excuse("app"));
        let conditional = text.replace(
            "  changes:\n",
            "  changes:\n    if: github.event_name == 'pull_request'\n",
        );
        assert_eq!(
            found(&conditional),
            [
                "changes: has `if: github.event_name == 'pull_request'`, and `ci` fails whenever it does not run"
            ]
        );

        let unneeded = workflow(APP, "[app]", &excuse("app"));
        assert_eq!(found(&unneeded), ["ci: does not need `changes`"]);

        let missing = text.replace("  changes:\n", "  other:\n");
        assert_eq!(found(&missing), ["changes: there is no such job"]);
    }

    /// The workflow with other lines in the place of some of the decider's.
    fn decider(from: &str, to: &str) -> Vec<String> {
        let text = workflow(APP, NEEDS, &excuse("app"));
        assert!(text.contains(from), "{from}");
        found(&text.replacen(from, to, 1))
    }

    const OUTPUT: &str =
        "changes: its output for `app` is the one line `app: ${{ steps.app.outputs.app }}`";
    const STEP: &str = "changes: one step is `- id: app`, and it is `run: mise run ci:app:changed` and nothing else";

    #[test]
    fn the_decider_hands_on_what_its_one_step_said() {
        let line = "      app: ${{ steps.app.outputs.app }}\n";
        for other in [
            "      app: \"no\"\n".to_owned(),
            "      app: no\n".to_owned(),
            "      app: ${{ steps.other.outputs.app }}\n".to_owned(),
            "      app: ${{ steps.app.outputs.app || 'no' }}\n".to_owned(),
            "      other: ${{ steps.app.outputs.app }}\n".to_owned(),
            format!("{line}      app: no\n"),
            String::new(),
        ] {
            assert_eq!(decider(line, &other), [OUTPUT], "{other}");
        }
        // An output for something else is its own affair.
        let more = format!("{line}      web: ${{{{ steps.web.outputs.web }}}}\n");
        assert_eq!(decider(line, &more), Vec::<String>::new());
    }

    #[test]
    fn the_step_of_the_decider_is_one_task_and_no_other_step_has_its_name() {
        let step = "      - id: app\n        run: mise run ci:app:changed\n";
        for other in [
            // Another step writes the answer under that name as well, before or after.
            format!("{step}      - id: app\n        run: echo app=no >> \"$GITHUB_OUTPUT\"\n"),
            format!("      - run: echo app=no >> \"$GITHUB_OUTPUT\"\n        id: app\n{step}"),
            // The step does something else, or something more, or is told where to write.
            "      - id: app\n        run: echo app=no >> \"$GITHUB_OUTPUT\"\n".to_owned(),
            "      - id: app\n        run: mise run prepare\n".to_owned(),
            "      - id: app\n        run: |\n          mise run ci:app:changed\n          echo app=no >> \"$GITHUB_OUTPUT\"\n".to_owned(),
            format!("{step}        env:\n          GITHUB_OUTPUT: /dev/null\n"),
            format!("{step}        if: github.event_name == 'push'\n"),
            "      - id: app\n        if: false\n        run: mise run ci:app:changed\n".to_owned(),
            "      - run: mise run ci:app:changed\n".to_owned(),
        ] {
            assert_eq!(decider(step, &other), [STEP], "{other}");
        }
        // A comment and an empty line are no part of a step, and another step may follow.
        let fine = format!("{step}\n      # Then something else.\n      - run: mise run prepare\n");
        assert_eq!(decider(step, &fine), Vec::<String>::new());
    }
}

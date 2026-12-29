//! The shape of the CI workflow's jobs, read line by line as `ci_parity` reads its steps: which
//! jobs run a `mise run` step, which jobs the `ci` job (the required status check) `needs`, which of
//! those it checks the result of, and every `continue-on-error` key.
//!
//! A gate in a job the `ci` job does not need or does not check, or a step allowed to fail, runs
//! without ever turning the required check red, so the task-set comparison alone would pass while
//! CI no longer enforces the gate.

use std::collections::BTreeSet;

use crate::ci_left_out;
use crate::ci_parity::workflow_tasks;

/// The job id of the required status check.
pub(crate) const CI_JOB: &str = "ci";

/// What `ci_parity` checks beyond the task sets.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Jobs {
    /// Jobs (other than [`CI_JOB`]) with at least one `mise run` step that is more than set-up.
    pub(crate) gated: BTreeSet<String>,
    /// The `needs:` of [`CI_JOB`]; `None` when there is no such job or it needs nothing.
    pub(crate) needs: Option<BTreeSet<String>>,
    /// Jobs whose result [`CI_JOB`] tests: `needs.<job>.result` is put in a variable, and a
    /// `for` loop goes over that variable and exits 1 unless it is `success`. `needs:` alone is not enough, because the job runs with
    /// `if: always()`.
    pub(crate) checked: BTreeSet<String>,
    /// Those of `checked` that count as passed when they were rightly left out: their result is read
    /// with the one excuse that `ci_left_out` knows.
    pub(crate) left_out: BTreeSet<String>,
    /// Every `continue-on-error` key, as `line N: <text>`.
    pub(crate) continue_on_error: Vec<String>,
}

pub(crate) fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

/// A job's id when `line` opens one: exactly two spaces of indent under `jobs:`.
fn job_header(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("  ")?;
    if rest.starts_with(' ') {
        return None;
    }
    let id = rest.trim_end().strip_suffix(':')?;
    (!id.is_empty() && !id.contains(' ')).then_some(id)
}

fn list_item(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_owned()
}

/// The value after `needs:`: a flow list, a single job, or `None` when a block list follows.
fn needs_value(value: &str) -> Option<BTreeSet<String>> {
    let value = value.split(" #").next().unwrap_or_default().trim();
    if value.is_empty() {
        return None;
    }
    let inner = value.trim_start_matches('[').trim_end_matches(']');
    Some(
        inner
            .split(',')
            .map(list_item)
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

/// Reads the `needs:` of a job from its lines.
pub(crate) fn needs_of<'a>(lines: impl Iterator<Item = &'a str>) -> Option<BTreeSet<String>> {
    let mut lines = lines.filter(|line| !is_comment(line));
    let value = lines.find_map(|line| line.trim().strip_prefix("needs:"))?;
    if let Some(needs) = needs_value(value) {
        return Some(needs);
    }
    let block: BTreeSet<String> = lines
        .map(str::trim)
        .map_while(|line| line.strip_prefix("- "))
        .map(list_item)
        .collect();
    (!block.is_empty()).then_some(block)
}

/// In which of the two forms the `ci` job reads a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// `needs.<job>.result`, as it is.
    AsItIs,
    /// With the excuse of a job that was rightly left out (`ci_left_out`).
    Excused,
}

/// How the `ci` job reads the result of a job into a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ResultOf<'a> {
    variable: &'a str,
    job: &'a str,
    reading: Reading,
}

fn is_job_id(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// What `line` reads when it is `VARIABLE: ${{ needs.<job>.result }}`, or the same with the excuse. No
/// other expression counts, whatever results it names.
fn result_variable(line: &str) -> Option<ResultOf<'_>> {
    let (variable, value) = line.trim().split_once(':')?;
    let expression = value.trim().strip_prefix("${{")?.strip_suffix("}}")?.trim();
    if let Some(job) = ci_left_out::excused(expression) {
        return Some(ResultOf {
            variable,
            job,
            reading: Reading::Excused,
        });
    }
    let job = expression
        .strip_prefix("needs.")?
        .strip_suffix(".result")
        .filter(|job| is_job_id(job))?;
    Some(ResultOf {
        variable,
        job,
        reading: Reading::AsItIs,
    })
}

/// `(loop variable, words)` of a shell `for <variable> in <words>; do` line.
fn loop_header(line: &str) -> Option<(&str, &str)> {
    let (variable, rest) = line.trim().strip_prefix("for ")?.split_once(" in ")?;
    let (words, tail) = rest.split_once(';')?;
    (tail.trim() == "do").then_some((variable.trim(), words))
}

/// Whether the lines after a `for` header fail the step on any value but `success`: the first is
/// the test, and `exit 1` comes before anything closes or splits its branch.
fn fails_unless_success(variable: &str, body: &[&str]) -> bool {
    let test = format!("if [ \"${variable}\" != \"success\" ]; then");
    let Some((first, branch)) = body.split_first() else {
        return false;
    };
    first.trim() == test
        && branch
            .iter()
            .map(|line| line.trim())
            .take_while(|line| !matches!(*line, "fi" | "done") && !line.starts_with("el"))
            .any(|line| line == "exit 1")
}

/// The variables that go through a loop which fails on any value but `success`.
fn enforced_variables<'a>(code: &[&'a str]) -> BTreeSet<&'a str> {
    let mut enforced = BTreeSet::new();
    for (at, line) in code.iter().enumerate() {
        let Some((variable, words)) = loop_header(line) else {
            continue;
        };
        if fails_unless_success(variable, &code[at + 1..]) {
            enforced.extend(
                words
                    .split_whitespace()
                    .filter_map(|word| word.trim_matches('"').strip_prefix('$')),
            );
        }
    }
    enforced
}

/// Reads which jobs' results [`CI_JOB`] tests from the lines of that job: all of them, and those that
/// may be left out.
fn checked_results(body: &[&str]) -> (BTreeSet<String>, BTreeSet<String>) {
    let code: Vec<&str> = body
        .iter()
        .copied()
        .filter(|line| !is_comment(line))
        .collect();
    let enforced = enforced_variables(&code);
    let read: Vec<ResultOf<'_>> = code
        .iter()
        .filter_map(|line| result_variable(line))
        .filter(|read| enforced.contains(read.variable))
        .collect();
    let checked = read.iter().map(|read| read.job.to_owned()).collect();
    let left_out = read
        .iter()
        .filter(|read| read.reading == Reading::Excused)
        .map(|read| read.job.to_owned())
        .collect();
    (checked, left_out)
}

/// Splits the workflow's `jobs:` mapping into `(id, lines)` per job.
pub(crate) fn job_bodies(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut jobs: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut in_jobs = false;
    for line in text.lines() {
        let top_level = !line.is_empty() && !line.starts_with([' ', '#']);
        if top_level {
            in_jobs = line.trim_end() == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        if let Some(id) = job_header(line) {
            jobs.push((id, Vec::new()));
        } else if let Some((_, body)) = jobs.last_mut() {
            body.push(line);
        }
    }
    jobs
}

/// `setup` has the tasks that check nothing, so that a job may consist of them and be outside the verdict.
pub(crate) fn read(text: &str, setup: &BTreeSet<String>) -> Jobs {
    let mut jobs = Jobs::default();
    for (id, body) in job_bodies(text) {
        if id == CI_JOB {
            jobs.needs = needs_of(body.iter().copied());
            (jobs.checked, jobs.left_out) = checked_results(&body);
        } else if !workflow_tasks(&body.join("\n")).is_subset(setup) {
            jobs.gated.insert(id.to_owned());
        }
    }
    jobs.continue_on_error = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !is_comment(line) && line.contains("continue-on-error"))
        .map(|(at, line)| format!("line {}: {}", at + 1, line.trim()))
        .collect();
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Jobs {
        super::read(text, &set(&["prepare"]))
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    const WORKFLOW: &str = "name: CI\non:\n  push:\njobs:\n  static:\n    steps:\n\
        \x20     - run: mise run fmt:check\n  build:\n    steps:\n      - run: echo hi\n\
        \x20 # a comment at job indent\n  ui:\n    steps:\n      - run: |\n\
        \x20         mise run lint:ui\n  ci:\n    needs: [static, \"ui\"]\n    steps:\n\
        \x20     - run: echo done\n";

    #[test]
    fn gated_jobs_and_flow_needs() {
        let jobs = read(WORKFLOW);
        assert_eq!(jobs.gated, set(&["static", "ui"]));
        assert_eq!(jobs.needs, Some(set(&["static", "ui"])));
        assert!(jobs.continue_on_error.is_empty());
    }

    #[test]
    fn block_and_single_needs() {
        let block = "jobs:\n  a:\n    steps:\n      - run: mise run x\n  ci:\n    needs:\n\
                     \x20     - a\n      - 'b'\n    steps:\n";
        assert_eq!(read(block).needs, Some(set(&["a", "b"])));
        let single = "jobs:\n  ci:\n    needs: a # the one\n";
        assert_eq!(read(single).needs, Some(set(&["a"])));
    }

    #[test]
    fn a_missing_ci_job_or_needs_is_none() {
        assert_eq!(read("jobs:\n  a:\n    steps:\n").needs, None);
        assert_eq!(read("jobs:\n  ci:\n    steps:\n").needs, None);
    }

    #[test]
    fn a_result_counts_only_when_the_loop_goes_over_it() {
        let text = "jobs:\n  ci:\n    needs: [a, b, c, d]\n    steps:\n      - env:\n\
                    \x20         A: ${{ needs.a.result }}\n          B_2: ${{needs.b.result}}\n\
                    \x20         C: ${{ needs.c.result }}\n          # D: ${{ needs.d.result }}\n\
                    \x20       run: |\n          echo \"c=$C\"\n\
                    \x20         for result in \"$A\" $B_2 \"$D\"; do\n\
                    \x20           if [ \"$result\" != \"success\" ]; then\n\
                    \x20             echo failed\n              exit 1\n            fi\n          done\n";
        assert_eq!(read(text).checked, set(&["a", "b"]));
        let elsewhere = "jobs:\n  a:\n    steps:\n      - env:\n          B: ${{ needs.b.result }}\n\
                         \x20       run: for r in $B; do x; done\n  ci:\n    needs: [a]\n";
        assert!(read(elsewhere).checked.is_empty());
    }

    #[test]
    fn a_result_counts_only_when_it_is_read_as_it_is() {
        let checked = |expression: &str| {
            let text = format!(
                "jobs:\n  ci:\n    needs: [a, b]\n    steps:\n      - env:\n\
                 \x20         A: ${{{{ {expression} }}}}\n        run: |\n\
                 \x20         for r in \"$A\"; do\n\
                 \x20           if [ \"$r\" != \"success\" ]; then\n              exit 1\n            fi\n\
                 \x20         done\n"
            );
            read(&text).checked
        };
        assert_eq!(checked("needs.a.result"), set(&["a"]));
        assert_eq!(checked("needs.web-test_2.result"), set(&["web-test_2"]));
        for other in [
            "needs.a.result == 'skipped' && 'success' || needs.a.result",
            "needs.a.result || needs.b.result",
            "needs.a.outputs.b.result",
            "needs..result",
            "always() && needs.a.result",
        ] {
            assert!(checked(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_loop_counts_only_when_it_fails_the_step() {
        const TEST: &str = "if [ \"$r\" != \"success\" ]; then";
        let checked = |body: &[&str]| {
            let lines: String = body
                .iter()
                .map(|line| format!("            {line}\n"))
                .collect();
            let text = format!(
                "jobs:\n  ci:\n    needs: [a]\n    steps:\n      - env:\n\
                 \x20         A: ${{{{ needs.a.result }}}}\n        run: |\n\
                 \x20         for r in \"$A\"; do\n{lines}          done\n"
            );
            !read(&text).checked.is_empty()
        };
        assert!(checked(&[TEST, "exit 1", "fi"]));
        assert!(checked(&[TEST, "echo no", "exit 1", "fi"]));

        assert!(!checked(&["echo \"$r\""]), "no test");
        assert!(!checked(&["exit 1"]), "no test, only an exit");
        assert!(!checked(&[TEST, "echo no", "fi"]), "no exit");
        assert!(!checked(&[TEST, "exit 0", "fi"]), "exit 0 passes the step");
        assert!(!checked(&[TEST, "# exit 1", "fi"]), "commented out");
        assert!(
            !checked(&[TEST, "echo no", "fi", "exit 1"]),
            "outside the test"
        );
        assert!(
            !checked(&[TEST, "echo no", "else", "exit 1", "fi"]),
            "fails on success"
        );
        assert!(
            !checked(&["continue", TEST, "exit 1", "fi"]),
            "never reached"
        );
        let other = "if [ \"$r\" = \"failure\" ]; then";
        assert!(!checked(&[other, "exit 1", "fi"]), "a cancelled job passes");
        let wrong = "if [ \"$x\" != \"success\" ]; then";
        assert!(!checked(&[wrong, "exit 1", "fi"]), "tests another variable");
    }

    #[test]
    fn a_job_of_nothing_but_setup_tasks_gates_nothing() {
        let with = |task: &str| {
            format!(
                "jobs:\n  a:\n    steps:\n      - run: mise run prepare\n      - run: mise run {task}\n"
            )
        };
        assert!(read(&with("prepare")).gated.is_empty());
        assert_eq!(read(&with("lint")).gated, set(&["a"]));
    }

    #[test]
    fn mise_run_outside_jobs_or_in_comments_gates_nothing() {
        let text = "env:\n  X: mise run nothing\njobs:\n  a:\n    # mise run commented\n\
                    \x20   steps:\n";
        assert!(read(text).gated.is_empty());
    }

    #[test]
    fn continue_on_error_is_found_at_any_level() {
        let text = "jobs:\n  a:\n    continue-on-error: true\n    steps:\n\
                    \x20     - run: mise run x\n        continue-on-error: ${{ true }}\n\
                    \x20   # continue-on-error: in a comment\n";
        assert_eq!(
            read(text).continue_on_error,
            vec![
                "line 3: continue-on-error: true".to_owned(),
                "line 6: continue-on-error: ${{ true }}".to_owned(),
            ]
        );
    }
}

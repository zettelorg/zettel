//! The shape of the CI workflow's jobs, read line by line as `ci_parity` reads its steps: which
//! jobs run a `mise run` step, which jobs the `ci` job (the required status check) `needs`, which of
//! those it checks the result of, and every `continue-on-error` key.
//!
//! A gate in a job the `ci` job does not need or does not check, or a step allowed to fail, runs
//! without ever turning the required check red, so the task-set comparison alone would pass while
//! CI no longer enforces the gate.

use std::collections::BTreeSet;

/// The job id of the required status check.
pub(crate) const CI_JOB: &str = "ci";

/// What `ci_parity` checks beyond the task sets.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Jobs {
    /// Jobs (other than [`CI_JOB`]) with at least one `mise run` step.
    pub(crate) gated: BTreeSet<String>,
    /// The `needs:` of [`CI_JOB`]; `None` when there is no such job or it needs nothing.
    pub(crate) needs: Option<BTreeSet<String>>,
    /// Jobs whose result [`CI_JOB`] tests: `needs.<job>.result` is put in a variable, and a
    /// `for` loop goes over that variable. `needs:` alone is not enough, because the job runs with
    /// `if: always()`.
    pub(crate) checked: BTreeSet<String>,
    /// Every `continue-on-error` key, as `line N: <text>`.
    pub(crate) continue_on_error: Vec<String>,
}

fn is_comment(line: &str) -> bool {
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

/// Reads the `needs:` of [`CI_JOB`] from the lines of that job.
fn ci_needs<'a>(lines: impl Iterator<Item = &'a str>) -> Option<BTreeSet<String>> {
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

/// `(variable, job)` when `line` is `VARIABLE: ${{ needs.<job>.result }}`.
fn result_variable(line: &str) -> Option<(&str, &str)> {
    let (variable, value) = line.trim().split_once(':')?;
    let expression = value.trim().strip_prefix("${{")?.strip_suffix("}}")?;
    let job = expression
        .trim()
        .strip_prefix("needs.")?
        .strip_suffix(".result")?;
    Some((variable, job))
}

/// The variables a shell `for … in "$A" "$B"; do` line goes over; empty for any other line.
fn loop_variables(line: &str) -> impl Iterator<Item = &str> {
    let words = line
        .trim()
        .strip_prefix("for ")
        .and_then(|rest| rest.split_once(" in "))
        .and_then(|(_, rest)| rest.split_once(';'))
        .map_or("", |(words, _)| words);
    words
        .split_whitespace()
        .filter_map(|word| word.trim_matches('"').strip_prefix('$'))
}

/// Reads which jobs' results [`CI_JOB`] tests from the lines of that job.
fn checked_results(body: &[&str]) -> BTreeSet<String> {
    let code = || body.iter().copied().filter(|line| !is_comment(line));
    let looped: BTreeSet<&str> = code().flat_map(loop_variables).collect();
    code()
        .filter_map(result_variable)
        .filter(|(variable, _)| looped.contains(variable))
        .map(|(_, job)| job.to_owned())
        .collect()
}

/// Splits the workflow's `jobs:` mapping into `(id, lines)` per job.
fn job_bodies(text: &str) -> Vec<(&str, Vec<&str>)> {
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

pub(crate) fn read(text: &str) -> Jobs {
    let mut jobs = Jobs::default();
    for (id, body) in job_bodies(text) {
        if id == CI_JOB {
            jobs.needs = ci_needs(body.iter().copied());
            jobs.checked = checked_results(&body);
        } else if body
            .iter()
            .any(|line| !is_comment(line) && line.contains("mise run "))
        {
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
                    \x20         for result in \"$A\" $B_2 \"$D\"; do\n            test\n";
        assert_eq!(read(text).checked, set(&["a", "b"]));
        let elsewhere = "jobs:\n  a:\n    steps:\n      - env:\n          B: ${{ needs.b.result }}\n\
                         \x20       run: for r in $B; do x; done\n  ci:\n    needs: [a]\n";
        assert!(read(elsewhere).checked.is_empty());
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

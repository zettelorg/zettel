//! `ci-parity`: the local `mise run ci` gate and the CI workflow must run the same tasks.
//!
//! `[tasks.ci]` promises "if this passes locally, it passes in CI". That promise goes quietly false
//! the day someone adds a job to `.github/workflows/ci.yml` without adding the task to
//! `[tasks.ci].depends` (or the reverse). This gate compares the two sets in both directions.
//!
//! It also reads the workflow's job shape (`ci_jobs`): every job with a `mise run` step must be in
//! the `ci` job's `needs:`, the one required status check, that job must test the result of every job
//! it needs, and no `continue-on-error` may appear. Each lets a gate go red without turning that
//! check red.
//!
//! Both sets are checked for emptiness first: a renamed workflow or a reshaped `depends` would
//! otherwise compare nothing to nothing and pass — so an empty set is a layout error (exit 2).

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};

use crate::ci_jobs::{self, CI_JOB, Jobs};
use crate::repo;
use crate::report::{Report, Section};

const WORKFLOW: &str = ".github/workflows/ci.yml";
const MISE: &str = ".mise/config.toml";

fn is_task_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, ':' | '_' | '-')
}

/// Every task invoked as `mise run <task>` in a workflow. YAML comment lines are ignored.
pub(crate) fn workflow_tasks(text: &str) -> BTreeSet<String> {
    const NEEDLE: &str = "mise run ";
    let mut tasks = BTreeSet::new();
    for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let mut rest = line;
        while let Some(at) = rest.find(NEEDLE) {
            rest = &rest[at + NEEDLE.len()..];
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| is_task_char(*c))
                .collect();
            if !name.is_empty() {
                tasks.insert(name);
            }
        }
    }
    tasks
}

/// `[tasks.ci].depends` from the mise config. Accepts an array of strings or a single
/// whitespace-separated string.
pub(crate) fn ci_depends(text: &str) -> Result<BTreeSet<String>> {
    let doc: toml::Table = toml::from_str(text).with_context(|| format!("cannot parse {MISE}"))?;
    let depends = doc
        .get("tasks")
        .and_then(|t| t.get("ci"))
        .ok_or_else(|| anyhow!("{MISE} has no [tasks.ci]"))?
        .get("depends")
        .ok_or_else(|| anyhow!("{MISE} [tasks.ci] has no `depends`"))?;
    if let Some(single) = depends.as_str() {
        return Ok(single.split_whitespace().map(str::to_owned).collect());
    }
    let items = depends
        .as_array()
        .ok_or_else(|| anyhow!("{MISE} [tasks.ci].depends must be an array of task names"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("{MISE} [tasks.ci].depends contains a non-string: {item}"))
        })
        .collect()
}

/// Decides the outcome. Pure. Empty inputs, or a workflow without a `ci` job that needs
/// something, are an error, never a pass.
pub(crate) fn evaluate(
    ci: &BTreeSet<String>,
    local: &BTreeSet<String>,
    jobs: &Jobs,
) -> Result<Report> {
    if ci.is_empty() {
        bail!("found no `mise run <task>` steps in {WORKFLOW}; refusing to compare an empty set");
    }
    if local.is_empty() {
        bail!("{MISE} [tasks.ci].depends is empty; refusing to compare an empty set");
    }
    let Some(needs) = &jobs.needs else {
        bail!(
            "{WORKFLOW} has no `{CI_JOB}` job with `needs:`; refusing to check the jobs against it"
        );
    };
    let mut report = Report::new(
        "ci-parity",
        format!(
            "{} task(s) run identically by CI and `mise run ci`",
            ci.len()
        ),
    );
    report.push(Section::new(
        format!("task(s) run in {WORKFLOW} but missing from [tasks.ci].depends"),
        ci.difference(local).cloned().collect(),
        format!(
            "Add each task to `depends` under [tasks.ci] in {MISE}, so `mise run ci` locally \
             runs everything CI runs."
        ),
    ));
    report.push(Section::new(
        format!("task(s) in [tasks.ci].depends that {WORKFLOW} never runs"),
        local.difference(ci).cloned().collect(),
        format!(
            "Add a `run: mise run <task>` step for each to {WORKFLOW} (or remove it from \
             [tasks.ci].depends if it is not a gate). CI must run every local gate."
        ),
    ));
    report.push(Section::new(
        format!("job(s) with a `mise run` step that the `{CI_JOB}` job does not need"),
        jobs.gated.difference(needs).cloned().collect(),
        format!(
            "Add each job to `needs:` of the `{CI_JOB}` job in {WORKFLOW} and to its result loop; \
             the `{CI_JOB}` job is the required status check, so a job outside it can \
             fail without blocking a merge."
        ),
    ));
    report.push(Section::new(
        format!("job(s) the `{CI_JOB}` job needs but does not check the result of"),
        needs.difference(&jobs.checked).cloned().collect(),
        format!(
            "The `{CI_JOB}` job runs with `if: always()`, so a needed job that failed does not fail \
             it. In its step in {WORKFLOW}, set `NAME: ${{{{ needs.<job>.result }}}}` under `env:` \
             and add \"$NAME\" to the `for result in ...; do` line. The loop counts only if it starts \
             with `if [ \"$result\" != \"success\" ]; then` and that branch runs `exit 1`."
        ),
    ));
    report.push(Section::new(
        format!("`continue-on-error` in {WORKFLOW}"),
        jobs.continue_on_error.clone(),
        "Remove it: a gate allowed to fail is not a gate. Make the step reliable, or move a \
         non-gate out of this workflow.",
    ));
    Ok(report)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    let workflow = repo::read(root, WORKFLOW)?;
    let ci = workflow_tasks(&workflow);
    let local = ci_depends(&repo::read(root, MISE)?)?;
    evaluate(&ci, &local, &ci_jobs::read(&workflow))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// Jobs whose shape passes: one gated job, needed by `ci`.
    fn needed() -> Jobs {
        Jobs {
            gated: set(&["a"]),
            needs: Some(set(&["a"])),
            checked: set(&["a"]),
            continue_on_error: Vec::new(),
        }
    }

    #[test]
    fn workflow_tasks_cases() {
        let text = "jobs:\n  a:\n    steps:\n      - run: mise run lint:rust\n\
                    #     - run: mise run commented:out\n      - run: |\n\
                    \x20         mise run test:rust && mise run   check:gen\n\
                    \x20     - run: mise run ratchet:pins # trailing comment\n\
                    \x20     - run: mise run \n      - run: mise run ci_parity-2\n";
        assert_eq!(
            workflow_tasks(text),
            set(&[
                "check:gen",
                "ci_parity-2",
                "lint:rust",
                "ratchet:pins",
                "test:rust"
            ])
        );
    }

    #[test]
    fn ci_depends_cases() {
        let text = "[tasks.ci]\ndepends = [\"fmt:check\", \"lint:rust\"]\n";
        assert_eq!(
            ci_depends(text).ok(),
            Some(set(&["fmt:check", "lint:rust"]))
        );
        let text = "[tasks.ci]\ndepends = \"a b\"\n";
        assert_eq!(ci_depends(text).ok(), Some(set(&["a", "b"])));
        assert!(ci_depends("[tasks.other]\n").is_err());
        assert!(ci_depends("[tasks.ci]\nrun = \"x\"\n").is_err());
        assert!(ci_depends("[tasks.ci]\ndepends = [1]\n").is_err());
    }

    #[test]
    fn matching_sets_pass() {
        let report = evaluate(&set(&["a", "b"]), &set(&["b", "a"]), &needed()).ok();
        assert!(report.is_some_and(|r| r.ok()));
    }

    #[test]
    fn missing_in_either_direction_fails() {
        let report = evaluate(
            &set(&["a", "ci-only"]),
            &set(&["a", "local-only"]),
            &needed(),
        );
        let report = report.ok().unwrap_or_else(|| panic!("evaluate errored"));
        assert_eq!(report.sections.len(), 2);
        let text = report.render_failure();
        assert!(
            text.contains("missing from [tasks.ci].depends:\n  ci-only"),
            "{text}"
        );
        assert!(text.contains("never runs:\n  local-only"), "{text}");
    }

    #[test]
    fn empty_sets_are_errors() {
        assert!(evaluate(&set(&[]), &set(&["a"]), &needed()).is_err());
        assert!(evaluate(&set(&["a"]), &set(&[]), &needed()).is_err());
        let no_ci_job = Jobs {
            needs: None,
            ..needed()
        };
        assert!(evaluate(&set(&["a"]), &set(&["a"]), &no_ci_job).is_err());
    }

    #[test]
    fn a_gated_job_outside_ci_needs_fails() {
        let jobs = Jobs {
            gated: set(&["a", "loose"]),
            ..needed()
        };
        let report = evaluate(&set(&["a"]), &set(&["a"]), &jobs);
        let text = report
            .ok()
            .unwrap_or_else(|| panic!("evaluate errored"))
            .render_failure();
        assert!(text.contains("does not need:\n  loose"), "{text}");
    }

    #[test]
    fn a_needed_job_whose_result_is_not_checked_fails() {
        let jobs = Jobs {
            needs: Some(set(&["a", "forgotten"])),
            ..needed()
        };
        let report = evaluate(&set(&["a"]), &set(&["a"]), &jobs);
        let text = report
            .ok()
            .unwrap_or_else(|| panic!("evaluate errored"))
            .render_failure();
        assert!(
            text.contains("does not check the result of:\n  forgotten"),
            "{text}"
        );
    }

    #[test]
    fn continue_on_error_fails() {
        let jobs = Jobs {
            continue_on_error: vec!["line 9: continue-on-error: true".to_owned()],
            ..needed()
        };
        let report = evaluate(&set(&["a"]), &set(&["a"]), &jobs);
        let text = report
            .ok()
            .unwrap_or_else(|| panic!("evaluate errored"))
            .render_failure();
        assert!(text.contains("line 9: continue-on-error: true"), "{text}");
    }

    #[test]
    fn the_real_workflow_needs_and_checks_every_gated_job() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let workflow = repo::read(&root, WORKFLOW).unwrap_or_else(|e| panic!("{e}"));
        let jobs = ci_jobs::read(&workflow);
        assert!(!jobs.gated.is_empty(), "{jobs:?}");
        let needs = jobs.needs.clone().unwrap_or_default();
        assert!(jobs.gated.is_subset(&needs), "{jobs:?}");
        assert_eq!(jobs.checked, needs, "{jobs:?}");
        assert!(jobs.continue_on_error.is_empty(), "{jobs:?}");
    }
}

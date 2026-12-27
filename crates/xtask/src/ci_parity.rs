//! `ci-parity`: the local `mise run ci` gate and the CI workflow must run the same tasks.
//!
//! `[tasks.ci]` promises "if this passes locally, it passes in CI". That promise goes quietly false
//! the day someone adds a job to `.gitea/workflows/ci.yaml` without adding the task to
//! `[tasks.ci].depends` (or the reverse). This gate compares the two sets in both directions.
//!
//! It also reads the workflow's job shape (`ci_jobs`): every job with a `mise run` step must be in
//! the `ci` job's `needs:`, the one required status check, that job must test the result of every job
//! it needs, and no `continue-on-error` may appear. Each lets a gate go red without turning that
//! check red.
//!
//! The steps themselves must have the one form in which a failing gate fails its step (`ci_steps`).
//!
//! The steps that only prepare a job (`SETUP_TASKS`: the tools, the CI cache) check nothing, so they
//! are left out of the comparison, and so are those that publish (`PUBLISH_TASKS`), which have rules of
//! their own (`ci_publish`). A workflow file where Gitea or the linters do not look
//! (`misplaced_workflows`) fails too: it would sit there and gate nothing.
//!
//! Both sets are checked for emptiness first: a renamed workflow or a reshaped `depends` would
//! otherwise compare nothing to nothing and pass — so an empty set is a layout error (exit 2).

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};

use crate::ci_jobs::{self, CI_JOB, Jobs};
use crate::ci_publish::{self, Publishing};
use crate::ci_steps;
use crate::repo;
use crate::report::{Report, Section};

const WORKFLOW: &str = ".gitea/workflows/ci.yaml";
/// Gitea ignores this directory as soon as `.gitea/workflows` exists.
const IGNORED_WORKFLOWS: &str = ".github/workflows/";
const WORKFLOWS: &str = ".gitea/workflows/";
const MISE: &str = ".mise/config.toml";

/// The tasks a CI job runs to get ready, or to print statistics. None checks anything, and locally
/// there is nothing for them to do. A task that can find a fault in the code is a gate and does not
/// belong here.
const SETUP_TASKS: &[&str] = &[
    "ci:cache:setup",
    "ci:cache:stats",
    "ci:cargo-mirror",
    "ci:compose",
    "ci:crates",
    "ci:docker-config",
    "ci:image:cache",
    "ci:image:push",
    "ci:tests:build",
    "ci:tests:fetch",
    "ci:tools",
    "ci:web:restore",
    "ci:web:save",
    // The UI gates depend on it. CI runs it on its own, without the credentials of the steps around it.
    "web:install",
];

/// The tasks that give something to other people. They run only after everything has passed, and never
/// locally.
const PUBLISH_TASKS: &[&str] = &["publish:chart", "publish:image"];

pub(crate) fn is_task_char(c: char) -> bool {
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

/// What the CI side of the comparison consists of.
#[derive(Debug)]
pub(crate) struct Workflow {
    /// Every task the workflow runs, set-up tasks included.
    pub(crate) tasks: BTreeSet<String>,
    pub(crate) jobs: Jobs,
    pub(crate) publishing: Publishing,
    /// Workflow files in a place where they do not run, or are not linted.
    pub(crate) misplaced: Vec<String>,
    /// Lines that let a gate fail unseen, or not run.
    pub(crate) loose: Vec<String>,
}

/// The files of `listed` that look like workflows and are not where Gitea and `lint:workflows` read
/// them: anything in [`IGNORED_WORKFLOWS`], and a `.yml` in [`WORKFLOWS`] (the linters take `*.yaml`).
pub(crate) fn misplaced_workflows(listed: &[String]) -> Vec<String> {
    listed
        .iter()
        .filter(|path| {
            path.starts_with(IGNORED_WORKFLOWS)
                || (path.starts_with(WORKFLOWS)
                    && repo::extension(path).is_some_and(|ext| ext == "yml"))
        })
        .cloned()
        .collect()
}

/// The sections that keep the list of set-up tasks honest.
fn setup_sections(
    ci: &BTreeSet<String>,
    local: &BTreeSet<String>,
    setup: &BTreeSet<String>,
) -> [Section; 2] {
    [
        Section::new(
            format!("set-up task(s) that {WORKFLOW} does not run"),
            setup.difference(ci).cloned().collect(),
            "Remove each from `SETUP_TASKS` in crates/xtask/src/ci_parity.rs.",
        ),
        Section::new(
            "set-up task(s) that are also in [tasks.ci].depends",
            setup.intersection(local).cloned().collect(),
            format!(
                "A task is a gate or a set-up step. Remove each from `depends` under [tasks.ci] in \
                 {MISE}, or from `SETUP_TASKS` in crates/xtask/src/ci_parity.rs."
            ),
        ),
    ]
}

fn publish_section(publishing: &Publishing) -> Section {
    Section::new(
        format!("publishing in {WORKFLOW} that is missing, or could come too early"),
        publishing.wrong.clone(),
        format!(
            "A job that runs one of `PUBLISH_TASKS` (crates/xtask/src/ci_parity.rs) has \
             `needs: [{CI_JOB}, …]` and `if: github.event_name == 'push'`, and runs no gate."
        ),
    )
}

/// Decides the outcome. Pure. Empty inputs, or a workflow without a `ci` job that needs
/// something, are an error, never a pass.
pub(crate) fn evaluate(
    workflow: &Workflow,
    local: &BTreeSet<String>,
    setup: &BTreeSet<String>,
) -> Result<Report> {
    let jobs = &workflow.jobs;
    let gates = &workflow.tasks - setup;
    let gates = &gates - &publish_tasks();
    if gates.is_empty() {
        bail!(
            "found no `mise run <task>` steps for a gate in {WORKFLOW}; refusing to compare an empty set"
        );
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
            gates.len()
        ),
    );
    report.push(Section::new(
        format!("task(s) run in {WORKFLOW} but missing from [tasks.ci].depends"),
        gates.difference(local).cloned().collect(),
        format!(
            "Add each task to `depends` under [tasks.ci] in {MISE}, so `mise run ci` locally \
             runs everything CI runs. Only a step that checks nothing goes in `SETUP_TASKS` in \
             crates/xtask/src/ci_parity.rs instead."
        ),
    ));
    report.push(Section::new(
        format!("task(s) in [tasks.ci].depends that {WORKFLOW} never runs"),
        local.difference(&workflow.tasks).cloned().collect(),
        format!(
            "Add a `run: mise run <task>` step for each to {WORKFLOW} (or remove it from \
             [tasks.ci].depends if it is not a gate). CI must run every local gate."
        ),
    ));
    for section in setup_sections(&workflow.tasks, local, setup) {
        report.push(section);
    }
    report.push(publish_section(&workflow.publishing));
    report.push(Section::new(
        "workflow file(s) that do not run or are not linted",
        workflow.misplaced.clone(),
        format!(
            "Move each to {WORKFLOWS} with the extension `.yaml`. Gitea ignores {IGNORED_WORKFLOWS} \
             because {WORKFLOWS} exists, and `lint:workflows` reads `*.yaml` only."
        ),
    ));
    report.push(Section::new(
        format!("job(s) with a `mise run` step that the `{CI_JOB}` job does not need"),
        (&(&jobs.gated - needs) - &workflow.publishing.jobs)
            .into_iter()
            .collect(),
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
        format!("line(s) in {WORKFLOW} that can hide a failing gate or skip it"),
        workflow.loose.clone(),
        "Run a task as `run: mise run <task>` and nothing else on the line, without `if:` or \
         `shell:`. Put what the step needs beyond that in the task. `if: always()` is for a set-up \
         task only.",
    ));
    report.push(Section::new(
        format!("`continue-on-error` in {WORKFLOW}"),
        jobs.continue_on_error.clone(),
        "Remove it: a gate allowed to fail is not a gate. Make the step reliable, or move a \
         non-gate out of this workflow.",
    ));
    Ok(report)
}

fn setup_tasks() -> BTreeSet<String> {
    SETUP_TASKS.iter().map(|task| (*task).to_owned()).collect()
}

fn publish_tasks() -> BTreeSet<String> {
    PUBLISH_TASKS
        .iter()
        .map(|task| (*task).to_owned())
        .collect()
}

fn read_workflow(root: &Path) -> Result<Workflow> {
    let text = repo::read(root, WORKFLOW)?;
    Ok(Workflow {
        tasks: workflow_tasks(&text),
        jobs: ci_jobs::read(&text),
        publishing: ci_publish::read(&text, &publish_tasks(), &setup_tasks()),
        misplaced: misplaced_workflows(&repo::listed_files(root)?),
        loose: ci_steps::loose(&text, &setup_tasks()),
    })
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    let local = ci_depends(&repo::read(root, MISE)?)?;
    evaluate(&read_workflow(root)?, &local, &setup_tasks())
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

    /// A workflow that runs `tasks`, in jobs of the shape `jobs`.
    fn workflow(tasks: &[&str], jobs: Jobs) -> Workflow {
        Workflow {
            tasks: set(tasks),
            jobs,
            publishing: Publishing::default(),
            misplaced: Vec::new(),
            loose: Vec::new(),
        }
    }

    /// The failure text for a workflow, compared with `[tasks.ci].depends` = `local`.
    fn failure(workflow: &Workflow, local: &[&str], setup: &[&str]) -> String {
        evaluate(workflow, &set(local), &set(setup))
            .unwrap_or_else(|e| panic!("evaluate errored: {e}"))
            .render_failure()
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
        let report = evaluate(
            &workflow(&["a", "b", "prepare"], needed()),
            &set(&["b", "a"]),
            &set(&["prepare"]),
        );
        assert!(report.is_ok_and(|r| r.ok()));
    }

    #[test]
    fn missing_in_either_direction_fails() {
        let text = failure(
            &workflow(&["a", "ci-only"], needed()),
            &["a", "local-only"],
            &[],
        );
        assert!(
            text.contains("missing from [tasks.ci].depends:\n  ci-only"),
            "{text}"
        );
        assert!(text.contains("never runs:\n  local-only"), "{text}");
    }

    #[test]
    fn a_setup_task_must_be_run_and_must_not_be_a_gate() {
        let text = failure(
            &workflow(&["a", "both"], needed()),
            &["a", "both"],
            &["both", "unused"],
        );
        assert!(text.contains("does not run:\n  unused"), "{text}");
        assert!(
            text.contains("also in [tasks.ci].depends:\n  both"),
            "{text}"
        );
    }

    #[test]
    fn empty_sets_are_errors() {
        let none = BTreeSet::new();
        let a = set(&["a"]);
        assert!(evaluate(&workflow(&[], needed()), &a, &none).is_err());
        assert!(
            evaluate(&workflow(&["a"], needed()), &a, &a).is_err(),
            "nothing but set-up"
        );
        assert!(evaluate(&workflow(&["a"], needed()), &none, &none).is_err());
        let no_ci_job = Jobs {
            needs: None,
            ..needed()
        };
        assert!(evaluate(&workflow(&["a"], no_ci_job), &a, &none).is_err());
    }

    #[test]
    fn a_gated_job_outside_ci_needs_fails() {
        let jobs = Jobs {
            gated: set(&["a", "loose"]),
            ..needed()
        };
        let text = failure(&workflow(&["a"], jobs), &["a"], &[]);
        assert!(text.contains("does not need:\n  loose"), "{text}");
    }

    #[test]
    fn a_publishing_job_is_outside_ci_needs_and_its_faults_fail() {
        let jobs = Jobs {
            gated: set(&["a", "last"]),
            ..needed()
        };
        let mut workflow = Workflow {
            publishing: Publishing {
                jobs: set(&["last"]),
                wrong: Vec::new(),
            },
            ..workflow(&["a", "publish:image"], jobs)
        };
        let report = |workflow: &Workflow| evaluate(workflow, &set(&["a"]), &set(&[]));
        assert!(report(&workflow).is_ok_and(|r| r.ok()));
        workflow.publishing.wrong = vec!["last: does not need `ci`".to_owned()];
        assert!(report(&workflow).is_ok_and(|r| !r.ok()));
    }

    #[test]
    fn a_needed_job_whose_result_is_not_checked_fails() {
        let jobs = Jobs {
            needs: Some(set(&["a", "forgotten"])),
            ..needed()
        };
        let text = failure(&workflow(&["a"], jobs), &["a"], &[]);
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
        let text = failure(&workflow(&["a"], jobs), &["a"], &[]);
        assert!(text.contains("line 9: continue-on-error: true"), "{text}");
    }

    #[test]
    fn a_loose_step_fails() {
        let workflow = Workflow {
            loose: vec!["line 9: run: mise run a || true".to_owned()],
            ..workflow(&["a"], needed())
        };
        let text = failure(&workflow, &["a"], &[]);
        assert!(text.contains("line 9: run: mise run a || true"), "{text}");
    }

    #[test]
    fn a_workflow_in_the_wrong_place_fails() {
        let listed = [
            ".gitea/actionlint.yaml",
            ".gitea/workflows/ci.yaml",
            ".gitea/workflows/extra.yml",
            ".github/workflows/ci.yml",
            ".github/workflows/old.yaml",
            "docs/.github/workflows/example.yml",
        ]
        .map(str::to_owned);
        let misplaced = misplaced_workflows(&listed);
        assert_eq!(misplaced, listed[2..5]);

        let workflow = Workflow {
            misplaced,
            ..workflow(&["a"], needed())
        };
        let text = failure(&workflow, &["a"], &[]);
        assert!(text.contains("  .github/workflows/ci.yml"), "{text}");
    }

    #[test]
    fn the_real_workflow_needs_and_checks_every_gated_job() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let workflow = read_workflow(&root).unwrap_or_else(|e| panic!("{e}"));
        let jobs = workflow.jobs;
        assert!(!jobs.gated.is_empty(), "{jobs:?}");
        let needs = jobs.needs.clone().unwrap_or_default();
        let publishing = workflow.publishing;
        assert!(!publishing.jobs.is_empty());
        assert_eq!(publishing.wrong, Vec::<String>::new());
        assert_eq!(&jobs.gated - &needs, publishing.jobs, "{jobs:?}");
        assert_eq!(jobs.checked, needs, "{jobs:?}");
        assert!(jobs.continue_on_error.is_empty(), "{jobs:?}");
        assert_eq!(workflow.misplaced, Vec::<String>::new());
        assert_eq!(workflow.loose, Vec::<String>::new());
    }
}

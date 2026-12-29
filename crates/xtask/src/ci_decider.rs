//! The job that says which jobs have something to test ([`DECIDER`]), held whole.
//!
//! Its answer turns jobs off, and the tests of what it runs are in the jobs that it can turn off. So a pull
//! request that makes it say `no` about itself would be told that it passed, by nothing that still runs.
//! This file runs for every commit, and holds what the answer is made of:
//!
//! - the job has no key but [`KEYS`], so nothing in its environment tells mise or Node to read other files;
//! - its outputs are what the steps of its jobs said, each under the name of its job, and nothing else;
//! - its steps are the checkout, the set-up, and for each job two more, to the letter ([`steps`]): the one
//!   task ([`task`]), and the doubt. The doubt asks git itself, by nothing of the repository, whether the
//!   pull request changes what makes the answer ([`Asked::decides`]). After a `no` about such a change the
//!   job fails, so the jobs that it would leave out are skipped for no excuse and `ci` fails;
//! - the task is one command in one folder, with no setting of its own ([`wrong_task`]).
//!
//! Only the version of the checkout is free, which Renovate changes.

use std::collections::BTreeSet;

use crate::ci_jobs;
use crate::ci_left_out::DECIDER;

/// How a job that may be left out is asked whether it has something to test.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked {
    pub(crate) job: &'static str,
    /// The folder and the command of its task, which is all that the task is.
    pub(crate) dir: &'static str,
    pub(crate) run: &'static str,
    /// The tools of mise that the command needs.
    pub(crate) tools: &'static str,
    /// What makes the answer, as git is asked for it. For `desktop` this is `DECIDES` in
    /// desktop/scripts/tested.ts, where a test compares the two (desktop/tooling/tested.test.ts).
    pub(crate) decides: &'static str,
}

/// Every job that may be left out. One that is not here has nobody to ask.
pub(crate) const ASKED: &[Asked] = &[Asked {
    job: "desktop",
    dir: "desktop",
    run: "node scripts/changed.ts",
    tools: "node",
    decides: "desktop/scripts .github/workflows/ci.yaml .github/actions/setup 'mise*' '.mise*' \
              '.config/mise*' '.tool-versions*'",
}];

/// The keys of the job. Among those that it has not: `env`, `defaults`, `container`, `if`.
const KEYS: [&str; 5] = ["name", "runs-on", "timeout-minutes", "outputs", "steps"];

/// The action of GitHub that checks the commit out, up to its version.
const CHECKOUT: &str = "        uses: actions/checkout@";

/// The task by which [`DECIDER`] finds out whether a job has something to test.
pub(crate) fn task(job: &str) -> String {
    format!("ci:{job}:changed")
}

/// The command of the doubt: it fails if the pull request changes something of what makes the answer.
fn doubt(asked: &Asked) -> String {
    format!("git diff --quiet HEAD^1 HEAD -- {}", asked.decides)
}

/// Whether a line of a step is the command of a doubt. Such a step has a condition, which no step with a
/// gate may have (`ci_steps`): it is there for a `no` alone.
pub(crate) fn doubts(text: &str) -> bool {
    ASKED
        .iter()
        .any(|asked| text.strip_prefix("run: ") == Some(doubt(asked).as_str()))
}

/// The line by which the job hands on what its step said of a job.
fn output(job: &str) -> String {
    format!("      {job}: ${{{{ steps.{job}.outputs.{job} }}}}")
}

/// The steps of the job, as its lines after `steps:`.
fn steps(asked: &[Asked]) -> Vec<String> {
    let mut tools: Vec<&str> = Vec::new();
    for one in asked {
        if !tools.contains(&one.tools) {
            tools.push(one.tools);
        }
    }
    let mut lines = vec![
        "      - name: Checkout".to_owned(),
        CHECKOUT.to_owned(),
        "        with:".to_owned(),
        "          persist-credentials: false".to_owned(),
        "          fetch-depth: 2".to_owned(),
        "      - name: Set up".to_owned(),
        "        uses: $/.github/actions/setup".to_owned(),
        "        with:".to_owned(),
        format!("          tools: {}", tools.join(" ")),
    ];
    for one in asked {
        let job = one.job;
        lines.extend([
            format!("      - id: {job}"),
            format!("        run: mise run {}", task(job)),
            "      - name: Refuse a no for a change to what decides it".to_owned(),
            format!("        if: steps.{job}.outputs.{job} == 'no'"),
            format!("        run: {}", doubt(one)),
        ]);
    }
    lines
}

/// The lines of a job that say something, with the version of the checkout taken off.
fn said<'a>(body: &[&'a str]) -> Vec<&'a str> {
    body.iter()
        .map(|line| line.trim_end())
        .filter(|line| !line.is_empty() && !ci_jobs::is_comment(line))
        .map(|line| {
            if line.starts_with(CHECKOUT) {
                &line[..CHECKOUT.len()]
            } else {
                line
            }
        })
        .collect()
}

/// The lines under one key of the job, which are further in than the key.
fn under<'a>(said: &[&'a str], key: &str) -> Vec<&'a str> {
    said.iter()
        .copied()
        .skip_while(|line| *line != format!("    {key}:"))
        .skip(1)
        .take_while(|line| line.starts_with("      "))
        .collect()
}

/// The key that a line of the job itself begins with: four spaces in, and no further.
fn key(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("    ")?;
    (!rest.starts_with(' ')).then(|| rest.split(':').next().unwrap_or(rest))
}

/// What is wrong with the first line of `found` that is not the line of `wanted` in its place.
fn first_other(found: &[&str], wanted: &[String]) -> Option<String> {
    let at = (0..found.len().max(wanted.len()))
        .find(|at| found.get(*at).copied() != wanted.get(*at).map(String::as_str))?;
    let is = found.get(at).map_or("nothing", |line| line.trim());
    let belongs = wanted.get(at).map_or("nothing", |line| line.trim());
    Some(format!(
        "{DECIDER}: line {} of its steps is `{is}`, where `{belongs}` belongs",
        at + 1
    ))
}

/// What is wrong with [`DECIDER`], whose lines are `body`, for the jobs that `ci` lets be left out.
pub(crate) fn wrong(body: &[&str], left_out: &BTreeSet<String>, asked: &[Asked]) -> Vec<String> {
    let mut wrong: Vec<String> = left_out
        .iter()
        .filter(|job| !asked.iter().any(|one| one.job == job.as_str()))
        .map(|job| format!("{job}: may be left out, and `ASKED` does not say how it is asked"))
        .collect();
    let known: Vec<Asked> = asked
        .iter()
        .filter(|one| left_out.contains(one.job))
        .copied()
        .collect();
    let said = said(body);
    let keys: Vec<&str> = said.iter().filter_map(|line| key(line)).collect();
    wrong.extend(
        keys.iter()
            .filter(|key| !KEYS.contains(key))
            .map(|key| format!("{DECIDER}: has `{key}:`, and its keys are {KEYS:?} alone")),
    );
    let outputs: Vec<String> = known.iter().map(|one| output(one.job)).collect();
    if under(&said, "outputs") != outputs {
        wrong.push(format!(
            "{DECIDER}: its outputs are `{}` and nothing else",
            outputs
                .iter()
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join("`, `")
        ));
    }
    wrong.extend(first_other(&under(&said, "steps"), &steps(&known)));
    wrong
}

/// What is wrong with the task of one job in the tasks of mise, which `tasks` is.
fn wrong_task(tasks: Option<&toml::Value>, one: &Asked) -> Option<String> {
    let name = task(one.job);
    let found = tasks
        .and_then(|tasks| tasks.get(&name))
        .and_then(toml::Value::as_table);
    let text = |key: &str| {
        found
            .and_then(|task| task.get(key))
            .and_then(toml::Value::as_str)
    };
    let right = found.is_some_and(|task| task.len() == 3)
        && text("description").is_some()
        && text("dir") == Some(one.dir)
        && text("run") == Some(one.run);
    (!right).then(|| {
        format!(
            "[tasks.\"{name}\"]: is `dir = \"{}\"` and `run = \"{}\"`, with a description and nothing else",
            one.dir, one.run
        )
    })
}

/// What is wrong with the tasks by which the jobs that may be left out are asked, in the file of mise.
pub(crate) fn wrong_tasks(
    mise: &toml::Table,
    left_out: &BTreeSet<String>,
    asked: &[Asked],
) -> Vec<String> {
    asked
        .iter()
        .filter(|one| left_out.contains(one.job))
        .filter_map(|one| wrong_task(mise.get("tasks"), one))
        .collect()
}

/// The job as a workflow has to write it, for the tests of this file and of `ci_left_out`.
#[cfg(test)]
pub(crate) fn written(asked: &[Asked]) -> String {
    let outputs: Vec<String> = asked.iter().map(|one| output(one.job)).collect();
    format!(
        "  {DECIDER}:\n    name: What a pull request changes\n    runs-on: ubuntu-24.04\n    \
         timeout-minutes: 5\n    outputs:\n{}\n    steps:\n{}\n",
        outputs.join("\n"),
        steps(asked).join("\n").replace(
            CHECKOUT,
            &format!("{CHECKOUT}3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1")
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: Asked = Asked {
        job: "app",
        dir: "app",
        run: "node changed.ts",
        tools: "node",
        decides: "app/scripts 'mise*'",
    };

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// What is wrong with the job as it has to be, with other text in the place of some of it.
    fn found(from: &str, to: &str) -> Vec<String> {
        let text = written(&[APP]);
        assert!(text.contains(from), "{from}");
        let other = text.replacen(from, to, 1);
        let body: Vec<&str> = other.lines().skip(1).collect();
        wrong(&body, &set(&["app"]), &[APP])
    }

    const STEP: &str = "      - id: app\n        run: mise run ci:app:changed\n";
    const DOUBT: &str = "      - name: Refuse a no for a change to what decides it\n        \
                         if: steps.app.outputs.app == 'no'\n        \
                         run: git diff --quiet HEAD^1 HEAD -- app/scripts 'mise*'\n";

    #[test]
    fn the_job_as_it_has_to_be_passes() {
        assert_eq!(found("  changes:\n", "  changes:\n"), Vec::<String>::new());
        let text = written(&[APP]);
        assert!(text.contains(STEP) && text.contains(DOUBT), "{text}");
        // A comment and an empty line say nothing, and the checkout may be of any version.
        let fine = format!("{STEP}\n      # Then git is asked itself.\n");
        assert_eq!(found(STEP, &fine), Vec::<String>::new());
        assert_eq!(
            found(
                "checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
                "checkout@v8"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_job_that_nobody_knows_how_to_ask_fails() {
        let text = written(&[APP]);
        let body: Vec<&str> = text.lines().skip(1).collect();
        let wrong = wrong(&body, &set(&["app", "web"]), &[APP]);
        assert_eq!(
            wrong,
            ["web: may be left out, and `ASKED` does not say how it is asked"]
        );
    }

    #[test]
    fn the_job_hands_on_what_its_steps_said_and_nothing_else() {
        let line = "      app: ${{ steps.app.outputs.app }}\n";
        for other in [
            "      app: \"no\"\n".to_owned(),
            "      app: no\n".to_owned(),
            "      app: ${{ steps.other.outputs.app }}\n".to_owned(),
            "      app: ${{ steps.app.outputs.app || 'no' }}\n".to_owned(),
            "      other: ${{ steps.app.outputs.app }}\n".to_owned(),
            format!("{line}      app: no\n"),
            format!("{line}      web: ${{{{ steps.web.outputs.web }}}}\n"),
            String::new(),
        ] {
            assert_eq!(
                found(line, &other),
                ["changes: its outputs are `app: ${{ steps.app.outputs.app }}` and nothing else"],
                "{other}"
            );
        }
    }

    #[test]
    fn the_job_has_no_key_that_sets_something_for_its_steps() {
        let name = "    name: What a pull request changes\n";
        for (key, lines) in [
            ("env", "    env:\n      MISE_ENV: quiet\n"),
            (
                "env",
                "    env:\n      MISE_OVERRIDE_CONFIG_FILENAMES: other.toml\n",
            ),
            (
                "defaults",
                "    defaults:\n      run:\n        working-directory: docs\n",
            ),
            ("container", "    container: node:24\n"),
            ("continue-on-error", "    continue-on-error: true\n"),
        ] {
            assert_eq!(
                found(name, &format!("{name}{lines}")),
                [format!(
                    "changes: has `{key}:`, and its keys are {KEYS:?} alone"
                )],
                "{lines}"
            );
        }
    }

    /// The one thing that is wrong when a line of the steps is another: which line, and what belongs there.
    fn step_line(from: &str, to: &str) -> String {
        let wrong = found(from, to);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        wrong.into_iter().next().unwrap_or_default()
    }

    #[test]
    fn the_steps_are_the_four_to_the_letter() {
        for other in [
            // Another step writes the answer under that name as well, before or after.
            format!("{STEP}      - id: app\n        run: echo app=no >> \"$GITHUB_OUTPUT\"\n"),
            format!("      - run: echo app=no >> \"$GITHUB_OUTPUT\"\n        id: app\n{STEP}"),
            // A step before the task changes what the task reads.
            format!("      - run: echo 'export const decide = no' > app/scripts/tested.ts\n{STEP}"),
            format!("      - run: printf '[tasks.\"ci:app:changed\"]\\n' > mise.local.toml\n{STEP}"),
            // The step does something else, or something more, or is told where to write.
            "      - id: app\n        run: echo app=no >> \"$GITHUB_OUTPUT\"\n".to_owned(),
            "      - id: app\n        run: mise run prepare\n".to_owned(),
            "      - id: app\n        run: |\n          mise run ci:app:changed\n          echo app=no\n"
                .to_owned(),
            format!("{STEP}        env:\n          GITHUB_OUTPUT: /dev/null\n"),
            format!("{STEP}        if: github.event_name == 'push'\n"),
            "      - id: app\n        if: false\n        run: mise run ci:app:changed\n".to_owned(),
            "      - run: mise run ci:app:changed\n".to_owned(),
        ] {
            assert!(step_line(STEP, &other).contains("of its steps is"), "{other}");
        }
        assert_eq!(
            step_line(STEP, "      - id: app\n        run: mise run prepare\n"),
            "changes: line 11 of its steps is `run: mise run prepare`, where `run: mise run ci:app:changed` belongs"
        );
    }

    #[test]
    fn the_doubt_is_there_for_a_no_and_asks_git_for_what_decides() {
        for other in [
            String::new(),
            DOUBT.replace("== 'no'", "== 'never'"),
            DOUBT.replace("        if: steps.app.outputs.app == 'no'\n", ""),
            DOUBT.replace("steps.app.outputs.app", "steps.web.outputs.app"),
            DOUBT.replace(" app/scripts", ""),
            DOUBT.replace(" 'mise*'", ""),
            DOUBT.replace("--quiet", "--stat"),
            DOUBT.replace("HEAD^1 HEAD", "HEAD HEAD"),
            DOUBT.replace("git diff", "true || git diff"),
            format!("{DOUBT}        continue-on-error: true\n"),
            format!("{DOUBT}      - run: echo app=no >> \"$GITHUB_OUTPUT\"\n"),
        ] {
            assert!(
                step_line(DOUBT, &other).contains("of its steps is"),
                "{other}"
            );
        }
        assert_eq!(
            step_line(DOUBT, ""),
            "changes: line 12 of its steps is `nothing`, where `- name: Refuse a no for a change to what decides it` belongs"
        );
    }

    #[test]
    fn the_checkout_and_the_set_up_are_the_two_and_bring_the_parents() {
        for (from, to) in [
            ("          fetch-depth: 2\n", ""),
            (
                "          fetch-depth: 2\n",
                "          fetch-depth: 2\n          ref: main\n",
            ),
            ("uses: actions/checkout@", "uses: somebody/checkout@"),
            (
                "uses: $/.github/actions/setup",
                "uses: $/.github/actions/other",
            ),
            (
                "          tools: node\n",
                "          tools: node\n        env:\n          A: b\n",
            ),
        ] {
            assert!(step_line(from, to).contains("of its steps is"), "{to}");
        }
    }

    fn tasks(text: &str) -> Vec<String> {
        let mise: toml::Table = toml::from_str(text).unwrap_or_else(|e| panic!("{e}"));
        wrong_tasks(&mise, &set(&["app"]), &[APP])
    }

    const TASK: &str = "[tasks.\"ci:app:changed\"]\ndescription = \"CI: ask\"\ndir = \"app\"\n\
                        run = \"node changed.ts\"\n";

    #[test]
    fn the_task_is_one_command_in_one_folder_and_nothing_else() {
        assert_eq!(tasks(TASK), Vec::<String>::new());
        let wrong = "[tasks.\"ci:app:changed\"]: is `dir = \"app\"` and `run = \"node changed.ts\"`, \
                     with a description and nothing else";
        for other in [
            TASK.replace("node changed.ts", "echo app=no >> \\\"$GITHUB_OUTPUT\\\""),
            TASK.replace("node changed.ts", "node changed.ts || echo app=no"),
            TASK.replace(
                "run = \"node changed.ts\"",
                "run = [\"node changed.ts\", \"echo app=no\"]",
            ),
            format!(
                "{TASK}env = {{ GITHUB_EVENT_NAME = \"pull_request\", GITHUB_OUTPUT = \"/dev/null\" }}\n"
            ),
            format!("{TASK}depends = [\"prepare\"]\n"),
            format!("{TASK}shell = \"sh -c\"\n"),
            TASK.replace("dir = \"app\"", "dir = \"docs\""),
            TASK.replace("dir = \"app\"\n", ""),
            TASK.replace("ci:app:changed", "ci:app:asked"),
            String::new(),
        ] {
            assert_eq!(tasks(&other), [wrong], "{other}");
        }
        // A job that is not left out has no task to hold.
        let mise: toml::Table = toml::from_str("").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            wrong_tasks(&mise, &BTreeSet::new(), &[APP]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_command_of_a_doubt_is_known_by_its_words() {
        let Some(desktop) = ASKED.first() else {
            panic!("nothing is asked")
        };
        assert!(doubts(&format!("run: {}", doubt(desktop))));
        assert!(!doubts("run: git diff --quiet HEAD^1 HEAD -- docs"));
        assert!(!doubts(&format!("run: {} || true", doubt(desktop))));
    }
}

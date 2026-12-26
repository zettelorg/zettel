//! The form of the CI workflow's steps. A gate counts only when its failure is the step's failure and
//! the step always runs, so everything that could undo either is refused:
//!
//! - a task is run as `run: mise run <task>` and nothing else. `mise run x || true`, a second command
//!   or a script around it can lose the exit status;
//! - a step has no `if:`, which could be false for good. Only `if: always()` on a set-up task is
//!   allowed, because the statistics are wanted after a failure too;
//! - nothing sets `shell:`, which decides what a failing command does.

use std::collections::BTreeSet;

const RUN: &str = "run: mise run ";

/// A step's key, with the 1-based number of its line.
#[derive(Debug, Clone, Copy)]
struct Key<'a> {
    line: usize,
    text: &'a str,
}

/// What matters of one step.
#[derive(Debug, Default)]
struct Step<'a> {
    /// The column of its `- `. Its keys are further in.
    indent: usize,
    condition: Option<Key<'a>>,
    task: Option<&'a str>,
}

impl Step<'_> {
    /// The step's `if:`, unless it is `always()` on a set-up task.
    fn refused_condition(&self, setup: &BTreeSet<String>) -> Option<String> {
        let condition = self.condition?;
        let for_setup = self.task.is_some_and(|task| setup.contains(task));
        let allowed = condition.text == "if: always()" && for_setup;
        (!allowed).then(|| shown(condition))
    }
}

fn shown(key: Key<'_>) -> String {
    format!("line {}: {}", key.line, key.text)
}

/// The task of a line that is exactly `run: mise run <task>`.
fn exact_task(text: &str) -> Option<&str> {
    text.strip_prefix(RUN)
        .filter(|task| !task.is_empty() && task.chars().all(crate::ci_parity::is_task_char))
}

/// The name of a `key: value` line, without quotes.
fn key_name(text: &str) -> Option<&str> {
    let (name, _) = text.split_once(':')?;
    Some(name.trim().trim_matches(|c| c == '"' || c == '\''))
}

/// Whether the line itself breaks a rule, whatever step it is in.
fn refused_line(text: &str) -> bool {
    key_name(text) == Some("shell") || (text.contains("mise run ") && exact_task(text).is_none())
}

/// Goes through the lines of a workflow, one step at a time.
#[derive(Debug)]
struct Reader<'a> {
    setup: &'a BTreeSet<String>,
    step: Option<Step<'a>>,
    found: Vec<String>,
}

impl<'a> Reader<'a> {
    /// Ends the open step, if any, and judges its `if:`.
    fn close(&mut self) {
        let setup = self.setup;
        let refused = self
            .step
            .take()
            .and_then(|step| step.refused_condition(setup));
        self.found.extend(refused);
    }

    /// A line further out than the open step's keys ends it, and a list item starts one.
    fn place(&mut self, indent: usize, is_item: bool) {
        if self.step.as_ref().is_some_and(|open| indent <= open.indent) {
            self.close();
        }
        if is_item && self.step.is_none() {
            self.step = Some(Step {
                indent,
                ..Step::default()
            });
        }
    }

    fn read(&mut self, key: Key<'a>) {
        if refused_line(key.text) {
            self.found.push(shown(key));
        }
        if let Some(open) = &mut self.step {
            open.task = open.task.or(exact_task(key.text));
            if key_name(key.text) == Some("if") {
                open.condition = Some(key);
            }
        }
    }
}

/// Every line of the workflow that lets a gate fail unseen, or not run, as `line N: <text>`.
pub(crate) fn loose(text: &str, setup: &BTreeSet<String>) -> Vec<String> {
    let mut reader = Reader {
        setup,
        step: None,
        found: Vec::new(),
    };
    for (at, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let item = trimmed.strip_prefix("- ");
        reader.place(line.len() - line.trim_start().len(), item.is_some());
        reader.read(Key {
            line: at + 1,
            text: item.unwrap_or(trimmed).trim_start(),
        });
    }
    reader.close();
    reader.found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loose lines of a workflow with these steps, where `ci:stats` is the only set-up task.
    fn loose_in(steps: &str) -> Vec<String> {
        let text =
            format!("jobs:\n  a:\n    needs:\n      - b\n    if: always()\n    steps:\n{steps}");
        loose(&text, &BTreeSet::from(["ci:stats".to_owned()]))
    }

    #[test]
    fn the_plain_form_passes() {
        let steps = "      - uses: actions/checkout@v7\n        with:\n          ref: x\n\
                     \x20     - run: mise run lint:ui\n        env:\n          A: b\n\
                     \x20     # - run: mise run x || true\n\
                     \x20     - if: always()\n        run: mise run ci:stats\n\
                     \x20     - run: mise run ci:stats\n        if: always()\n\
                     \x20     - run: |\n          if [ \"$r\" != ok ]; then\n            exit 1\n          fi\n";
        assert_eq!(loose_in(steps), Vec::<String>::new());
    }

    #[test]
    fn a_task_run_in_any_other_form_fails() {
        for run in [
            "run: mise run x || true",
            "run: mise run x; true",
            "run: mise run x && echo done",
            "run: mise run x | tee log",
            "run: mise run x # why not",
            "run: \"mise run x\"",
            "run: set +e; mise run x",
            "run: mise run  x",
            "run: mise run ",
        ] {
            let found = loose_in(&format!("      - {run}\n"));
            // The last case is no task at all, and `ci_parity` misses it on the other side.
            let want = if run.ends_with("run ") { 0 } else { 1 };
            assert_eq!(found.len(), want, "{run}: {found:?}");
        }
        let block = "      - run: |\n          mise run x\n          true\n";
        assert_eq!(loose_in(block), ["line 8: mise run x"]);
    }

    #[test]
    fn a_condition_fails_unless_it_is_always_on_a_setup_task() {
        let cases = [
            ("      - if: false\n        run: mise run x\n", 1),
            ("      - run: mise run x\n        if: always()\n", 1),
            ("      - run: mise run x\n        \"if\": false\n", 1),
            ("      - if: failure()\n        run: mise run ci:stats\n", 1),
            ("      - if: always()\n        uses: some/action@v1\n", 1),
            ("      - if: always()\n        run: mise run ci:stats\n", 0),
            (
                "      - if: false\n        run: mise run x\n      - run: mise run y\n",
                1,
            ),
        ];
        for (steps, want) in cases {
            let found = loose_in(steps);
            assert_eq!(found.len(), want, "{steps}: {found:?}");
        }
    }

    #[test]
    fn a_shell_of_its_own_fails_at_any_level() {
        let step = "      - run: mise run x\n        shell: bash -c '{0} || true'\n";
        assert_eq!(loose_in(step), ["line 8: shell: bash -c '{0} || true'"]);
        let defaults = "defaults:\n  run:\n    shell: bash\njobs:\n";
        assert_eq!(loose(defaults, &BTreeSet::new()), ["line 3: shell: bash"]);
    }
}

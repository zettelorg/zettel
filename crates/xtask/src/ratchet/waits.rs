//! `ratchet waits`: a test waits for what it waits for, and not for an amount of time.
//!
//! A sleep in a test hopes that some time is enough. On a busy machine it is not, and the test fails now and
//! then; or it is far too much, and the test passes although what it looked for would still have come. So every
//! fixed wait in test code is counted, for each file, and the cap is zero.
//!
//! Counted in Rust: a call of a function named like the sleeps of tokio, of `std::thread` and of Postgres, on a
//! line that is not a comment. Counted in TypeScript and JavaScript: Playwright's wait for a time, a timer
//! that a promise waits for and that is set for longer than no time at all, and a call of the helper that
//! pauses. The deadline of a test (`test.setTimeout`) is not a wait, and neither is a timer that only runs
//! something later, which nobody waits for.
//!
//! Test code is what never ships: see [`is_test_path`], and in a Rust source file what follows
//! `#[cfg(test)]` and the `mod … {` under it.
//!
//! Two lists hold what is there (`waits_kept.rs`). [`ALLOWED`] is short: the real passing of time is what is
//! tested there, or it is the one helper that looks again after a pause.
//! [`OWED`] is what has not been turned into a wait for the thing itself yet: it only ever gets shorter. Both
//! hold exact numbers, by the rules of `frozen.rs`.
//!
//! The names are assembled with `concat!` so this file does not count itself.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use super::frozen::{Frozen, Limit, Measured, Wording, unjustified};
use super::lang::Lang;
use super::lines::{count, language_floor};
use super::waits_kept::{ALLOWED, OWED};
use crate::repo;
use crate::report::{Report, Section};

/// Where the two lists are.
const KEPT_FILE: &str = "crates/xtask/src/ratchet/waits_kept.rs";

/// Where the floors are.
const THIS_FILE: &str = "crates/xtask/src/ratchet/waits.rs";

/// The sleeps of tokio and of `std::thread`, and with the first of them `pg_` + `sleep(` in a statement.
const RUST_WAITS: &[&str] = &[concat!("sle", "ep("), concat!("sle", "ep_until(")];

/// Playwright's wait for an amount of time.
const BROWSER_WAIT: &str = concat!("waitFor", "Timeout(");

/// The timers of a script.
const TIMERS: &[&str] = &[concat!("set", "Timeout("), concat!("set", "Interval(")];

/// Where a script makes a promise, before the `(` or the `<` of what it is given. A timer that is set inside one
/// is a timer that somebody waits for.
const PROMISE: &str = "new Promise";

/// The helper of the UI's tests for a moment of real time (`web/src/test/rest.ts`).
const PAUSE: &str = concat!("pa", "use(");

/// How long a test of Playwright may take: a deadline, and no wait.
const DEADLINE: &str = concat!("test.set", "Timeout(");

/// Vacuous-pass guards, as in `lines.rs`: test files of each language. Raise as the repo grows.
const MIN_RUST: usize = 750;
const MIN_SCRIPT: usize = 550;

const WORDING: Wording = Wording {
    offender_heading: "test file(s) that wait a fixed time",
    unit: "waits",
    list: "ALLOWED or OWED",
    file: KEPT_FILE,
    fix: "Wait for the thing itself. Rust: `until`, `until_seen`, `until_equal` (zettel-test-support), \
          `TestDb::until_waiting` for somebody who waits for a lock, `TestDb::until_at_door` to act in the \
          middle of a statement, `passes` on a clock that the test has stopped. Browser: a locator or \
          `expect(…).toPass()`, a route that the test lets go, `page.clock`. vitest: `waitFor`, or fake \
          timers, and `settle` before a look at what did not happen.\ndocs/testing.md, \"How a test \
          waits\", has the reasons. Neither list is a way past this gate: ALLOWED is for a wait whose passing \
          of time is what is tested, and OWED for what was there before the gate.",
};

/// Whether a file is test code as a whole.
pub(crate) fn is_test_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    match Lang::of(path) {
        Some(Lang::Rust) => {
            let mut parts = path.split('/');
            let in_crates = parts.next() == Some("crates");
            let of_tests = parts.next().is_some_and(|krate| {
                matches!(krate, "e2e" | "test-support" | "search-eval") || krate.ends_with("-mock")
            });
            let in_folder = path
                .split('/')
                .any(|part| part == "tests" || part.ends_with("_tests"));
            in_crates
                && (of_tests
                    || in_folder
                    || name.ends_with("_tests.rs")
                    || matches!(name, "tests.rs" | "testing.rs"))
        }
        Some(Lang::Script) => {
            let stem = name.split('.').next().unwrap_or(name);
            ["web/e2e/", "web/tooling/", "web/src/test/"]
                .iter()
                .any(|folder| path.starts_with(folder))
                || path.contains("/testing/")
                || stem == "testing"
                || stem.ends_with("-testing")
                || name.contains(".test.")
                || name.contains(".spec.")
        }
        Some(Lang::Style) | None => false,
    }
}

/// The lines of a Rust file that are test code: all of them, or what follows the test module of a source file.
fn rust_test_lines<'a>(path: &str, content: &'a str) -> Vec<&'a str> {
    let lines: Vec<&str> = content.lines().collect();
    if is_test_path(path) {
        return lines;
    }
    let opens_module = |line: &str| {
        let line = line.trim_start();
        let line = line.strip_prefix("pub(crate) ").unwrap_or(line);
        line.starts_with("mod ") && line.trim_end().ends_with('{')
    };
    let begins = lines
        .windows(2)
        .position(|pair| pair[0].trim() == "#[cfg(test)]" && opens_module(pair[1]));
    begins.map_or_else(Vec::new, |at| lines[at..].to_vec())
}

fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("//") || line.starts_with('*') || line.starts_with("/*")
}

/// The fixed waits in the test code of a Rust file. Pure.
pub(crate) fn rust_waits(path: &str, content: &str) -> u64 {
    let lines = rust_test_lines(path, content);
    let code = lines.iter().filter(|line| !is_comment(line));
    let found = code.map(|line| {
        RUST_WAITS
            .iter()
            .map(|wait| line.matches(wait).count())
            .sum::<usize>()
    });
    count(found.sum())
}

/// What a call is given, from behind its `(` to the `)` that closes it, split at its commas. `None` if the call
/// does not end on this line.
fn arguments(rest: &str) -> Option<Vec<&str>> {
    let (mut depth, mut begin, mut found) = (0usize, 0usize, Vec::new());
    for (at, ch) in rest.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                found.push(rest[begin..at].trim());
                return Some(found);
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                found.push(rest[begin..at].trim());
                begin = at + 1;
            }
            _ => {}
        }
    }
    None
}

/// Whether a timer is set for no time at all: the next turn of the page, which is an order and not a wait.
fn is_a_turn(rest: &str) -> bool {
    arguments(rest).is_some_and(|given| match given.as_slice() {
        [_callback] => true,
        [_callback, time, ..] => *time == "0",
        [] => false,
    })
}

/// The timers of one line that are set for some time.
fn timers(line: &str) -> usize {
    let deadlines = line.matches(DEADLINE).count();
    let set: usize = TIMERS
        .iter()
        .map(|timer| {
            line.match_indices(timer)
                .filter(|(at, _)| !is_a_turn(&line[at + timer.len()..]))
                .count()
        })
        .sum();
    set.saturating_sub(deadlines)
}

/// The calls of one line that pause for some time. Not what declares the helper, nor the `pause` of something
/// else, which is called on it or with nothing.
fn pauses(line: &str) -> usize {
    let is_a_wait = |at: usize| {
        let before = &line[..at];
        let of_another =
            before.ends_with(|ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.');
        let given = arguments(&line[at + PAUSE.len()..]);
        let for_some_time = given.is_some_and(
            |given| matches!(given.as_slice(), [time] if !time.is_empty() && *time != "0"),
        );
        !of_another && !before.ends_with("function ") && for_some_time
    };
    line.match_indices(PAUSE)
        .filter(|(at, _)| is_a_wait(*at))
        .count()
}

/// Whether a promise is made on this line.
fn makes_a_promise(line: &str) -> bool {
    line.match_indices(PROMISE)
        .any(|(at, made)| line[at + made.len()..].starts_with(['(', '<']))
}

/// How far a line is moved in. The formatter keeps that true to how deep the line is.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The fixed waits in a script of tests. Pure.
///
/// A timer counts where a promise is being made around it, which is how a script waits for one. Such a promise
/// goes from the line that begins it to the next line that is moved in no further. A timer outside of one only
/// runs something later: the watch of the tests' timers passes them on like that, and nobody waits there.
pub(crate) fn script_waits(content: &str) -> u64 {
    let is_code = |line: &&str| !is_comment(line) && !line.trim().is_empty();
    // How far the line is moved in that begins the promise which is being made.
    let mut promised: Option<usize> = None;
    let mut found = 0;
    for line in content.lines().filter(is_code) {
        if promised.is_some_and(|begun| indent(line) <= begun) {
            promised = None;
        }
        if promised.is_none() && makes_a_promise(line) {
            promised = Some(indent(line));
        }
        let awaited = promised.map_or(0, |_| timers(line));
        found += line.matches(BROWSER_WAIT).count() + awaited + pauses(line);
    }
    count(found)
}

/// The waits of every test file, and how many files of each language were looked at.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) measured: Vec<Measured>,
    pub(crate) rust_files: usize,
    pub(crate) script_files: usize,
    pub(crate) rust_waits: u64,
    pub(crate) script_waits: u64,
}

impl Found {
    /// Takes one file in. Pure.
    pub(crate) fn add(&mut self, path: &str, content: &str) {
        match Lang::of(path) {
            Some(Lang::Rust) => {
                let waits = rust_waits(path, content);
                self.rust_files += usize::from(is_test_path(path));
                self.rust_waits += waits;
                self.measured.push(Measured::new(path, waits));
            }
            Some(Lang::Script) if is_test_path(path) => {
                let waits = script_waits(content);
                self.script_files += 1;
                self.script_waits += waits;
                self.measured.push(Measured::new(path, waits));
            }
            Some(Lang::Script | Lang::Style) | None => {}
        }
    }
}

/// One frozen number for each file: what it may keep and what it owes.
fn kept(allowed: &[Frozen], owed: &[Frozen]) -> Vec<Frozen> {
    let mut by_path: BTreeMap<&str, Frozen> = BTreeMap::new();
    for entry in allowed.iter().chain(owed) {
        by_path
            .entry(entry.key)
            .and_modify(|both| both.value += entry.value)
            .or_insert(*entry);
    }
    by_path.into_values().collect()
}

/// A path that one list names twice, or a number of zero: neither says anything.
fn misplaced(list: &[Frozen]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    list.iter()
        .filter(|entry| !seen.insert(entry.key) || entry.value == 0)
        .map(|entry| entry.key.to_owned())
        .collect()
}

/// Decides the outcome. Pure.
pub(crate) fn evaluate(
    found: &Found,
    allowed: &[Frozen],
    owed: &[Frozen],
    floors: (usize, usize),
) -> Report {
    let sum = |list: &[Frozen]| list.iter().map(|entry| entry.value).sum::<u64>();
    let mut report = Report::new(
        "ratchet waits",
        format!(
            "{} Rust and {} script test file(s): {} and {} fixed wait(s), of which {} are allowed and {} owed",
            found.rust_files,
            found.script_files,
            found.rust_waits,
            found.script_waits,
            sum(allowed),
            sum(owed),
        ),
    );
    report.push(language_floor(
        "Rust test",
        found.rust_files,
        floors.0,
        THIS_FILE,
    ));
    report.push(language_floor(
        "script test",
        found.script_files,
        floors.1,
        THIS_FILE,
    ));
    let mut without_reason = unjustified(allowed);
    without_reason.extend(unjustified(owed));
    report.push(Section::new(
        "entr(y/ies) without a reason",
        without_reason,
        "Say what the wait buys, and what it would cost to remove it.",
    ));
    let mut twice = misplaced(allowed);
    twice.extend(misplaced(owed));
    report.push(Section::new(
        "entr(y/ies) that a list has twice, or with no wait",
        twice,
        format!("One entry for a file in each list of {KEPT_FILE}, with the number of its waits."),
    ));
    Limit {
        cap: 0,
        exceptions: &kept(allowed, owed),
        wording: WORDING,
    }
    .check(&found.measured, &mut report);
    report
}

fn collect(root: &Path) -> Result<Found> {
    let mut found = Found::default();
    for path in repo::listed_files(root)? {
        if matches!(Lang::of(&path), Some(Lang::Rust | Lang::Script)) {
            let bytes = std::fs::read(root.join(&path))?;
            found.add(&path, &String::from_utf8_lossy(&bytes));
        }
    }
    Ok(found)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(
        &collect(root)?,
        ALLOWED,
        OWED,
        (MIN_RUST, MIN_SCRIPT),
    ))
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod tests;

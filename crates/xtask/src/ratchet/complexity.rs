//! `ratchet complexity`: cognitive complexity caps, measured by `arborist`.
//!
//! Two inclusive caps per language, in [`RUST`] and [`SCRIPT`]: one on each function, and one on the
//! SUM over a file's functions.
//!
//! Why arborist and not clippy's `cognitive_complexity`: clippy's number was measured to be badly
//! off (a flat `match` dispatch scores 112 in clippy and 3 in arborist; clippy's score correlates
//! with raw SLOC more than with branching). arborist parses each file with tree-sitter, so this gate
//! needs no workspace compile.
//!
//! The file set is every `crates/<name>/src/**/*.rs` and every hand-written script anywhere in the
//! git listing, discovered dynamically — a hand-maintained list drifts and silently skips new
//! crates.
//!
//! The same scan refuses source compiled from outside a crate's `src/` (`seams`): an `include!`
//! of code, or a `#[path]` module reaching out of it, would compile code this gate never measures.
//! It refuses scripts that leave the rules for `web/` in the same way (`script_seams`).
//!
//! The file cap is a SUM, so extracting a helper function in the same file does not lower it.
//! Relieving it means moving code into a sibling module.

use std::path::Path;

use anyhow::{Context as _, Result};

use super::cognitive::Scores;
use super::frozen::{Limit, Measured, Wording};
use super::lang::Lang;
use super::lines::language_floor;
use super::{cognitive_rust, cognitive_script, script_seams, seams};
use crate::repo;
use crate::report::{Report, Section};

const FILE: &str = "crates/xtask/src/ratchet/complexity.rs";

const FILE_FIX: &str = "The file cap is a SUM over the file's functions, so extracting a helper in \
     the same file does not help: move a cohesive group of functions into a sibling module.";

/// One language's caps, exceptions and scan floor.
///
/// Exception lists SHIP EMPTY. A function's key is `"path::function_name"` (when a file has several
/// functions with the same name, it gets a `#N` suffix, the 1-based order of appearance, e.g.
/// `"...rs::new#2"`); a file's key is its repo-relative path. Entry: `Frozen { key, value: <exact
/// score>, reason: "<why — more than 20 chars>" }`. Lower `value` when the score improves; delete
/// the entry when it drops under the cap.
#[derive(Debug, Clone, Copy)]
struct Gate<'a> {
    label: &'static str,
    function: Limit<'a>,
    file: Limit<'a>,
    /// Vacuous-pass guard: fewer analyzed files than this means the scan is broken. Raise as the
    /// repository grows.
    min_scanned: usize,
}

const RUST: Gate = Gate {
    label: "Rust",
    function: Limit {
        cap: 15,
        exceptions: &[],
        wording: Wording {
            offender_heading: "Rust function(s) over the cognitive-complexity cap",
            unit: "cognitive",
            list: "RUST.function.exceptions",
            file: FILE,
            fix: "Extract pure, unit-testable helpers; flatten nesting with early returns and \
                  `let ... else`; replace flag-driven branching with a match on an enum.",
        },
    },
    file: Limit {
        cap: 150,
        exceptions: &[],
        wording: Wording {
            offender_heading: "Rust file(s) over the summed cognitive-complexity cap",
            unit: "cognitive",
            list: "RUST.file.exceptions",
            file: FILE,
            fix: FILE_FIX,
        },
    },
    min_scanned: 320,
};

const SCRIPT: Gate = Gate {
    label: "TypeScript",
    function: Limit {
        cap: 15,
        exceptions: &[],
        wording: Wording {
            offender_heading: "TypeScript function(s) over the cognitive-complexity cap",
            unit: "cognitive",
            list: "SCRIPT.function.exceptions",
            file: FILE,
            fix: "In a component or a custom hook each handler and callback is capped on its own; \
                  anywhere else, closures count toward the function they are written in. Split the \
                  component, extract pure helpers to module level, and replace conditional chains \
                  with a `Record` over a union.",
        },
    },
    file: Limit {
        cap: 100,
        exceptions: &[],
        wording: Wording {
            offender_heading: "TypeScript file(s) over the summed cognitive-complexity cap",
            unit: "cognitive",
            list: "SCRIPT.file.exceptions",
            file: FILE,
            fix: FILE_FIX,
        },
    },
    min_scanned: 445,
};

/// A Rust function, a TypeScript function, a Rust file, a TypeScript file.
#[cfg(test)]
pub(super) const CAPS: [u64; 4] = [
    RUST.function.cap,
    SCRIPT.function.cap,
    RUST.file.cap,
    SCRIPT.file.cap,
];

/// The measured functions of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileMetrics {
    path: String,
    functions: Scores,
}

impl FileMetrics {
    fn total(&self) -> u64 {
        self.functions.iter().map(|(_, score)| score).sum()
    }
}

/// What one scan found in one language.
#[derive(Debug, Default)]
struct Scan {
    files: Vec<FileMetrics>,
    unparsed: Vec<String>,
}

impl Scan {
    fn add(&mut self, path: String, scores: Result<Scores>) {
        match scores {
            Ok(functions) => self.files.push(FileMetrics { path, functions }),
            Err(err) => self.unparsed.push(format!("{path}: {err}")),
        }
    }
}

/// The language `path` is measured as, or `None` when this gate does not govern it.
fn governed(path: &str) -> Option<Lang> {
    let lang = Lang::of(path)?;
    let mut parts = path.split('/');
    let inside = match lang {
        Lang::Rust => matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some("crates"), Some(name), Some("src")) if !name.is_empty()
        ),
        Lang::Script => true,
        Lang::Style => false,
    };
    inside.then_some(lang)
}

/// Stable keys for a file's functions: `path::name`, with `#N` appended when a name repeats.
fn function_keys(file: &FileMetrics) -> Vec<Measured> {
    let mut out = Vec::with_capacity(file.functions.len());
    for (index, (name, score)) in file.functions.iter().enumerate() {
        let same: Vec<usize> = file
            .functions
            .iter()
            .enumerate()
            .filter(|(_, (other, _))| other == name)
            .map(|(i, _)| i)
            .collect();
        let key = if same.len() > 1 {
            let ordinal = same.iter().position(|i| *i == index).unwrap_or(0) + 1;
            format!("{}::{name}#{ordinal}", file.path)
        } else {
            format!("{}::{name}", file.path)
        };
        out.push(Measured::new(key, *score));
    }
    out
}

/// Holds one language's scan to its gate and returns what to say if it passes. Pure.
fn evaluate(scan: &Scan, gate: &Gate, report: &mut Report) -> String {
    let functions: Vec<Measured> = scan.files.iter().flat_map(function_keys).collect();
    let totals: Vec<Measured> = scan
        .files
        .iter()
        .map(|f| Measured::new(f.path.clone(), f.total()))
        .collect();
    report.push(language_floor(
        gate.label,
        scan.files.len(),
        gate.min_scanned,
        FILE,
    ));
    report.push(Section::new(
        format!("{} file(s) that could not be parsed", gate.label),
        scan.unparsed.clone(),
        "An unparsed file is an unmeasured file. Check it compiles; if it does, the tree-sitter \
         grammar lags the language — restructure the construct or upgrade arborist-metrics.",
    ));
    gate.function.check(&functions, report);
    gate.file.check(&totals, report);
    format!(
        "{}: {} file(s), {} function(s), highest function {} of {}, highest file {} of {}",
        gate.label,
        scan.files.len(),
        functions.len(),
        highest(&functions),
        gate.function.cap,
        highest(&totals),
        gate.file.cap,
    )
}

fn highest(measured: &[Measured]) -> u64 {
    measured.iter().map(|m| m.value).max().unwrap_or(0)
}

/// Everything found: one scan per language, and the ways out of what is measured or linted.
#[derive(Debug, Default)]
struct Found {
    rust: Scan,
    script: Scan,
    escapes: Vec<String>,
    script_escapes: Vec<String>,
}

impl Found {
    /// Measures one file into the scan of its language. Pure.
    fn add(&mut self, lang: Lang, path: String, source: &str) {
        match lang {
            Lang::Rust => {
                self.escapes.extend(seams::escapes(&path, source));
                self.rust.add(path, cognitive_rust::scores(source));
            }
            Lang::Script => {
                self.script_escapes.extend(script_seams::misplaced(&path));
                let tree = cognitive_script::parse_script(&path, source);
                if let Ok(tree) = &tree {
                    self.script_escapes
                        .extend(script_seams::escapes(&path, source, tree));
                }
                let scores = tree.map(|tree| cognitive_script::scores(&path, source, &tree));
                self.script.add(path, scores);
            }
            Lang::Style => {}
        }
    }
}

fn collect(root: &Path) -> Result<Found> {
    let mut found = Found::default();
    for path in repo::listed_files(root)? {
        if let Some(lang) = governed(&path) {
            let bytes =
                std::fs::read(root.join(&path)).with_context(|| format!("cannot read `{path}`"))?;
            found.add(lang, path, &String::from_utf8_lossy(&bytes));
        }
    }
    Ok(found)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    let found = collect(root)?;
    let mut report = Report::new("ratchet complexity", String::new());
    let rust = evaluate(&found.rust, &RUST, &mut report);
    let script = evaluate(&found.script, &SCRIPT, &mut report);
    report.summary = format!("{rust}; {script}");
    report.push(seams::section(found.escapes));
    report.push(script_seams::section(found.script_escapes));
    Ok(report)
}

#[cfg(test)]
#[path = "complexity_tests.rs"]
mod tests;

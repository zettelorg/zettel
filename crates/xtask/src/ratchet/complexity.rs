//! `ratchet complexity`: cognitive complexity caps, measured by `arborist`.
//!
//! Two caps, both inclusive:
//! - per function: cognitive complexity <= [`MAX_FUNCTION`];
//! - per file: the SUM of its functions' cognitive complexity <= [`MAX_FILE`].
//!
//! Why arborist and not clippy's `cognitive_complexity`: clippy's number was measured to be badly
//! off (a flat `match` dispatch scores 112 in clippy and 3 in arborist; clippy's score correlates
//! with raw SLOC more than with branching). arborist parses each file with tree-sitter, so this gate
//! needs no workspace compile.
//!
//! The file set is every `crates/<name>/src/**/*.rs` in the git listing, discovered dynamically —
//! a hand-maintained crate list drifts and silently skips new crates.
//!
//! The same scan refuses source compiled from outside a crate's `src/` (`seams`): an `include!`
//! of code, or a `#[path]` module reaching out of it, would compile code this gate never measures.
//!
//! The file cap is a SUM, so extracting a helper function in the same file does not lower it.
//! Relieving it means moving code into a sibling module.

use std::path::Path;

use anyhow::Result;
use arborist::FileReport;

use super::frozen::{self, Frozen, Measured, Wording};
use super::lines::scan_floor;
use super::seams;
use crate::repo;
use crate::report::{Report, Section};

/// Maximum cognitive complexity of any single function. Matches `clippy.toml`.
pub(crate) const MAX_FUNCTION: u64 = 25;

/// Maximum SUM of cognitive complexity across the functions of one file.
pub(crate) const MAX_FILE: u64 = 200;

/// Vacuous-pass guard: fewer analyzed files than this means the scan is broken. Raise as the
/// workspace grows.
const MIN_SCANNED: usize = 10;

/// Functions permitted over [`MAX_FUNCTION`], frozen at their exact score (+0 tolerance).
///
/// SHIPS EMPTY. Key format: `"crates/x/src/file.rs::function_name"` (arborist reports bare
/// names; when a file has several functions with the same name, the key gets a `#N` suffix, the
/// 1-based order of appearance, e.g. `"...rs::new#2"`). Entry:
/// `Frozen { key, value: <exact score>, reason: "<why — more than 20 chars>" }`. Lower `value`
/// when the function improves; delete the entry when it drops under the cap.
const FUNCTION_EXCEPTIONS: &[Frozen] = &[];

/// Files permitted over [`MAX_FILE`], frozen at their exact summed score (+0 tolerance).
///
/// SHIPS EMPTY. Key: the repo-relative path. Same editing rules as [`FUNCTION_EXCEPTIONS`].
const FILE_EXCEPTIONS: &[Frozen] = &[];

const FILE: &str = "crates/xtask/src/ratchet/complexity.rs";

const FUNCTION_WORDING: Wording = Wording {
    offender_heading: "function(s) over the cognitive-complexity cap of 25",
    unit: "cognitive",
    list: "FUNCTION_EXCEPTIONS",
    file: FILE,
    fix: "Extract pure, unit-testable helpers; flatten nesting with early returns and `let ... else`; \
          replace flag-driven branching with a match on an enum.",
};

const FILE_WORDING: Wording = Wording {
    offender_heading: "file(s) over the summed cognitive-complexity cap of 200",
    unit: "cognitive",
    list: "FILE_EXCEPTIONS",
    file: FILE,
    fix: "The file cap is a SUM over the file's functions, so extracting a helper in the same file \
          does not help: move a cohesive group of functions into a sibling module.",
};

/// The metrics of one analyzed file, reduced to what the gate needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileMetrics {
    pub(crate) path: String,
    /// `(function name, cognitive score)` in order of appearance.
    pub(crate) functions: Vec<(String, u64)>,
}

impl FileMetrics {
    fn from_report(path: String, report: &FileReport) -> Self {
        Self {
            path,
            functions: report
                .functions
                .iter()
                .map(|f| (f.name.clone(), f.cognitive))
                .collect(),
        }
    }

    fn total(&self) -> u64 {
        self.functions.iter().map(|(_, score)| score).sum()
    }
}

/// Whether `path` is under some `crates/<name>/src/` and is Rust.
pub(crate) fn governed(path: &str) -> bool {
    let mut parts = path.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some("crates"), Some(name), Some("src")) if !name.is_empty()
    ) && repo::extension(path).as_deref() == Some("rs")
}

/// Stable keys for a file's functions: `path::name`, with `#N` appended when a name repeats.
pub(crate) fn function_keys(file: &FileMetrics) -> Vec<Measured> {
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

/// Decides the outcome. Pure.
pub(crate) fn evaluate(
    files: &[FileMetrics],
    unparsed: &[String],
    function_exceptions: &[Frozen],
    file_exceptions: &[Frozen],
    min_scanned: usize,
) -> Report {
    let functions: Vec<Measured> = files.iter().flat_map(function_keys).collect();
    let totals: Vec<Measured> = files
        .iter()
        .map(|f| Measured::new(f.path.clone(), f.total()))
        .collect();
    let mut report = Report::new(
        "ratchet complexity",
        format!(
            "{} file(s), {} function(s) analyzed; none over {MAX_FUNCTION} per function or \
             {MAX_FILE} per file",
            files.len(),
            functions.len()
        ),
    );
    report.push(scan_floor(files.len(), min_scanned, FILE));
    report.push(Section::new(
        "file(s) arborist could not parse",
        unparsed.to_vec(),
        "An unparsed file is an unmeasured file. Check it compiles; if it does, arborist's grammar \
         lags the language — restructure the construct or upgrade arborist-metrics.",
    ));
    frozen::render(
        &frozen::evaluate(&functions, function_exceptions, MAX_FUNCTION),
        &FUNCTION_WORDING,
        &mut report,
    );
    frozen::render(
        &frozen::evaluate(&totals, file_exceptions, MAX_FILE),
        &FILE_WORDING,
        &mut report,
    );
    report
}

/// What one scan found: the measured files, the unparsed ones and the seams out of `src/`.
struct Scan {
    files: Vec<FileMetrics>,
    unparsed: Vec<String>,
    escapes: Vec<String>,
}

fn collect(root: &Path) -> Result<Scan> {
    let mut scan = Scan {
        files: Vec::new(),
        unparsed: Vec::new(),
        escapes: Vec::new(),
    };
    for path in repo::listed_files(root)? {
        if !governed(&path) {
            continue;
        }
        let content = String::from_utf8_lossy(&std::fs::read(root.join(&path))?).into_owned();
        scan.escapes.extend(seams::escapes(&path, &content));
        match arborist::analyze_file(root.join(&path)) {
            Ok(report) => scan.files.push(FileMetrics::from_report(path, &report)),
            Err(err) => scan.unparsed.push(format!("{path}: {err}")),
        }
    }
    Ok(scan)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    let scan = collect(root)?;
    let mut report = evaluate(
        &scan.files,
        &scan.unparsed,
        FUNCTION_EXCEPTIONS,
        FILE_EXCEPTIONS,
        MIN_SCANNED,
    );
    report.push(seams::section(scan.escapes));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, functions: &[(&str, u64)]) -> FileMetrics {
        FileMetrics {
            path: path.to_owned(),
            functions: functions
                .iter()
                .map(|(n, s)| ((*n).to_owned(), *s))
                .collect(),
        }
    }

    #[test]
    fn exception_reasons_are_substantive() {
        assert!(frozen::unjustified(FUNCTION_EXCEPTIONS).is_empty());
        assert!(frozen::unjustified(FILE_EXCEPTIONS).is_empty());
    }

    #[test]
    fn governed_cases() {
        let cases: &[(&str, bool)] = &[
            ("crates/api/src/lib.rs", true),
            ("crates/server/src/routes/health.rs", true),
            ("crates/server/tests/it.rs", false),
            ("crates/server/build.rs", false),
            ("crates/api/src/notes.md", false),
            ("web/src/main.ts", false),
            ("other/crates/x/src/lib.rs", false),
        ];
        for (path, want) in cases {
            assert_eq!(governed(path), *want, "{path}");
        }
    }

    #[test]
    fn duplicate_names_get_ordinals() {
        let keys = function_keys(&file("a.rs", &[("new", 1), ("run", 2), ("new", 3)]));
        let names: Vec<&str> = keys.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(names, vec!["a.rs::new#1", "a.rs::run", "a.rs::new#2"]);
    }

    #[test]
    fn real_arborist_scores_a_flat_match_low() {
        let source = "fn f(x: u8) -> u8 { match x { 0 => 1, 1 => 2, 2 => 3, 3 => 4, _ => 0 } }\n\
                      fn g(a: bool, b: bool) -> u8 { if a { if b { 1 } else { 2 } } else { 3 } }\n";
        let report = arborist::analyze_source(source, arborist::Language::Rust)
            .unwrap_or_else(|err| panic!("arborist failed: {err}"));
        let metrics = FileMetrics::from_report("x.rs".to_owned(), &report);
        let scores: Vec<(&str, u64)> = metrics
            .functions
            .iter()
            .map(|(n, s)| (n.as_str(), *s))
            .collect();
        assert_eq!(scores.len(), 2, "{scores:?}");
        assert!(scores.iter().all(|(_, s)| *s <= 5), "{scores:?}");
        assert_eq!(metrics.total(), scores.iter().map(|(_, s)| s).sum::<u64>());
    }

    #[test]
    fn under_caps_passes() {
        let files = vec![file("a.rs", &[("f", 25), ("g", 25)])];
        assert!(evaluate(&files, &[], &[], &[], 1).ok());
    }

    #[test]
    fn function_over_cap_fails() {
        let files = vec![file("a.rs", &[("f", 26)])];
        let report = evaluate(&files, &[], &[], &[], 1);
        let text = report.render_failure();
        assert!(text.contains("26 cognitive  a.rs::f"), "{text}");
        assert!(text.contains("Extract pure, unit-testable helpers"));
    }

    #[test]
    fn file_sum_over_cap_fails_with_sibling_module_advice() {
        let metrics = FileMetrics {
            path: "big.rs".to_owned(),
            functions: (0..11).map(|i| (format!("f{i}"), 20)).collect(),
        };
        let report = evaluate(&[metrics], &[], &[], &[], 1);
        let text = report.render_failure();
        assert!(text.contains("220 cognitive  big.rs"), "{text}");
        assert!(text.contains("sibling module"));
    }

    #[test]
    fn frozen_function_semantics() {
        let exceptions = [
            Frozen {
                key: "a.rs::exact",
                value: 30,
                reason: "a sufficiently long justification",
            },
            Frozen {
                key: "a.rs::improved",
                value: 40,
                reason: "a sufficiently long justification",
            },
            Frozen {
                key: "a.rs::deleted",
                value: 40,
                reason: "a sufficiently long justification",
            },
        ];
        let files = vec![file("a.rs", &[("exact", 30), ("improved", 35)])];
        let report = evaluate(&files, &[], &exceptions, &[], 1);
        let text = report.render_failure();
        assert_eq!(report.problem_count(), 2, "{text}");
        assert!(text.contains("(slack)"));
        assert!(text.contains("(unknown)"));
    }

    #[test]
    fn unparsed_files_and_empty_scans_fail() {
        let report = evaluate(&[], &["crates/a/src/x.rs: boom".to_owned()], &[], &[], 1);
        let text = report.render_failure();
        assert!(text.contains("could not parse"));
        assert!(text.contains("expected at least 1"));
    }
}

//! `ratchet lines`: no hand-written source file may exceed its language's cap on physical lines
//! ([`RUST`], [`WEB`]).
//!
//! Length is not quality, but it is a proxy for how much has to be held in the head at once to
//! change a file safely. The cap is a forcing function for extraction toward pure, unit-testable
//! helpers.
//!
//! *Physical* lines (`str::lines().count()`): comments and blank lines count. A counter with no
//! comment-scrubbing states cannot have a state bug that quietly under-counts.
//!
//! The same scan also fails any governed file containing a NUL byte: git then treats it as binary,
//! and it silently drops out of every diff and review. That is never exceptable.

use std::path::Path;

use anyhow::{Context as _, Result};

use super::frozen::{Limit, Measured, Wording};
use super::lang::Lang;
use crate::repo;
use crate::report::{Report, Section};

const FILE: &str = "crates/xtask/src/ratchet/lines.rs";

/// One group of languages with a cap, exceptions and scan floor in common.
///
/// Exception lists SHIP EMPTY and should stay that way. To add an entry (only when extraction is
/// genuinely wrong), write `Frozen { key: "repo/relative/path.rs", value: <exact current line
/// count>, reason: "<why, and what would remove it — more than 20 chars>" }`. When the file
/// shrinks, lower `value` in the same commit; when it drops under the cap, delete the entry. The
/// gate fails on either being forgotten.
#[derive(Debug, Clone, Copy)]
struct Gate<'a> {
    label: &'static str,
    limit: Limit<'a>,
    /// Vacuous-pass guard: a scan that finds fewer files than this is a broken scan (wrong root,
    /// broken git listing), not a clean tree. Keep it below the real count but close enough that
    /// losing a whole crate or `web/` would trip it; raise it as the repo grows.
    min_scanned: usize,
}

const RUST: Gate = Gate {
    label: "Rust",
    limit: Limit {
        cap: 600,
        exceptions: &[],
        wording: Wording {
            offender_heading: "Rust file(s) too long",
            unit: "lines",
            list: "RUST.limit.exceptions",
            file: FILE,
            fix: "Extract pure, unit-testable helpers into a sibling module (a long test module \
                  moves to `<name>_tests.rs`) rather than adding an exception.",
        },
    },
    min_scanned: 450,
};

/// TypeScript, JavaScript and CSS.
const WEB: Gate = Gate {
    label: "web",
    limit: Limit {
        cap: 400,
        exceptions: &[],
        wording: Wording {
            offender_heading: "TypeScript, JavaScript or CSS file(s) too long",
            unit: "lines",
            list: "WEB.limit.exceptions",
            file: FILE,
            fix: "Move a component, a hook or a group of pure helpers into its own module rather \
                  than adding an exception.",
        },
    },
    min_scanned: 450,
};

/// Rust, web.
#[cfg(test)]
pub(super) const CAPS: [u64; 2] = [RUST.limit.cap, WEB.limit.cap];

/// One scanned file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileScan {
    path: String,
    lines: u64,
    /// 1-based line of the first NUL byte, if any.
    nul_at: Option<u64>,
}

/// 1-based line of the first NUL in `content`. Counts newlines before the byte, not `lines()`,
/// which would be off by one whenever the NUL is not at the start of a line.
fn nul_line(content: &str) -> Option<u64> {
    content
        .find('\0')
        .map(|offset| count(content[..offset].matches('\n').count()) + 1)
}

pub(crate) fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Measures one file's content. Pure.
fn scan_content(path: &str, content: &str) -> FileScan {
    FileScan {
        path: path.to_owned(),
        lines: count(content.lines().count()),
        nul_at: nul_line(content),
    }
}

/// Holds one group's files to its gate and returns what to say if it passes. Pure.
fn evaluate(scans: &[FileScan], gate: &Gate, report: &mut Report) -> String {
    report.push(language_floor(
        gate.label,
        scans.len(),
        gate.min_scanned,
        FILE,
    ));
    report.push(Section::new(
        format!(
            "{} file(s) contain a NUL byte, so git treats them as binary",
            gate.label
        ),
        scans
            .iter()
            .filter_map(|s| s.nul_at.map(|line| format!("line {line:>5}  {}", s.path)))
            .collect(),
        "The file still compiles, but `git diff` and pull requests show no patch, so it cannot be \
         reviewed. Remove the byte (use an escape such as `\\0` in string literals). There is no \
         exception for this.",
    ));
    let measured: Vec<Measured> = scans
        .iter()
        .map(|s| Measured::new(s.path.clone(), s.lines))
        .collect();
    gate.limit.check(&measured, report);
    format!(
        "{}: {} file(s), longest {} of {}",
        gate.label,
        scans.len(),
        measured.iter().map(|m| m.value).max().unwrap_or(0),
        gate.limit.cap
    )
}

/// A section that fails when a scan found suspiciously few files.
pub(crate) fn scan_floor(scanned: usize, min_scanned: usize, file: &str) -> Section {
    language_floor("source", scanned, min_scanned, file)
}

/// [`scan_floor`] for a scan of one language, named by `label`.
pub(crate) fn language_floor(
    label: &str,
    scanned: usize,
    min_scanned: usize,
    file: &str,
) -> Section {
    let items = if scanned < min_scanned {
        vec![format!(
            "scanned {scanned} {label} file(s), expected at least {min_scanned}"
        )]
    } else {
        Vec::new()
    };
    Section::new(
        format!("{label} scan found too few files to be trusted (vacuous-pass guard)"),
        items,
        format!(
            "Check that `git ls-files` works from the repo root and that source files are not \
             being ignored. If files were genuinely removed, lower the floor in {file} in the \
             same commit."
        ),
    )
}

/// Collects every governed file, Rust and web apart. I/O.
fn collect(root: &Path) -> Result<(Vec<FileScan>, Vec<FileScan>)> {
    let (mut rust, mut web) = (Vec::new(), Vec::new());
    for path in repo::listed_files(root)? {
        let group = match Lang::of(&path) {
            Some(Lang::Rust) => &mut rust,
            Some(Lang::Script | Lang::Style) => &mut web,
            None => continue,
        };
        let bytes =
            std::fs::read(root.join(&path)).with_context(|| format!("cannot read `{path}`"))?;
        group.push(scan_content(&path, &String::from_utf8_lossy(&bytes)));
    }
    Ok((rust, web))
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    let (rust, web) = collect(root)?;
    let mut report = Report::new("ratchet lines", String::new());
    let rust = evaluate(&rust, &RUST, &mut report);
    let web = evaluate(&web, &WEB, &mut report);
    report.summary = format!("{rust}; {web}");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ratchet::frozen::{self, Frozen};

    fn scan(path: &str, lines: u64) -> FileScan {
        FileScan {
            path: path.to_owned(),
            lines,
            nul_at: None,
        }
    }

    /// Evaluates `scans` with `gate`'s cap and a scan floor of one.
    fn check(gate: &Gate, scans: &[FileScan]) -> Report {
        let gate = Gate {
            min_scanned: 1,
            ..*gate
        };
        let mut report = Report::new("ratchet lines", "");
        evaluate(scans, &gate, &mut report);
        report
    }

    #[test]
    fn exception_reasons_are_substantive() {
        for gate in [RUST, WEB] {
            assert!(frozen::unjustified(gate.limit.exceptions).is_empty());
        }
    }

    #[test]
    fn nul_line_cases() {
        let cases: &[(&str, Option<u64>)] = &[
            ("clean\ntext\n", None),
            ("\0", Some(1)),
            ("abc\0def", Some(1)),
            ("a\nb\0", Some(2)),
            ("a\n\0", Some(2)),
            ("a\nb\nc\0\0", Some(3)),
        ];
        for (content, want) in cases {
            assert_eq!(nul_line(content), *want, "{content:?}");
        }
    }

    #[test]
    fn scan_content_counts_physical_lines() {
        let found = scan_content("a.rs", "// c\n\nfn main() {}\n");
        assert_eq!(found.lines, 3);
        assert_eq!(found.nul_at, None);
    }

    #[test]
    fn each_language_has_its_own_cap() {
        for gate in [&RUST, &WEB] {
            let cap = gate.limit.cap;
            assert!(check(gate, &[scan("a", cap)]).ok());
            let text = check(gate, &[scan("big", cap + 1)]).render_failure();
            assert!(text.contains(&format!("{} lines  big", cap + 1)), "{text}");
            assert!(text.contains("rather than adding an exception"), "{text}");
        }
    }

    #[test]
    fn too_few_files_of_either_language_fails() {
        for gate in [RUST, WEB] {
            let mut report = Report::new("ratchet lines", "");
            evaluate(&[scan("a", 1)], &gate, &mut report);
            let text = report.render_failure();
            assert!(text.contains(&format!("scanned 1 {} file(s)", gate.label)));
        }
    }

    #[test]
    fn nul_byte_fails_even_when_excepted() {
        let mut bad = scan("a.rs", 1200);
        bad.nul_at = Some(7);
        let gate = Gate {
            limit: Limit {
                exceptions: &[Frozen {
                    key: "a.rs",
                    value: 1200,
                    reason: "a perfectly long justification",
                }],
                ..RUST.limit
            },
            ..RUST
        };
        let report = check(&gate, &[bad]);
        let text = report.render_failure();
        assert!(text.contains("line     7  a.rs"), "{text}");
        assert_eq!(report.problem_count(), 1);
    }
}

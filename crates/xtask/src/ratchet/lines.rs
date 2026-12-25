//! `ratchet lines`: no governed source file may exceed [`MAX_LINES`] physical lines.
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

use super::frozen::{self, Frozen, Measured, Wording};
use super::is_generated;
use crate::repo;
use crate::report::{Report, Section};

/// Hard cap on physical lines per governed file. Inclusive.
pub(crate) const MAX_LINES: u64 = 1000;

/// Extensions governed by the cap: the ones that describe control flow or styling logic.
const SOURCE_EXTS: &[&str] = &["rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "css"];

/// Vacuous-pass guard: a scan that finds fewer governed files than this is a broken scan (wrong
/// root, broken git listing), not a clean tree. Keep it below the real count but close enough that
/// losing a whole crate or `web/` would trip it; raise it as the repo grows.
pub(crate) const MIN_SCANNED: usize = 15;

/// Files permitted to exceed [`MAX_LINES`], frozen at their current line count.
///
/// SHIPS EMPTY and should stay that way. To add an entry (only when extraction is genuinely
/// wrong), write `Frozen { key: "repo/relative/path.rs", value: <exact current line count>,
/// reason: "<why, and what would remove it — more than 20 chars>" }`. When the file shrinks, lower
/// `value` in the same commit; when it drops under the cap, delete the entry. The gate fails on
/// either being forgotten.
const EXCEPTIONS: &[Frozen] = &[];

const WORDING: Wording = Wording {
    offender_heading: "source file(s) over the 1000-line cap",
    unit: "lines",
    list: "EXCEPTIONS",
    file: "crates/xtask/src/ratchet/lines.rs",
    fix: "Extract pure, unit-testable helpers (or split the module into siblings) rather than \
          adding an exception.",
};

/// One scanned file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileScan {
    pub(crate) path: String,
    pub(crate) lines: u64,
    /// 1-based line of the first NUL byte, if any.
    pub(crate) nul_at: Option<u64>,
}

/// Whether the line cap speaks about `path`.
pub(crate) fn governed(path: &str) -> bool {
    !is_generated(path)
        && repo::extension(path).is_some_and(|ext| SOURCE_EXTS.contains(&ext.as_str()))
}

/// 1-based line of the first NUL in `content`. Counts newlines before the byte, not `lines()`,
/// which would be off by one whenever the NUL is not at the start of a line.
pub(crate) fn nul_line(content: &str) -> Option<u64> {
    content
        .find('\0')
        .map(|offset| count(content[..offset].matches('\n').count()) + 1)
}

pub(crate) fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Measures one file's content. Pure.
pub(crate) fn scan_content(path: &str, content: &str) -> FileScan {
    FileScan {
        path: path.to_owned(),
        lines: count(content.lines().count()),
        nul_at: nul_line(content),
    }
}

/// Decides the outcome. Pure: no filesystem, no git.
pub(crate) fn evaluate(scans: &[FileScan], exceptions: &[Frozen], min_scanned: usize) -> Report {
    let mut report = Report::new(
        "ratchet lines",
        format!(
            "{} source file(s) scanned, none over the {MAX_LINES}-line cap",
            scans.len()
        ),
    );
    report.push(scan_floor(scans.len(), min_scanned, WORDING.file));
    report.push(Section::new(
        "source file(s) contain a NUL byte, so git treats them as binary",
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
    frozen::render(
        &frozen::evaluate(&measured, exceptions, MAX_LINES),
        &WORDING,
        &mut report,
    );
    report
}

/// A section that fails when a scan found suspiciously few files.
pub(crate) fn scan_floor(scanned: usize, min_scanned: usize, file: &str) -> Section {
    let items = if scanned < min_scanned {
        vec![format!(
            "scanned {scanned} governed file(s), expected at least {min_scanned}"
        )]
    } else {
        Vec::new()
    };
    Section::new(
        "scan(s) found too few files to be trusted (vacuous-pass guard)",
        items,
        format!(
            "Check that `git ls-files` works from the repo root and that source files are not \
             being ignored. If files were genuinely removed, lower MIN_SCANNED in {file} in the \
             same commit."
        ),
    )
}

/// Collects every governed file. I/O.
fn collect(root: &Path) -> Result<Vec<FileScan>> {
    let mut scans = Vec::new();
    for path in repo::listed_files(root)? {
        if !governed(&path) {
            continue;
        }
        let bytes =
            std::fs::read(root.join(&path)).with_context(|| format!("cannot read `{path}`"))?;
        scans.push(scan_content(&path, &String::from_utf8_lossy(&bytes)));
    }
    Ok(scans)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(&collect(root)?, EXCEPTIONS, MIN_SCANNED))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(path: &str, lines: u64) -> FileScan {
        FileScan {
            path: path.to_owned(),
            lines,
            nul_at: None,
        }
    }

    #[test]
    fn exception_reasons_are_substantive() {
        assert!(frozen::unjustified(EXCEPTIONS).is_empty());
    }

    #[test]
    fn governed_cases() {
        let cases: &[(&str, bool)] = &[
            ("crates/api/src/lib.rs", true),
            ("web/src/App.tsx", true),
            ("web/src/index.css", true),
            ("web/vite.config.mjs", true),
            ("web/src/api/generated/Info.ts", false),
            ("README.md", false),
            ("Cargo.toml", false),
            ("web/src/Big.TS", true),
        ];
        for (path, want) in cases {
            assert_eq!(governed(path), *want, "{path}");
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
    fn clean_tree_passes() {
        let scans: Vec<FileScan> = (0..3).map(|i| scan(&format!("f{i}.rs"), 1000)).collect();
        let report = evaluate(&scans, &[], 3);
        assert!(report.ok(), "{}", report.render_failure());
    }

    #[test]
    fn too_few_files_fails() {
        let report = evaluate(&[scan("a.rs", 1)], &[], 2);
        assert!(!report.ok());
        assert!(report.render_failure().contains("expected at least 2"));
    }

    #[test]
    fn nul_byte_fails_even_when_excepted() {
        let mut bad = scan("a.rs", 1200);
        bad.nul_at = Some(7);
        let exceptions = [Frozen {
            key: "a.rs",
            value: 1200,
            reason: "a perfectly long justification",
        }];
        let report = evaluate(&[bad], &exceptions, 1);
        let text = report.render_failure();
        assert!(text.contains("line     7  a.rs"), "{text}");
        assert_eq!(report.problem_count(), 1);
    }

    #[test]
    fn over_cap_file_fails_with_extraction_advice() {
        let report = evaluate(&[scan("big.rs", 1001)], &[], 1);
        let text = report.render_failure();
        assert!(text.contains("  1001 lines  big.rs"), "{text}");
        assert!(text.contains("Extract pure, unit-testable helpers"));
    }
}

//! `ratchet sql`: runtime strings may become SQL in named files only.
//!
//! sqlx's query functions take a `&'static str` as a statement and nothing else, unless the caller
//! wraps the string in `AssertSqlSafe`, which switches that check off. Each use is therefore a
//! place where an injection is possible and a reviewer must look, so the files that may use it are
//! listed in [`ALLOWED`], and a use anywhere else fails. So does an entry whose file no longer uses
//! it.
//!
//! The scan covers every `.rs` file, tests included, and reads code only: a line that starts with
//! `//` may name the wrapper. `clippy.toml` bans the other ways to run a runtime string:
//! `QueryBuilder`, the `COPY` methods (`copy_in_raw`, `copy_out_raw`), which take a plain `&str`,
//! and leaking a `String`, `Box` or `Vec`.
//!
//! One way is left to reviewers: a string built once into a `static` `OnceLock` or `LazyLock` is a
//! `&'static str` too.
//!
//! The name is assembled with `concat!` so this file does not flag itself.

use std::path::Path;

use anyhow::Result;

use super::lines::scan_floor;
use crate::repo;
use crate::report::{Report, Section};

const WRAPPER: &str = concat!("Assert", "SqlSafe");

const THIS_FILE: &str = "crates/xtask/src/ratchet/sql.rs";

/// Vacuous-pass guard, same meaning as in `lines.rs`. Raise as the repo grows.
const MIN_SCANNED: usize = 55;

/// A file that may build SQL at run time, and why that is safe there.
#[derive(Debug, Clone, Copy)]
struct Allowed {
    path: &'static str,
    reason: &'static str,
}

/// Every file that may use the wrapper. An entry is a reviewed decision, not a way past the gate:
/// bind the value instead unless Postgres takes no parameter in that position.
const ALLOWED: &[Allowed] = &[
    Allowed {
        path: "crates/db/src/sql.rs",
        reason: "puts statements together from literals; a value only ever becomes `$n`, which a \
                 property test holds it to",
    },
    Allowed {
        path: "crates/test-support/src/template.rs",
        reason: "CREATE/ALTER/DROP DATABASE take no bind parameters; the only value formatted in is \
                 a DbName, whose characters are checked",
    },
];

/// The uses of the wrapper in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileUses {
    path: String,
    /// 1-based line numbers.
    lines: Vec<usize>,
}

/// Finds every line of code that names the wrapper. Pure.
fn scan(path: &str, content: &str) -> FileUses {
    let lines = content
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//") && line.contains(WRAPPER))
        .map(|(at, _)| at + 1)
        .collect();
    FileUses {
        path: path.to_owned(),
        lines,
    }
}

fn is_allowed(path: &str, allowed: &[Allowed]) -> bool {
    allowed.iter().any(|entry| entry.path == path)
}

fn is_used(path: &str, files: &[FileUses]) -> bool {
    files
        .iter()
        .any(|file| file.path == path && !file.lines.is_empty())
}

/// Decides the outcome. Pure.
fn evaluate(files: &[FileUses], allowed: &[Allowed], min_scanned: usize) -> Report {
    let mut report = Report::new(
        "ratchet sql",
        format!(
            "{} Rust file(s) scanned; {WRAPPER} only in the {} allowed",
            files.len(),
            allowed.len()
        ),
    );
    report.push(scan_floor(files.len(), min_scanned, THIS_FILE));
    report.push(Section::new(
        format!("use(s) of {WRAPPER} outside the allowed files"),
        files
            .iter()
            .filter(|file| !is_allowed(&file.path, allowed))
            .flat_map(|file| {
                file.lines
                    .iter()
                    .map(|line| format!("{}:{line}", file.path))
            })
            .collect(),
        "Write the statement as a string literal and pass every value with `.bind(..)`.",
    ));
    report.push(Section::new(
        format!("allowed file(s) that do not use {WRAPPER}"),
        allowed
            .iter()
            .filter(|entry| !is_used(entry.path, files))
            .map(|entry| format!("{} ({})", entry.path, entry.reason))
            .collect(),
        format!("Delete the entry from ALLOWED in {THIS_FILE}, or correct its path."),
    ));
    report
}

fn collect(root: &Path) -> Result<Vec<FileUses>> {
    repo::listed_files(root)?
        .into_iter()
        .filter(|path| repo::extension(path).as_deref() == Some("rs"))
        .map(|path| Ok(scan(&path, &repo::read(root, &path)?)))
        .collect()
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(&collect(root)?, ALLOWED, MIN_SCANNED))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HARNESS: Allowed = Allowed {
        path: "harness.rs",
        reason: "DDL takes no bind parameters",
    };

    fn wrapped(sql: &str) -> String {
        format!("fn f() {{\n    raw_sql({WRAPPER}({sql}));\n}}\n")
    }

    #[test]
    fn scan_finds_code_and_skips_comments() {
        assert_eq!(scan("a.rs", &wrapped("s")).lines, vec![2]);
        let import = format!("use sqlx::{WRAPPER} as Fine;\n");
        assert_eq!(scan("a.rs", &import).lines, vec![1]);
        let trailing = format!("query({WRAPPER}(s)) // reviewed\n");
        assert_eq!(scan("a.rs", &trailing).lines, vec![1]);
        let prose = format!("//! {WRAPPER}\n    /// {WRAPPER}\n// {WRAPPER}\n");
        assert!(scan("a.rs", &prose).lines.is_empty());
    }

    #[test]
    fn only_the_allowed_file_passes() {
        let files = [scan("harness.rs", &wrapped("s")), scan("b.rs", "fn b() {}")];
        let report = evaluate(&files, &[HARNESS], 2);
        assert!(report.ok(), "{}", report.render_failure());
    }

    #[test]
    fn a_use_elsewhere_fails_and_names_the_line() {
        let files = [
            scan("harness.rs", &wrapped("s")),
            scan("crates/db/src/pages.rs", &wrapped("format!(\"{table}\")")),
        ];
        let report = evaluate(&files, &[HARNESS], 2);
        let text = report.render_failure();
        assert_eq!(report.problem_count(), 1, "{text}");
        assert!(text.contains("  crates/db/src/pages.rs:2\n"), "{text}");
    }

    #[test]
    fn an_allowed_file_without_a_use_or_missing_fails() {
        for files in [vec![scan("harness.rs", "")], vec![scan("other.rs", "")]] {
            let report = evaluate(&files, &[HARNESS], 1);
            let text = report.render_failure();
            assert_eq!(report.problem_count(), 1, "{text}");
            assert!(text.contains("do not use"), "{text}");
        }
    }

    #[test]
    fn too_few_files_fails() {
        let files = [scan("harness.rs", &wrapped("s"))];
        assert!(!evaluate(&files, &[HARNESS], 2).ok());
    }
}

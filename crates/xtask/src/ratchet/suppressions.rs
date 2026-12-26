//! `ratchet suppressions`: the number of lint-suppression escape hatches per file may only fall.
//!
//! Counted per file:
//! - Rust (`.rs`): outer and inner `allow` / `expect` attributes, and each `allow(` / `expect(`
//!   inside a `cfg_attr(…)`, over every line it spans (a suppression applied only under a
//!   condition).
//! - TypeScript / JavaScript: `eslint-disable` (any form, including `-next-line` / `-line`),
//!   `oxlint-disable`, `@ts-ignore`, `@ts-expect-error`, `@ts-nocheck`, and comments that configure
//!   a rule for the file (`eslint` followed by rule settings).
//!
//! Every suppression is a place a lint stopped protecting the code. The cap is zero; files that
//! legitimately need some are frozen in [`BASELINE`] at their exact count, with a reason.
//!
//! NOTE: the patterns below are assembled with `concat!` so this file does not count its own
//! pattern table as suppressions. Keep it that way if you edit them.

use std::path::Path;

use anyhow::Result;

use super::frozen::{Frozen, Limit, Measured, Wording};
use super::lang::Lang;
use super::lines::{count, scan_floor};
use crate::repo;
use crate::report::Report;

/// Suppression markers in Rust sources.
const RUST_PATTERNS: &[&str] = &[
    concat!("#", "[allow("),
    concat!("#", "![allow("),
    concat!("#", "[expect("),
    concat!("#", "![expect("),
];

/// What makes a line a conditional attribute, and the lint levels counted on it.
const CFG_ATTR: &str = concat!("cfg_attr", "(");
const CFG_LEVELS: &[&str] = &[concat!("allow", "("), concat!("expect", "(")];

/// Suppression markers in TS/JS sources.
const SCRIPT_PATTERNS: &[&str] = &[
    concat!("eslint", "-disable"),
    concat!("oxlint", "-disable"),
    concat!("@ts", "-ignore"),
    concat!("@ts", "-expect-error"),
    concat!("@ts", "-nocheck"),
];

/// Vacuous-pass guard, same meaning as in `lines.rs`. Raise as the repo grows.
const MIN_SCANNED: usize = 900;

/// Files permitted to carry suppressions, frozen at their exact current count.
///
/// SHIPS EMPTY. To add one: `Frozen { key: "repo/relative/path.rs", value: <exact count>,
/// reason: "<why the lint is wrong here — more than 20 chars>" }`. Prefer the `expect` attribute
/// with a `reason = "..."` over `allow` in Rust, so a suppression that stops being needed warns.
/// Removing a suppression means lowering `value` in the same commit (or deleting the entry at 0).
const BASELINE: &[Frozen] = &[];

const WORDING: Wording = Wording {
    offender_heading: "file(s) with new lint suppressions",
    unit: "hatches",
    list: "BASELINE",
    file: "crates/xtask/src/ratchet/suppressions.rs",
    fix: "Fix the code the lint flagged instead of silencing it. If the lint is wrong, narrow the \
          suppression to one item and explain it with `reason = \"...\"`.",
};

/// The patterns that apply to `path`, or `None` when the file is not governed.
pub(crate) fn patterns_for(path: &str) -> Option<&'static [&'static str]> {
    match Lang::of(path)? {
        Lang::Rust => Some(RUST_PATTERNS),
        Lang::Script => Some(SCRIPT_PATTERNS),
        Lang::Style => None,
    }
}

/// Counts every non-overlapping occurrence of every pattern. Pure.
///
/// Patterns are chosen so none is a substring of another in the same table, so nothing is counted
/// twice (the inner-attribute forms differ from the outer ones by the `!`).
pub(crate) fn count_suppressions(content: &str, patterns: &[&str]) -> u64 {
    patterns
        .iter()
        .map(|pattern| count(content.matches(pattern).count()))
        .sum()
}

/// Every lint level ([`CFG_LEVELS`]) inside a [`CFG_ATTR`], from its `(` to the matching `)`
/// however many lines it spans (rustfmt puts a long one's level on a line of its own). Pure.
/// A nested `cfg_attr` lies inside its parent's span and is not scanned again, and the plain
/// attribute patterns never match inside one (its level follows the condition, not `#[`), so
/// nothing is counted twice.
pub(crate) fn conditional_hatches(content: &str) -> u64 {
    let mut total = 0;
    let mut rest = content;
    while let Some(start) = rest.find(CFG_ATTR) {
        let body = &rest[start + CFG_ATTR.len()..];
        let span = &body[..closing_paren(body)];
        total += count_suppressions(span, CFG_LEVELS);
        rest = &body[span.len()..];
    }
    total
}

/// The byte offset of the `)` closing a group whose `(` came just before `body`, else its
/// length (an attribute left open runs to the end of the file).
fn closing_paren(body: &str) -> usize {
    let mut depth = 0usize;
    for (at, ch) in body.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return at,
            ')' => depth -= 1,
            _ => {}
        }
    }
    body.len()
}

/// Comments that configure rules in place: `eslint`, then a rule name and a colon. ESLint reads
/// them only from block comments; a line comment written that way is counted too. Pure.
pub(crate) fn config_comments(content: &str) -> u64 {
    let opened = ["/*", "//"]
        .iter()
        .flat_map(|open| content.split(open).skip(1))
        .filter(|comment| configures_a_rule(comment))
        .count();
    count(opened)
}

/// Whether the text after a comment's opening is `eslint <rule>:`.
fn configures_a_rule(comment: &str) -> bool {
    let body = comment.trim_start_matches(|c: char| c == '*' || c.is_whitespace());
    let Some(settings) = body.strip_prefix("eslint") else {
        return false;
    };
    let rule = settings.trim_start();
    let end = rule
        .find(|c: char| !(c.is_alphanumeric() || "\"'@/_-".contains(c)))
        .unwrap_or(rule.len());
    rule.len() < settings.len() && end > 0 && rule[end..].trim_start().starts_with(':')
}

/// Every suppression in one governed file. Pure.
pub(crate) fn count_file(path: &str, content: &str, patterns: &[&str]) -> u64 {
    let in_context = match Lang::of(path) {
        Some(Lang::Rust) => conditional_hatches(content),
        Some(Lang::Script) => config_comments(content),
        Some(Lang::Style) | None => 0,
    };
    count_suppressions(content, patterns) + in_context
}

/// Decides the outcome. Pure.
pub(crate) fn evaluate(measured: &[Measured], baseline: &[Frozen], min_scanned: usize) -> Report {
    let total: u64 = measured.iter().map(|m| m.value).sum();
    let mut report = Report::new(
        "ratchet suppressions",
        format!(
            "{} file(s) scanned, {total} suppression(s), all within the baseline",
            measured.len()
        ),
    );
    report.push(scan_floor(measured.len(), min_scanned, WORDING.file));
    Limit {
        cap: 0,
        exceptions: baseline,
        wording: WORDING,
    }
    .check(measured, &mut report);
    report
}

fn collect(root: &Path) -> Result<Vec<Measured>> {
    let mut measured = Vec::new();
    for path in repo::listed_files(root)? {
        let Some(patterns) = patterns_for(&path) else {
            continue;
        };
        let bytes = std::fs::read(root.join(&path))?;
        let hits = count_file(&path, &String::from_utf8_lossy(&bytes), patterns);
        measured.push(Measured::new(path, hits));
    }
    Ok(measured)
}

pub(crate) fn run(root: &Path) -> Result<Report> {
    Ok(evaluate(&collect(root)?, BASELINE, MIN_SCANNED))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_reasons_are_substantive() {
        assert!(crate::ratchet::frozen::unjustified(BASELINE).is_empty());
    }

    #[test]
    fn patterns_for_cases() {
        assert_eq!(patterns_for("crates/a/src/lib.rs"), Some(RUST_PATTERNS));
        assert_eq!(patterns_for("web/src/App.tsx"), Some(SCRIPT_PATTERNS));
        assert_eq!(patterns_for("web/eslint.config.mjs"), Some(SCRIPT_PATTERNS));
        assert_eq!(patterns_for("web/src/api/generated/Info.ts"), None);
        assert_eq!(patterns_for("web/tool.mts"), Some(SCRIPT_PATTERNS));
        assert_eq!(patterns_for("web/src/index.css"), None);
        assert_eq!(patterns_for("README.md"), None);
    }

    #[test]
    fn rust_counting_cases() {
        let outer = concat!("#", "[allow(dead_code)]");
        let inner = concat!("#", "![allow(clippy::all)]");
        let expect = concat!("#", "[expect(unused, reason = \"x\")]");
        let inner_expect = concat!("#", "![expect(unused)]");
        let cases: Vec<(String, u64)> = vec![
            ("fn main() {}".to_owned(), 0),
            (outer.to_owned(), 1),
            (inner.to_owned(), 1),
            (format!("{outer}\n{expect}\n{inner_expect}\n{inner}"), 4),
            (format!("{outer} {outer}"), 2),
            ("#[derive(Debug)] // allow( in prose".to_owned(), 0),
        ];
        for (content, want) in cases {
            assert_eq!(
                count_suppressions(&content, RUST_PATTERNS),
                want,
                "{content}"
            );
        }
    }

    #[test]
    fn cfg_attr_counting_cases() {
        let test_only = concat!("#", "[cfg_", "attr(test, al", "low(dead_code))]");
        let both = concat!(
            "#",
            "![cfg_",
            "attr(not(test), ex",
            "pect(unused), al",
            "low(clippy::x))]"
        );
        let plain = concat!("#", "[cfg_", "attr(feature = \"x\", derive(Debug))]");
        assert_eq!(conditional_hatches(test_only), 1);
        assert_eq!(conditional_hatches(both), 2);
        assert_eq!(conditional_hatches(plain), 0);
        let file = format!("{test_only}\n{}\n", concat!("#", "[allow(x)]"));
        assert_eq!(count_file("crates/a/src/lib.rs", &file, RUST_PATTERNS), 2);
        assert_eq!(count_file("web/src/a.ts", test_only, SCRIPT_PATTERNS), 0);
    }

    #[test]
    fn cfg_attr_spanning_lines_is_counted() {
        // rustfmt's form for a long conditional attribute: the level on its own line.
        let split = concat!(
            "#",
            "[cfg_",
            "attr(\n    test,\n    al",
            "low(clippy::unwrap_used)\n)]\nfn f() {}\n"
        );
        assert_eq!(conditional_hatches(split), 1);
        let two_levels = concat!(
            "#",
            "[cfg_",
            "attr(\n    not(test),\n    ex",
            "pect(unused),\n    al",
            "low(dead_code)\n)]\n"
        );
        assert_eq!(conditional_hatches(two_levels), 2);
        // A level after the attribute closed is not the attribute's.
        let after = concat!(
            "#",
            "[cfg_",
            "attr(test, derive(Debug))]\nfn al",
            "low(x: u8) {}\n"
        );
        assert_eq!(conditional_hatches(after), 0);
        // A nested conditional is one hatch, not one per `cfg_attr`.
        let nested = concat!("#", "[cfg_", "attr(a, cfg_", "attr(b, al", "low(x)))]");
        assert_eq!(conditional_hatches(nested), 1);
    }

    #[test]
    fn a_plain_and_a_conditional_on_one_line_count_once_each() {
        let line = concat!("#", "[allow(x)] #", "[cfg_", "attr(test, al", "low(y))]");
        assert_eq!(count_file("crates/a/src/lib.rs", line, RUST_PATTERNS), 2);
    }

    #[test]
    fn script_counting_cases() {
        let cases: &[(&str, u64)] = &[
            ("const a = 1;", 0),
            ("// eslint-disable-next-line no-console", 1),
            ("/* eslint-disable */\n// eslint-disable-line", 2),
            ("// @ts-ignore\n// @ts-expect-error\n// @ts-nocheck", 3),
            ("// oxlint-disable-next-line", 1),
        ];
        for (content, want) in cases {
            assert_eq!(
                count_suppressions(content, SCRIPT_PATTERNS),
                *want,
                "{content}"
            );
        }
    }

    #[test]
    fn eslint_configuration_comments_are_counted() {
        let cases: &[(&str, u64)] = &[
            (concat!("/* esl", "int \"no-var\": \"off\" */"), 1),
            (concat!("/*esl", "int eqeqeq:0, curly: 2*/"), 1),
            (concat!("/*\n * esl", "int\n * no-var: off */"), 0),
            (
                concat!(
                    "/*\n   esl",
                    "int\n   @typescript-esl",
                    "int/no-explicit-any: off\n*/"
                ),
                1,
            ),
            (concat!("// esl", "int 'no-var': 'off'"), 1),
            (concat!("f(); /** esl", "int no-var : 0 */ g();"), 1),
            ("// eslint counts paths: see the docs", 0),
            ("import x from \"eslint/config\"; // eslint", 0),
            ("const a = { eslint: 1 };", 0),
        ];
        for (content, want) in cases {
            assert_eq!(
                count_file("web/src/a.ts", content, SCRIPT_PATTERNS),
                *want,
                "{content}"
            );
        }
    }

    #[test]
    fn clean_files_pass_and_new_suppression_fails() {
        let clean = vec![Measured::new("a.rs", 0), Measured::new("b.ts", 0)];
        assert!(evaluate(&clean, &[], 2).ok());

        let dirty = vec![Measured::new("a.rs", 2), Measured::new("b.ts", 0)];
        let report = evaluate(&dirty, &[], 2);
        let text = report.render_failure();
        assert!(text.contains("2 hatches  a.rs"), "{text}");
        assert!(text.contains("Fix the code the lint flagged"));
    }

    #[test]
    fn baseline_semantics() {
        let baseline = [
            Frozen {
                key: "exact.rs",
                value: 2,
                reason: "a sufficiently long justification",
            },
            Frozen {
                key: "cleaned.rs",
                value: 1,
                reason: "a sufficiently long justification",
            },
        ];
        let measured = vec![Measured::new("exact.rs", 2), Measured::new("cleaned.rs", 0)];
        let report = evaluate(&measured, &baseline, 1);
        let text = report.render_failure();
        assert_eq!(report.problem_count(), 1, "{text}");
        assert!(text.contains("stale"));
    }
}

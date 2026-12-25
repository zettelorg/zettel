//! The one output shape every gate in this crate produces.
//!
//! A gate collects (I/O), evaluates (pure), and returns a [`Report`]. `main` turns the report into
//! text and an exit code. Keeping rendering here means every gate explains its failures the same
//! way: a heading per failure category, the offending items, and a paragraph telling the developer
//! exactly what to do next.

use std::fmt::Write as _;

/// One failure category inside a [`Report`], e.g. "new offenders" or "stale exceptions".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// One-line description of what went wrong, without the count (the renderer adds it).
    pub(crate) heading: String,
    /// The offending items, one per line, already formatted.
    pub(crate) items: Vec<String>,
    /// What the developer should do about it. Actionable, not descriptive.
    pub(crate) advice: String,
}

impl Section {
    pub(crate) fn new(
        heading: impl Into<String>,
        items: Vec<String>,
        advice: impl Into<String>,
    ) -> Self {
        Self {
            heading: heading.into(),
            items,
            advice: advice.into(),
        }
    }
}

/// The outcome of one gate: a summary for the passing case and zero or more failure sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    /// Gate name as the developer typed it, e.g. `ratchet lines`.
    pub(crate) gate: &'static str,
    /// Printed on success only: what was checked, so a pass is not silent about its scope. Summaries
    /// assert success ("none over the cap"), so the failure verdict deliberately omits them.
    pub(crate) summary: String,
    /// Failure categories. Empty means the gate passed.
    pub(crate) sections: Vec<Section>,
}

impl Report {
    pub(crate) fn new(gate: &'static str, summary: impl Into<String>) -> Self {
        Self {
            gate,
            summary: summary.into(),
            sections: Vec::new(),
        }
    }

    /// Adds `section` only when it has items, so callers can push every category unconditionally.
    pub(crate) fn push(&mut self, section: Section) {
        if !section.items.is_empty() {
            self.sections.push(section);
        }
    }

    pub(crate) fn ok(&self) -> bool {
        self.sections.is_empty()
    }

    /// Total number of failing items across all sections.
    pub(crate) fn problem_count(&self) -> usize {
        self.sections
            .iter()
            .map(|section| section.items.len())
            .sum()
    }

    /// The success line (stdout).
    pub(crate) fn render_ok(&self) -> String {
        format!("xtask {}: ok — {}\n", self.gate, self.summary)
    }

    /// The full failure listing (stderr). Ends with a one-line verdict so the last line of a CI log
    /// says what failed.
    pub(crate) fn render_failure(&self) -> String {
        let mut out = String::new();
        for section in &self.sections {
            let _ = writeln!(out, "{} {}:", section.items.len(), section.heading);
            for item in &section.items {
                let _ = writeln!(out, "  {item}");
            }
            let _ = writeln!(out);
            for line in section.advice.lines() {
                let _ = writeln!(out, "  → {line}");
            }
            let _ = writeln!(out);
        }
        let _ = writeln!(
            out,
            "xtask {}: FAILED — {} problem(s)",
            self.gate,
            self.problem_count()
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_sections_are_dropped_and_report_passes() {
        let mut report = Report::new("demo", "3 files");
        report.push(Section::new("nothing", Vec::new(), "n/a"));
        assert!(report.ok());
        assert_eq!(report.render_ok(), "xtask demo: ok — 3 files\n");
    }

    #[test]
    fn failure_rendering_lists_items_advice_and_verdict() {
        let mut report = Report::new("demo", "3 files");
        report.push(Section::new(
            "thing(s) broke",
            vec!["a".to_owned(), "b".to_owned()],
            "fix it\nthen rerun",
        ));
        assert!(!report.ok());
        assert_eq!(report.problem_count(), 2);
        let text = report.render_failure();
        assert!(text.contains("2 thing(s) broke:\n  a\n  b\n"));
        assert!(text.contains("  → fix it\n  → then rerun\n"));
        assert!(text.ends_with("xtask demo: FAILED — 2 problem(s)\n"));
        assert!(
            !text.contains("3 files"),
            "success summary must not appear on failure"
        );
    }
}

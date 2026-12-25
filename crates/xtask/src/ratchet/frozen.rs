//! The shared forward-only ratchet policy: measured values against a cap and a frozen baseline.
//!
//! Every ratchet in this crate (lines, complexity, suppressions) reduces to the same question:
//! "for each thing measured, is its value within the cap, and if not, is it a known, frozen
//! exception that has not grown?" This module answers that once, purely, so each ratchet only
//! owns its collection step and its wording.
//!
//! Outcomes, all failures, none advisory:
//!
//! | category     | condition                                                                 |
//! |--------------|---------------------------------------------------------------------------|
//! | offender     | over the cap, not frozen                                                  |
//! | regression   | over the cap, frozen, value ABOVE the frozen number                       |
//! | slack        | over the cap, frozen, value BELOW the frozen number (update the number!)  |
//! | stale        | at or under the cap but still frozen (delete the entry)                   |
//! | unknown      | frozen key matches nothing measured (renamed, deleted, not governed)      |
//! | duplicate    | the same key frozen twice                                                 |
//! | unjustified  | a frozen entry whose reason is 20 characters or fewer                     |
//!
//! The only pass for a frozen entry is "over the cap and EXACTLY at its frozen number". Slack is a
//! failure because an entry left at the old number is headroom the code can silently grow back
//! into; stale is a failure because an entry that outlives its fix re-permits the next offender.

use std::collections::{BTreeMap, BTreeSet};

use crate::report::{Report, Section};

/// Minimum length (after trimming) of a frozen entry's reason, exclusive.
pub(crate) const MIN_REASON_CHARS: usize = 20;

/// One frozen exception: a key (usually a repo-relative path), its frozen value, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frozen {
    pub(crate) key: &'static str,
    pub(crate) value: u64,
    pub(crate) reason: &'static str,
}

/// One measurement: a key and the value measured for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Measured {
    pub(crate) key: String,
    pub(crate) value: u64,
}

impl Measured {
    pub(crate) fn new(key: impl Into<String>, value: u64) -> Self {
        Self {
            key: key.into(),
            value,
        }
    }
}

/// A measurement paired with the frozen number it was compared against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Drift {
    pub(crate) key: String,
    pub(crate) value: u64,
    pub(crate) frozen: u64,
}

/// Everything wrong, by category. See the module docs for the meaning of each.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) offenders: Vec<Measured>,
    pub(crate) regressions: Vec<Drift>,
    pub(crate) slack: Vec<Drift>,
    pub(crate) stale: Vec<Measured>,
    pub(crate) unknown: Vec<String>,
    pub(crate) duplicates: Vec<String>,
    pub(crate) unjustified: Vec<String>,
}

#[cfg(test)]
impl Outcome {
    fn ok(&self) -> bool {
        self.offenders.is_empty()
            && self.regressions.is_empty()
            && self.slack.is_empty()
            && self.stale.is_empty()
            && self.unknown.is_empty()
            && self.duplicates.is_empty()
            && self.unjustified.is_empty()
    }
}

/// Keys whose reason is too short to be a justification.
pub(crate) fn unjustified(frozen: &[Frozen]) -> Vec<String> {
    frozen
        .iter()
        .filter(|entry| entry.reason.trim().chars().count() <= MIN_REASON_CHARS)
        .map(|entry| entry.key.to_owned())
        .collect()
}

/// Applies the ratchet policy. Pure.
///
/// `measured` must cover EVERY scanned key, not only the ones over the cap — that is what makes
/// `stale` (frozen, present, compliant) distinguishable from `unknown` (frozen, absent).
fn evaluate(measured: &[Measured], frozen: &[Frozen], cap: u64) -> Outcome {
    let mut outcome = Outcome {
        unjustified: unjustified(frozen),
        ..Outcome::default()
    };
    let mut table: BTreeMap<&str, u64> = BTreeMap::new();
    for entry in frozen {
        if table.insert(entry.key, entry.value).is_some() {
            outcome.duplicates.push(entry.key.to_owned());
        }
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for item in measured {
        seen.insert(item.key.as_str());
        classify(
            item,
            table.get(item.key.as_str()).copied(),
            cap,
            &mut outcome,
        );
    }
    outcome.unknown = table
        .keys()
        .filter(|key| !seen.contains(*key))
        .map(|key| (*key).to_owned())
        .collect();
    sort(&mut outcome);
    outcome
}

fn classify(item: &Measured, frozen: Option<u64>, cap: u64, outcome: &mut Outcome) {
    let drift = |frozen| Drift {
        key: item.key.clone(),
        value: item.value,
        frozen,
    };
    match frozen {
        None if item.value > cap => outcome.offenders.push(item.clone()),
        None => {}
        Some(_) if item.value <= cap => outcome.stale.push(item.clone()),
        Some(frozen) if item.value > frozen => outcome.regressions.push(drift(frozen)),
        Some(frozen) if item.value < frozen => outcome.slack.push(drift(frozen)),
        Some(_) => {}
    }
}

fn sort(outcome: &mut Outcome) {
    // Worst first, key breaks ties so output is deterministic.
    outcome
        .offenders
        .sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.key.cmp(&b.key)));
    outcome
        .regressions
        .sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.key.cmp(&b.key)));
    outcome.slack.sort_by(|a, b| a.key.cmp(&b.key));
    outcome.stale.sort_by(|a, b| a.key.cmp(&b.key));
    outcome.duplicates.sort();
    outcome.unjustified.sort();
}

/// A cap with its frozen exceptions and the words that explain it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limit<'a> {
    /// Highest allowed value, inclusive.
    pub(crate) cap: u64,
    pub(crate) exceptions: &'a [Frozen],
    pub(crate) wording: Wording,
}

impl Limit<'_> {
    /// Holds `measured` (every scanned key, see [`evaluate`]) to this limit.
    pub(crate) fn check(&self, measured: &[Measured], report: &mut Report) {
        let outcome = evaluate(measured, self.exceptions, self.cap);
        render(&outcome, self.cap, &self.wording, report);
    }
}

/// Per-ratchet wording used to turn an [`Outcome`] into report sections.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wording {
    /// What is over, e.g. "source file(s) too long". The cap is appended when rendered.
    pub(crate) offender_heading: &'static str,
    /// Unit printed after values, e.g. "lines".
    pub(crate) unit: &'static str,
    /// Name of the const holding the frozen list, e.g. `EXCEPTIONS`.
    pub(crate) list: &'static str,
    /// Repo-relative source file holding that const.
    pub(crate) file: &'static str,
    /// How to fix a new offender without adding an exception.
    pub(crate) fix: &'static str,
}

/// Renders every non-empty category of `outcome` into `report`.
fn render(outcome: &Outcome, cap: u64, wording: &Wording, report: &mut Report) {
    let Wording {
        unit, list, file, ..
    } = *wording;
    report.push(Section::new(
        format!("{} (cap {cap})", wording.offender_heading),
        outcome
            .offenders
            .iter()
            .map(|m| format!("{:>6} {unit}  {}", m.value, m.key))
            .collect(),
        format!(
            "{}\nOnly if an exception is genuinely right: add `Frozen {{ key, value, reason }}` to \
             {list} in {file} with the exact current value and a reason longer than \
             {MIN_REASON_CHARS} characters.",
            wording.fix
        ),
    ));
    report.push(Section::new(
        "frozen entr(y/ies) grew past the frozen number (regression)",
        drift_items(&outcome.regressions, unit),
        format!(
            "Bring each back down to at most its frozen number. Do not raise the number in {list}: \
             the ratchet only moves toward the cap.\n{}",
            wording.fix
        ),
    ));
    report.push(Section::new(
        "frozen entr(y/ies) improved but the frozen number was not lowered (slack)",
        drift_items(&outcome.slack, unit),
        format!(
            "Nice work — now lock it in: in {file}, update the frozen number in {list} to the new \
             value shown above, in the same commit. Otherwise the code can grow back into the \
             headroom with this gate printing clean."
        ),
    ));
    render_bookkeeping(outcome, wording, report);
}

fn render_bookkeeping(outcome: &Outcome, wording: &Wording, report: &mut Report) {
    let Wording {
        unit, list, file, ..
    } = *wording;
    report.push(Section::new(
        "frozen entr(y/ies) now within the cap (stale)",
        outcome
            .stale
            .iter()
            .map(|m| format!("{:>6} {unit}  {}", m.value, m.key))
            .collect(),
        format!(
            "Delete these entries from {list} in {file}. An exception that outlives its fix \
             silently re-permits the next offender at that key."
        ),
    ));
    report.push(Section::new(
        "frozen entr(y/ies) match nothing that was measured (unknown)",
        outcome.unknown.clone(),
        format!(
            "The key was renamed, deleted, or is not governed by this ratchet. Delete or repoint \
             the entry in {list} ({file}); as written it protects nothing."
        ),
    ));
    report.push(Section::new(
        "key(s) frozen more than once",
        outcome.duplicates.clone(),
        format!("Keep exactly one entry per key in {list} ({file})."),
    ));
    report.push(Section::new(
        "frozen entr(y/ies) without a real reason",
        outcome.unjustified.clone(),
        format!(
            "Every entry in {list} ({file}) needs a reason longer than {MIN_REASON_CHARS} \
             characters saying why the exception is right and what would remove it."
        ),
    ));
}

fn drift_items(drifts: &[Drift], unit: &str) -> Vec<String> {
    drifts
        .iter()
        .map(|d| format!("{:>6} {unit}  {}  (frozen at {})", d.value, d.key, d.frozen))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REASON: &str = "a reason that is comfortably long enough";

    fn frozen(key: &'static str, value: u64) -> Frozen {
        Frozen {
            key,
            value,
            reason: REASON,
        }
    }

    fn keys(measured: &[Measured]) -> Vec<&str> {
        measured.iter().map(|m| m.key.as_str()).collect()
    }

    #[test]
    fn every_category_is_reached() {
        let measured = vec![
            Measured::new("ok.rs", 10),
            Measured::new("new.rs", 120),
            Measured::new("grew.rs", 130),
            Measured::new("shrank.rs", 110),
            Measured::new("exact.rs", 150),
            Measured::new("fixed.rs", 90),
        ];
        let frozen = [
            frozen("grew.rs", 125),
            frozen("shrank.rs", 115),
            frozen("exact.rs", 150),
            frozen("fixed.rs", 140),
            frozen("gone.rs", 200),
            frozen("exact.rs", 150),
            Frozen {
                key: "lazy.rs",
                value: 1,
                reason: "  because  ",
            },
        ];
        let outcome = evaluate(&measured, &frozen, 100);
        assert_eq!(keys(&outcome.offenders), vec!["new.rs"]);
        assert_eq!(
            outcome.regressions,
            vec![Drift {
                key: "grew.rs".into(),
                value: 130,
                frozen: 125
            }]
        );
        assert_eq!(
            outcome.slack,
            vec![Drift {
                key: "shrank.rs".into(),
                value: 110,
                frozen: 115
            }]
        );
        assert_eq!(keys(&outcome.stale), vec!["fixed.rs"]);
        assert_eq!(outcome.unknown, vec!["gone.rs", "lazy.rs"]);
        assert_eq!(outcome.duplicates, vec!["exact.rs"]);
        assert_eq!(outcome.unjustified, vec!["lazy.rs"]);
        assert!(!outcome.ok());
    }

    #[test]
    fn exact_frozen_value_and_under_cap_pass() {
        let measured = vec![Measured::new("a.rs", 100), Measured::new("b.rs", 150)];
        let outcome = evaluate(&measured, &[frozen("b.rs", 150)], 100);
        assert!(outcome.ok(), "{outcome:?}");
    }

    #[test]
    fn cap_is_inclusive() {
        let outcome = evaluate(&[Measured::new("a.rs", 100)], &[], 100);
        assert!(outcome.ok());
        let outcome = evaluate(&[Measured::new("a.rs", 101)], &[], 100);
        assert_eq!(keys(&outcome.offenders), vec!["a.rs"]);
    }

    #[test]
    fn zero_cap_treats_any_occurrence_as_offender() {
        let outcome = evaluate(
            &[Measured::new("a.rs", 1), Measured::new("b.rs", 0)],
            &[],
            0,
        );
        assert_eq!(keys(&outcome.offenders), vec!["a.rs"]);
    }

    #[test]
    fn offenders_are_sorted_worst_first() {
        let measured = vec![
            Measured::new("b.rs", 200),
            Measured::new("a.rs", 200),
            Measured::new("c.rs", 300),
        ];
        let outcome = evaluate(&measured, &[], 100);
        assert_eq!(keys(&outcome.offenders), vec!["c.rs", "a.rs", "b.rs"]);
    }

    #[test]
    fn render_mentions_actionable_fixes() {
        let measured = vec![
            Measured::new("new.rs", 120),
            Measured::new("shrank.rs", 110),
        ];
        let limit = Limit {
            cap: 100,
            exceptions: &[frozen("shrank.rs", 115)],
            wording: Wording {
                offender_heading: "file(s) too long",
                unit: "lines",
                list: "EXCEPTIONS",
                file: "crates/xtask/src/ratchet/lines.rs",
                fix: "Extract pure helpers.",
            },
        };
        let mut report = Report::new("ratchet demo", "2 files");
        limit.check(&measured, &mut report);
        let text = report.render_failure();
        assert!(text.contains("file(s) too long (cap 100)"), "{text}");
        assert!(text.contains("Extract pure helpers."));
        assert!(text.contains("update the frozen number in EXCEPTIONS"));
        assert!(text.contains("   110 lines  shrank.rs  (frozen at 115)"));
        assert_eq!(report.problem_count(), 2);
    }
}

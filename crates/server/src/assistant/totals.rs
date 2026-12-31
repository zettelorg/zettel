//! What rows come to together: a sum, and how many there are for each month. Nothing is asked here.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use zettel_api::{Property, PropertyKind, PropertyValue, RowGroup, RowsGroup};

use super::ask::Question;
use super::inside::{ReadRow, ReadValue};
use super::values::yes_or_no;

const WITHOUT: &str = "without a value";

/// How many months are told one by one. Of more there are the years alone.
const MONTHS: usize = 24;

/// How many decimal places are added up exactly. Whoever has more of them gets a sum that is as exact as the numbers are.
const PLACES: usize = 9;

/// A number as so many billionths, if it is that.
fn billionths(number: f64) -> Option<i128> {
    // The shortest text that means this number, which is what somebody has typed.
    let text = number.to_string();
    let (whole, parts) = text.split_once('.').unwrap_or((&text, ""));
    if parts.len() > PLACES {
        return None;
    }
    format!("{whole}{parts:0<PLACES$}").parse().ok()
}

/// Numbers that are added up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sum {
    /// `None` as soon as one of them is no whole number of billionths, or they are too large for that.
    exact: Option<i128>,
    about: f64,
    /// How many rows have a number.
    rows: usize,
}

impl Default for Sum {
    fn default() -> Self {
        Self {
            exact: Some(0),
            about: 0.0,
            rows: 0,
        }
    }
}

impl Sum {
    pub(super) fn add(&mut self, number: f64) {
        let exact = self.exact.zip(billionths(number));
        self.exact = exact.and_then(|(sum, number)| sum.checked_add(number));
        self.about += number;
        self.rows += 1;
    }

    pub(super) fn words(&self) -> String {
        let Some(sum) = self.exact else {
            return format!("about {}", self.about);
        };
        let sign = if sum < 0 { "-" } else { "" };
        let digits = format!("{:0>1$}", sum.unsigned_abs(), PLACES + 1);
        let (whole, parts) = digits.split_at(digits.len() - PLACES);
        let number = format!("{sign}{whole}.{parts}");
        number
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

/// Some of the rows.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Group {
    rows: usize,
    sum: Sum,
}

/// What was read of all rows that fit, for a sum or for counts by month.
#[derive(Debug, Default)]
pub(super) struct Totals {
    of_all: Group,
    /// By the name of the group, as [`group_name`] has it, or by year and by month.
    of_groups: BTreeMap<String, Group>,
}

/// Whether the rows have to be read for what is asked: the route adds nothing up, and has no groups by a day.
pub(super) fn are_read_for(question: &Question<'_>) -> bool {
    question.sum_of.is_some() || question.count_by.is_some_and(is_by_day)
}

pub(super) fn is_by_day(by: &Property) -> bool {
    by.kind == PropertyKind::Date
}

/// The groups that a row with this value is counted in.
fn groups_of(value: Option<ReadValue<'_>>, by: &Property) -> Vec<String> {
    match value.map(ReadValue::value) {
        Some(PropertyValue::Select { option }) => vec![option.name.as_str().to_owned()],
        Some(PropertyValue::Checkbox { ticked }) => vec![yes_or_no(*ticked).to_owned()],
        Some(PropertyValue::Date { day, .. }) => {
            let day = day.to_string();
            ["2026".len(), "2026-05".len()]
                .map(|end| day[..end].to_owned())
                .to_vec()
        }
        // One that is not ticked has no value.
        _ if by.kind == PropertyKind::Checkbox => vec![yes_or_no(false).to_owned()],
        _ => vec![WITHOUT.to_owned()],
    }
}

fn group_name(group: &RowsGroup) -> &str {
    match (group.group.group(), &group.name) {
        (RowGroup::Ticked, _) => yes_or_no(true),
        (RowGroup::Unticked, _) => yes_or_no(false),
        (RowGroup::Thing(_), Some(name)) => name,
        (RowGroup::Thing(_), None) | (RowGroup::None, _) => WITHOUT,
    }
}

impl Totals {
    pub(super) fn add(&mut self, row: ReadRow<'_>, question: &Question<'_>) {
        let number = question.sum_of.and_then(|of| row.value(of));
        let number = match number.map(ReadValue::value) {
            Some(PropertyValue::Number { number }) => Some(f64::from(*number)),
            _ => None,
        };
        let add = |group: &mut Group| {
            group.rows += 1;
            if let Some(number) = number {
                group.sum.add(number);
            }
        };
        add(&mut self.of_all);
        if let Some(by) = question.count_by {
            for group in groups_of(row.value(by), by) {
                add(self.of_groups.entry(group).or_default());
            }
        }
    }

    /// The sum over all rows. It comes first: there is room for it when there is none for the groups.
    pub(super) fn sum_in_words(&self, of: &Property) -> String {
        format!(
            "Sum of {}: {} (of the {} rows that have one)\n",
            of.name.as_str(),
            self.of_all.sum.words(),
            self.of_all.sum.rows
        )
    }

    /// If not all of `count` rows were read.
    pub(super) fn in_part(&self, count: u32) -> Option<String> {
        let read = self.of_all.rows;
        let is_all = usize::try_from(count).is_ok_and(|count| read >= count);
        (!is_all).then(|| {
            format!("This is of the first {read} rows alone, and there are {count}. Ask with a filter, for one part after the other.\n")
        })
    }
}

fn line(lines: &mut String, name: &str, rows: usize, sum: Option<Sum>) {
    let _always_fits = write!(lines, "- {name}: {rows} rows");
    if let Some(sum) = sum {
        let _always_fits = write!(lines, ", sum {}", sum.words());
    }
    lines.push('\n');
}

/// How many rows each group has, and its sum if one was asked for. The route knows the groups of options, with those that are
/// empty.
pub(super) fn groups_in_words(
    question: &Question<'_>,
    groups: &[RowsGroup],
    totals: &Totals,
) -> Option<String> {
    let by = question.count_by?;
    let mut lines = format!("By {}:\n", by.name.as_str());
    let sum = |group: &Group| question.sum_of.map(|_| group.sum);
    if is_by_day(by) {
        let all = &totals.of_groups;
        let is_month = |name: &str| name.len() == "2026-05".len();
        let months = all.keys().filter(|name| is_month(name)).count();
        let shown = all
            .iter()
            .filter(|(name, _)| months <= MONTHS || !is_month(name));
        for (name, group) in shown {
            line(&mut lines, name, group.rows, sum(group));
        }
    } else {
        for group in groups {
            let name = group_name(group);
            let of_group = totals.of_groups.get(name).copied().unwrap_or_default();
            let rows = usize::try_from(group.count).unwrap_or(usize::MAX);
            line(&mut lines, name, rows, sum(&of_group));
        }
    }
    Some(lines)
}

#[cfg(test)]
#[path = "totals_tests.rs"]
mod tests;

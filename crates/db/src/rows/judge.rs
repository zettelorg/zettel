//! Whether a row fits what a view asks of it. No input and output here.

use sqlx::types::Uuid;
use sqlx::types::time::{OffsetDateTime, UtcOffset};
use zettel_api::{Comparison, Day, Fits, PropertyKind, RowField, ShownDays};

use super::facts::{Fact, Facts};
use crate::databases::{Operand, Resolved, Subject, Test, Tests, Things};

/// Who asks, and when.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asker {
    pub(super) me: Uuid,
    pub(super) today: Day,
}

/// The day in UTC.
fn day_of(at: OffsetDateTime) -> Day {
    at.to_offset(UtcOffset::UTC).date().into()
}

/// How many of `tests` have to hold, given whether each does. Without a test, a row fits.
fn holds(fits: Fits, mut each: impl Iterator<Item = bool>, is_empty: bool) -> bool {
    match fits {
        Fits::All => each.all(|holds| holds),
        Fits::Any => is_empty || each.any(|holds| holds),
    }
}

impl Asker {
    /// Whether the row fits all that the setup asks, in the way it says.
    pub(super) fn fits(self, setup: &Resolved, row: &Facts) -> bool {
        let count = setup.tests.tests.len();
        let mut from = count;
        let alone = self.each(&setup.tests, 0, row);
        let groups = setup.groups.iter().map(|group| {
            let first = from;
            from += group.tests.len();
            let each = self.each(group, first, row).into_iter();
            holds(group.fits, each, group.tests.is_empty())
        });
        let each: Vec<bool> = alone.into_iter().chain(groups).collect();
        holds(setup.tests.fits, each.iter().copied(), each.is_empty())
    }

    /// `first` is the number of the first test, as [`Facts::hits`] has it.
    fn each(self, tests: &Tests, first: usize, row: &Facts) -> Vec<bool> {
        let tests = tests.tests.iter().enumerate();
        tests
            .map(|(at, test)| self.holds(test, first + at, row))
            .collect()
    }

    fn holds(self, test: &Test, nth: usize, row: &Facts) -> bool {
        let fact = match test.subject {
            Subject::Property(property, _) => row.of.get(&property),
            Subject::Field(_) => None,
        };
        match &test.with {
            Operand::Presence => {
                let is_filled = match test.subject {
                    Subject::Property(..) => fact.is_some(),
                    Subject::Field(RowField::Title) => !row.is_untitled,
                    Subject::Field(RowField::CreatedAt | RowField::UpdatedAt) => true,
                    Subject::Field(RowField::CreatedBy) => row.created_by.is_some(),
                };
                is_filled == (test.is == Comparison::Filled)
            }
            Operand::Text(_) => {
                let is_wanted = matches!(test.is, Comparison::Contains | Comparison::Exactly);
                row.hits.contains(&nth) == is_wanted
            }
            Operand::Ticked(ticked) => {
                (fact.is_some() == *ticked) == (test.is == Comparison::Exactly)
            }
            Operand::Number(number) => {
                let has = fact.and_then(|fact| fact.number);
                compares(has, f64::from(*number), test.is)
            }
            Operand::Days(span) => {
                let (first, last) = (span.first.on(self.today), span.last.on(self.today));
                is_on(days(test.subject, fact, row), (first, last), test.is)
            }
            Operand::Things(things) => {
                let maker = row.created_by.into_iter();
                let has_one = match test.subject {
                    Subject::Field(_) => self.has_one(things, maker),
                    Subject::Property(..) => {
                        let has = fact
                            .into_iter()
                            .flat_map(|fact| fact.things.iter().copied());
                        self.has_one(things, has)
                    }
                };
                let is_wanted = matches!(test.is, Comparison::AnyOf | Comparison::Exactly);
                has_one == is_wanted
            }
        }
    }

    fn has_one(self, wanted: &Things, mut has: impl Iterator<Item = Uuid>) -> bool {
        has.any(|id| wanted.ids.contains(&id) || (wanted.me && id == self.me))
    }
}

fn days(subject: Subject, fact: Option<&Fact>, row: &Facts) -> Option<(Day, Day)> {
    let at = match subject {
        Subject::Field(RowField::CreatedAt) => row.created_at,
        Subject::Field(RowField::UpdatedAt) => row.updated_at,
        Subject::Field(RowField::Title | RowField::CreatedBy) => return None,
        Subject::Property(..) => return fact?.days,
    };
    let day = day_of(at);
    Some((day, day))
}

/// A row without a number is not the one that is meant, and is neither above nor below it.
fn compares(has: Option<f64>, number: f64, is: Comparison) -> bool {
    let Some(has) = has else {
        return is == Comparison::Not;
    };
    match is {
        Comparison::Exactly => has.total_cmp(&number).is_eq(),
        Comparison::Not => has.total_cmp(&number).is_ne(),
        Comparison::Below => has < number,
        Comparison::AtMost => has <= number,
        Comparison::Above => has > number,
        Comparison::AtLeast => has >= number,
        Comparison::Contains
        | Comparison::Lacks
        | Comparison::Before
        | Comparison::After
        | Comparison::Within
        | Comparison::AnyOf
        | Comparison::NoneOf
        | Comparison::Empty
        | Comparison::Filled => false,
    }
}

/// Days are on each day from the first to the last, before a day if they end before it, and after one if they begin after it.
fn is_on(has: Option<(Day, Day)>, (first, last): (Day, Day), is: Comparison) -> bool {
    let Some((from, to)) = has else {
        return is == Comparison::Not;
    };
    let touches = from <= last && to >= first;
    match is {
        Comparison::Exactly | Comparison::Within => touches,
        Comparison::Not => !touches,
        Comparison::Before => to < first,
        Comparison::After => from > last,
        Comparison::Contains
        | Comparison::Lacks
        | Comparison::Below
        | Comparison::AtMost
        | Comparison::Above
        | Comparison::AtLeast
        | Comparison::AnyOf
        | Comparison::NoneOf
        | Comparison::Empty
        | Comparison::Filled => false,
    }
}

/// Whether a row is on one of the days that a calendar shows.
pub(super) fn is_shown(setup: &Resolved, shown: ShownDays, row: &Facts) -> bool {
    let has = setup.date_property.and_then(|date| row.of.get(&date)?.days);
    has.is_some_and(|(from, to)| {
        shown.from.is_none_or(|first| to >= first) && shown.to.is_none_or(|last| from <= last)
    })
}

/// Whether rows of this kind are ticked or not, and never without a value.
pub(super) fn is_tick(kind: PropertyKind) -> bool {
    kind == PropertyKind::Checkbox
}

#[cfg(test)]
#[path = "judge_tests.rs"]
mod tests;

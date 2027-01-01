//! Days in a filter: ones of the calendar, and ones that move with it.

use std::fmt;

use zettel_api::Day;

/// A day, or one so many days after today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DayRef {
    On(Day),
    FromToday(i32),
}

const TODAY: &str = "today";

/// Ten thousand days are 27 years.
const FARTHEST: i32 = 10_000;

fn read_day(text: &str) -> Option<DayRef> {
    let text = text.trim();
    let Some(rest) = text.strip_prefix(TODAY) else {
        return Day::read(text).map(DayRef::On);
    };
    if rest.is_empty() {
        return Some(DayRef::FromToday(0));
    }
    let is_signed = rest.starts_with(['+', '-']);
    let days: i32 = rest.parse().ok().filter(|_| is_signed)?;
    (-FARTHEST..=FARTHEST)
        .contains(&days)
        .then_some(DayRef::FromToday(days))
}

impl DayRef {
    /// Which day it is if this is today. At the end of the calendar it is the last one there is.
    pub(crate) fn on(self, today: Day) -> Day {
        match self {
            Self::On(day) => day,
            Self::FromToday(days) => today.plus(days).unwrap_or(today),
        }
    }
}

impl fmt::Display for DayRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::On(day) => day.fmt(f),
            Self::FromToday(0) => f.write_str(TODAY),
            Self::FromToday(days) => write!(f, "{TODAY}{days:+}"),
        }
    }
}

/// From one day to another, both of them included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) first: DayRef,
    pub(crate) last: DayRef,
}

impl Span {
    pub(crate) fn is_one_day(self) -> bool {
        self.first == self.last
    }
}

/// `2026-05-01`, `today+7`, or two of these with a `/` between them.
pub(crate) fn read_span(text: &str) -> Option<Span> {
    let (first, last) = match text.split_once('/') {
        Some((first, last)) => (read_day(first)?, read_day(last)?),
        None => {
            let day = read_day(text)?;
            (day, day)
        }
    };
    let is_backwards = match (first, last) {
        (DayRef::On(first), DayRef::On(last)) => first > last,
        (DayRef::FromToday(first), DayRef::FromToday(last)) => first > last,
        // Which of them comes first depends on the day.
        (DayRef::On(_), DayRef::FromToday(_)) | (DayRef::FromToday(_), DayRef::On(_)) => false,
    };
    (!is_backwards).then_some(Span { first, last })
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_one_day() {
            return self.first.fmt(f);
        }
        write!(f, "{}/{}", self.first, self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_can_move_with_the_calendar() {
        let today = Day::read("2026-05-10").unwrap();
        for (text, day) in [
            ("today", "2026-05-10"),
            ("today+7", "2026-05-17"),
            ("today-10", "2026-04-30"),
            ("2026-01-01", "2026-01-01"),
        ] {
            let span = read_span(text).unwrap();
            assert!(span.is_one_day());
            assert_eq!(span.to_string(), text);
            assert_eq!(span.first.on(today).to_string(), day);
        }
        let week = read_span("today/today+6").unwrap();
        assert_eq!(week.to_string(), "today/today+6");
        for wrong in [
            "",
            "tomorrow",
            "today7",
            "today+",
            "today+99999",
            "today+1/today",
            "/",
            "2026-05-01/",
            "2026-05-02/2026-05-01",
        ] {
            assert_eq!(read_span(wrong), None, "{wrong}");
        }
    }
}

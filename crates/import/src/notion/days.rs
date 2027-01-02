//! The days that Notion writes: `May 4, 2026`, `May 4, 2026 9:30 AM (GMT+2)`, and two of them with an arrow between.

use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// More than two days with their times and zones take.
const LONGEST: usize = 200;

/// A day, and the time of it if there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct When {
    pub(super) day: Date,
    pub(super) time: Option<(Time, UtcOffset)>,
}

impl When {
    /// A time without a zone is taken for UTC.
    pub(super) fn moment(self) -> OffsetDateTime {
        let (time, offset) = self.time.unwrap_or((Time::MIDNIGHT, UtcOffset::UTC));
        self.day.with_time(time).assume_offset(offset)
    }
}

/// `May 4, 2026`, `2026/05/04` or `2026-05-04`. Any other order of numbers could mean two days.
fn day(text: &str) -> Option<Date> {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if let Some((year, rest)) = text.split_once(['/', '-']) {
        let (month, day) = rest.split_once(['/', '-'])?;
        if year.len() != 4 || ![year, month, day].into_iter().all(digits) {
            return None;
        }
        let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
        return Date::from_calendar_date(year.parse().ok()?, month, day.parse().ok()?).ok();
    }
    let (month, rest) = text.split_once(' ')?;
    let (day, year) = rest.split_once(',')?;
    let month = month.to_lowercase();
    let number = MONTHS.iter().zip(1_u8..).find_map(|(name, number)| {
        let is_it = *name == month || name.get(..3) == Some(&month);
        is_it.then_some(number)
    })?;
    let year = year.trim();
    if day.len() > 2 || year.len() != 4 || !digits(year) || !digits(day) {
        return None;
    }
    Date::from_calendar_date(
        year.parse().ok()?,
        Month::try_from(number).ok()?,
        day.parse().ok()?,
    )
    .ok()
}

/// `9:30 AM`, `9:30`, and behind it `(GMT+2)` or the letters of a zone, which are taken for nothing.
fn time(text: &str) -> Option<(Time, UtcOffset)> {
    let (text, zone) = match text.split_once('(') {
        Some((text, zone)) => (text.trim(), zone.strip_suffix(')')?),
        None => (text.trim(), ""),
    };
    let (clock, half) = match text.split_once(' ') {
        Some((clock, half)) => (clock, Some(half.trim().to_ascii_uppercase())),
        None => (text, None),
    };
    let (hour, minute) = clock.split_once(':')?;
    let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half.as_deref() {
        None => hour,
        Some("AM") if (1..=12).contains(&hour) => hour % 12,
        Some("PM") if (1..=12).contains(&hour) => hour % 12 + 12,
        Some(_) => return None,
    };
    Some((Time::from_hms(hour, minute, 0).ok()?, offset(zone)))
}

fn offset(zone: &str) -> UtcOffset {
    let hours = zone
        .strip_prefix("GMT")
        .or_else(|| zone.strip_prefix("UTC"));
    let read = hours.and_then(|hours| {
        let (hours, minutes) = hours.split_once(':').unwrap_or((hours, "0"));
        let hours: i8 = hours.parse().ok()?;
        let minutes: i8 = minutes.parse().ok()?;
        UtcOffset::from_hms(hours, minutes.checked_mul(hours.signum())?, 0).ok()
    });
    read.unwrap_or(UtcOffset::UTC)
}

fn when(text: &str) -> Option<When> {
    let text = text.trim();
    let text = text.strip_prefix('@').unwrap_or(text);
    if let Some(day) = day(text) {
        return Some(When { day, time: None });
    }
    // The day ends with its year, and that is before the next space.
    let (at, _) = text.match_indices(' ').find(|(at, _)| {
        let before = text.get(..*at).unwrap_or_default();
        day(before).is_some()
    })?;
    let (before, after) = text.split_at(at);
    Some(When {
        day: day(before)?,
        time: Some(time(after)?),
    })
}

/// One day, or the first and the last of some. The last one can be only a time of the same day.
pub(super) fn days(text: &str) -> Option<(When, Option<When>)> {
    // Each space in it could be the end of a day, and a cell can be as long as a file.
    if text.len() > LONGEST {
        return None;
    }
    let Some((first, last)) = text.split_once('→') else {
        return Some((when(text)?, None));
    };
    let first = when(first)?;
    let last = when(last).or_else(|| {
        Some(When {
            day: first.day,
            time: Some(time(last)?),
        })
    })?;
    (last.moment() >= first.moment()).then_some((first, Some(last)))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use time::macros::{date, datetime};

    use super::*;

    #[test]
    fn days_are_read_as_notion_writes_them() {
        let one = |text: &str| days(text).map(|(day, last)| (day.moment(), last.map(When::moment)));
        let day = datetime!(2026-05-04 00:00 UTC);
        for text in [
            "May 4, 2026",
            "@May 4, 2026 ",
            "2026/05/04",
            "2026-05-04",
            "may 04, 2026",
        ] {
            assert_eq!(one(text), Some((day, None)), "{text}");
        }
        let time = datetime!(2026-12-04 20:45 UTC);
        assert_eq!(one("December 4, 2026 8:45 PM"), Some((time, None)));
        assert_eq!(one("Dec 4, 2026 22:45 (GMT+2)"), Some((time, None)));
        assert_eq!(
            one("December 4, 2026 12:45 PM (PST)").map(|it| it.0.hour()),
            Some(12)
        );
        let last = datetime!(2026-05-09 00:00 UTC);
        assert_eq!(one("May 4, 2026 → May 9, 2026"), Some((day, Some(last))));
        let (_, last) = days("May 4, 2026 9:00 AM → 11:30 AM").unwrap();
        assert_eq!(last.map(|last| last.day), Some(date!(2026 - 05 - 04)));
    }

    #[test]
    fn what_could_be_something_else_is_no_day() {
        for text in [
            "",
            "04/05/2026",
            "4 May 2026",
            "May 2026",
            "May 32, 2026",
            "Mayor 4, 2026",
            "May 4, 2026 or later",
            "2026-5",
            "May 9, 2026 → May 4, 2026",
            "@Today",
            &"May 4, 2026 ".repeat(20),
        ] {
            assert_eq!(days(text), None, "{text}");
        }
    }

    /// A zone that there is not is as good as none.
    #[test]
    fn a_time_with_an_odd_zone_is_one_without() {
        let time = datetime!(2026-05-04 09:30 UTC);
        for zone in [
            "GMT-1:-128",
            "GMT-128:-128",
            "GMT-128:127",
            "GMT+99",
            "UTC-",
            "GMT:",
        ] {
            let read = days(&format!("May 4, 2026 9:30 ({zone})"));
            assert_eq!(read.map(|(day, _)| day.moment()), Some(time), "{zone}");
        }
    }

    /// Something like what Notion writes, with numbers that are at the end of what there is.
    fn odd() -> impl Strategy<Value = String> {
        let number = prop_oneof![
            any::<i16>().prop_map(|number| number.to_string()),
            prop::sample::select(vec![
                "-128", "127", "255", "0", "0000", "9999", "12", "59", "-1"
            ])
            .prop_map(str::to_owned),
        ];
        let day = prop::sample::select(vec![
            "May 4, 2026",
            "Jan 1, 0000",
            "Dec 31, 9999",
            "0000/01/01",
            "9999-12-31",
        ]);
        let time = (
            day,
            number.clone(),
            number.clone(),
            number.clone(),
            number.clone(),
        );
        let time = (time, prop::sample::select(vec!["", " AM", " PM"]));
        let time = time.prop_map(|((day, hour, minute, hours, minutes), half)| {
            format!("{day} {hour}:{minute}{half} (GMT{hours}:{minutes})")
        });
        let fixed = (number.clone(), number.clone())
            .prop_map(|(hours, minutes)| format!("Dec 31, 9999 11:59 PM (GMT{hours}:{minutes})"));
        let sign = prop::sample::select(vec![
            "May", "GMT", "UTC+", ":", "(", ")", " ", ",", "/", "-", "@", "→", "AM", "é",
        ]);
        let pieces = prop_oneof![number, sign.prop_map(str::to_owned)];
        let pieces = prop::collection::vec(pieces, 0..12).prop_map(|pieces| pieces.concat());
        prop_oneof![time, fixed, pieces]
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// One cell that nobody can read ends no import.
        #[test]
        fn no_cell_is_too_odd(first in odd(), last in odd()) {
            for text in [format!("{first} → {last}"), first] {
                if let Some((first, last)) = days(&text) {
                    let moments = [Some(first), last].map(|day| day.map(When::moment));
                    prop_assert!(moments[1].is_none() || moments[1] >= moments[0], "{}", text);
                }
            }
        }
    }
}

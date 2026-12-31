//! When a note was made and changed: as it says itself, or as the archive does.

use time::format_description::BorrowedFormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Date, OffsetDateTime, PrimitiveDateTime};
use zettel_api::Timestamp;

use super::front::Property;

/// What a note is about as often as when it was made: a trip, a letter, somebody's birthday.
const DATE: &str = "date";
const MADE: [&str; 6] = [
    "created",
    "datecreated",
    "createdat",
    "creationdate",
    "ctime",
    "createdtime",
];
const CHANGED: [&str; 9] = [
    "updated",
    "modified",
    "updatedat",
    "modifiedat",
    "lastmodified",
    "lastmod",
    "datemodified",
    "dateupdated",
    "mtime",
];

/// What a property is called, whatever its case and the signs between its words.
pub(super) fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| !matches!(c, ' ' | '-' | '_'));
    letters.flat_map(char::to_lowercase).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum When {
    Made(OffsetDateTime),
    Changed(OffsetDateTime),
    /// It can be when it was made, and something else as well.
    Date(OffsetDateTime),
}

/// The time that a property says, if it is about one that a page can have: not after `now`, and not before anything was a file.
pub(super) fn when(property: &Property, now: OffsetDateTime) -> Option<When> {
    let [text] = property.value.texts() else {
        return None;
    };
    let name = plain(&property.name);
    let of = if name == DATE {
        When::Date
    } else if MADE.contains(&&*name) {
        When::Made
    } else if CHANGED.contains(&&*name) {
        When::Changed
    } else {
        return None;
    };
    let time = time(text.trim())?;
    (OffsetDateTime::UNIX_EPOCH..=now)
        .contains(&time)
        .then(|| of(time))
}

/// A date, or one with a time. Without a zone it is taken for UTC.
fn time(text: &str) -> Option<OffsetDateTime> {
    const DAY: &[BorrowedFormatItem<'_>] = format_description!("[year]-[month]-[day]");
    const LOCAL: [&[BorrowedFormatItem<'_>]; 4] = [
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]"),
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
        format_description!("[year]-[month]-[day]T[hour]:[minute]"),
        format_description!("[year]-[month]-[day] [hour]:[minute]"),
    ];
    if let Ok(exact) = OffsetDateTime::parse(text, &Rfc3339) {
        return Some(exact);
    }
    if let Ok(day) = Date::parse(text, DAY) {
        return Some(day.midnight().assume_utc());
    }
    let mut local = LOCAL
        .iter()
        .filter_map(|form| PrimitiveDateTime::parse(text, form).ok());
    local.next().map(PrimitiveDateTime::assume_utc)
}

/// Whether the archive says when the notes were changed. One that says the same of all, or nothing, says when somebody has
/// packed or copied them.
pub(super) fn are_told(times: impl Iterator<Item = Option<i64>>) -> bool {
    // The first day that a ZIP can say.
    const NOTHING: i64 = 315_619_200;
    let mut times = times;
    let Some(Some(first)) = times.next() else {
        return false;
    };
    let mut others = times.peekable();
    let is_alone = others.peek().is_none();
    first > NOTHING && (is_alone || others.any(|time| time != Some(first)))
}

pub(super) fn of_archive(time: Option<i64>) -> Option<Timestamp> {
    Some(OffsetDateTime::from_unix_timestamp(time?).ok()?.into())
}

#[cfg(test)]
mod tests {
    use super::super::front::Value;
    use super::*;

    #[test]
    fn a_time_is_read_as_people_and_programs_write_it() {
        let of = |name: &str, text: &str| {
            let value = Value::One(text.to_owned());
            let property = Property {
                name: name.to_owned(),
                value,
            };
            when(&property, time::macros::datetime!(2026-12-31 00:00 UTC))
        };
        let day = time::macros::datetime!(2026-12-27 00:00 UTC);
        let hour = time::macros::datetime!(2026-12-27 10:30 UTC);
        assert_eq!(of("Date Created", "2026-12-27"), Some(When::Made(day)));
        assert_eq!(
            of("last-modified", "2026-12-27T10:30"),
            Some(When::Changed(hour))
        );
        assert_eq!(
            of("updated", "2026-12-27 10:30:00"),
            Some(When::Changed(hour))
        );
        assert_eq!(
            of("date", "2026-12-27T11:30:00+01:00"),
            Some(When::Date(hour))
        );
        assert_eq!(of("created", "2027-06-01"), None);
        assert_eq!(of("created", "1945-05-08"), None);
        assert_eq!(of("date", "last week"), None);
        assert_eq!(of("due", "2026-12-27"), None);
    }

    #[test]
    fn one_time_for_all_is_when_they_were_packed() {
        let are = |times: &[Option<i64>]| are_told(times.iter().copied());
        assert!(are(&[Some(1_700_000_000), Some(1_700_000_009)]));
        assert!(are(&[Some(1_700_000_000)]));
        assert!(!are(&[Some(1_700_000_000); 3]));
        assert!(!are(&[]));
        assert!(!are(&[None, Some(1_700_000_000)]));
        assert!(!are(&[Some(315_532_800)]));
    }
}

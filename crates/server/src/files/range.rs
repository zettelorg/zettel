//! Which part of a file a request asks for (RFC 9110, section 14).

use axum::http::{HeaderMap, header};
use zettel_db::files::ByteRange;

/// What to answer with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Whole,
    Range(ByteRange),
    /// The file has no such part.
    Nothing,
}

impl Part {
    /// A range that cannot be read, and one in another unit than bytes, is as if it was not there. So is a list
    /// of several: a client that sends one can take the whole file as well.
    pub(super) fn asked_for(headers: &HeaderMap, tag: &str, size: u64) -> Self {
        let mut ranges = headers.get_all(header::RANGE).iter();
        let (Some(range), None) = (ranges.next(), ranges.next()) else {
            return Self::Whole;
        };
        // The part has to fit to another one, of this file and no other version of it.
        let fits = headers
            .get(header::IF_RANGE)
            .is_none_or(|wanted| wanted.as_bytes() == tag.as_bytes());
        let range = range.to_str().ok().filter(|_| fits);
        range
            .and_then(|range| read(range, size))
            .unwrap_or(Self::Whole)
    }
}

fn read(range: &str, size: u64) -> Option<Part> {
    let (unit, range) = range.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = range.trim().split_once('-')?;
    let (first, last) = (digits(first)?, digits(last)?);
    let (start, end) = match (first, last) {
        (None, None) => return None,
        // So many at the end. An empty file has no part that could be named, so it is sent as a whole.
        (None, Some(_)) if size == 0 => return None,
        (None, Some(length)) => (size.saturating_sub(length), size),
        (Some(first), None) => (first, size),
        (Some(first), Some(last)) if first > last => return None,
        (Some(first), Some(last)) => (first, last.saturating_add(1).min(size)),
    };
    Some(if start < end {
        Part::Range(ByteRange { start, end })
    } else {
        Part::Nothing
    })
}

/// `Some(None)` for nothing at all. A number that is too large is larger than every file.
fn digits(text: &str) -> Option<Option<u64>> {
    if text.is_empty() {
        return Some(None);
    }
    let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| Some(text.parse().unwrap_or(u64::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG: &str = "\"a\"";

    fn asked(ranges: &[&str], if_range: Option<&str>, size: u64) -> Part {
        let mut headers = HeaderMap::new();
        for range in ranges {
            headers.append(header::RANGE, range.parse().unwrap());
        }
        if let Some(tag) = if_range {
            headers.insert(header::IF_RANGE, tag.parse().unwrap());
        }
        Part::asked_for(&headers, TAG, size)
    }

    #[test]
    fn a_range_is_right_at_every_edge() {
        let part = |start, end| Part::Range(ByteRange { start, end });
        for (range, expected) in [
            ("bytes=0-0", part(0, 1)),
            ("bytes=0-9", part(0, 10)),
            ("bytes=0-10", part(0, 10)),
            ("bytes=0-", part(0, 10)),
            ("bytes=9-9", part(9, 10)),
            ("bytes=9-", part(9, 10)),
            ("bytes=3-5", part(3, 6)),
            ("bytes=-1", part(9, 10)),
            ("bytes=-10", part(0, 10)),
            ("bytes=-11", part(0, 10)),
            ("BYTES=1-2", part(1, 3)),
            ("bytes= 1-2 ", part(1, 3)),
            ("bytes=2-18446744073709551615", part(2, 10)),
            ("bytes=2-99999999999999999999999", part(2, 10)),
            ("bytes=10-", Part::Nothing),
            ("bytes=10-11", Part::Nothing),
            ("bytes=99999999999999999999999-", Part::Nothing),
            ("bytes=-0", Part::Nothing),
            ("bytes=5-4", Part::Whole),
            ("bytes=-", Part::Whole),
            ("bytes=", Part::Whole),
            ("bytes", Part::Whole),
            ("", Part::Whole),
            ("bytes=a-b", Part::Whole),
            ("bytes=+1-2", Part::Whole),
            ("bytes=1--2", Part::Whole),
            ("bytes=--1", Part::Whole),
            ("bytes=0x1-2", Part::Whole),
            ("bytes=0-1,3-4", Part::Whole),
            ("bytes=0-1,", Part::Whole),
            ("items=0-1", Part::Whole),
        ] {
            assert_eq!(asked(&[range], None, 10), expected, "{range:?}");
        }
        assert_eq!(asked(&[], None, 10), Part::Whole);
        assert_eq!(asked(&["bytes=0-1", "bytes=3-4"], None, 10), Part::Whole);
    }

    #[test]
    fn an_empty_file_has_no_parts() {
        for (range, expected) in [
            ("bytes=0-", Part::Nothing),
            ("bytes=0-0", Part::Nothing),
            ("bytes=-5", Part::Whole),
            ("bytes=-0", Part::Whole),
        ] {
            assert_eq!(asked(&[range], None, 0), expected, "{range:?}");
        }
    }

    #[test]
    fn a_part_of_another_version_is_the_whole_file() {
        let part = Part::Range(ByteRange { start: 1, end: 10 });
        for (tag, expected) in [
            (TAG, part),
            ("\"b\"", Part::Whole),
            // Only a strong one will do.
            ("W/\"a\"", Part::Whole),
            ("Fri, 25 Dec 2026 10:00:00 GMT", Part::Whole),
        ] {
            assert_eq!(asked(&["bytes=1-"], Some(tag), 10), expected, "{tag}");
        }
    }
}

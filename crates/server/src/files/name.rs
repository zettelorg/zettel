//! The name of a file in `Content-Disposition` (RFC 6266), as this server writes it and as others do, and in an address.

use std::fmt::Write as _;

use percent_encoding::percent_decode_str;
use url::Url;
use zettel_api::{FileDisposition, FileName};

/// The name is there twice: for old clients in ASCII, and for all others as it is, in characters that mean
/// nothing in a header. Whatever is in a name, it stays inside of its quotes.
pub(crate) fn content_disposition(disposition: FileDisposition, name: &FileName) -> String {
    let what = match disposition {
        FileDisposition::Inline => "inline",
        FileDisposition::Attachment => "attachment",
    };
    let plain: String = name.as_str().chars().map(plain).collect();
    let mut value = format!("{what}; filename=\"{plain}\"; filename*=UTF-8''");
    for byte in name.as_str().bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            value.push(char::from(byte));
        } else {
            // Writing to a string does not fail.
            let _ = write!(value, "%{byte:02X}");
        }
    }
    value
}

/// Some clients read `%22` as a quote, so that is not left either.
fn plain(character: char) -> char {
    match character {
        '"' | '\\' | '%' => '_',
        ' '..='~' => character,
        _ => '_',
    }
}

/// The name that another server gives to a file with this `Content-Disposition`, if it does: the one in Unicode before the
/// one for old clients.
pub(super) fn named_in(disposition: &str) -> Option<FileName> {
    let mut plain = None;
    for (key, value) in parameters(disposition) {
        if key.eq_ignore_ascii_case("filename*") {
            // The character set, the language and the name.
            let mut parts = value.splitn(3, '\'');
            let is_unicode = parts.next()?.eq_ignore_ascii_case("utf-8");
            let name = parts.nth(1).filter(|_| is_unicode);
            let name = name.and_then(|name| percent_decode_str(name).decode_utf8().ok());
            if let Some(name) = name.and_then(|name| last_of(&name)) {
                return Some(name);
            }
        } else if key.eq_ignore_ascii_case("filename") {
            plain = plain.or_else(|| last_of(&value));
        }
    }
    plain
}

/// What stands behind the first `;` of a header, as pairs. A value in quotes can have a `;` in it, and a `\` before a
/// character that would end it.
fn parameters(header: &str) -> Vec<(&str, String)> {
    let mut found = Vec::new();
    let mut rest = header.split_once(';').map_or("", |(_, rest)| rest);
    while let Some((key, value)) = rest.split_once('=') {
        let (mut text, mut is_quoted, mut is_escaped) = (String::new(), false, false);
        let mut end = value.len();
        for (at, c) in value.char_indices() {
            match c {
                _ if is_escaped => {
                    text.push(c);
                    is_escaped = false;
                }
                '\\' if is_quoted => is_escaped = true,
                '"' => is_quoted = !is_quoted,
                ';' if !is_quoted => {
                    end = at + 1;
                    break;
                }
                _ => text.push(c),
            }
        }
        // A key without a value may stand before it.
        let key = key.rsplit(';').next().unwrap_or(key).trim();
        found.push((key, text.trim().to_owned()));
        rest = value.get(end..).unwrap_or_default();
    }
    found
}

/// The name at the end of an address: of the one that somebody gave, or of the one that it led to. That one says better
/// what is there, unless only the first looks like the name of a file. An address without any is called by its server.
pub(super) fn named_by(given: &Url, answered: &Url) -> Option<FileName> {
    let looks_like_one = |name: &FileName| name.as_str().contains('.');
    let (first, last) = (end_of(given), end_of(answered));
    let last_is_one = last.as_ref().is_some_and(looks_like_one);
    let named = match first.filter(looks_like_one) {
        Some(first) if !last_is_one => Some(first),
        Some(_) | None => last,
    };
    named.or_else(|| FileName::nearest(answered.host_str()?))
}

fn end_of(address: &Url) -> Option<FileName> {
    let mut parts = address.path_segments()?;
    let last = parts.rfind(|part| !part.is_empty())?;
    last_of(&percent_decode_str(last).decode_utf8_lossy())
}

/// Some send the whole path that the file had on somebody's machine.
fn last_of(path: &str) -> Option<FileName> {
    FileName::nearest(path.rsplit(['/', '\\']).next()?)
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;
    use proptest::prelude::*;

    use super::*;

    fn sent(name: &str) -> String {
        let name = FileName::try_from(name.to_owned()).unwrap();
        content_disposition(FileDisposition::Attachment, &name)
    }

    #[test]
    fn a_name_stays_in_its_place() {
        for (name, plain, full) in [
            ("report.pdf", "report.pdf", "report.pdf"),
            ("a b.txt", "a b.txt", "a%20b.txt"),
            ("Übersicht.txt", "_bersicht.txt", "%C3%9Cbersicht.txt"),
            (
                "a\"; filename=\"b.exe",
                "a_; filename=_b.exe",
                "a%22%3B%20filename%3D%22b.exe",
            ),
            ("100%22.txt", "100_22.txt", "100%2522.txt"),
            ("it's;x=*.txt", "it's;x=*.txt", "it%27s%3Bx%3D%2A.txt"),
            ("\u{1f41f}", "_", "%F0%9F%90%9F"),
        ] {
            let expected = format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{full}");
            assert_eq!(sent(name), expected);
        }
        let name = FileName::try_from("a.png".to_owned()).unwrap();
        let shown = content_disposition(FileDisposition::Inline, &name);
        assert!(shown.starts_with("inline; "), "{shown}");
    }

    #[test]
    fn the_name_that_another_server_gives_is_read() {
        for (header, name) in [
            ("attachment", None),
            ("", None),
            ("attachment; filename=plan.pdf", Some("plan.pdf")),
            ("inline;filename = \"a; b.txt\" ; size=3", Some("a; b.txt")),
            (
                "attachment; filename=\"a \\\"b\\\".txt\"",
                Some("a \"b\".txt"),
            ),
            (
                "attachment; FILENAME=\"C:\\\\plans\\\\a.txt\"",
                Some("a.txt"),
            ),
            (
                "attachment; filename=\"_.txt\"; filename*=UTF-8\'\'%C3%9C.txt",
                Some("Ü.txt"),
            ),
            (
                "attachment; filename*=utf-8\'de\'%C3%9C.txt; filename=u.txt",
                Some("Ü.txt"),
            ),
            // In characters of another set, there is the plain one.
            (
                "attachment; filename*=ISO-8859-1\'\'%DC.txt; filename=u.txt",
                Some("u.txt"),
            ),
            ("attachment; filename=\"\"", None),
            ("attachment; filename=\"..\"", None),
            ("attachment; filename=\"half", Some("half")),
            ("attachment; x; filename=a.txt", Some("a.txt")),
        ] {
            let found = named_in(header);
            assert_eq!(found.as_ref().map(FileName::as_str), name, "{header}");
        }
    }

    #[test]
    fn a_file_without_a_name_is_called_by_its_address() {
        for (given, answered, name) in [
            ("https://a.org/x/plan.pdf?v=1#p2", None, "plan.pdf"),
            ("https://a.org/%C3%9Cber%20uns.txt", None, "Über uns.txt"),
            ("https://a.org/a%2Fb.txt", None, "b.txt"),
            ("https://a.org/photo/", None, "photo"),
            ("https://a.org/", None, "a.org"),
            (
                "https://a.org/latest",
                Some("https://b.org/v2/tool.zip"),
                "tool.zip",
            ),
            (
                "https://a.org/plan.pdf",
                Some("https://b.org/0a1b2c"),
                "plan.pdf",
            ),
            (
                "https://a.org/latest",
                Some("https://b.org/0a1b2c"),
                "0a1b2c",
            ),
        ] {
            let given: Url = given.parse().unwrap();
            let answered = answered.map_or_else(|| given.clone(), |url| url.parse().unwrap());
            let found = named_by(&given, &answered).unwrap();
            assert_eq!(found.as_str(), name, "{given}");
        }
    }

    proptest! {
        /// What this server writes, it reads as well.
        #[test]
        fn a_name_that_was_sent_is_read_back(raw in "\\PC{1,40}|[\"%;=\r\n\'a-c]{1,40}") {
            let Ok(name) = FileName::try_from(raw) else { return Ok(()) };
            let value = content_disposition(FileDisposition::Attachment, &name);
            prop_assert_eq!(named_in(&value), Some(name));
        }

        #[test]
        fn no_header_is_too_odd(header in "\\PC{0,60}|[;=\"\\\\\'a-z* ]{0,60}") {
            let _ = named_in(&header);
        }

        #[test]
        fn every_name_can_be_sent_and_ends_where_it_should(raw in "\\PC{1,40}|[\"\\\\%;=\r\n'a-c]{1,40}") {
            let Ok(name) = FileName::try_from(raw) else { return Ok(()) };
            let value = content_disposition(FileDisposition::Attachment, &name);
            prop_assert!(HeaderValue::try_from(value.as_str()).is_ok());
            prop_assert!(value.is_ascii() && !value.contains('\\'));
            prop_assert_eq!(value.matches('"').count(), 2);
            let (_, full) = value.split_once("filename*=UTF-8''").unwrap();
            prop_assert!(!full.contains([';', ' ', ',', '\'']));
        }
    }
}

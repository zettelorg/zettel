//! The name of a file in `Content-Disposition` (RFC 6266).

use std::fmt::Write as _;

use zettel_api::{FileDisposition, FileName};

/// The name is there twice: for old clients in ASCII, and for all others as it is, in characters that mean
/// nothing in a header. Whatever is in a name, it stays inside of its quotes.
pub(super) fn content_disposition(disposition: FileDisposition, name: &FileName) -> String {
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

    proptest! {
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

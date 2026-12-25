//! The cookie that holds a session's secret.

use axum::http::{HeaderMap, header};

/// Over HTTPS. The `__Host-` prefix makes browsers refuse the cookie unless this exact host set it
/// securely, so a sibling host cannot plant one.
const SECURE_NAME: &str = "__Host-zettel_session";
/// Over plain HTTP, where browsers refuse the prefix.
const PLAIN_NAME: &str = "zettel_session";

fn name(https: bool) -> &'static str {
    if https { SECURE_NAME } else { PLAIN_NAME }
}

/// The session secret a browser sent. Something that cannot be one is ignored without asking the
/// database.
pub(crate) fn session_secret(headers: &HeaderMap, https: bool) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(known, value)| *known == name(https) && is_secret(value))
        .map(|(_, value)| value)
}

/// Whether `value` looks like what the server puts in the cookie: 32 bytes in lower-case hex.
fn is_secret(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const SECRET: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn read(lines: &[&str], https: bool) -> Option<String> {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append(header::COOKIE, HeaderValue::from_str(line).unwrap());
        }
        session_secret(&headers, https).map(str::to_owned)
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        let plain = format!("a=b; zettel_session={SECRET}; c=d");
        assert_eq!(read(&[&plain], false).as_deref(), Some(SECRET));
        // HTTP/2 may split the header.
        assert_eq!(read(&["a=b", &plain], false).as_deref(), Some(SECRET));
        let secure = format!("__Host-zettel_session={SECRET}");
        assert_eq!(read(&[&secure], true).as_deref(), Some(SECRET));
    }

    #[test]
    fn the_name_for_http_does_not_count_over_https() {
        let plain = format!("zettel_session={SECRET}");
        assert_eq!(read(&[&plain], true), None);
        let secure = format!("__Host-{plain}");
        assert_eq!(read(&[&secure], false), None);
    }

    #[test]
    fn a_value_that_cannot_be_a_secret_is_ignored() {
        for value in [
            "",
            "x",
            &SECRET.to_uppercase(),
            &SECRET[1..],
            &format!("{SECRET}0"),
        ] {
            assert_eq!(read(&[&format!("zettel_session={value}")], false), None);
        }
        assert_eq!(read(&[], false), None);
        assert_eq!(read(&["zettel_session"], false), None);
    }
}

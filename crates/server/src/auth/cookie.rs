//! The cookie that holds a session's secret.

use std::fmt;
use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponseParts, ResponseParts};
use zettel_db::{SESSION_LIFETIME, SessionSecret};

use crate::{ApiError, PublicUrl};

/// How the session cookie is written and read. It depends on how browsers reach the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCookie {
    /// Over HTTPS. The `__Host-` prefix makes browsers refuse the cookie unless this exact host
    /// set it securely, so a sibling host cannot plant one.
    Secure,
    /// Over plain HTTP, where browsers refuse the prefix.
    Plain,
}

impl SessionCookie {
    /// The cookie for a server at `url`.
    #[must_use]
    pub fn for_url(url: &PublicUrl) -> Self {
        if url.is_https() {
            Self::Secure
        } else {
            Self::Plain
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Secure => "__Host-zettel_session",
            Self::Plain => "zettel_session",
        }
    }

    /// Signs the browser in: `(cookie.set(&secret), Json(me))`.
    #[must_use]
    pub fn set(self, secret: &SessionSecret) -> SetCookie {
        self.write(secret.expose(), SESSION_LIFETIME)
    }

    /// Signs the browser out: `(cookie.clear(), StatusCode::NO_CONTENT)`.
    #[must_use]
    pub fn clear(self) -> SetCookie {
        self.write("", Duration::ZERO)
    }

    fn write(self, value: &str, lifetime: Duration) -> SetCookie {
        let secure = match self {
            Self::Secure => "; Secure",
            Self::Plain => "",
        };
        SetCookie(format!(
            "{}={value}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}",
            self.name(),
            lifetime.as_secs()
        ))
    }

    /// The secret a browser sent.
    pub(super) fn read(self, headers: &HeaderMap) -> Option<SessionSecret> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|line| line.to_str().ok())
            .flat_map(|line| line.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| *name == self.name())
            .find_map(|(_, value)| SessionSecret::parse(value))
    }
}

/// A `Set-Cookie` header, for the front of a response tuple.
pub struct SetCookie(String);

/// Without the value, which is a secret.
impl fmt::Debug for SetCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SetCookie(..)")
    }
}

impl IntoResponseParts for SetCookie {
    type Error = ApiError;

    fn into_response_parts(self, mut parts: ResponseParts) -> Result<ResponseParts, ApiError> {
        let mut value = HeaderValue::try_from(self.0).map_err(|error| {
            tracing::error!(%error, "the session cookie is not a header");
            ApiError::internal()
        })?;
        value.set_sensitive(true);
        parts.headers_mut().append(header::SET_COOKIE, value);
        Ok(parts)
    }
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse as _;

    use super::*;

    const SECRET: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn read(lines: &[&str], cookie: SessionCookie) -> Option<String> {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append(header::COOKIE, HeaderValue::from_str(line).unwrap());
        }
        cookie
            .read(&headers)
            .map(|secret| secret.expose().to_owned())
    }

    fn sent(cookie: SetCookie) -> String {
        let response = (cookie, "").into_response();
        let value = response.headers().get(header::SET_COOKIE).unwrap();
        assert!(!format!("{value:?}").contains("zettel"), "{value:?}");
        value.to_str().unwrap().to_owned()
    }

    #[test]
    fn the_cookie_has_every_flag_the_connection_allows() {
        let https = PublicUrl::parse("https://notes.example.org").unwrap();
        let http = PublicUrl::parse("http://192.168.1.5:8080").unwrap();
        let secret = SessionSecret::from_bytes(&[0xab; 32]);
        let value = secret.expose();
        let secure = SessionCookie::for_url(&https).set(&secret);
        assert_eq!(format!("{secure:?}"), "SetCookie(..)");
        assert_eq!(
            sent(secure),
            format!(
                "__Host-zettel_session={value}; Path=/; Max-Age=15552000; HttpOnly; \
                 SameSite=Lax; Secure"
            )
        );
        assert_eq!(
            sent(SessionCookie::for_url(&http).set(&secret)),
            format!("zettel_session={value}; Path=/; Max-Age=15552000; HttpOnly; SameSite=Lax")
        );
    }

    #[test]
    fn clearing_the_cookie_ends_it_at_once() {
        assert_eq!(
            sent(SessionCookie::Secure.clear()),
            "__Host-zettel_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax; Secure"
        );
    }

    #[test]
    fn what_was_set_is_read_back() {
        for cookie in [SessionCookie::Secure, SessionCookie::Plain] {
            let secret = SessionSecret::from_bytes(&[0xab; 32]);
            let set = sent(cookie.set(&secret));
            let (pair, _) = set.split_once(';').unwrap();
            assert_eq!(read(&[pair], cookie).as_deref(), Some(secret.expose()));
        }
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        let plain = format!("a=b; zettel_session={SECRET}; c=d");
        assert_eq!(
            read(&[&plain], SessionCookie::Plain).as_deref(),
            Some(SECRET)
        );
        // HTTP/2 may split the header.
        let split = read(&["a=b", &plain], SessionCookie::Plain);
        assert_eq!(split.as_deref(), Some(SECRET));
    }

    #[test]
    fn the_name_for_http_does_not_count_over_https() {
        let plain = format!("zettel_session={SECRET}");
        assert_eq!(read(&[&plain], SessionCookie::Secure), None);
        let secure = format!("__Host-{plain}");
        assert_eq!(read(&[&secure], SessionCookie::Plain), None);
    }

    #[test]
    fn a_value_that_cannot_be_a_secret_is_ignored() {
        let upper = SECRET.to_uppercase();
        let long = format!("{SECRET}0");
        for value in ["", "x", &upper, &SECRET[1..], &long] {
            let pair = format!("zettel_session={value}");
            assert_eq!(read(&[&pair], SessionCookie::Plain), None, "{value}");
        }
        assert_eq!(read(&[], SessionCookie::Plain), None);
        assert_eq!(read(&["zettel_session"], SessionCookie::Plain), None);
    }
}

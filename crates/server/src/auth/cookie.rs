//! Cookies: the one that holds a session's secret, and the rules for all of them.

use std::fmt;
use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponseParts, ResponseParts};
use zettel_db::{SESSION_LIFETIME, SessionSecret};

use crate::{ApiError, PublicUrl};

/// How browsers reach the server, which decides how well a cookie can be protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    /// The `__Host-` prefix makes browsers refuse the cookie unless this exact host set it securely,
    /// so a sibling host cannot plant one.
    Https,
    /// Browsers refuse the prefix here.
    Http,
}

impl Transport {
    fn of(url: &PublicUrl) -> Self {
        if url.is_https() {
            Self::Https
        } else {
            Self::Http
        }
    }
}

/// A cookie of this server, and the rules that all of them follow: scripts cannot read it, it goes to
/// this host only, and over HTTPS nobody else can have set it.
///
/// `SameSite=Lax`, because a browser that comes back from a sign-in provider has to bring it along.
/// It does not protect a `GET`, so no `GET` may change anything because of a cookie alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCookie {
    /// Without the prefix.
    name: String,
    lifetime: Duration,
    transport: Transport,
}

impl HostCookie {
    /// The cookie `name` of a server at `url`. The browser drops it after `lifetime`.
    #[must_use]
    pub fn new(url: &PublicUrl, name: &'static str, lifetime: Duration) -> Self {
        Self::over(Transport::of(url), name, lifetime)
    }

    fn over(transport: Transport, name: &'static str, lifetime: Duration) -> Self {
        Self {
            name: name.to_owned(),
            lifetime,
            transport,
        }
    }

    /// The same cookie with `_` and `suffix` after its name, so that a browser can hold several.
    /// `None` unless `suffix` consists of ASCII letters, digits, `-` and `_`: it may come from an
    /// address, and must not add anything else to a header.
    #[must_use]
    pub fn with_suffix(mut self, suffix: &str) -> Option<Self> {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        if suffix.is_empty() || !suffix.bytes().all(is_plain) {
            return None;
        }
        self.name.push('_');
        self.name.push_str(suffix);
        Some(self)
    }

    /// Gives the browser `value`, which the server has made: letters, digits, `-` and `_`.
    #[must_use]
    pub fn set(&self, value: &str) -> SetCookie {
        self.write(value, self.lifetime)
    }

    /// Takes it back.
    #[must_use]
    pub fn clear(&self) -> SetCookie {
        self.write("", Duration::ZERO)
    }

    fn write(&self, value: &str, lifetime: Duration) -> SetCookie {
        let secure = match self.transport {
            Transport::Https => "; Secure",
            Transport::Http => "",
        };
        SetCookie(format!(
            "{}{}={value}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}",
            self.prefix(),
            self.name,
            lifetime.as_secs()
        ))
    }

    fn prefix(&self) -> &'static str {
        match self.transport {
            Transport::Https => "__Host-",
            Transport::Http => "",
        }
    }

    /// What a browser sent under this name, not checked in any way. It may send several.
    pub fn read<'h>(&self, headers: &'h HeaderMap) -> impl Iterator<Item = &'h str> {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|line| line.to_str().ok())
            .flat_map(|line| line.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| name.strip_prefix(self.prefix()) == Some(self.name.as_str()))
            .map(|(_, value)| value)
    }
}

/// How the session cookie is written and read. It depends on how browsers reach the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCookie {
    /// Over HTTPS.
    Secure,
    /// Over plain HTTP.
    Plain,
}

impl SessionCookie {
    /// The cookie for a server at `url`.
    #[must_use]
    pub fn for_url(url: &PublicUrl) -> Self {
        match Transport::of(url) {
            Transport::Https => Self::Secure,
            Transport::Http => Self::Plain,
        }
    }

    fn cookie(self) -> HostCookie {
        let transport = match self {
            Self::Secure => Transport::Https,
            Self::Plain => Transport::Http,
        };
        HostCookie::over(transport, "zettel_session", SESSION_LIFETIME)
    }

    /// What browsers call it.
    #[must_use]
    pub fn name(self) -> String {
        let cookie = self.cookie();
        format!("{}{}", cookie.prefix(), cookie.name)
    }

    /// Signs the browser in: `(cookie.set(&secret), Json(me))`.
    #[must_use]
    pub fn set(self, secret: &SessionSecret) -> SetCookie {
        self.cookie().set(secret.expose())
    }

    /// Signs the browser out: `(cookie.clear(), StatusCode::NO_CONTENT)`.
    #[must_use]
    pub fn clear(self) -> SetCookie {
        self.cookie().clear()
    }

    /// The secret a browser sent.
    pub(super) fn read(self, headers: &HeaderMap) -> Option<SessionSecret> {
        self.cookie().read(headers).find_map(SessionSecret::parse)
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
            tracing::error!(%error, "a cookie is not a header");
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

    #[test]
    fn every_cookie_follows_the_same_rules() {
        let https = PublicUrl::parse("https://notes.example.org").unwrap();
        let http = PublicUrl::parse("http://localhost:5173").unwrap();
        let minutes = Duration::from_secs(600);
        let secure = HostCookie::new(&https, "zettel_x", minutes);
        assert_eq!(
            sent(secure.set("v")),
            "__Host-zettel_x=v; Path=/; Max-Age=600; HttpOnly; SameSite=Lax; Secure"
        );
        let plain = HostCookie::new(&http, "zettel_x", minutes);
        let one = plain.clone().with_suffix("aB3-_").unwrap();
        assert_eq!(
            sent(one.set("v")),
            "zettel_x_aB3-_=v; Path=/; Max-Age=600; HttpOnly; SameSite=Lax"
        );
        assert_eq!(
            sent(one.clear()),
            "zettel_x_aB3-_=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
        );

        let mut headers = HeaderMap::new();
        let line = "zettel_x=1; zettel_x_aB3-_=2; __Host-zettel_x=3; zettel_x=4";
        headers.insert(header::COOKIE, HeaderValue::from_static(line));
        assert_eq!(plain.read(&headers).collect::<Vec<_>>(), ["1", "4"]);
        assert_eq!(one.read(&headers).collect::<Vec<_>>(), ["2"]);
        assert_eq!(secure.read(&headers).collect::<Vec<_>>(), ["3"]);
    }

    /// The suffix comes from the address of a callback, which anybody can write.
    #[test]
    fn a_suffix_adds_nothing_to_the_header() {
        let url = PublicUrl::parse("https://notes.example.org").unwrap();
        let cookie = HostCookie::new(&url, "zettel_x", Duration::from_secs(600));
        for bad in ["", "a;b", "a=b", "a b", "a,b", "a\r\nb", "é"] {
            assert_eq!(cookie.clone().with_suffix(bad), None, "{bad:?}");
        }
    }
}

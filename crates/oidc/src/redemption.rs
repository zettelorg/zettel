//! The token endpoint: what it is sent, and what counts of its answer.

use reqwest::{RequestBuilder, StatusCode};
use url::form_urlencoded::byte_serialize;

use crate::Error;
use crate::http::Answer;
use crate::metadata::SecretIn;
use crate::object::Object;
use crate::refresh::RefreshToken;
use crate::settings::Settings;

/// The errors the standards define for this endpoint. Another text is not repeated: it could be
/// anything, the code or the secret that was sent included.
const REFUSALS: [&str; 6] = [
    "invalid_request",
    "invalid_client",
    "invalid_grant",
    "unauthorized_client",
    "unsupported_grant_type",
    "invalid_scope",
];

/// The scopes the provider says it granted.
///
/// The address of the sign-in passes through the browser, where it can be edited, so this may be
/// more or less than was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantedScopes {
    /// It does not say. By the standard this means "as requested", but by whoever sent the request
    /// that reached it.
    NotStated,
    Stated(Vec<String>),
}

pub(crate) struct Tokens {
    pub(crate) id_token: String,
    pub(crate) scopes: GrantedScopes,
    /// Only [`crate::refresh`] says what it is good for.
    pub(crate) refresh: Option<RefreshToken>,
    access: Option<Access>,
}

struct Access {
    token: String,
    kind: Option<String>,
}

/// What the tokens are asked for with.
#[derive(Clone, Copy)]
pub(crate) enum Grant<'a> {
    /// It is worth nothing without the verifier.
    Code {
        code: &'a str,
        verifier: &'a str,
    },
    Refresh(&'a RefreshToken),
}

/// Asks for the tokens. No grant is worth anything without the client secret.
pub(crate) fn request(
    post: RequestBuilder,
    settings: &Settings,
    secret_in: SecretIn,
    grant: Grant<'_>,
) -> RequestBuilder {
    let mut form = match grant {
        Grant::Code { code, verifier } => vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &settings.redirect_uri),
            ("code_verifier", verifier),
        ],
        // Without a scope it means the one that was granted before (RFC 6749, 6).
        Grant::Refresh(token) => vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", token.expose()),
        ],
    };
    let request = match secret_in {
        // RFC 6749, 2.3.1: both parts are encoded first.
        SecretIn::Header => post.basic_auth(
            encoded(&settings.client_id),
            Some(encoded(&settings.client_secret)),
        ),
        SecretIn::Body => {
            form.push(("client_id", &settings.client_id));
            form.push(("client_secret", &settings.client_secret));
            post
        }
    };
    request.form(&form)
}

/// Percent-encoding, with `%20` for a space. The `+` of the form encoding means the same by the
/// standard, but authentik takes it literally. A real `+` is `%2B` either way.
fn encoded(text: &str) -> String {
    let form: String = byte_serialize(text.as_bytes()).collect();
    form.replace('+', "%20")
}

impl Tokens {
    pub(crate) fn read(answer: &Answer) -> Result<Self, Error> {
        if answer.status != StatusCode::OK {
            return Err(refusal(answer));
        }
        Self::of(&Object::read("its token answer", &answer.body)?)
    }

    fn of(body: &Object) -> Result<Self, Error> {
        let owned = |name| Ok::<_, Error>(body.optional_text(name)?.map(str::to_owned));
        let kind = owned("token_type")?;
        Ok(Self {
            id_token: body.text("id_token")?.to_owned(),
            scopes: scopes(body.optional_text("scope")?),
            refresh: refresh_token(body),
            access: owned("access_token")?.map(|token| Access { token, kind }),
        })
    }

    /// The token for the userinfo endpoint. `None` if there is none. One that is not a bearer token
    /// must not be used as if it were.
    pub(crate) fn bearer(&self) -> Result<Option<&str>, Error> {
        let Some(access) = &self.access else {
            return Ok(None);
        };
        match access.kind.as_deref() {
            Some(kind) if kind.eq_ignore_ascii_case("bearer") => Ok(Some(&access.token)),
            Some(_) | None => Err(Error::invalid("its access token is not a bearer token")),
        }
    }
}

fn scopes(text: Option<&str>) -> GrantedScopes {
    match text {
        None => GrantedScopes::NotStated,
        Some(text) => GrantedScopes::Stated(text.split_whitespace().map(str::to_owned).collect()),
    }
}

/// The next refresh token in an answer. One that is no text or empty counts as none: the sign-in that it came with
/// is good all the same.
pub(crate) fn refresh_token(body: &Object) -> Option<RefreshToken> {
    let text = body.get("refresh_token")?.as_str()?;
    (!text.is_empty()).then(|| RefreshToken::new(text.to_owned()))
}

pub(crate) fn refusal(answer: &Answer) -> Error {
    let body = Object::read("its refusal", &answer.body).ok();
    let given = body.as_ref().and_then(|body| body.text("error").ok());
    let known = given.and_then(|given| REFUSALS.into_iter().find(|one| *one == given));
    let status = answer.status;
    Error::Refused(match (known, given) {
        (Some(known), _) => format!("{known} ({status})"),
        (None, Some(_)) => format!("an error outside of the standard ({status})"),
        (None, None) => format!("no reason given ({status})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(status: u16, body: &str) -> Answer {
        Answer {
            status: StatusCode::from_u16(status).unwrap(),
            body: body.as_bytes().to_vec(),
        }
    }

    fn tokens(body: &str) -> Result<Tokens, Error> {
        Tokens::read(&answer(200, body))
    }

    #[test]
    fn a_refusal_repeats_only_words_of_the_standard() {
        for (body, expected) in [
            (r#"{"error": "invalid_grant"}"#, "invalid_grant"),
            (
                r#"{"error": "code c0de is used"}"#,
                "outside of the standard",
            ),
            (r#"{"error": 1}"#, "no reason"),
            ("<h1>c0de</h1>", "no reason"),
        ] {
            let error = tokens_error(&answer(400, body));
            assert!(matches!(&error, Error::Refused(_)), "{error}");
            let text = error.to_string();
            assert!(text.contains(expected) && text.contains("400"), "{text}");
            assert!(!text.contains("c0de"), "{text}");
        }
        assert!(matches!(
            tokens_error(&answer(201, "{}")),
            Error::Refused(_)
        ));
    }

    fn tokens_error(answer: &Answer) -> Error {
        Tokens::read(answer).err().unwrap()
    }

    #[test]
    fn a_space_and_a_plus_stay_apart() {
        assert_eq!(encoded("a b+c%&é"), "a%20b%2Bc%25%26%C3%A9");
    }

    #[test]
    fn an_answer_without_an_id_token_is_refused() {
        assert!(tokens(r#"{"id_token": "x"}"#).is_ok());
        for wrong in [
            "{}",
            r#"{"id_token": 1}"#,
            r#"{"id_token": null}"#,
            "[]",
            "",
        ] {
            assert!(tokens(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_a_bearer_token_is_used() {
        let bearer = |rest: &str| {
            let it = tokens(&format!(r#"{{"id_token": "x"{rest}}}"#)).unwrap();
            it.bearer().map(|token| token.map(str::to_owned))
        };
        assert_eq!(bearer(""), Ok(None));
        let good = r#", "access_token": "a", "token_type": "Bearer""#;
        assert_eq!(bearer(good), Ok(Some("a".to_owned())));
        assert!(bearer(r#", "access_token": "a", "token_type": "DPoP""#).is_err());
        assert!(bearer(r#", "access_token": "a""#).is_err());
    }

    #[test]
    fn scopes_are_what_the_provider_says_or_unknown() {
        let read =
            |rest: &str| tokens(&format!(r#"{{"id_token": "x"{rest}}}"#)).map(|it| it.scopes);
        let stated =
            |all: &[&str]| GrantedScopes::Stated(all.iter().map(|&one| one.to_owned()).collect());
        assert_eq!(read(""), Ok(GrantedScopes::NotStated));
        assert_eq!(
            read(r#", "scope": "openid email""#),
            Ok(stated(&["openid", "email"]))
        );
        assert_eq!(read(r#", "scope": """#), Ok(stated(&[])));
        assert!(read(r#", "scope": ["openid"]"#).is_err());
    }
}

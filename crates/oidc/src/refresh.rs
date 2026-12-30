//! Asking the provider about somebody again, without them: with the refresh token that came with their sign-in.
//!
//! A provider says little when it refuses one. `invalid_grant` is its word for a person who was deactivated, for a
//! token that is too old, for one that was used before, and for more. So the answer here is only what is certain:
//! what is known of the *token* afterwards. What that says about the person is for whoever knows its history.

use std::fmt;
use std::time::Duration;

use reqwest::RequestBuilder;

use crate::Error;
use crate::cache::Need;
use crate::client::{Client, within};
use crate::http::{Answer, TIMEOUT, Unsent, send_once};
use crate::object::Object;
use crate::person::{Person, Profile, ProviderSession, Subject};
use crate::redemption::{Grant, GrantedScopes, Tokens, refresh_token, refusal, request};
use crate::settings::{OFFLINE_ACCESS, Settings};
use crate::token::{Kind, Now};

/// How long it takes at most to find out that the provider is there, and to read what it says about the person. With
/// the limit of the request between the two, all of it is over after [`LONGEST`].
const BEFORE: Duration = Duration::from_secs(6);
const AFTER: Duration = Duration::from_secs(4);

/// How long [`Client::refresh`] takes at most.
pub const LONGEST: Duration = BEFORE.saturating_add(TIMEOUT).saturating_add(AFTER);

/// Lets this server ask the provider about one person. Many providers give another one with each answer, and the one
/// before is worth nothing then. A secret, like a password for this one purpose.
#[derive(Clone, PartialEq, Eq)]
pub struct RefreshToken(String);

impl RefreshToken {
    #[must_use]
    pub fn new(token: String) -> Self {
        Self(token)
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RefreshToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RefreshToken(..)")
    }
}

/// What the provider answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refreshed {
    /// The person is still there, and this is what it says about them now.
    Known {
        person: Box<Person>,
        /// To ask with the next time. `None`: with the same one.
        next: Option<RefreshToken>,
    },
    /// `invalid_grant`: it does not take this token, for one of many reasons.
    Refused,
}

/// Why nobody knows more than before, by what became of the token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unrefreshed {
    /// The provider did not get it, or would not hear this server at all. The token is as good as before.
    #[error(transparent)]
    NotAsked(Error),
    /// It was sent, and no answer came back, or one that says nothing at all, such as the page of a proxy. It may have
    /// been used up.
    #[error(transparent)]
    Unanswered(Error),
    /// The provider took it, and what it says about the person cannot be used.
    #[error("{error}")]
    Unusable {
        error: Error,
        next: Option<RefreshToken>,
    },
}

/// The refresh token of a sign-in, if it is one that this server asked for and that outlives the person's session.
pub(crate) fn usable(tokens: &Tokens, settings: &Settings) -> Option<RefreshToken> {
    if !settings.asks_to_ask_again() {
        return None;
    }
    let token = tokens.refresh.clone()?;
    if let GrantedScopes::Stated(scopes) = &tokens.scopes
        && !scopes.iter().any(|scope| scope == OFFLINE_ACCESS)
    {
        tracing::warn!(
            "the sign-in provider gave a refresh token, and does not say that it granted offline_access: it is not \
             kept, because it may end with the session there"
        );
        return None;
    }
    Some(token)
}

/// The ID token of an answer to a refresh token. There is no attempt that it belongs to, so it need not have a nonce,
/// but it must be about the same person (OpenID Connect, 12.2).
struct RenewedIdToken<'a>(&'a str);

impl Kind for RenewedIdToken<'_> {
    const NAME: &'static str = "an ID token";
    const TYPES: &'static [&'static str] = &["JWT"];
    type Content = Person;

    fn content(&self, claims: &Object, now: Now) -> Result<Person, Error> {
        crate::id_token::check_age(claims, now)?;
        let subject = Subject::required(claims)?;
        if subject.as_str() != self.0 {
            return Err(Error::invalid("a renewed ID token is about somebody else"));
        }
        Ok(Person {
            subject,
            session: ProviderSession::optional(claims)?,
            logged_in_at: crate::id_token::said_login(claims),
            profile: Profile::read(claims),
        })
    }
}

/// How the token endpoint answered: whether it took the token.
enum Reply {
    Taken(Answer),
    Refused,
}

impl Client {
    /// Asks about the person `subject`, who gave this server `token` when they signed in.
    ///
    /// The provider is asked whether it is there before it gets the token, so that one that is away uses none up.
    ///
    /// # Errors
    ///
    /// Whatever goes wrong says nothing about the person: see [`Unrefreshed`].
    pub async fn refresh(
        &self,
        token: &RefreshToken,
        subject: &str,
    ) -> Result<Refreshed, Unrefreshed> {
        let ready = within(BEFORE, async {
            let provider = self.provider(Need::Fresh).await?;
            if !provider.is_recent() {
                self.require_presence().await?;
            }
            let post = self.http().await?;
            let metadata = &provider.value.metadata;
            let post = post.post(&metadata.token_endpoint);
            let grant = Grant::Refresh(token);
            Ok(request(post, &self.settings, metadata.secret_in, grant))
        });
        let request = ready.await.map_err(Unrefreshed::NotAsked)?;
        match reply(sent(request).await?)? {
            Reply::Refused => Ok(Refreshed::Refused),
            Reply::Taken(answer) => {
                let body = Object::read("its token answer", &answer.body);
                let next = refresh_token(&body.map_err(Unrefreshed::Unanswered)?);
                match within(AFTER, self.renewed(&answer, subject)).await {
                    Ok(person) => Ok(Refreshed::Known {
                        person: Box::new(person),
                        next,
                    }),
                    Err(error) => Err(Unrefreshed::Unusable { error, next }),
                }
            }
        }
    }

    async fn renewed(&self, answer: &Answer, subject: &str) -> Result<Person, Error> {
        let tokens = Tokens::read(answer)?;
        let person = self
            .token(&tokens.id_token, &RenewedIdToken(subject))
            .await?;
        let provider = self.provider(Need::Fresh).await?.value;
        self.completed(person, &provider.metadata, &tokens).await
    }
}

/// Sends the token. Whether the provider got it is what matters most if there is no answer.
async fn sent(request: RequestBuilder) -> Result<Answer, Unrefreshed> {
    let sending = async { Ok(send_once(request).await) };
    match within(TIMEOUT, sending).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(Unsent::NotSent(error))) => Err(Unrefreshed::NotAsked(error)),
        Ok(Err(Unsent::Sent(error))) | Err(error) => Err(Unrefreshed::Unanswered(error)),
    }
}

/// Only the one word that the standard has for it counts as a refusal of the token. Any other refusal is about this
/// server, such as a wrong client secret, or comes from a proxy.
fn reply(answer: Answer) -> Result<Reply, Unrefreshed> {
    if answer.status.is_success() {
        return Ok(Reply::Taken(answer));
    }
    let body = Object::read("its refusal", &answer.body).ok();
    let word = body.as_ref().and_then(|body| body.text("error").ok());
    if word == Some("invalid_grant") {
        return Ok(Reply::Refused);
    }
    Err(Unrefreshed::NotAsked(refusal(&answer)))
}

#[cfg(test)]
mod tests {
    use reqwest::StatusCode;

    use super::*;

    #[test]
    fn only_the_word_of_the_standard_refuses_a_token() {
        let answer = |status: u16, body: &str| {
            reply(Answer {
                status: StatusCode::from_u16(status).unwrap(),
                body: body.as_bytes().to_vec(),
            })
        };
        let refused = r#"{"error": "invalid_grant"}"#;
        assert!(matches!(answer(400, refused), Ok(Reply::Refused)));
        for (status, body) in [
            (401, r#"{"error": "invalid_client"}"#),
            (400, r#"{"error": "unauthorized_client"}"#),
            (400, r#"{"error": "invalid_scope"}"#),
            (400, r#"{"error": "Invalid_Grant"}"#),
            (400, r#"{"error_description": "invalid_grant"}"#),
            (400, "invalid_grant"),
            (404, "<h1>no such page</h1>"),
            (403, ""),
        ] {
            let not_asked = answer(status, body);
            assert!(
                matches!(not_asked, Err(Unrefreshed::NotAsked(_))),
                "{status} {body}"
            );
        }
    }

    #[test]
    fn a_token_is_not_shown() {
        let token = RefreshToken::new("SECRET".to_owned());
        let shown = format!(
            "{token:?} {:?}",
            Unrefreshed::Unusable {
                error: Error::invalid("x"),
                next: Some(token.clone()),
            }
        );
        assert!(!shown.contains("SECRET"), "{shown}");
    }
}

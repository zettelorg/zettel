//! From the credentials in a request to whoever sent it.

use std::convert::Infallible;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{Extensions, HeaderMap, HeaderValue, header};
use zettel_api::{ApiErrorCode, ApiTokenSecret, WorkspaceId};
use zettel_db::{
    Arrival, Channel, Credential, Db, DbError, InstanceAdmin, NamedChange, Principal, Refusal,
    SecretHash, SessionPrincipal, SessionSecret,
};

use super::SessionCookie;
use crate::AppState;
use crate::app_error::AppError;
use crate::http::client_info;

/// What a request shows to prove who sent it.
#[derive(Debug)]
pub(crate) enum Presented {
    Nothing,
    Session(SecretHash<SessionSecret>),
    Token(SecretHash<ApiTokenSecret>),
    /// The session of the person for whom the assistant of the server asks. No request from outside shows this:
    /// see [`channel`].
    Assistant(SecretHash<SessionSecret>),
}

impl Presented {
    /// The SHA-256 of the secret, if there is one.
    pub(crate) fn hash(&self) -> Option<[u8; 32]> {
        match self {
            Self::Nothing => None,
            Self::Session(secret) | Self::Assistant(secret) => Some(secret.as_bytes()),
            Self::Token(secret) => Some(secret.as_bytes()),
        }?
        .try_into()
        .ok()
    }
}

/// Reads the credentials without asking the database, of a request that came by `channel`.
///
/// The assistant shows the session of its person, and that makes it the assistant and nobody else: whoever asks
/// for a person or for a program has to say what becomes of it. Anything else that it shows is nothing.
pub(crate) fn presented(headers: &HeaderMap, cookie: SessionCookie, channel: Channel) -> Presented {
    match (channel, by_headers(headers, cookie)) {
        (Channel::Rest | Channel::Mcp, shown) => shown,
        (Channel::Assistant, Presented::Session(secret)) => Presented::Assistant(secret),
        (
            Channel::Assistant,
            Presented::Nothing | Presented::Token(_) | Presented::Assistant(_),
        ) => Presented::Nothing,
    }
}

/// The cookie counts only without an `Authorization` header, even a useless one. The cross-site
/// rule lets a request with that header pass, so if its cookie counted too, any junk in the header
/// would switch that rule off.
fn by_headers(headers: &HeaderMap, cookie: SessionCookie) -> Presented {
    let mut authorization = headers.get_all(header::AUTHORIZATION).iter();
    match (authorization.next(), authorization.next()) {
        (None, _) => cookie.read(headers).map_or(Presented::Nothing, |secret| {
            Presented::Session(SecretHash::of(&secret))
        }),
        (Some(value), None) => bearer(value).map_or(Presented::Nothing, |secret| {
            Presented::Token(SecretHash::of(&secret))
        }),
        // Two of them: nobody can say which one was meant.
        (Some(_), Some(_)) => Presented::Nothing,
    }
}

/// The API token in `Bearer ztl_pat_…`, if its checksum is right.
fn bearer(value: &HeaderValue) -> Option<ApiTokenSecret> {
    let (scheme, secret) = value.to_str().ok()?.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| secret.trim().to_owned())
        .and_then(|secret| ApiTokenSecret::try_from(secret).ok())
}

/// Goes with a request when the database was asked who sent it, and did not answer in time. Whoever wants to
/// know is told so at once, instead of waiting for as long again.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NotAnswered;

/// Where to look up who sent the request.
fn directory<'a>(parts: &Parts, state: &'a AppState) -> Result<&'a Db, AppError> {
    if parts.extensions.get::<NotAnswered>().is_some() {
        let error = anyhow::anyhow!("nobody could say who sent this request");
        return Err(DbError::Unavailable(error).into());
    }
    Ok(state.db())
}

async fn session(
    secret: &SecretHash<SessionSecret>,
    parts: &Parts,
    state: &AppState,
) -> Result<Option<SessionPrincipal>, AppError> {
    let client = client_info(parts, &state.config().trusted_proxies);
    let directory = directory(parts, state)?;
    let found = directory.principal_by_session(secret, client).await?;
    Ok(found.map(|person| person.naming(change(parts))))
}

/// The name that the request gives its change: see `http::once`.
fn change(parts: &Parts) -> Option<NamedChange> {
    parts.extensions.get().copied()
}

/// Which way a request came. Whoever passes one on inside the server says so in its extensions, which
/// nobody can fill from outside: no header, cookie, address or body becomes one.
pub(crate) fn channel(extensions: &Extensions) -> Channel {
    let channel = extensions.get::<Channel>().copied();
    channel.unwrap_or(Channel::Rest)
}

/// Whoever sent the request, a person or a program.
pub(crate) async fn principal(
    parts: &Parts,
    state: &AppState,
) -> Result<Option<Principal>, AppError> {
    let arrival = arrival(parts, state, None).await?;
    Ok(arrival.map(Arrival::into_caller))
}

/// The same, with what they are in the workspace that the request asks for. Both are one question to the database, and
/// whoever goes into that workspace ([`Db::let_in`]) asks no other.
pub(super) async fn arrival(
    parts: &Parts,
    state: &AppState,
    workspace: Option<WorkspaceId>,
) -> Result<Option<Arrival>, AppError> {
    let channel = channel(&parts.extensions);
    let found = match presented(&parts.headers, state.session_cookie(), channel) {
        Presented::Nothing => return Ok(None),
        Presented::Session(secret) => {
            let client = client_info(parts, &state.config().trusted_proxies);
            let directory = directory(parts, state)?;
            directory
                .session_arrives(&secret, client, workspace)
                .await?
        }
        Presented::Token(secret) => {
            let directory = directory(parts, state)?;
            directory.token_arrives(&secret, channel, workspace).await?
        }
        // A session that has ended is nobody here either. The person did not come themselves, so this is no
        // use of it, and nothing is written down about it. It changes nothing, so it names nothing.
        Presented::Assistant(secret) => {
            let directory = directory(parts, state)?;
            return Ok(directory.assistant_arrives(&secret, workspace).await?);
        }
    };
    Ok(found.map(|caller| caller.naming(change(parts))))
}

/// The AI client that sent the request to `/api/mcp`. A session cookie does not count there.
pub(crate) async fn ai_client(
    parts: &Parts,
    state: &AppState,
) -> Result<Option<Principal>, AppError> {
    let shown = presented(&parts.headers, state.session_cookie(), Channel::Mcp);
    let Presented::Token(secret) = shown else {
        return Ok(None);
    };
    let directory = directory(parts, state)?;
    Ok(directory.principal_by_token(&secret, Channel::Mcp).await?)
}

/// Whoever sent the request, for a connection that outlives it and has to look them up again. List it
/// after `Scoped`, which is what decides whether they may get in. The assistant keeps nothing open: what it
/// may read is asked anew with each of its requests.
#[derive(Debug)]
pub(crate) struct Caller(pub(crate) Principal);

impl FromRequestParts<AppState> for Caller {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let caller = principal(parts, state)
            .await?
            .ok_or(Refusal::SIGN_IN_FIRST)?;
        match caller.credential() {
            Credential::Session { .. } | Credential::Token { .. } => Ok(Self(caller)),
            Credential::Assistant { .. } => Err(Refusal::ASSISTANT_ONLY_READS.into()),
        }
    }
}

/// The secret in the session cookie, for signing out. Whether it is valid does not matter then.
#[derive(Debug)]
pub(crate) struct PresentedSession(pub(crate) Option<SecretHash<SessionSecret>>);

impl FromRequestParts<AppState> for PresentedSession {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        let channel = channel(&parts.extensions);
        Ok(Self(
            match presented(&parts.headers, state.session_cookie(), channel) {
                Presented::Session(secret) => Some(secret),
                // The assistant does not sign its person out.
                Presented::Nothing | Presented::Token(_) | Presented::Assistant(_) => None,
            },
        ))
    }
}

/// The person at the browser, for public routes that answer differently to one who is signed in.
/// An API token is not a person, so with one this is `None`.
#[derive(Debug)]
pub(crate) struct MaybeSession(pub(crate) Option<SessionPrincipal>);

impl FromRequestParts<AppState> for MaybeSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let channel = channel(&parts.extensions);
        match presented(&parts.headers, state.session_cookie(), channel) {
            Presented::Session(secret) => session(&secret, parts, state).await.map(Self),
            Presented::Nothing | Presented::Token(_) => Ok(Self(None)),
            Presented::Assistant(_) => Err(Refusal::ASSISTANT_ONLY_READS.into()),
        }
    }
}

/// The person at the browser. 401 when nobody is signed in, and 403 for a valid API token: it is
/// known, but no person. Nor is the assistant, which only has the session of one: no handler gets a person
/// from it, so it does nothing that takes one.
#[derive(Debug)]
pub(crate) struct CurrentSession(pub(crate) SessionPrincipal);

impl FromRequestParts<AppState> for CurrentSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let channel = channel(&parts.extensions);
        let person = match presented(&parts.headers, state.session_cookie(), channel) {
            Presented::Nothing => None,
            Presented::Session(secret) => session(&secret, parts, state).await?,
            Presented::Assistant(_) => return Err(Refusal::ASSISTANT_ONLY_READS.into()),
            Presented::Token(secret) => match directory(parts, state)?
                .principal_by_token(&secret, channel)
                .await?
            {
                None => None,
                Some(_program) => {
                    return Err(AppError::refused(
                        ApiErrorCode::Forbidden,
                        "an API token cannot do this, sign in with a browser",
                    ));
                }
            },
        };
        person
            .map(Self)
            .ok_or_else(|| Refusal::SIGN_IN_FIRST.into())
    }
}

/// The program that sent the request, with its API token. 403 for a person at a browser, who is known but
/// no program.
#[derive(Debug)]
pub(crate) struct CurrentProgram(pub(crate) Principal);

impl FromRequestParts<AppState> for CurrentProgram {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let caller = principal(parts, state)
            .await?
            .ok_or(Refusal::SIGN_IN_FIRST)?;
        match caller.credential() {
            Credential::Token { .. } => Ok(Self(caller)),
            Credential::Session { .. } | Credential::Assistant { .. } => Err(AppError::refused(
                ApiErrorCode::Forbidden,
                "only an API token can ask about itself",
            )),
        }
    }
}

/// An admin of this server, at a browser. 403 for everyone else who is signed in.
#[derive(Debug)]
pub(crate) struct AsInstanceAdmin(pub(crate) InstanceAdmin);

impl FromRequestParts<AppState> for AsInstanceAdmin {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let CurrentSession(person) = CurrentSession::from_request_parts(parts, state).await?;
        let admin = person.instance_admin().map(Self);
        admin.ok_or_else(|| Refusal::NOT_AN_ADMIN.into())
    }
}

/// Somebody at a browser who makes workspaces on this server: an admin of it, or if it is set to that, everybody
/// whom its admins have let in as more than a guest. How many they have made is asked by `Db::create_workspace`, which also asks all of this again.
#[derive(Debug)]
pub(crate) struct AsWorkspaceMaker(pub(crate) SessionPrincipal);

impl FromRequestParts<AppState> for AsWorkspaceMaker {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let CurrentSession(person) = CurrentSession::from_request_parts(parts, state).await?;
        state.db().makes_workspaces(&person).await?;
        Ok(Self(person))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COOKIE: &str =
        "zettel_session=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn kind(authorization: &[&str]) -> &'static str {
        kind_on(Channel::Rest, authorization)
    }

    fn kind_on(channel: Channel, authorization: &[&str]) -> &'static str {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static(COOKIE));
        for value in authorization {
            headers.append(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        }
        match presented(&headers, SessionCookie::Plain, channel) {
            Presented::Nothing => "nothing",
            Presented::Session(_) => "session",
            Presented::Token(_) => "token",
            Presented::Assistant(_) => "assistant",
        }
    }

    #[test]
    fn the_assistant_shows_a_session_and_nothing_else() {
        let secret = ApiTokenSecret::from_bytes(&[7; 32]);
        let token = format!("Bearer {}", secret.expose());
        assert_eq!(kind_on(Channel::Assistant, &[]), "assistant");
        assert_eq!(kind_on(Channel::Assistant, &[&token]), "nothing");
        assert_eq!(kind_on(Channel::Assistant, &["junk"]), "nothing");
        assert_eq!(kind_on(Channel::Mcp, &[]), "session");
        assert_eq!(kind_on(Channel::Mcp, &[&token]), "token");
        assert!(channel(&Extensions::new()) == Channel::Rest);
    }

    #[test]
    fn the_authorization_header_decides_whether_the_cookie_counts() {
        let secret = ApiTokenSecret::from_bytes(&[7; 32]);
        let good = format!("Bearer {}", secret.expose());
        assert_eq!(kind(&[]), "session");
        assert_eq!(kind(&[&good]), "token");
        assert_eq!(kind(&[&good.replacen("Bearer", "bearer", 1)]), "token");
        for useless in ["", "Bearer", "Bearer ", "Basic YTpi", secret.expose()] {
            assert_eq!(kind(&[useless]), "nothing", "{useless}");
        }
        assert_eq!(kind(&[&format!("{good}0")]), "nothing", "a wrong checksum");
        assert_eq!(kind(&[&good, &good]), "nothing", "two headers");
    }
}

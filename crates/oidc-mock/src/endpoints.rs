use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::Router;
use axum::extract::{Form, OriginalUri, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Redirect, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use url::Url;

use crate::grants::{self, Granted, Refusal, authenticate};
use crate::signer::random_text;
use crate::tokens::id_claims;
use crate::{Counts, Endpoint, Misbehaviour, Shared, Trouble};

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    let endpoints = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/authorize/", get(authorize))
        .route("/jwks/", get(keys))
        .route("/token/", post(token))
        .route("/userinfo/", get(userinfo))
        .with_state(shared);
    Router::new().nest("/application/o/zettel", endpoints)
}

impl Shared {
    /// Counts a request, and answers it if the endpoint is in trouble.
    async fn trouble(&self, endpoint: Endpoint) -> Option<Response> {
        let trouble = {
            let mut state = self.state();
            count(&mut state.counts, endpoint);
            let mut rules = state.misbehaviour.iter();
            rules.find_map(|how| match_trouble(how, endpoint))
        }?;
        match trouble {
            Trouble::Status(status, body) => {
                let status = StatusCode::from_u16(status).unwrap_or(StatusCode::IM_A_TEAPOT);
                Some((status, body).into_response())
            }
            Trouble::Redirect => {
                let target = format!("{}.well-known/openid-configuration", self.issuer);
                Some(Redirect::temporary(&target).into_response())
            }
            Trouble::TooLarge => Some(vec![b' '; 1024 * 1024].into_response()),
            Trouble::Hangs => std::future::pending().await,
            Trouble::Late(seconds) => {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                None
            }
            Trouble::Held => {
                // An error would only mean that there is no door: nobody closes the semaphore.
                if let Ok(through) = self.door.acquire().await {
                    through.forget();
                }
                None
            }
        }
    }
}

fn match_trouble(how: &Misbehaviour, endpoint: Endpoint) -> Option<Trouble> {
    if *how == Misbehaviour::Down {
        return Some(Trouble::Status(503, String::new()));
    }
    if let Misbehaviour::At(at, trouble) = how
        && *at == endpoint
    {
        return Some(trouble.clone());
    }
    None
}

fn count(counts: &mut Counts, endpoint: Endpoint) {
    let counter = match endpoint {
        Endpoint::Discovery => &mut counts.discovery,
        Endpoint::Keys => &mut counts.keys,
        Endpoint::Token => &mut counts.token,
        Endpoint::Userinfo => &mut counts.userinfo,
    };
    *counter += 1;
}

async fn discovery(State(shared): State<Arc<Shared>>) -> Response {
    if let Some(trouble) = shared.trouble(Endpoint::Discovery).await {
        return trouble;
    }
    Json(shared.discovery()).into_response()
}

/// The page of the provider that a browser is sent to: see [`crate::MockProvider::welcome`].
async fn authorize(State(shared): State<Arc<Shared>>, OriginalUri(uri): OriginalUri) -> Response {
    let log_in = || {
        let url = Url::parse(&shared.issuer)?.join(&uri.to_string())?;
        let mut fields = url.query_pairs();
        let hint = fields.find(|(name, _)| name == "login_hint");
        let (_, name) = hint.context("nobody logs in")?;
        let who = {
            let state = shared.state();
            let who = state.people.iter().find(|who| who.username == name);
            who.context("no such account")?.clone()
        };
        shared.authorize(url.as_str(), &who)
    };
    match log_in() {
        Ok(back) => Redirect::to(&back).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, format!("{error:#}")).into_response(),
    }
}

async fn keys(State(shared): State<Arc<Shared>>) -> Response {
    if let Some(trouble) = shared.trouble(Endpoint::Keys).await {
        return trouble;
    }
    let state = shared.state();
    let other = state.misbehaviour.iter().find_map(|how| {
        if let Misbehaviour::KeySet(set) = how {
            return Some(set.clone());
        }
        None
    });
    Json(other.unwrap_or_else(|| state.signer.key_set())).into_response()
}

async fn token(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Form(form): Form<grants::Form>,
) -> Response {
    if let Some(trouble) = shared.trouble(Endpoint::Token).await {
        return trouble;
    }
    let header = authorization(&headers);
    if shared
        .state()
        .misbehaviour
        .contains(&Misbehaviour::EchoedRequest)
    {
        let everything = format!("{} {form:?}", header.unwrap_or_default());
        let body = Json(json!({ "error": everything, "error_description": everything }));
        return (StatusCode::BAD_REQUEST, body).into_response();
    }
    let answer = shared.exchange(header, &form);
    let is_lost = Misbehaviour::LosesTheAnswer;
    if shared.state().misbehaviour.contains(&is_lost) {
        return std::future::pending().await;
    }
    match answer {
        Ok(Ok(answer)) => ([(CACHE_CONTROL, "no-store")], Json(answer)).into_response(),
        Ok(Err(refusal)) => {
            let status = match refusal {
                Refusal::InvalidClient => StatusCode::UNAUTHORIZED,
                Refusal::InvalidRequest | Refusal::InvalidGrant | Refusal::UnsupportedGrantType => {
                    StatusCode::BAD_REQUEST
                }
            };
            (status, Json(json!({ "error": refusal.word() }))).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

async fn userinfo(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(trouble) = shared.trouble(Endpoint::Userinfo).await {
        return trouble;
    }
    let state = shared.state();
    let token = authorization(&headers).and_then(|it| it.strip_prefix("Bearer "));
    let Some(who) = token.and_then(|token| state.grants.who_has(token)) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut claims = Value::Object(who.claims());
    for how in &state.misbehaviour {
        if let Misbehaviour::Userinfo(name, value) = how {
            claims[name] = value.clone();
        }
    }
    Json(claims).into_response()
}

fn authorization(headers: &HeaderMap) -> Option<&str> {
    headers.get(AUTHORIZATION)?.to_str().ok()
}

impl Shared {
    /// The token endpoint: checks the client, then the code, and makes the tokens. The outer error
    /// is a fault of this mock.
    fn exchange(
        &self,
        header: Option<&str>,
        form: &grants::Form,
    ) -> Result<Result<Value, Refusal>> {
        let discovery = self.discovery();
        let methods = discovery["token_endpoint_auth_methods_supported"].as_array();
        let methods: Vec<&str> = methods
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if let Err(refusal) = authenticate(header, form, (&methods, &self.client_secret)) {
            return Ok(Err(refusal));
        }
        let mut guard = self.state();
        let state = &mut *guard;
        state.secrets.extend(form.get("code_verifier").cloned());
        let granted = match state.granted(form) {
            Ok(granted) => granted,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let (who, nonce, asked) = match granted {
            Granted::Code(grant) => (grant.who, Some(grant.request.nonce), grant.request.scope),
            Granted::Refreshed(who, scope) => (who, None, scope),
        };
        let scope = state.refreshes.granted_scope(&asked);
        let claims = id_claims(&self.issuer, &who, nonce.as_deref())?;
        let id_token = self.sign(state, "JWT", claims)?;
        let access_token = random_text()?;
        state.secrets.push(access_token.clone());
        let next = state.refreshes.next(form, &who, &scope)?;
        state.secrets.extend(next.clone());
        state.grants.add_access(access_token.clone(), who);
        let mut answer = json!({
            "access_token": access_token,
            "token_type": "Bearer",
            "scope": scope,
            "expires_in": 300,
            "id_token": id_token,
        });
        if let Some(next) = next {
            answer["refresh_token"] = json!(next);
        }
        for how in &state.misbehaviour {
            if let Misbehaviour::TokenAnswer(name, value) = how {
                answer[name] = value.clone();
            }
        }
        Ok(Ok(answer))
    }
}

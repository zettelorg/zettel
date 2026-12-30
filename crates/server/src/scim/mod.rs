//! `/api/scim/v2`: where the sign-in provider says by itself who there is and who is in which group (SCIM 2.0, RFC 7643
//! and 7644).
//!
//! The one who calls is a program of the provider, with a secret that an admin of the server has made for it. That secret
//! is no session and no API token: it opens these routes and no other, and these take nothing else. So they are not in the
//! document of the API, and no command and no tool is made of them. What the provider reads here is its own list, as it
//! has written it. What follows from the list for accounts is in `crates/db/src/sso/scim`.
//!
//! As little of the standard is here as providers need: people, groups, `PATCH`, and the question which one has a name.

mod admin;
mod answer;
mod filter;
mod follow;
mod groups;
mod patch;
mod people;
mod resource;

pub use follow::follow_the_list;
pub(crate) use follow::soon;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::header;
use axum::http::request::Parts;
use axum::routing::get;
use serde::Deserialize;
use serde_json::Value;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, ScimSecret};
use zettel_db::sso::{ScimCaller, ScimWanted};
use zettel_db::{DbError, SecretHash};

use self::answer::ScimError;
use self::filter::Filter;
use self::resource::unusable;
use crate::AppState;
use crate::app_error::AppError;
use crate::http::{Client, ProviderTurn, check_values, parse};

/// The address of the list, after that of the server.
pub(crate) const BASE: &str = "/api/scim/v2";

/// A group with 10,000 members is 600 kB.
const BODY_LIMIT: usize = 1024 * 1024;

/// Most that are listed at once.
const PAGE: u32 = 200;

/// The routes of admins, which are as all others.
pub(crate) fn settings() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(admin::get_scim_settings, admin::remove_scim_access))
        .routes(routes!(admin::create_scim_secret))
        .routes(routes!(admin::answer_scim_held))
}

/// Those of the provider.
pub(crate) fn routes() -> Router<AppState> {
    let list = Router::new()
        .route("/ServiceProviderConfig", get(answer::config))
        .route("/ResourceTypes", get(answer::resource_types))
        .route("/Schemas", get(answer::schemas))
        .route("/Users", get(people::list).post(people::add))
        .route(
            "/Users/{id}",
            get(people::one)
                .put(people::put)
                .patch(people::patch)
                .delete(people::delete),
        )
        .route("/Groups", get(groups::list).post(groups::add))
        .route(
            "/Groups/{id}",
            get(groups::one)
                .put(groups::put)
                .patch(groups::patch)
                .delete(groups::delete),
        );
    Router::new().nest(BASE, list.layer(DefaultBodyLimit::max(BODY_LIMIT)))
}

/// The provider, which has shown the secret. It holds one of the few turns that there are for it.
struct Caller {
    list: ScimCaller,
    _turn: ProviderTurn,
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = ScimError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ScimError> {
        let Ok(client) = Client::from_request_parts(parts, state).await;
        let limits = state.limits();
        let Some(list) = admitted(parts, state, &client).await? else {
            limits.no_provider(client.ip)?;
            return Err(ScimError::unknown_caller());
        };
        limits.provider()?;
        let _turn = limits.provider_turn().await?;
        Ok(Self { list, _turn })
    }
}

/// `None` for a request that does not come from the provider.
async fn admitted(
    parts: &Parts,
    state: &AppState,
    client: &Client,
) -> Result<Option<ScimCaller>, AppError> {
    let (Some(provider), Some(secret)) = (state.sso(), shown(parts)) else {
        return Ok(None);
    };
    let _asking = state.limits().stranger(client).await?;
    let issuer = &provider.config().issuer;
    let list = state.db().admit_scim(SecretHash::of(&secret), issuer).await;
    match list {
        Ok(list) => Ok(Some(list)),
        Err(DbError::Refused(refusal)) if refusal.code == ApiErrorCode::Unauthenticated => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// `Bearer` and the secret, once. A cookie is not looked at.
fn shown(parts: &Parts) -> Option<ScimSecret> {
    let mut all = parts.headers.get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (all.next(), all.next()) else {
        return None;
    };
    let (scheme, secret) = value.to_str().ok()?.split_once(' ')?;
    let is_bearer = scheme.eq_ignore_ascii_case("bearer");
    is_bearer
        .then(|| secret.trim().to_owned())
        .and_then(|secret| secret.try_into().ok())
}

/// A body as JSON, whatever it says that it is: providers write `application/scim+json`, or `application/json`. No page of
/// another site gets here, because that cannot send the secret.
struct Sent(Value);

impl FromRequest<AppState> for Sent {
    type Rejection = ScimError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ScimError> {
        let bytes = Bytes::from_request(request, state).await;
        let bytes = bytes.map_err(AppError::from)?;
        check_values(&bytes)?;
        Ok(Self(parse(&bytes)?))
    }
}

/// The resource that an address names. An id that is none is nobody's.
struct Id(Uuid);

impl FromRequestParts<AppState> for Id {
    type Rejection = ScimError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ScimError> {
        let path = Path::<String>::from_request_parts(parts, state).await;
        let id = path.ok().and_then(|Path(id)| Uuid::try_parse(&id).ok());
        id.map(Self).ok_or_else(ScimError::not_found)
    }
}

/// Which part of a list is asked for.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    filter: Option<String>,
    start_index: Option<i64>,
    count: Option<i64>,
}

/// The same, as the database takes it. `name` is the attribute that says what somebody or something is called.
struct Part {
    wanted: ScimWanted,
    /// How many come before it, and how many are wanted.
    range: (u32, u32),
}

impl Part {
    fn of(parts: &Parts, name: &str) -> Result<Self, ScimError> {
        let Ok(Query(asked)) = Query::<Asked>::try_from_uri(&parts.uri) else {
            return Err(unusable("invalidValue", "startIndex and count are numbers").into());
        };
        let wanted = match asked.filter.as_deref() {
            None => ScimWanted::All,
            Some(filter) => wanted(filter, name)?,
        };
        let most = |number: i64| u32::try_from(number.max(0)).unwrap_or(u32::MAX);
        Ok(Self {
            wanted,
            range: (
                // It counts from 1, and what is less means 1.
                most(asked.start_index.unwrap_or(1).saturating_sub(1)),
                most(asked.count.unwrap_or(PAGE.into())).min(PAGE),
            ),
        })
    }
}

fn wanted(filter: &str, name: &str) -> Result<ScimWanted, ScimError> {
    let not_one = unusable(
        "invalidFilter",
        "this server looks for one by its name, its externalId or its id: `userName eq \"ana\"`",
    );
    let Filter { attribute, value } = Filter::read(filter).ok_or(not_one)?;
    Ok(match attribute.as_str() {
        "externalid" => ScimWanted::External(value),
        // Nobody has an id that is none.
        "id" => ScimWanted::Id(Uuid::try_parse(&value).unwrap_or_default()),
        attribute if attribute == name => ScimWanted::Named(value),
        _ => return Err(not_one.into()),
    })
}

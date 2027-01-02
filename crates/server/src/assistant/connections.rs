//! `/api/admin/assistant`: the connections to providers.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_ai::{Address, ProviderKey, Side};
use zettel_api::{
    AiAddress, AiCheckInput, AiConnection, AiConnectionId, AiConnectionInput, AiDestination,
    AiKeyChange, AiKeyState, AiOverview, AiPlace, AiSecretKey,
};
use zettel_db::assistant::{NewKey, SealedKey, StoredConnection, WantedConnection};

use super::Assistant;
use super::checks::{self, Wanted};
use super::vault::{self, Purpose};
use super::way::{NoWay, Reason, on, to_provider};
use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// The most models that one connection offers.
const MOST_MODELS: usize = 50;

#[derive(Debug, Deserialize)]
pub(crate) struct ConnectionPath {
    connection_id: AiConnectionId,
}

/// The connections to providers of language models, and the workspaces that one can be for.
///
/// No key is in it, only the last four characters of each.
#[utoipa::path(
    get,
    path = "/api/admin/assistant",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The connections", body = AiOverview),
        Refusals,
    )
)]
pub(crate) async fn get_assistant_overview(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<AiOverview>, AppError> {
    let assistant = state.assistant();
    let connections = state.db().ai_connections(&admin).await?;
    Ok(Json(AiOverview {
        secret_key: match assistant.vault {
            Some(_) => AiSecretKey::Set,
            None => AiSecretKey::Missing,
        },
        connections: (connections.into_iter())
            .map(|connection| shown(assistant, connection))
            .collect(),
        workspaces: state.db().workspaces_for_ai(&admin).await?,
    }))
}

/// Adds a connection to a provider.
///
/// Nothing is sent there. Only an admin of the server can enter an address, because it may be in the network of the server.
///
/// `bad_request`: the address is none that a provider can have, or has no https outside the network of the server
/// (`field` is `address`). There is a key, and the server has no `ZETTEL_SECRET_KEY` to keep it with (`field` is
/// `key`). `conflict`: a new connection has no key to keep.
#[utoipa::path(
    post,
    path = "/api/admin/assistant/connections",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("add")),
    ),
    request_body = AiConnectionInput,
    responses(
        (status = 201, description = "The new connection", body = AiConnection),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn add_assistant_connection(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(input): Body<AiConnectionInput>,
) -> Result<(StatusCode, Json<AiConnection>), AppError> {
    on(&state)?;
    let id = AiConnectionId::generate();
    let ready = Ready::new(state.assistant(), id, &input)?;
    let wanted = ready.wanted(&input);
    let added = state.db().add_ai_connection(&admin, id, wanted).await?;
    Ok((StatusCode::CREATED, Json(shown(state.assistant(), added))))
}

/// Changes a connection.
///
/// What came of the last check is forgotten. A workspace whose model is not there any more, or that may not choose the connection any more, has no assistant
/// until its admins choose again. If the beginning of the address changes, everybody is asked again before anything of theirs goes there. Each such workspace has
/// a line about it in its log.
///
/// If the kind of provider or the beginning of the address changes while a model over it reads the pages for search by meaning,
/// the one that comes with the server reads them all again.
///
/// `bad_request`: as for a new one. `conflict`: the key cannot be kept, because it was entered for another address or
/// another kind of provider.
#[utoipa::path(
    put,
    path = "/api/admin/assistant/connections/{connection_id}",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("connection_id" = AiConnectionId, Path),
    ),
    request_body = AiConnectionInput,
    responses(
        (status = 200, description = "The changed connection", body = AiConnection),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_assistant_connection(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(ConnectionPath { connection_id: id }): PathParams<ConnectionPath>,
    Body(input): Body<AiConnectionInput>,
) -> Result<Json<AiConnection>, AppError> {
    on(&state)?;
    let ready = Ready::new(state.assistant(), id, &input)?;
    let changing = state.clone();
    let work = async move {
        let wanted = ready.wanted(&input);
        let changed = changing.db().change_ai_connection(&admin, id, wanted);
        let changed = changed.await;
        // Also if nobody knows whether it was changed.
        forget(&changing, id);
        changed
    };
    let changed = state.to_its_end(work).await??;
    Ok(Json(shown(state.assistant(), changed)))
}

/// Nothing that was made of the connection as it was goes on: no check, and no model that reads pages over it.
fn forget(state: &AppState, id: AiConnectionId) {
    state.assistant().checks.forget(id);
    if let Some(meaning) = state.meaning() {
        meaning.forget_connection(id);
    }
}

/// Deletes a connection with its key.
///
/// Workspaces that use it have no assistant any more, and a line about it in their logs.
/// If a model over it reads the pages for search by meaning, the one that comes with the server reads them all again.
#[utoipa::path(
    delete,
    path = "/api/admin/assistant/connections/{connection_id}",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("connection_id" = AiConnectionId, Path),
    ),
    responses(
        (status = 204, description = "The connection is gone"),
        Refusals,
    )
)]
pub(crate) async fn delete_assistant_connection(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(ConnectionPath { connection_id: id }): PathParams<ConnectionPath>,
) -> Result<StatusCode, AppError> {
    let changing = state.clone();
    let work = async move {
        let deleted = changing.db().delete_ai_connection(&admin, id).await;
        forget(&changing, id);
        deleted
    };
    state.to_its_end(work).await??;
    Ok(StatusCode::NO_CONTENT)
}

/// Begins to check whether a connection works.
///
/// The overview says what came of it. Asks the provider for its models. With a model it also sends a greeting, asks it to use a tool and perhaps sends a
/// long text, all of them made up, which costs a few thousand tokens. If a check is running already, it goes on.
///
/// `conflict`: the key has to be entered again.
#[utoipa::path(
    post,
    path = "/api/admin/assistant/connections/{connection_id}/check",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("connection_id" = AiConnectionId, Path),
    ),
    request_body = AiCheckInput,
    responses(
        (status = 204, description = "It is being checked"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn start_assistant_check(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(ConnectionPath { connection_id: id }): PathParams<ConnectionPath>,
    Body(input): Body<AiCheckInput>,
) -> Result<StatusCode, AppError> {
    let on = on(&state)?;
    let stored = state.db().ai_connection(&admin, id).await?;
    let endpoint = to_provider(state.assistant().vault.as_ref(), on, Reason::Check(&stored));
    let endpoint = endpoint.map_err(|why| match why {
        NoWay::KeyClosed => UNREADABLE.into(),
        NoWay::NoAddress(why) => about("address", why),
        NoWay::Broken(broken) => AppError::Internal(broken.into()),
    })?;
    let wanted = Wanted {
        connection: stored,
        endpoint,
        model: input.model,
    };
    checks::start(&state, admin, wanted);
    Ok(StatusCode::NO_CONTENT)
}

const UNREADABLE: zettel_db::Refusal = zettel_db::Refusal::new(
    zettel_api::ApiErrorCode::Conflict,
    "this server cannot read the key of the connection: enter it again",
);

/// What was entered, once it is known to be possible.
struct Ready {
    address: AiAddress,
    origin: AiAddress,
    key: SealedChange,
}

enum SealedChange {
    Keep,
    None,
    Sealed(SealedKey),
}

impl Ready {
    fn new(
        assistant: &Assistant,
        id: AiConnectionId,
        input: &AiConnectionInput,
    ) -> Result<Self, AppError> {
        if input.models.len() > MOST_MODELS {
            return Err(about("models", "a connection offers up to 50 models"));
        }
        for (field, tokens) in [
            ("person_daily_tokens", input.person_daily_tokens),
            ("workspace_daily_tokens", input.workspace_daily_tokens),
        ] {
            if tokens == 0 {
                return Err(about(
                    field,
                    "at least 1. To stop it, take the connection away",
                ));
            }
        }
        let address = parsed(&input.address)?;
        let origin = ai_address(address.origin())?;
        let key = match &input.key {
            AiKeyChange::Keep => SealedChange::Keep,
            AiKeyChange::None => SealedChange::None,
            AiKeyChange::Set { key } => {
                let vault = assistant.vault.as_ref().ok_or_else(|| {
                    about(
                        "key",
                        "this server cannot keep a key, because ZETTEL_SECRET_KEY is not set",
                    )
                })?;
                let purpose = Purpose {
                    connection: id,
                    provider: input.provider,
                    origin: origin.as_str(),
                };
                SealedChange::Sealed(vault::seal(vault, key, purpose).map_err(AppError::Internal)?)
            }
        };
        Ok(Self {
            // As it is used: without a slash at the end, and with the name in lower case.
            address: ai_address(address.as_str().to_owned())?,
            origin,
            key,
        })
    }

    fn wanted<'a>(&'a self, input: &'a AiConnectionInput) -> WantedConnection<'a> {
        WantedConnection {
            name: &input.name,
            provider: input.provider,
            address: &self.address,
            origin: &self.origin,
            key: match &self.key {
                SealedChange::Keep => NewKey::Keep,
                SealedChange::None => NewKey::None,
                SealedChange::Sealed(sealed) => NewKey::Sealed(sealed),
            },
            models: &input.models,
            reach: &input.reach,
            person_daily_tokens: input.person_daily_tokens,
            workspace_daily_tokens: input.workspace_daily_tokens,
        }
    }
}

fn about(field: &str, message: impl Into<String>) -> AppError {
    AppError::bad_request(field, message)
}

fn parsed(address: &AiAddress) -> Result<Address, AppError> {
    Address::parse(address.as_str()).map_err(|error| about("address", error.to_string()))
}

/// Punycode can make an address longer than what was entered.
fn ai_address(address: String) -> Result<AiAddress, AppError> {
    AiAddress::try_from(address).map_err(|error| about("address", error.to_string()))
}

/// The key of a stored connection.
enum Key {
    None,
    Open(ProviderKey),
    /// Without the secret key of the server that sealed it.
    Closed,
}

fn key_of(assistant: &Assistant, stored: &StoredConnection) -> Key {
    let Some(sealed) = &stored.key else {
        return Key::None;
    };
    let vault = assistant.vault.as_ref();
    match vault.and_then(|vault| vault::open(vault, sealed, stored.into())) {
        Some(key) => Key::Open(key),
        None => Key::Closed,
    }
}

/// Where text goes, for whoever has to decide about it.
pub(crate) fn destination(origin: AiAddress) -> AiDestination {
    let side = Address::parse(origin.as_str()).map(|address| address.side());
    AiDestination {
        place: match side {
            Ok(Side::OwnNetwork) => AiPlace::OwnNetwork,
            // Also an address that was stored and is none by now: nobody is told that their text stays inside.
            Ok(Side::Outside) | Err(_) => AiPlace::Outside,
        },
        origin,
    }
}

fn shown(assistant: &Assistant, stored: StoredConnection) -> AiConnection {
    let key = match key_of(assistant, &stored) {
        Key::None => AiKeyState::None,
        Key::Open(key) => AiKeyState::Set {
            last_four: key.last_four(),
        },
        Key::Closed => AiKeyState::Unreadable,
    };
    AiConnection {
        check: assistant.checks.of(&stored),
        id: stored.id,
        name: stored.name,
        provider: stored.provider,
        address: stored.address,
        destination: destination(stored.origin),
        key,
        models: stored.models,
        reach: stored.reach,
        person_daily_tokens: stored.person_daily_tokens,
        workspace_daily_tokens: stored.workspace_daily_tokens,
    }
}

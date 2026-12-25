//! The HTTP server as a library, so integration tests and the `gen` binary can
//! build the exact router and OpenAPI document the `zettel` binary serves.

mod app_error;
mod compression;
pub mod error;
mod items;
mod routes;
mod spa;

pub use error::ApiError;

use axum::Router;
use axum::middleware::map_request;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;
use zettel_api::ApiErrorBody;
use zettel_db::Db;

/// Default listen address when `ZETTEL_BIND` is unset.
pub const DEFAULT_BIND: &str = "127.0.0.1:8080";

/// The OpenAPI document. Paths are listed here explicitly; schemas are pulled
/// in from the `body = ...` of each `#[utoipa::path]`. [`ApiErrorBody`] and
/// the [`ApiError`] response are registered explicitly because any `/api`
/// request can produce one (unknown paths do) whether or not a route lists
/// it. Routes that can fail reference it as
/// `(status = 404, response = ApiError)`.
///
/// Every schema here must have a ts-rs twin and vice versa:
/// `tests/wire_types.rs` enforces it. Building it needs no database, which
/// is what lets `gen` run anywhere.
#[derive(Debug, OpenApi)]
#[openapi(
    info(title = "zettel", description = "The HTTP API of the Zettel server."),
    paths(routes::health, routes::info, items::list_items, items::create_item),
    components(
        schemas(
            ApiErrorBody,
            // Not in any route yet. Each brings the types it contains.
            zettel_api::AccessLevel, zettel_api::AccessListId, zettel_api::ApiTokenId,
            zettel_api::AuditEntryId, zettel_api::GroupId, zettel_api::InviteId,
            zettel_api::PageId, zettel_api::SessionId, zettel_api::SpaceId, zettel_api::UserId,
            zettel_api::WorkspaceId,
            zettel_api::Icon, zettel_api::PageTitle, zettel_api::Position, zettel_api::SpaceName,
            zettel_api::TakeoverReason,
            zettel_api::ChangePassword, zettel_api::ClaimInstance, zettel_api::LoginRequest,
            zettel_api::ResetPassword, zettel_api::SessionInfo, zettel_api::SessionState,
            zettel_api::UpdateProfile,
            zettel_api::AdminUser, zettel_api::UpdateUser,
            zettel_api::NewWorkspace, zettel_api::UpdateWorkspace,
            zettel_api::Group, zettel_api::GroupInput, zettel_api::Member, zettel_api::UpdateMember,
            zettel_api::AcceptInvite, zettel_api::CreatedInvite, zettel_api::InvitePreview,
            zettel_api::InviteTokenInput, zettel_api::NewInvite,
            zettel_api::CreatedApiToken, zettel_api::NewApiToken,
            zettel_api::AuditPage,
        ),
        responses(ApiError)
    )
)]
pub struct ApiDoc;

/// Everything a handler can reach. Cheap to clone: so is [`Db`].
#[derive(Debug, Clone)]
pub struct AppState {
    db: Db,
}

impl AppState {
    /// State backed by `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// The database handle.
    #[must_use]
    pub fn db(&self) -> &Db {
        &self.db
    }
}

/// Builds the full application router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api", routes::api())
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", ApiDoc::openapi()))
        // Everything outside /api is the single-page app (or a hint that it
        // was not embedded).
        .fallback(spa::serve)
        // The last layer added is the outermost: `accept_identity` rewrites the
        // request before `compression::layer` reads it, and the trace covers all.
        .layer(compression::layer())
        .layer(map_request(compression::accept_identity))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Renders the OpenAPI document exactly as it is committed to
/// `api/openapi.json`: pretty-printed with a trailing newline, so diffs are
/// readable and byte-stable.
///
/// # Errors
///
/// Fails only if the document cannot be serialized, which is a build-time bug.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&ApiDoc::openapi())?;
    json.push('\n');
    Ok(json)
}

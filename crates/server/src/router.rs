//! The whole application as one router.

use axum::Router;
use axum::extract::OriginalUri;
use utoipa::OpenApi as _;
use utoipa_swagger_ui::SwaggerUi;

use crate::openapi::ApiDoc;
use crate::{ApiError, AppState, http, identity, meta, spa, tenancy};

/// Builds the full application router.
pub fn router(state: AppState) -> Router {
    let app = Router::new()
        .nest("/api", api())
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", ApiDoc::openapi()))
        // Everything outside /api is the single-page app (or a hint that it
        // was not embedded).
        .fallback(spa::serve)
        .with_state(state);
    http::layers(app)
}

/// Routes relative to `/api`. Unknown API paths get a JSON 404 instead of
/// falling through to the SPA, so a typo in a client URL is not answered with
/// HTML.
fn api() -> Router<AppState> {
    Router::new()
        .merge(meta::routes())
        .merge(identity::routes())
        .merge(tenancy::routes())
        .fallback(no_such_route)
}

/// `/api` fallback: a typed `not_found` error naming the path.
/// `OriginalUri`, not `Uri`: inside `nest("/api", ..)` the latter has the
/// prefix stripped.
async fn no_such_route(OriginalUri(uri): OriginalUri) -> ApiError {
    ApiError::not_found(format!("no such API route: {}", uri.path()))
}

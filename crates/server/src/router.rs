//! The whole application as one router.

use axum::Router;
use axum::extract::OriginalUri;
use utoipa::openapi::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

use crate::openapi::describe;
use crate::{ApiError, AppState, http, identity, meta, spa, tenancy};

/// Builds the full application router.
pub fn router(state: AppState) -> Router {
    let (api, document) = documented();
    let app = api
        // Unknown API paths get a JSON 404 instead of falling through to the
        // SPA, so a typo in a client URL is not answered with HTML.
        .nest("/api", Router::new().fallback(no_such_route))
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", document))
        // Everything outside /api is the single-page app (or a hint that it
        // was not embedded).
        .fallback(spa::serve)
        .with_state(state);
    http::layers(app)
}

/// Every route of the API, and the document that describes them. Both come from
/// the same `routes!(..)`, which reads the path and the method from each
/// `#[utoipa::path]`, so a route cannot be served without being documented.
pub(crate) fn documented() -> (Router<AppState>, OpenApi) {
    OpenApiRouter::with_openapi(describe())
        .merge(meta::routes())
        .merge(identity::routes())
        .merge(tenancy::routes())
        .split_for_parts()
}

/// `/api` fallback: a typed `not_found` error naming the path.
/// `OriginalUri`, not `Uri`: inside `nest("/api", ..)` the latter has the
/// prefix stripped.
async fn no_such_route(OriginalUri(uri): OriginalUri) -> ApiError {
    ApiError::not_found(format!("no such API route: {}", uri.path()))
}

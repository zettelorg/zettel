//! The whole application as one router.

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{Method, Uri};
use axum::response::{IntoResponse as _, Response};
use utoipa::openapi::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use zettel_api::ApiErrorCode;

use crate::app_error::AppError;
use crate::http::NoWorkspace;
use crate::openapi::{
    close_requests, describe, describe_layers, describe_single_lines, describe_what_is_not_built,
};
use crate::{
    Ai, ApiError, AppState, Mcp, activity, assistant, audience, collab, comments, content,
    databases, docs, events, exports, files, http, identity, imports, inbox, mcp, meta, pages,
    personal, previews, properties, public, sandbox, scim, search, sharing, spa, spaces, sso, tags,
    tenancy,
};

/// Builds the full application router.
pub fn router(state: AppState) -> Router {
    let (api, document) = documented();
    let app = api
        .merge(docs::routes(document, state.config()))
        // For what a block shows, which is neither a route of the API nor a file of the UI.
        .merge(sandbox::routes())
        // For a program of the sign-in provider, with a secret that opens nothing else.
        .merge(scim::routes())
        // For the routes added so far. axum adds the `Allow` header.
        .method_not_allowed_fallback(wrong_method)
        .fallback(no_route)
        .with_state(state.clone());
    let app = http::layers(app, state.clone());
    let app = assistant::around(app);
    let app = match (state.config().ai, state.config().mcp) {
        (Ai::On, Mcp::On) => mcp::around(app, &state),
        (Ai::Off, _) | (_, Mcp::Off) => app,
    };
    // Outermost, so only what comes from outside is written out.
    http::without_workspace(app, state)
}

/// Every route of the API, and the document that describes them. Both come from
/// the same `routes!(..)`, which reads the path and the method from each
/// `#[utoipa::path]`, so a route cannot be served without being documented.
pub(crate) fn documented() -> (Router<AppState>, OpenApi) {
    let (routes, mut document) = OpenApiRouter::with_openapi(describe())
        .merge(meta::routes())
        .merge(identity::routes())
        .merge(tenancy::routes())
        .merge(sso::routes())
        .merge(scim::settings())
        .merge(spaces::routes())
        .merge(assistant::routes())
        .merge(crate::meaning::routes())
        .merge(pages::routes())
        .merge(sharing::routes())
        .merge(public::routes())
        .merge(collab::routes())
        .merge(content::routes())
        .merge(files::routes())
        .merge(exports::routes())
        .merge(tags::routes())
        .merge(properties::routes())
        .merge(databases::routes())
        .merge(comments::routes())
        .merge(inbox::routes())
        .merge(imports::routes())
        .merge(search::routes())
        .merge(personal::routes())
        .merge(previews::routes())
        .merge(events::routes())
        .merge(audience::routes())
        .merge(activity::routes())
        .split_for_parts();
    describe_layers(&mut document);
    describe_single_lines(&mut document);
    describe_what_is_not_built(&mut document);
    close_requests(&mut document);
    (routes, document)
}

/// Everything outside the API is the single-page app (or a hint that it was not
/// embedded). An unknown API path is a typed `unknown_route`, so a typo in a
/// client's URL is not answered with HTML. So is what programs look up about a
/// server under `/.well-known/`, where a page would look like an answer. An address without its workspace gets here if
/// nobody could say which one is meant, and is told why.
async fn no_route(State(state): State<AppState>, request: Request) -> Response {
    if let Some(why) = request.extensions().get::<NoWorkspace>() {
        return AppError::from(*why).into_response();
    }
    let uri = request.uri();
    let path = uri.path();
    if path == mcp::PATH && state.config().ai == Ai::Off {
        let message =
            "AI is turned off on this server (ZETTEL_AI=off), and so is the address for AI clients";
        return ApiError::new(ApiErrorCode::UnknownRoute, message).into_response();
    }
    if http::is_api(path) || path == "/.well-known" || path.starts_with("/.well-known/") {
        let message = format!("no such API route: {}", http::without_secrets(path));
        return ApiError::new(ApiErrorCode::UnknownRoute, message).into_response();
    }
    spa::serve(uri)
}

pub(crate) async fn wrong_method(method: Method, uri: Uri) -> ApiError {
    ApiError::new(
        ApiErrorCode::MethodNotAllowed,
        format!(
            "{method} is not possible on {}",
            http::without_secrets(uri.path())
        ),
    )
}

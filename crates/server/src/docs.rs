//! The page that documents the API. It is Swagger UI's own page, with Zettel's icon in its tab.

use axum::Router;
use axum::http::header;
use axum::routing::get;
use utoipa::openapi::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

/// The addresses at which the page asks for the icon of its tab, and Zettel's icon in those sizes.
/// `mise run gen:icons` makes both files from the drawing of the UI.
const ICONS: [(&str, &[u8]); 2] = [
    (
        "/api/docs/favicon-16x16.png",
        include_bytes!("docs/favicon-16x16.png"),
    ),
    (
        "/api/docs/favicon-32x32.png",
        include_bytes!("docs/favicon-32x32.png"),
    ),
];

/// Swagger UI for `document`, at `/api/docs`. It has an icon of its own at the same two addresses, and an
/// address that is written out comes before the one that stands for all its files.
pub(crate) fn routes<S: Clone + Send + Sync + 'static>(document: OpenApi) -> Router<S> {
    let page: Router<S> = SwaggerUi::new("/api/docs")
        .url("/api/openapi.json", document)
        .into();
    ICONS.into_iter().fold(page, |page, (path, png)| {
        let icon = move || async move { ([(header::CONTENT_TYPE, "image/png")], png) };
        page.route(path, get(icon))
    })
}

//! Tags of a workspace, and on its pages.

mod manage;
mod pages;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::TagId;

use crate::AppState;

/// `{tag_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct TagPath {
    tag_id: TagId,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::list_tags, manage::create_tag))
        .routes(routes!(manage::change_tag, manage::delete_tag))
        .routes(routes!(pages::list_tagged_pages))
        .routes(routes!(pages::list_tags_on_page))
        .routes(routes!(pages::tag_pages))
        .routes(routes!(pages::tag_page, pages::untag_page))
}

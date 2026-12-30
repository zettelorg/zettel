//! Comments on pages: threads about a page, and what people say in them.
//!
//! Whoever can open a page reads its comments, and a visitor with a public link never does: there is no route
//! for them here, and what they get of a page has no field for comments.

mod remarks;
mod said;
mod threads;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{CommentId, PageId, ThreadId};

use crate::AppState;

/// `{page_id}` and `{thread_id}` in the path, with the workspace left to the gate.
#[derive(Debug, Deserialize)]
pub(crate) struct ThreadPath {
    page_id: PageId,
    thread_id: ThreadId,
}

/// The same with `{comment_id}`.
#[derive(Debug, Deserialize)]
pub(crate) struct CommentPath {
    page_id: PageId,
    thread_id: ThreadId,
    comment_id: CommentId,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(threads::list_threads, threads::create_thread))
        .routes(routes!(threads::get_thread, threads::delete_thread))
        .routes(routes!(threads::set_thread_state))
        .routes(routes!(remarks::add_comment))
        .routes(routes!(said::answer_thread))
        .routes(routes!(said::change_comment, said::delete_comment))
}

//! What the assistant of the server may ask at all.
//!
//! It reads pages for a person and does nothing else, so the routes that answer it are a list, and whatever is
//! not on it is refused here, before anything is looked up: a route that changes something, one outside of a
//! workspace, which knows of no switch, no agreement and no space that is closed to the assistant, and what is
//! no route at all. The gate of a route (`auth/scoped.rs`) asks the same list, and then decides as about
//! everybody.

use axum::extract::{MatchedPath, Request};
use axum::http::{Extensions, Method};
use axum::middleware::Next;
use axum::response::Response;
use zettel_db::{Channel, Refusal};

use crate::app_error::AppError;
use crate::auth::channel;
use crate::openapi::operation;

/// The operations that answer the assistant. Each of them only reads: no row of any table is different after
/// it, whatever it finds. One that repairs what it reads, or that writes down that something is damaged, is
/// not for this list. The tests have their own copy, `tests/http/sweep/assistant.txt`, which is compared with
/// what every route answers.
const READS: [&str; 22] = [
    "download_file",
    "get_database",
    "get_page",
    "get_page_audience",
    "get_page_blocks",
    "get_page_tree",
    "get_space_audience",
    "list_favorites",
    "list_files",
    "list_page_backlinks",
    "list_page_properties",
    "list_page_tree",
    "list_pages",
    "list_recent_pages",
    "list_spaces",
    "list_tagged_pages",
    "list_tags",
    "list_tags_on_page",
    "list_trashed_pages",
    "read_page",
    "search_pages",
    "search_rows",
];

/// Refuses whatever the assistant asks that is not on its list. Everybody else passes.
pub(crate) async fn only_its_reads(request: Request, next: Next) -> Result<Response, AppError> {
    match channel(request.extensions()) {
        Channel::Rest | Channel::Mcp => {}
        Channel::Assistant => on_its_list(request.method(), request.extensions())?,
    }
    Ok(next.run(request).await)
}

/// Whether the request, which is the assistant's, is for an operation on its list. The gate of a route asks
/// this once more, so that the list holds wherever such a request came in.
pub(crate) fn on_its_list(method: &Method, extensions: &Extensions) -> Result<(), AppError> {
    let route = extensions.get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let operation = operation(method, route)?;
    if operation.is_some_and(|operation| READS.contains(&operation.id.as_str())) {
        Ok(())
    } else {
        Err(Refusal::ASSISTANT_ONLY_READS.into())
    }
}

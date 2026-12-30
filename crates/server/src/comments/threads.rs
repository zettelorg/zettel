//! The threads of a page.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    CommentId, NewThread, PageId, SetThreadState, Thread, ThreadId, ThreadList, ThreadStart,
    ThreadState, ThreadWithComments, WorkspaceId,
};

use super::ThreadPath;
use super::remarks::body_of;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::content::{Words, start_thread_on, take_off};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `?state=&after=`: which threads of a page, and where the list goes on.
#[derive(Debug, Deserialize)]
pub(crate) struct Listed {
    state: Option<ThreadState>,
    after: Option<ThreadId>,
}

/// `?after=`: where the comments of a thread go on.
#[derive(Debug, Deserialize)]
pub(crate) struct Behind {
    after: Option<CommentId>,
}

/// Lists the comment threads of a page, oldest first and 25 at a time.
///
/// Each has its first comment and its newest. Everybody who can open the page reads them, also while it is in
/// the trash. `named` has whoever wrote, resolved or is mentioned here and is in the workspace, and the pages
/// that the comments link to, of those that the caller can open. A comment whose `said` is `unreadable` is
/// damaged where it is stored.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("state" = Option<ThreadState>, Query, description = "The threads in this state; `open` if left out"),
        ("after" = Option<ThreadId>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the threads", body = ThreadList),
        Refusals,
    )
)]
pub(crate) async fn list_threads(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Listed {
        state: which,
        after,
    }): Query<Listed>,
) -> Result<Json<ThreadList>, AppError> {
    let which = which.unwrap_or(ThreadState::Open);
    let threads = state.db().threads(&scope, page_id, which, after);
    Ok(Json(threads.await?))
}

/// Starts a comment thread about a page or about some words of it, with its first comment.
///
/// It takes the level `comment` on the page. Everybody who can open the page reads it, and a visitor of a
/// public link never does. `page_trashed`: the page is in the trash. `conflict`: the page has 2,000 threads,
/// which is the most.
///
/// With `start` and `end` the thread is about the words between them, which get its mark:
/// nothing else of the page changes, and nobody has edited it by that. Each is a place in the text as an
/// editor names the end of a selection (a relative position of Yjs, in hex digits). The thread and its mark
/// are stored together or not at all, and the answer comes when they are. `bad_request` about `start`: one
/// of them is no place, there is no text between them that takes a comment, or it is more than 5,000
/// UTF-16 units, as a browser counts characters, or in more than 100 pieces of text. `conflict`: the page does not have these places, or some of the words
/// have 20 threads already. `page_busy` and `rate_limited`: try again later.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("comment")),
        ("x-in-space" = json!(true)),
        // `add_comment` does it too, and finds the words by what they say.
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = NewThread,
    responses(
        (status = 201, description = "The new thread", body = Thread),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_thread(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(new): Body<NewThread>,
) -> Result<(StatusCode, Json<Thread>), AppError> {
    let ThreadStart { target, says } = ThreadStart::try_from(new)?;
    let says = body_of(&state, &scope, says).await?;
    let thread = match Words::of(&target) {
        None => state.db().create_thread(&scope, page_id, &says).await?,
        Some(words) => start_thread_on(&state, &scope, page_id, &says, words).await?,
    };
    Ok((StatusCode::CREATED, Json(thread)))
}

/// Gets a comment thread with what was said in it, oldest first and 50 comments at a time.
///
/// Each part has the thread itself, with its first comment and its newest. A thread of another page is
/// `not_found`, like one that is not there.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("thread_id" = ThreadId, Path),
        ("after" = Option<CommentId>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "The thread and one part of its comments", body = ThreadWithComments),
        Refusals,
    )
)]
pub(crate) async fn get_thread(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ThreadPath { page_id, thread_id }): PathParams<ThreadPath>,
    Query(Behind { after }): Query<Behind>,
) -> Result<Json<ThreadWithComments>, AppError> {
    let thread = state.db().thread(&scope, (page_id, thread_id), after);
    Ok(Json(thread.await?))
}

/// Sets the state of a comment thread: resolved, or open again.
///
/// It takes the level `comment` on the page, also for a thread that somebody else began. The state that it has
/// changes nothing. `page_trashed`: the page is in the trash.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/state",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("comment")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("thread_id" = ThreadId, Path),
    ),
    request_body = SetThreadState,
    responses(
        (status = 200, description = "The thread as it is now", body = Thread),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_thread_state(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ThreadPath { page_id, thread_id }): PathParams<ThreadPath>,
    Body(SetThreadState { state: to }): Body<SetThreadState>,
) -> Result<Json<Thread>, AppError> {
    let at = (page_id, thread_id);
    Ok(Json(state.db().set_thread_state(&scope, at, to).await?))
}

/// Deletes a comment thread with everything that was said in it, whoever said it.
///
/// It takes full access to the page, and is written to the log of the workspace. `page_trashed`: the page is
/// in the trash.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("thread_id" = ThreadId, Path),
    ),
    responses(
        (status = 204, description = "The thread is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_thread(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(ThreadPath { page_id, thread_id }): PathParams<ThreadPath>,
) -> Result<StatusCode, AppError> {
    let at = (page_id, thread_id);
    let left = state.db().delete_thread(&scope, at).await;
    let left = left.inspect_err(|error| state.collab().may_have_left(error))?;
    take_off(&state, left).await;
    Ok(StatusCode::NO_CONTENT)
}

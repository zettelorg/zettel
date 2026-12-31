//! What is said in a thread.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    ChangedComment, Comment, CommentId, CommentInput, CommentWords, PageId, ThreadId, WorkspaceId,
};

use super::remarks::{body_of, new_body_of};
use super::{CommentPath, ThreadPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::content::take_off;
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Answers in a comment thread of a page.
///
/// It takes the level `comment` on the page. `page_trashed`: the page is in the trash. `conflict`: the thread
/// is resolved and has to be opened again first, or it has 100 comments, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("comment")),
        ("x-in-space" = json!(true)),
        // `add_comment` does it too.
        ("x-mcp" = json!("off")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("thread_id" = ThreadId, Path),
    ),
    request_body = CommentInput,
    responses(
        (status = 201, description = "The new comment", body = Comment),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn answer_thread(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ThreadPath { page_id, thread_id }): PathParams<ThreadPath>,
    Body(said): Body<CommentInput>,
) -> Result<(StatusCode, Json<Comment>), AppError> {
    let says = body_of(&state, &scope, CommentWords::try_from(said)?).await?;
    let at = (page_id, thread_id);
    let comment = state.db().add_comment(&scope, at, &says).await?;
    Ok((StatusCode::CREATED, Json(comment)))
}

/// Changes what a comment says, for whoever wrote it.
///
/// Say the whole comment anew, in `markdown` or as `text`. In a link to a page or a person that it names already, write
/// the name of today, or end words of your own with `<!-- -->`: anything else is refused as `bad_request`, because it can be
/// an older name. A mention and the title of a page hold no bold, italic or code, which is left out there. Whoever is
/// mentioned now and was not before is told if they can open the page. The answer has what it said before (`was`), and
/// that sent back undoes the change. Its Markdown, sent back as an answer has it, changes nothing. `forbidden`: somebody
/// else wrote it, whatever the caller may do with the page. `page_trashed`: the page is in the trash.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}",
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
        ("comment_id" = CommentId, Path),
    ),
    request_body = CommentInput,
    responses(
        (status = 200, description = "The comment as it is now, and what it said before", body = ChangedComment),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_comment(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(path): PathParams<CommentPath>,
    Body(said): Body<CommentInput>,
) -> Result<Json<ChangedComment>, AppError> {
    let says = CommentWords::try_from(said)?;
    let says = new_body_of(&state, &scope, &path, says).await?;
    let at = (path.page_id, path.thread_id, path.comment_id);
    Ok(Json(state.db().change_comment(&scope, at, &says).await?))
}

/// Deletes a comment: one's own, or anybody's with full access to the page.
///
/// A thread goes with its last comment. Deleting what somebody else wrote is written to the log of the
/// workspace. A program needs a token with the scope `full`, also for a comment of its owner: what is deleted is
/// gone for good. `forbidden`: somebody else wrote it, and the caller has no full access to the page.
/// `page_trashed`: the page is in the trash.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("comment")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("thread_id" = ThreadId, Path),
        ("comment_id" = CommentId, Path),
    ),
    responses(
        (status = 204, description = "The comment is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_comment(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(path): PathParams<CommentPath>,
) -> Result<StatusCode, AppError> {
    let at = (path.page_id, path.thread_id, path.comment_id);
    let left = state.db().delete_comment(&scope, at).await;
    let left = left.inspect_err(|error| state.collab().may_have_left(error))?;
    take_off(&state, left).await;
    Ok(StatusCode::NO_CONTENT)
}

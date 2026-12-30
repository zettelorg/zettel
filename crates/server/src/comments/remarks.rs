//! Commenting on a page in one call, whatever the comment is about, and reading what it says.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    AddComment, AddedComment, CommentBody, CommentMarkdown, CommentPlace, CommentWords, PageId,
    Remark, Thread, WorkspaceId,
};
use zettel_db::Scope;
use zettel_doc::markdown::{NamedThere, Reading, remark};

use super::CommentPath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::content::{Words, parsed, start_thread_on};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// What somebody says, as a comment is stored. Markdown is read with the names that they can see, and something in it
/// that no comment has is refused and not left out.
pub(super) async fn body_of(
    state: &AppState,
    scope: &Scope,
    says: CommentWords,
) -> Result<CommentBody, AppError> {
    match says {
        CommentWords::Line(body) => Ok(body),
        CommentWords::Markdown(markdown) => {
            read(state, scope, markdown, NamedThere::default()).await
        }
    }
}

/// The same for a comment that is there and says something else from now on. Its writer has read it, and the pages and
/// people in it may have other names since: a link to one of them has to say the name of today, or that its words are the
/// author's. Whoever may not change the comment is told that, and nothing about the names in it.
pub(super) async fn new_body_of(
    state: &AppState,
    scope: &Scope,
    path: &CommentPath,
    says: CommentWords,
) -> Result<CommentBody, AppError> {
    let markdown = match says {
        CommentWords::Line(body) => return Ok(body),
        CommentWords::Markdown(markdown) => markdown,
    };
    let at = (path.page_id, path.thread_id, path.comment_id);
    let before = state.db().comment_body(scope, at).await?;
    // One that is damaged names nothing.
    let named = before.map(|body| NamedThere::of(body.as_slice()));
    read(state, scope, markdown, named.unwrap_or_default()).await
}

async fn read(
    state: &AppState,
    scope: &Scope,
    markdown: CommentMarkdown,
    named: NamedThere,
) -> Result<CommentBody, AppError> {
    let wrong = |message: String| AppError::BadRequest {
        message,
        field: Some("markdown".to_owned()),
    };
    let parsed = parsed(state, scope, markdown.into(), Reading::Remark(named)).await?;
    let line = remark(parsed).map_err(|error| wrong(error.to_string()))?;
    CommentBody::try_from(line).map_err(|error| wrong(error.to_string()))
}

/// Comments on a page, on some words of it, or in a thread that is there.
///
/// Say it in `markdown`: paragraphs with bold, italic, code and links, and `[@Name](zettel:user/<id>)` mentions
/// somebody, who is told if they can open the page. The answer does not say if they cannot: `get_page_access` says who
/// can. A mention and the title of a page hold no bold, italic or code, which is left out there. With `quote` it is about these words of the page, for example
/// `{"quote": "next Tuesday", "markdown": "The 14th?"}`: copy them as `read_page` has them, from one paragraph, list item
/// or cell, and enough of them that they are there only once. Code takes no comment. With `thread_id` it answers in that
/// thread. With neither it is about the whole page. It takes the level `comment` on the page, and the text of the page stays as it is.
/// `bad_request` about `quote`: these words are nowhere on the page or in several places, which the message shows, or they
/// are too many. `conflict`: the thread is resolved and has to be opened again first, or the page, the thread or the words
/// have as many comments as they may have. `page_trashed`: the page is in the trash. `page_busy` and `rate_limited`: try
/// again later.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/comments",
    tag = "comments",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("comment")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = AddComment,
    responses(
        (status = 201, description = "The new comment, and the thread that it is in", body = AddedComment),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn add_comment(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(said): Body<AddComment>,
) -> Result<(StatusCode, Json<AddedComment>), AppError> {
    let Remark { on, says } = Remark::try_from(said)?;
    let says = body_of(&state, &scope, says).await?;
    let db = state.db();
    let added = match on {
        CommentPlace::Page => begun(db.create_thread(&scope, page_id, &says).await?),
        CommentPlace::Quote(quote) => {
            let words = Words::Quoted(quote);
            begun(start_thread_on(&state, &scope, page_id, &says, words).await?)
        }
        CommentPlace::Thread(thread_id) => AddedComment {
            thread_id,
            comment: db.add_comment(&scope, (page_id, thread_id), &says).await?,
        },
    };
    Ok((StatusCode::CREATED, Json(added)))
}

/// The comment that a new thread begins with.
fn begun(thread: Thread) -> AddedComment {
    AddedComment {
        thread_id: thread.id,
        comment: thread.first,
    }
}

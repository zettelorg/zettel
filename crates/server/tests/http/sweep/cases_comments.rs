//! The threads of comments on a page, and what is said in them.

use axum::http::StatusCode;
use serde_json::json;
use zettel_api::{CommentId, ThreadId};

use super::cases_bodies::{edited_by_members, read_by_all};
use super::world::{Caller, World};
use super::{Case, no_body, no_query};

type Path = Vec<(&'static str, String)>;

fn with_thread(mut path: Path, thread: ThreadId) -> Path {
    path.push(("thread_id", thread.0.to_string()));
    path
}

fn with_comment(mut path: Path, comment: CommentId) -> Path {
    path.push(("comment_id", comment.0.to_string()));
    path
}

/// A thread with two comments, on a page that everybody can read.
fn read(world: &World) -> Path {
    with_thread(read_by_all(world), world.comments.open)
}

/// A thread on a page of the space, where everybody but the guest may write.
fn talk(world: &World) -> Path {
    with_thread(edited_by_members(world), world.talk.thread)
}

/// Its first comment, which only whoever owns both workspaces may change.
fn said(world: &World) -> Path {
    with_comment(talk(world), world.talk.first)
}

const WORDS: &str = "Who brings the map?";

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/threads",
            path: read_by_all,
            query: |_| "?state=open&after=00000000-0000-7000-8000-000000000000&limit=20".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads",
            path: edited_by_members,
            query: no_query,
            body: |_| {
                let body = json!([{ "type": "text", "text": WORDS, "marks": [] }]);
                json!({ "text": body })
            },
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/comments",
            path: edited_by_members,
            query: no_query,
            body: |_| json!({ "markdown": "Who brings the **map**?" }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "GET /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
            path: read,
            // Whatever comes after no comment at all: the whole thread.
            query: |_| "?after=00000000-0000-7000-8000-000000000000&limit=20".to_owned(),
            body: no_body,
            caller: Caller::Guest,
            success: StatusCode::OK,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/state",
            path: talk,
            query: no_query,
            body: |_| json!({ "state": "resolved" }),
            caller: Caller::Member,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
            path: talk,
            query: no_query,
            body: no_body,
            caller: Caller::Owner,
            success: StatusCode::NO_CONTENT,
        },
        Case {
            op: "POST /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments",
            path: talk,
            query: no_query,
            body: |_| json!({ "text": [{ "type": "text", "text": WORDS, "marks": [] }] }),
            caller: Caller::Member,
            success: StatusCode::CREATED,
        },
        Case {
            op: "PUT /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}",
            path: said,
            query: no_query,
            body: |_| json!({ "text": [{ "type": "text", "text": WORDS, "marks": [] }] }),
            // Nobody else may: a comment is changed by whoever wrote it.
            caller: Caller::Both,
            success: StatusCode::OK,
        },
        Case {
            op: "DELETE /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}/comments/{comment_id}",
            path: said,
            query: no_query,
            body: no_body,
            // Their own. `comments/deleting.rs` has somebody else's.
            caller: Caller::Both,
            success: StatusCode::NO_CONTENT,
        },
    ]
}

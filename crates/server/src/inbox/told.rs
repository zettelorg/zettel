//! The inbox of the caller in one workspace.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    NotificationId, NotificationList, NotificationState, PartOf, ReadThrough, SetNotificationState,
    Unread, WorkspaceId,
};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};

/// `?state=`: which notifications.
#[derive(Debug, Deserialize)]
pub(crate) struct Listed {
    state: Option<NotificationState>,
}

/// `{notification_id}` in the path, with the workspace left to the gate.
#[derive(Debug, Deserialize)]
pub(crate) struct NotificationPath {
    notification_id: NotificationId,
}

/// Lists what the caller was told in the workspace, newest first.
///
/// Somebody is told when a comment or the text of a page mentions them, when somebody answers in a thread that they
/// wrote in, and when somebody starts a thread on a page that they made. Each notification has its page as it is
/// called now and its comment as it is now. A mention in the text (`page_mention`) is told about a minute after it was
/// written, and is listed for as long as it stands there: all that one person mentions the caller for on one page is one
/// entry, whose `mention_id` is the newest. Only what is about a page that the caller can open now is listed, and nothing
/// about a page in the trash. `named` is as for a thread.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/notifications",
    tag = "notifications",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        PartOf<NotificationList>,
        ("state" = Option<NotificationState>, Query, description = "Only those in this state; all if left out"),
    ),
    responses(
        (status = 200, description = "One part of the inbox", body = NotificationList),
        Refusals,
    )
)]
pub(crate) async fn list_notifications(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(part): Query<PartOf<NotificationList>>,
    Query(Listed { state: which }): Query<Listed>,
) -> Result<Json<NotificationList>, AppError> {
    let told = state.db().notifications(&scope, which, part);
    Ok(Json(told.await?))
}

/// Gets how many notifications the caller has not read in the workspace.
///
/// It counts what the list would show, and never past 99: then `count` is `more_than`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/notifications/count",
    tag = "notifications",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(("workspace_id" = WorkspaceId, Path)),
    responses(
        (status = 200, description = "How many are unread", body = Unread),
        Refusals,
    )
)]
pub(crate) async fn get_notification_count(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<Unread>, AppError> {
    Ok(Json(state.db().unread(&scope).await?))
}

/// Sets whether the caller has read one of their notifications, and answers how many are unread then.
///
/// For an entry that stands for several mentions on a page it sets all of them.
///
/// One that is not in the list of the caller is `not_found`: somebody else's, and one about a page that they
/// cannot open now.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/notifications/{notification_id}/state",
    tag = "notifications",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("notification_id" = NotificationId, Path),
    ),
    request_body = SetNotificationState,
    responses(
        (status = 200, description = "How many are unread now", body = Unread),
        Refusals,
    )
)]
pub(crate) async fn set_notification_state(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(NotificationPath { notification_id }): PathParams<NotificationPath>,
    Body(SetNotificationState { state: to }): Body<SetNotificationState>,
) -> Result<Json<Unread>, AppError> {
    let db = state.db();
    let unread = db.set_notification_state(&scope, notification_id, to);
    Ok(Json(unread.await?))
}

/// Sets a notification of the caller and every older one as read, and answers how many are unread then.
///
/// `through` is the newest one that the caller has seen. What came after it stays unread. One about a page
/// that was closed to the caller while they looked, and is open to them again by now, is older than that one
/// and is set as read with the rest. `not_found`: `through` is not in the list of the caller.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/notifications/read",
    tag = "notifications",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(("workspace_id" = WorkspaceId, Path)),
    request_body = ReadThrough,
    responses(
        (status = 200, description = "How many are unread now", body = Unread),
        Refusals,
    )
)]
pub(crate) async fn set_notifications_read(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Body(ReadThrough { through }): Body<ReadThrough>,
) -> Result<Json<Unread>, AppError> {
    let unread = state.db().set_notifications_read(&scope, through);
    Ok(Json(unread.await?))
}

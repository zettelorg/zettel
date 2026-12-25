//! `GET /api/session`: what the UI asks before anything else.

use axum::Json;
use axum::extract::State;
use zettel_api::SessionState;
use zettel_db::SetupState;

use crate::app_error::AppError;
use crate::auth::MaybeSession;
use crate::{ApiError, AppState};

/// Who is signed in, if anybody.
///
/// Being signed out is an answer here, not a failure. An API token does not
/// count as being signed in.
#[utoipa::path(
    get,
    path = "/api/session",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The state of this browser", body = SessionState),
        (status = 500, response = ApiError),
        (status = 503, response = ApiError),
    )
)]
pub(crate) async fn current_session(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
) -> Result<Json<SessionState>, AppError> {
    let answer = match session {
        Some(session) => SessionState::Authenticated {
            me: state.db().me(&session).await?,
        },
        None => match state.db().setup_state().await? {
            SetupState::Unclaimed => SessionState::SetupRequired,
            SetupState::Claimed => SessionState::Anonymous,
        },
    };
    Ok(Json(answer))
}

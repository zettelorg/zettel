//! The questions of a conversation: one is asked, its answer is read while it comes, and it can be stopped.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::time::{sleep, timeout};
use utoipa::IntoParams;
use zettel_api::{
    AiConversationId, AiRevision, AiTurnId, AiTurnNow, AiTurnStanding, AiTurnState, Day, NewAiTurn,
    WorkspaceId,
};
use zettel_db::assistant::{AnswerText, AskedTurn, Begins, NotBegun, StoredTurn};
use zettel_db::{Refusal, Scope};

use super::conversations::{ConversationPath, shown_turn};
use super::inside::ForPerson;
use super::live::WAIT;
use super::run::{Asked, answer};
use super::way::{AiOn, on};
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Place, Query};
use crate::{ApiError, AppState, Lane};

/// How long whoever stops a question waits for its end at most.
const UNTIL_STOPPED: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
pub(crate) struct TurnPath {
    conversation_id: AiConversationId,
    turn_id: AiTurnId,
}

/// Which state of a question its reader has.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct SeenTurn {
    /// The `revision` of the last answer: this one comes when there is something new, or after ten seconds. Without
    /// it the answer comes at once.
    #[serde(default)]
    pub(super) seen: Option<AiRevision>,
}

/// Asks the assistant something in a conversation, and says that it is being answered.
///
/// The answer comes afterwards: read the question again and again with `seen` until it is not `running` any more. If
/// nobody does that for a while it is stopped. Only by this anything goes to a provider: the question, the earlier ones
/// of the conversation with their answers, and what the assistant reads for it.
///
/// `forbidden`: AI is turned off on this server, the workspace has no assistant, or the caller has not agreed to where
/// their text goes. `conflict`: a question of the caller is still being answered in this workspace, or `instead_of` is
/// not the last one. `rate_limited`: the caller or the workspace has used what they may in a day, and `Retry-After`
/// says when there is more.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("conversation_id" = AiConversationId, Path),
    ),
    request_body = NewAiTurn,
    responses(
        (status = 202, description = "The question is being answered", body = AiTurnNow),
        Refusals,
        (status = 409, response = ApiError),
        (status = 429, response = ApiError),
    )
)]
pub(crate) async fn start_assistant_turn(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ConversationPath { conversation_id }): PathParams<ConversationPath>,
    person: ForPerson,
    Body(new): Body<NewAiTurn>,
) -> Result<(StatusCode, Json<AiTurnNow>), AppError> {
    let on = on(&state)?;
    let today = day_of(new.today, OffsetDateTime::now_utc().date().into())?;
    let by = (on, person, today);
    let work = begin(state.clone(), scope, conversation_id, new, by);
    // If whoever asks goes away now, a question that is stored is answered all the same, or stopped.
    let begun = state.to_its_end(work).await??;
    Ok((StatusCode::ACCEPTED, Json(begun)))
}

async fn begin(
    state: AppState,
    scope: Scope,
    conversation: AiConversationId,
    new: NewAiTurn,
    (on, person, today): (AiOn, ForPerson, Day),
) -> Result<AiTurnNow, AppError> {
    let NewAiTurn {
        question,
        instead_of,
        // `day_of` has read it.
        today: _,
    } = new;
    let asked = AskedTurn {
        conversation,
        question: &question,
        instead_of,
    };
    let live = &state.assistant().live;
    let id = AiTurnId::generate();
    // Without this, somebody who looks between the commit and the entry would take it for one that nobody answers. If nobody
    // knows whether it is stored, this goes as well, and it is one that nobody answers.
    let beginning = live.begins(id);
    let begins = Begins {
        id,
        is_answered: &|turn| live.is_here(turn),
    };
    let turn = state.db().begin_ai_turn(&scope, asked, begins).await?;
    let turn = turn.map_err(refused)?;
    let begun = StoredTurn {
        id: turn.id(),
        question: question.clone(),
        answer: AnswerText::default(),
        state: AiTurnState::Running,
        standing: AiTurnStanding::Kept,
        sources: Vec::new(),
        from_before: Vec::new(),
        looked_up: Vec::new(),
        model: turn.used().choice.model.clone(),
        started_at: OffsetDateTime::now_utc().into(),
    };
    let now = AiTurnNow {
        turn: shown_turn(begun.clone(), Vec::new()),
        revision: AiRevision::MIN,
    };
    let asked = Asked {
        state: state.clone(),
        on,
        person,
        question,
        turn,
        today,
    };
    // What waits for the last sockets when the server stops waits for this as well.
    let seat = state
        .assistant()
        .live
        .enter(&scope, (begun.id, conversation), begun);
    drop(beginning);
    state.sockets().spawn(answer(asked, seat));
    Ok(now)
}

/// The day of whoever asks, if they say it. Nowhere is it another one than in UTC, the day before it or the day after.
fn day_of(said: Option<Day>, here: Day) -> Result<Day, AppError> {
    let Some(day) = said else {
        return Ok(here);
    };
    let days = [here.plus(-1), Some(here), here.plus(1)];
    if days.contains(&Some(day)) {
        Ok(day)
    } else {
        Err(AppError::bad_request(
            "today",
            "it is this day nowhere now: say the day of your own clock, or leave it out",
        ))
    }
}

pub(super) fn refused(why: NotBegun) -> AppError {
    match why {
        NotBegun::Off => Refusal::ASSISTANT_OFF.into(),
        NotBegun::NotAgreed => Refusal::ASSISTANT_NOT_AGREED.into(),
        NotBegun::LimitTooSmall => Refusal::LIMIT_TOO_SMALL.into(),
        NotBegun::OverLimit { resets_at, limit } => {
            tracing::info!(
                whose = limit.whose(),
                "has used what it may ask the assistant in a day"
            );
            let wait = OffsetDateTime::from(resets_at) - OffsetDateTime::now_utc();
            AppError::RateLimited {
                wait: Duration::try_from(wait).unwrap_or(Duration::from_secs(1)),
            }
        }
    }
}

/// Gets a question with its answer, as far as that has come.
///
/// While it is `running`, send the `revision` of the last answer as `seen`: then the next one comes as soon as there is
/// more. Each has all of the answer so far. What is `running` is watched by whoever reads it, and one that nobody reads
/// for 90 seconds is stopped.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("conversation_id" = AiConversationId, Path),
        ("turn_id" = AiTurnId, Path),
        SeenTurn,
    ),
    responses(
        (status = 200, description = "The question", body = AiTurnNow),
        Refusals,
    )
)]
pub(crate) async fn get_assistant_turn(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(TurnPath {
        conversation_id,
        turn_id,
    }): PathParams<TurnPath>,
    Query(SeenTurn { seen }): Query<SeenTurn>,
    place: Place,
) -> Result<Json<AiTurnNow>, AppError> {
    // Whoever waits here must not keep the other requests of their browser from being answered.
    place.give_back();
    let turns = &state.assistant().live;
    let live = turns.find(&scope, conversation_id, turn_id);
    if let (Some(live), Some(seen)) = (&live, seen) {
        tokio::select! {
            () = live.news(seen) => {}
            () = state.shutdown().cancelled() => {}
        }
    }
    drop(live);
    let db = state.db();
    // Neither the text of the answer nor its blocks are made here: that is for the processor.
    let turn = match turns.find(&scope, conversation_id, turn_id) {
        Some(live) => {
            let now = live.now();
            let revision = now.revision;
            let pages = db.pages_of_ai_turn(&scope, &now.turn).await?;
            let shown = move || shown_turn(now.shown(), pages);
            let turn = state.cpu().run(Lane::Interactive, shown).await?;
            return Ok(Json(AiTurnNow { turn, revision }));
        }
        None => ended(&state, &scope, (conversation_id, turn_id), seen).await?,
    };
    let pages = db.pages_of_ai_turn(&scope, &turn).await?;
    let shown = move || shown_turn(turn, pages);
    let turn = state.cpu().run(Lane::Interactive, shown).await?;
    let revision = AiRevision::MIN;
    Ok(Json(AiTurnNow { turn, revision }))
}

/// A question that this server is not answering, as it is stored. One that is `running` all the same is nobody's any
/// more, and ends here. One that is about to be answered has no news: whoever waits for some does not ask again at once.
async fn ended(
    state: &AppState,
    scope: &Scope,
    (conversation, turn): (AiConversationId, AiTurnId),
    seen: Option<AiRevision>,
) -> Result<StoredTurn, AppError> {
    let db = state.db();
    let stored = db.ai_turn(scope, conversation, turn).await?;
    if stored.state != AiTurnState::Running {
        return Ok(stored);
    }
    if !state.assistant().live.is_here(turn) {
        db.interrupt_ai_turn(scope, conversation, turn).await?;
        // It may have ended by itself a moment ago.
        return Ok(db.ai_turn(scope, conversation, turn).await?);
    }
    if seen.is_some() {
        tokio::select! {
            () = sleep(WAIT / 4) => {}
            () = state.shutdown().cancelled() => {}
        }
    }
    Ok(stored)
}

/// Stops a question that is being answered.
///
/// What the model has written until then stays. Nothing more is asked of the provider. One that has ended already
/// stays as it is.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}/turns/{turn_id}/stop",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("conversation_id" = AiConversationId, Path),
        ("turn_id" = AiTurnId, Path),
    ),
    responses(
        (status = 204, description = "It is not being answered any more"),
        Refusals,
    )
)]
pub(crate) async fn cancel_assistant_turn(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(TurnPath {
        conversation_id,
        turn_id,
    }): PathParams<TurnPath>,
) -> Result<StatusCode, AppError> {
    let turns = &state.assistant().live;
    if let Some(live) = turns.find(&scope, conversation_id, turn_id) {
        live.stop();
        // Its task stores what there is of it. Only if that takes too long nothing of it is kept.
        let _in_time = timeout(UNTIL_STOPPED, live.is_out()).await;
    }
    let db = state.db();
    db.interrupt_ai_turn(&scope, conversation_id, turn_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

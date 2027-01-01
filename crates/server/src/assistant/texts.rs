//! Help with the text of a page: somebody asks for it, reads along while it is written, and can stop it.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    AiRevision, Block, HelpAsked, NewTextHelp, PageId, TextHelpId, TextHelpNow, TextHelpState,
    WIRE_LIMITS, WorkspaceId,
};
use zettel_db::assistant::FOR_THE_ANSWER;
use zettel_db::{PageAccess, Refusal, Scope};
use zettel_doc::blocks::count_letters;
use zettel_doc::markdown::Masked;

use super::help::{Asked, ReadAs, Source, Standing, help};
use super::turns::{SeenTurn, refused};
use super::way::{AiOn, on};
use super::wording::{BareFence, Wording};
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Place, Query};
use crate::{ApiError, AppState, Lane};

const NO_HELP: Refusal = Refusal::new(
    zettel_api::ApiErrorCode::NotFound,
    "nobody is helping with this text any more: ask again",
);

#[derive(Debug, Deserialize)]
pub(crate) struct TextPath {
    page_id: PageId,
}

#[derive(Debug, Deserialize)]
pub(crate) struct HelpPath {
    page_id: PageId,
    help_id: TextHelpId,
}

/// Asks for help with the text of a page: to improve it, to translate it, to go on from there.
///
/// The answer comes afterwards: read it again and again with `seen` until it is not `running` any more. It is a suggestion:
/// nothing on the page is changed, and nothing of it is stored. Only by this something goes to a provider: the text in the
/// request, without the addresses of its links and without the names of people and pages in it, and the title of the page
/// where something new is written.
///
/// A person has one of these at a time in a workspace: another one stops it. `forbidden`: AI is turned off on this server,
/// the workspace has no assistant, the page is in a space that is closed to it, or the caller has not agreed to where their
/// text goes. `conflict`: it needs more than there is for a whole day. `rate_limited`: the caller or the workspace has used
/// what they may in a day, and `Retry-After` says when there is more.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/text-help",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = NewTextHelp,
    responses(
        (status = 202, description = "It is being written", body = TextHelpNow),
        Refusals,
        (status = 409, response = ApiError),
        (status = 429, response = ApiError),
    )
)]
pub(crate) async fn start_text_help(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(TextPath { page_id }): PathParams<TextPath>,
    Body(new): Body<NewTextHelp>,
) -> Result<(StatusCode, Json<TextHelpNow>), AppError> {
    let on = on(&state)?;
    let page = state.db().text_to_change(&scope, page_id).await?;
    let asked = HelpAsked::try_from(new)?;
    let work = begin(state.clone(), page, asked, on);
    // If whoever asks goes away now, what has its go-ahead is written all the same, or stopped.
    let begun = state.sockets().clone().spawn(work).await;
    let begun = begun.map_err(|error| AppError::Internal(error.into()))?;
    Ok((StatusCode::ACCEPTED, Json(begun?)))
}

/// What of a page is sent, by the field that it came in, and how much that may be.
fn sent(asked: &HelpAsked) -> (&[Block], &'static str, usize, ReadAs) {
    match asked {
        HelpAsked::Change { how, blocks } => {
            let read_as = match how {
                zettel_api::TextChange::Summarise => ReadAs::Beside,
                zettel_api::TextChange::Improve
                | zettel_api::TextChange::Shorten
                | zettel_api::TextChange::Lengthen
                | zettel_api::TextChange::Correct
                | zettel_api::TextChange::Simplify
                | zettel_api::TextChange::Translate(_)
                | zettel_api::TextChange::Own(_) => ReadAs::Changed,
            };
            (blocks, "blocks", WIRE_LIMITS.help_text_chars, read_as)
        }
        HelpAsked::Write { before, .. } => (
            before,
            "before",
            WIRE_LIMITS.help_before_chars,
            ReadAs::Beside,
        ),
    }
}

async fn begin(
    state: AppState,
    page: PageAccess,
    asked: HelpAsked,
    on: AiOn,
) -> Result<TextHelpNow, AppError> {
    let (blocks, field, most, read_as) = sent(&asked);
    if count_letters(blocks) > most {
        let message = format!("`{field}` has more than {most} characters: mark less at once");
        return Err(AppError::bad_request(field, message));
    }
    let facts = state.db().page_facts(&page).await?;
    let blocks = blocks.to_vec();
    let made = state
        .cpu()
        .run(Lane::Interactive, move || Masked::new(&blocks));
    let masked = made
        .await?
        .map_err(|error| AppError::bad_request(field, error.to_string()))?;
    let wording = Wording::new(&asked, &facts.title, masked.markdown());
    let taking = |reads: Option<u32>| {
        let most = wording.most_written(reads).saturating_sub(FOR_THE_ANSWER);
        wording.weight().saturating_add(most)
    };
    let begun = state.db().begin_text_help(&page, taking).await?;
    let helping = begun.map_err(refused)?;
    let standing = Standing {
        id: TextHelpId::generate(),
        state: TextHelpState::Running,
        source: Arc::new(Source {
            masked,
            read_as,
            fence: BareFence::of(&asked),
        }),
    };
    let id = standing.id;
    let seat = (state.assistant().helps).enter_alone(page.scope(), (id, page.page_id()), standing);
    let work = help(
        Asked {
            state: state.clone(),
            on,
            most_tokens: wording.most_written(helping.context_tokens()),
            wording,
            helping,
        },
        seat,
    );
    // What waits for the last sockets when the server stops waits for this as well.
    state.sockets().spawn(work);
    Ok(TextHelpNow {
        id,
        state: TextHelpState::Running,
        blocks: Vec::new(),
        revision: AiRevision::MIN,
    })
}

/// Gets help with a text as far as it has come.
///
/// While it is `running`, send the `revision` of the last answer as `seen`: then the next one comes as soon as there is
/// more. Each has all of the text so far. What nobody reads for 90 seconds is stopped, and what has ended is there for as
/// long and then gone: `not_found`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("help_id" = TextHelpId, Path),
        SeenTurn,
    ),
    responses(
        (status = 200, description = "The suggestion", body = TextHelpNow),
        Refusals,
    )
)]
pub(crate) async fn get_text_help(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(HelpPath { page_id, help_id }): PathParams<HelpPath>,
    Query(SeenTurn { seen }): Query<SeenTurn>,
    place: Place,
) -> Result<Json<TextHelpNow>, AppError> {
    // Whoever waits here must not keep the other requests of their browser from being answered.
    place.give_back();
    let live = found(&state, &scope, page_id, help_id)?;
    if let Some(seen) = seen {
        tokio::select! {
            () = live.news(seen) => {}
            () = state.shutdown().cancelled() => {}
        }
    }
    let now = live.now();
    drop(live);
    let (standing, revision) = (now.turn, now.revision);
    let (id, reached) = (standing.id, standing.state);
    let read = state
        .cpu()
        .run(Lane::Interactive, move || standing.blocks(&now.text));
    let (reached, blocks) = match read.await? {
        Ok(blocks) => (reached, blocks),
        // More blocks than a page may have, or something else that no page takes.
        Err(_unreadable) => {
            let why = zettel_api::AiTurnFailure::BadAnswer;
            (TextHelpState::Failed { why }, Vec::new())
        }
    };
    Ok(Json(TextHelpNow {
        id,
        state: reached,
        blocks,
        revision,
    }))
}

fn found(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    help: TextHelpId,
) -> Result<Arc<super::live::Live<Standing>>, Refusal> {
    state
        .assistant()
        .helps
        .find(scope, page, help)
        .ok_or(NO_HELP)
}

/// Stops help that is being written.
///
/// What the model has written until then stays to be read for a while. Nothing more is asked of the provider.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/text-help/{help_id}/stop",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("help_id" = TextHelpId, Path),
    ),
    responses(
        (status = 204, description = "It is not being written any more"),
        Refusals,
    )
)]
pub(crate) async fn cancel_text_help(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(HelpPath { page_id, help_id }): PathParams<HelpPath>,
) -> Result<StatusCode, AppError> {
    found(&state, &scope, page_id, help_id)?.stop();
    Ok(StatusCode::NO_CONTENT)
}

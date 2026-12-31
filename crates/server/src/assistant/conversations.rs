//! What a member has asked the assistant: their conversations. Nobody else gets one, and no program does.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    AiConversation, AiConversationEdit, AiConversationId, AiConversationList, AiConversationTurns,
    AiLookup, AiPage, AiSource, AiTurn, NewAiConversation, NoNext, PageId, PageNode, PartOf,
    WorkspaceId,
};
use zettel_db::assistant::{Lookup, StoredConversation, StoredTurn};

use super::answer::as_blocks;
use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::{ApiError, AppState, Lane};

/// `{conversation_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct ConversationPath {
    pub(super) conversation_id: AiConversationId,
}

/// Lists the caller's conversations with the assistant in this workspace, the one that was used last first.
///
/// `running` is the question that is being answered at the moment, in whichever of them: read it as `get_assistant_turn` says,
/// or it is stopped. There are at most 500 conversations. Nobody else gets them, whatever they are in the workspace.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant/conversations",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The caller's conversations", body = AiConversationList),
        Refusals,
    )
)]
pub(crate) async fn list_assistant_conversations(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
) -> Result<Json<AiConversationList>, AppError> {
    let db = state.db();
    let (items, running) =
        tokio::try_join!(db.ai_conversations(&scope), db.running_ai_turn(&scope))?;
    Ok(Json(AiConversationList {
        items,
        next: NoNext,
        running,
    }))
}

/// Begins a conversation with the assistant, in which nothing is asked yet.
///
/// Nothing goes to a provider by this. `conflict`: the caller has 500 conversations here, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/assistant/conversations",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("add")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewAiConversation,
    responses(
        (status = 201, description = "The new conversation", body = AiConversation),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_assistant_conversation(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    Body(new): Body<NewAiConversation>,
) -> Result<(StatusCode, Json<AiConversation>), AppError> {
    let made = state.db().create_ai_conversation(&scope, &new).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Gets one of the caller's conversations with its questions and their answers, the newest first.
///
/// A part has fewer than were asked for when they are long.
///
/// An answer names the pages that it rests on by numbers. Each of them is as the caller may know it now: one that
/// they cannot open any more has neither an id nor a title.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("conversation_id" = AiConversationId, Path),
        PartOf<AiConversationTurns>,
    ),
    responses(
        (status = 200, description = "The conversation", body = AiConversationTurns),
        Refusals,
    )
)]
pub(crate) async fn get_assistant_conversation(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ConversationPath { conversation_id }): PathParams<ConversationPath>,
    Query(part): Query<PartOf<AiConversationTurns>>,
) -> Result<Json<AiConversationTurns>, AppError> {
    let db = state.db();
    let stored = db.ai_conversation(&scope, conversation_id, part).await?;
    // Reading Markdown takes the processor a while when an answer is long.
    let shown = state.cpu().run(Lane::Interactive, move || shown(stored));
    Ok(Json(shown.await?))
}

/// Gives one of the caller's conversations another title.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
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
    request_body = AiConversationEdit,
    responses(
        (status = 200, description = "The conversation", body = AiConversation),
        Refusals,
    )
)]
pub(crate) async fn rename_assistant_conversation(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ConversationPath { conversation_id }): PathParams<ConversationPath>,
    Body(AiConversationEdit { title }): Body<AiConversationEdit>,
) -> Result<Json<AiConversation>, AppError> {
    let db = state.db();
    let renamed = db.rename_ai_conversation(&scope, conversation_id, &title);
    Ok(Json(renamed.await?))
}

/// Deletes one of the caller's conversations, with all that was asked and answered in it.
///
/// A question that is still being answered ends by that.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/assistant/conversations/{conversation_id}",
    tag = "assistant",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("conversation_id" = AiConversationId, Path),
    ),
    responses(
        (status = 204, description = "The conversation is gone"),
        Refusals,
    )
)]
pub(crate) async fn delete_assistant_conversation(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ConversationPath { conversation_id }): PathParams<ConversationPath>,
) -> Result<StatusCode, AppError> {
    let db = state.db();
    db.delete_ai_conversation(&scope, conversation_id).await?;
    state.assistant().live.stop_in(conversation_id);
    Ok(StatusCode::NO_CONTENT)
}

/// The pages that the reader of a conversation can open, by id.
struct Readable(BTreeMap<PageId, PageNode>);

impl Readable {
    fn page(&self, page: PageId) -> AiPage {
        match self.0.get(&page) {
            Some(page) => AiPage::Readable {
                id: page.id,
                title: page.title.clone(),
                icon: page.icon.clone(),
            },
            None => AiPage::Hidden,
        }
    }

    fn lookup(&self, lookup: Lookup) -> AiLookup {
        match lookup {
            Lookup::Search { words } => AiLookup::Search { words },
            Lookup::Page { page } => AiLookup::Page {
                page: self.page(page),
            },
            Lookup::Spaces => AiLookup::Spaces,
            Lookup::Tags => AiLookup::Tags,
            Lookup::Recent => AiLookup::Recent,
        }
    }

    /// A turn as its person gets it.
    fn turn(&self, turn: StoredTurn) -> AiTurn {
        let sources = turn.sources.iter().map(|(number, page)| AiSource {
            number: *number,
            page: self.page(*page),
            from_earlier: turn.from_before.contains(page),
        });
        AiTurn {
            id: turn.id,
            question: turn.question,
            answer: as_blocks(turn.answer.as_str(), &turn.sources),
            state: turn.state,
            standing: turn.standing,
            sources: sources.collect(),
            looked_up: (turn.looked_up.into_iter())
                .map(|lookup| self.lookup(lookup))
                .collect(),
            model: turn.model,
            started_at: turn.started_at,
        }
    }
}

impl From<Vec<PageNode>> for Readable {
    fn from(pages: Vec<PageNode>) -> Self {
        Self(pages.into_iter().map(|page| (page.id, page)).collect())
    }
}

/// One question for its person, who can read `pages`. Reading Markdown takes the processor a while when an answer is
/// long.
pub(super) fn shown_turn(turn: StoredTurn, pages: Vec<PageNode>) -> AiTurn {
    Readable::from(pages).turn(turn)
}

fn shown(stored: StoredConversation) -> AiConversationTurns {
    let readable = Readable::from(stored.pages);
    AiConversationTurns {
        conversation: stored.conversation,
        items: (stored.turns.into_iter())
            .map(|turn| readable.turn(turn))
            .collect(),
        next: stored.next,
    }
}

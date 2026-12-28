//! What a member has asked the assistant: their conversations. Nobody else gets one, and no program does.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    AiConversation, AiConversationEdit, AiConversationId, AiConversationTurns, AiLookup, AiPage,
    AiSource, AiTurn, AiTurnId, NewAiConversation, PageId, PageNode, WorkspaceId,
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
    conversation_id: AiConversationId,
}

/// `?before=`
#[derive(Debug, Deserialize)]
pub(crate) struct Before {
    before: Option<AiTurnId>,
}

/// Lists the caller's conversations with the assistant in this workspace, the one that was used last first.
///
/// There are at most 500. Nobody else gets them, whatever they are in the workspace.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/assistant/conversations",
    tag = "assistant",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The caller's conversations", body = [AiConversation]),
        Refusals,
    )
)]
pub(crate) async fn list_assistant_conversations(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
) -> Result<Json<Vec<AiConversation>>, AppError> {
    Ok(Json(state.db().ai_conversations(&scope).await?))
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

/// Gets one of the caller's conversations with the last of its questions and their answers: up to 20, and fewer
/// when they are long.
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
        ("before" = Option<AiTurnId>, Query, description = "The `earlier` of the part after this one, which is its first id; left out for the last questions"),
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
    Query(Before { before }): Query<Before>,
) -> Result<Json<AiConversationTurns>, AppError> {
    let db = state.db();
    let stored = db.ai_conversation(&scope, conversation_id, before).await?;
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
    pub(super) fn turn(&self, turn: StoredTurn) -> AiTurn {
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

fn shown(stored: StoredConversation) -> AiConversationTurns {
    let pages = stored.pages.into_iter().map(|page| (page.id, page));
    let readable = Readable(pages.collect());
    AiConversationTurns {
        conversation: stored.conversation,
        turns: (stored.turns.into_iter())
            .map(|turn| readable.turn(turn))
            .collect(),
        earlier: stored.earlier,
    }
}

//! What a member has asked the assistant: the conversations, and who reads them.
//!
//! A conversation is its person's, at a browser. Every statement here names the account beside the id, so
//! somebody else's is not there for anybody: not for an admin of the workspace, not for a program with a token of
//! its person, and not for the assistant. It goes with the membership.

use std::collections::BTreeSet;
use std::fmt;

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiConversation, AiConversationId, AiConversationTitle, AiConversationTurns, AiRunningTurn,
    AiTurnId, ApiErrorCode, Made, NewAiConversation, PageNode, PartOf, WorkspaceRole,
};

use super::stored::{StoredTurn, turn_of, turns_of};
use super::turns::LONGEST_TURN;
use crate::codec::decode;
use crate::tenancy::read_all;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// How many conversations one member may keep in a workspace, because they are all sent in one answer.
pub const MOST_CONVERSATIONS: i64 = 500;

const TOO_MANY: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "you have 500 conversations here, which is the most: delete one first",
);

impl Refusal {
    /// For a conversation that is not there, and for somebody else's: the two must not be told apart.
    pub const NO_CONVERSATION: Self = Self::new(ApiErrorCode::NotFound, "no such conversation");
}

/// Refuses whoever is not a member at a browser. A guest has no assistant, and neither a program nor the
/// assistant itself has any business with what a person has asked it.
pub(super) fn own(scope: &Scope) -> Result<(), Refusal> {
    scope.require(WorkspaceRole::Member)?;
    scope.authority().is_a_person()
}

#[derive(sqlx::FromRow)]
struct ConversationRow {
    id: Uuid,
    title: String,
    created_at: OffsetDateTime,
    used_at: OffsetDateTime,
}

impl TryFrom<ConversationRow> for AiConversation {
    type Error = DbError;

    fn try_from(row: ConversationRow) -> Result<Self, DbError> {
        Ok(Self {
            id: AiConversationId(row.id),
            title: decode(row.title)?,
            created_at: row.created_at.into(),
            used_at: row.used_at.into(),
        })
    }
}

/// A conversation with some of what was asked in it. `Debug` says how much of it there is, and neither its title
/// nor the title of a page.
pub struct StoredConversation {
    pub conversation: AiConversation,
    /// The newest first.
    pub turns: Vec<StoredTurn>,
    /// Where the list of them goes on.
    pub next: Option<AiTurnId>,
    /// Those of the pages that `turns` name which the caller can read now, as they see them. A page that is
    /// not here is not there for them: they have lost it, or it is in the trash or gone.
    pub pages: Vec<PageNode>,
}

impl fmt::Debug for StoredConversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("StoredConversation");
        shown.field("id", &self.conversation.id);
        shown.field("turns", &self.turns.len());
        shown.field("next", &self.next);
        shown.field("pages", &self.pages.len()).finish()
    }
}

/// The caller's conversation `id`, if they have it.
pub(super) async fn of_caller(
    conn: impl sqlx::PgExecutor<'_>,
    scope: &Scope,
    id: AiConversationId,
) -> Result<AiConversation, DbError> {
    let row: Option<ConversationRow> = sqlx::query_as(
        "SELECT id, title, created_at, used_at FROM ai_conversations
          WHERE workspace_id = $1 AND user_id = $2 AND id = $3",
    )
    .bind(scope.workspace_id().0)
    .bind(scope.user_id().0)
    .bind(id.0)
    .fetch_optional(conn)
    .await?;
    row.ok_or(Refusal::NO_CONVERSATION)?.try_into()
}

/// A transaction of the caller about their own conversations.
pub(super) async fn write_own(db: &Db, scope: &Scope) -> Result<WorkspaceTx, DbError> {
    own(scope)?;
    let tx = db.write_in(scope).await?;
    // Their role may be another one by now.
    own(tx.scope())?;
    Ok(tx)
}

impl Db {
    /// The caller's conversations with the assistant in this workspace, the one that was used last first.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest and for whoever is not a person at a browser. Otherwise fails if the query fails.
    pub async fn ai_conversations(&self, scope: &Scope) -> Result<Vec<AiConversation>, DbError> {
        own(scope)?;
        let rows: Vec<ConversationRow> = sqlx::query_as(
            "SELECT id, title, created_at, used_at FROM ai_conversations
              WHERE workspace_id = $1 AND user_id = $2 ORDER BY used_at DESC, id DESC LIMIT $3",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(MOST_CONVERSATIONS)
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }

    /// The question of the caller that is being answered in this workspace, if one is. One that nobody can be answering
    /// any more is none: it ends when they ask the next.
    ///
    /// # Errors
    ///
    /// As for [`Db::ai_conversations`].
    pub async fn running_ai_turn(&self, scope: &Scope) -> Result<Option<AiRunningTurn>, DbError> {
        own(scope)?;
        let running: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT t.conversation_id, t.id FROM ai_turns t
               JOIN ai_conversations c ON c.workspace_id = t.workspace_id AND c.id = t.conversation_id
              WHERE c.workspace_id = $1 AND c.user_id = $2 AND t.state = 'running'
                AND t.started_at >= now() - make_interval(secs => $3)
              ORDER BY t.id DESC LIMIT 1",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(LONGEST_TURN.as_secs_f64())
        .fetch_optional(&self.pool)
        .await?;
        Ok(running.map(|(conversation, turn)| AiRunningTurn {
            conversation_id: AiConversationId(conversation),
            turn_id: AiTurnId(turn),
        }))
    }

    /// One of them, with a part of its questions, the last ones first.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`], and as for [`Db::ai_conversations`].
    pub async fn ai_conversation(
        &self,
        scope: &Scope,
        id: AiConversationId,
        wanted: PartOf<AiConversationTurns>,
    ) -> Result<StoredConversation, DbError> {
        own(scope)?;
        let conversation = of_caller(&self.pool, scope, id).await?;
        let (turns, next) = turns_of(&self.pool, scope.workspace_id(), id, wanted).await?;
        let named = turns.iter().flat_map(StoredTurn::pages);
        let named: BTreeSet<Uuid> = named.map(|page| page.0).collect();
        // As the person themselves, who reads more than their assistant does.
        let pages = self.live_pages(scope, named.into_iter().collect()).await?;
        Ok(StoredConversation {
            conversation,
            turns,
            next,
            pages,
        })
    }

    /// One question of the caller, as it is stored.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`], also if the conversation has no such question, and as for
    /// [`Db::ai_conversations`].
    pub async fn ai_turn(
        &self,
        scope: &Scope,
        conversation: AiConversationId,
        turn: AiTurnId,
    ) -> Result<StoredTurn, DbError> {
        own(scope)?;
        of_caller(&self.pool, scope, conversation).await?;
        let turn = turn_of(&self.pool, scope.workspace_id(), conversation, turn).await?;
        Ok(turn.ok_or(Refusal::NO_CONVERSATION)?)
    }

    /// Those of the pages that `turn` names which the caller can read now, as they see them.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_of_ai_turn(
        &self,
        scope: &Scope,
        turn: &StoredTurn,
    ) -> Result<Vec<PageNode>, DbError> {
        let named: BTreeSet<Uuid> = turn.pages().map(|page| page.0).collect();
        self.live_pages(scope, named.into_iter().collect()).await
    }

    /// Begins a conversation of the caller. Nothing is asked by that.
    ///
    /// # Errors
    ///
    /// `conflict` if they have 500 already, and as for [`Db::ai_conversations`].
    pub async fn create_ai_conversation(
        &self,
        scope: &Scope,
        new: &NewAiConversation,
    ) -> Result<AiConversation, DbError> {
        retry(|| self.create_ai_conversation_once(scope, new)).await
    }

    async fn create_ai_conversation_once(
        &self,
        scope: &Scope,
        new: &NewAiConversation,
    ) -> Result<AiConversation, DbError> {
        let mut tx = write_own(self, scope).await?;
        let id = AiConversationId::generate();
        // Nobody makes one of theirs meanwhile: the transaction has the lock of the workspace.
        let row: ConversationRow = sqlx::query_as(
            "INSERT INTO ai_conversations (workspace_id, id, user_id, title) VALUES ($1, $2, $3, $4)
             RETURNING id, title, created_at, used_at",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(scope.user_id().0)
        .bind(new.title.as_str())
        .fetch_one(tx.conn())
        .await?;
        let kept: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ai_conversations WHERE workspace_id = $1 AND user_id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .fetch_one(tx.conn())
        .await?;
        if kept > MOST_CONVERSATIONS {
            return Err(TOO_MANY.into());
        }
        tx.tell_made(Made::AiConversation {
            conversation_id: id,
        });
        tx.commit().await?;
        row.try_into()
    }

    /// Gives a conversation of the caller another title.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`], and as for [`Db::ai_conversations`].
    pub async fn rename_ai_conversation(
        &self,
        scope: &Scope,
        id: AiConversationId,
        title: &AiConversationTitle,
    ) -> Result<AiConversation, DbError> {
        retry(|| self.rename_ai_conversation_once(scope, id, title)).await
    }

    async fn rename_ai_conversation_once(
        &self,
        scope: &Scope,
        id: AiConversationId,
        title: &AiConversationTitle,
    ) -> Result<AiConversation, DbError> {
        let mut tx = write_own(self, scope).await?;
        let row: Option<ConversationRow> = sqlx::query_as(
            "UPDATE ai_conversations SET title = $4
              WHERE workspace_id = $1 AND user_id = $2 AND id = $3
             RETURNING id, title, created_at, used_at",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(id.0)
        .bind(title.as_str())
        .fetch_optional(tx.conn())
        .await?;
        let row = row.ok_or(Refusal::NO_CONVERSATION)?;
        tx.commit().await?;
        row.try_into()
    }

    /// Deletes a conversation of the caller with all that was asked and answered in it. A question that is
    /// still being answered ends by that.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_CONVERSATION`], and as for [`Db::ai_conversations`].
    pub async fn delete_ai_conversation(
        &self,
        scope: &Scope,
        id: AiConversationId,
    ) -> Result<(), DbError> {
        retry(|| self.delete_ai_conversation_once(scope, id)).await
    }

    async fn delete_ai_conversation_once(
        &self,
        scope: &Scope,
        id: AiConversationId,
    ) -> Result<(), DbError> {
        let mut tx = write_own(self, scope).await?;
        let deleted = sqlx::query(
            "DELETE FROM ai_conversations WHERE workspace_id = $1 AND user_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        if deleted.rows_affected() == 0 {
            return Err(Refusal::NO_CONVERSATION.into());
        }
        tx.commit().await
    }
}

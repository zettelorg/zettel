//! The assistant of one workspace: which connection it uses, and who has agreed.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiAddress, AiChoice, AiConnectionId, AiConnectionName, AiModel, ApiErrorCode, Timestamp,
    WorkspaceId, WorkspaceRole,
};

use super::connections::models_of;
use super::reach::is_offered;
use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

const NOT_OFFERED: Refusal = Refusal::new(
    ApiErrorCode::NotFound,
    "no such connection or model for this workspace",
);

const ELSEWHERE_BY_NOW: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "the assistant is off, or its text goes to another address by now",
);

/// What the workspace `$1` uses, if it may use it. Whoever takes a connection away from a workspace takes its
/// choice away as well (`told.rs`), and this still asks each time: nothing goes anywhere by a row alone.
const IN_USE: &str = concat!(
    "SELECT w.connection_id, w.model, c.origin
       FROM ai_workspaces w JOIN ai_connections c ON c.id = w.connection_id
      WHERE w.workspace_id = $1 AND ",
    is_offered!("$1")
);

/// A connection that a workspace may choose.
#[derive(Debug, Clone)]
pub struct OfferedConnection {
    pub id: AiConnectionId,
    pub name: AiConnectionName,
    pub origin: AiAddress,
    pub models: Vec<AiModel>,
    pub person_daily_tokens: u32,
    pub workspace_daily_tokens: u32,
}

/// What a workspace uses.
#[derive(Debug, Clone)]
pub struct AssistantInUse {
    pub choice: AiChoice,
    pub origin: AiAddress,
}

#[derive(sqlx::FromRow)]
struct OfferRow {
    id: Uuid,
    name: String,
    origin: String,
    person_daily_tokens: i64,
    workspace_daily_tokens: i64,
}

async fn in_use(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
) -> Result<Option<AssistantInUse>, DbError> {
    let row: Option<(Uuid, String, String)> = sqlx::query_as(IN_USE)
        .bind(workspace.0)
        .fetch_optional(conn)
        .await?;
    let in_use = row.map(|(connection, model, origin)| {
        Ok(AssistantInUse {
            choice: AiChoice {
                connection_id: AiConnectionId(connection),
                model: decode(model)?,
            },
            origin: decode(origin)?,
        })
    });
    in_use.transpose()
}

/// The origin of a connection that the workspace may use with this model.
async fn offered_origin(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    choice: &AiChoice,
) -> Result<Option<String>, DbError> {
    // An admin of the server who changes the connection has it locked. The question below sees only what was
    // stored before it began, so wait for them first, with a statement of its own.
    sqlx::query("SELECT 1 FROM ai_connections WHERE id = $1 FOR KEY SHARE")
        .bind(choice.connection_id.0)
        .execute(&mut *conn)
        .await?;
    // Nobody can take the model away before this is committed.
    let sql = concat!(
        "SELECT c.origin FROM ai_connections c JOIN ai_models m ON m.connection_id = c.id
          WHERE c.id = $2 AND m.model = $3 AND ",
        is_offered!("$1"),
        " FOR KEY SHARE OF c, m"
    );
    Ok(sqlx::query_scalar(sql)
        .bind(workspace.0)
        .bind(choice.connection_id.0)
        .bind(choice.model.as_str())
        .fetch_optional(conn)
        .await?)
}

impl Db {
    /// What the workspace uses; `None` if it has no assistant.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn assistant(&self, scope: &Scope) -> Result<Option<AssistantInUse>, DbError> {
        let mut conn = self.pool.acquire().await?;
        in_use(&mut conn, scope.workspace_id()).await
    }

    /// When the caller agreed that their text goes to `origin`.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn agreed_to_ai(
        &self,
        scope: &Scope,
        origin: &AiAddress,
    ) -> Result<Option<Timestamp>, DbError> {
        let at: Option<OffsetDateTime> = sqlx::query_scalar(
            "SELECT agreed_at FROM ai_agreements WHERE workspace_id = $1 AND user_id = $2 AND origin = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(origin.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(at.map(Into::into))
    }

    /// The connections that the workspace may choose, by name.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn offered_ai_connections(
        &self,
        scope: &Scope,
    ) -> Result<Vec<OfferedConnection>, DbError> {
        scope.require(WorkspaceRole::Admin)?;
        let mut conn = self.pool.acquire().await?;
        let sql = concat!(
            "SELECT c.id, c.name, c.origin, c.person_daily_tokens, c.workspace_daily_tokens
               FROM ai_connections c WHERE ",
            is_offered!("$1"),
            " ORDER BY lower(c.name), c.id"
        );
        let rows: Vec<OfferRow> = sqlx::query_as(sql)
            .bind(scope.workspace_id().0)
            .fetch_all(&mut *conn)
            .await?;
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let mut models = models_of(&mut conn, &ids).await?;
        let offers = rows.into_iter().map(|row| {
            Ok(OfferedConnection {
                id: AiConnectionId(row.id),
                name: decode(row.name)?,
                origin: decode(row.origin)?,
                models: models.remove(&row.id).unwrap_or_default(),
                person_daily_tokens: decode(row.person_daily_tokens)?,
                workspace_daily_tokens: decode(row.workspace_daily_tokens)?,
            })
        });
        offers.collect()
    }

    /// Switches the assistant of the workspace on with this choice, or off. Nobody's agreement comes with it.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for a connection or a model that the workspace may not use.
    /// Otherwise fails if a query fails.
    pub async fn choose_assistant(
        &self,
        scope: &Scope,
        choice: Option<&AiChoice>,
    ) -> Result<(), DbError> {
        retry(|| self.choose_assistant_once(scope, choice)).await
    }

    async fn choose_assistant_once(
        &self,
        scope: &Scope,
        choice: Option<&AiChoice>,
    ) -> Result<(), DbError> {
        let workspace = scope.workspace_id();
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let before = in_use(tx.conn(), workspace).await?;
        match choice {
            Some(choice) => {
                let origin = offered_origin(tx.conn(), workspace, choice).await?;
                let origin = decode(origin.ok_or(NOT_OFFERED)?)?;
                sqlx::query(
                    "INSERT INTO ai_workspaces (workspace_id, connection_id, model) VALUES ($1, $2, $3)
                     ON CONFLICT (workspace_id) DO UPDATE SET connection_id = $2, model = $3",
                )
                .bind(workspace.0)
                .bind(choice.connection_id.0)
                .bind(choice.model.as_str())
                .execute(tx.conn())
                .await?;
                let (model, origin) = (&choice.model, &origin);
                tx.audit(&WorkspaceAudit::AssistantSwitchedOn { model, origin })
                    .await?;
            }
            None => {
                sqlx::query("DELETE FROM ai_workspaces WHERE workspace_id = $1")
                    .bind(workspace.0)
                    .execute(tx.conn())
                    .await?;
                if before.is_some() {
                    tx.audit(&WorkspaceAudit::AssistantSwitchedOff).await?;
                }
            }
        }
        tx.signal(WorkspaceSignal::WorkspaceChanged);
        tx.commit().await
    }

    /// Notes that the caller agrees that their text goes to `origin`, which is where it goes at the moment.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest, `conflict` if it goes elsewhere by now, or nowhere. Otherwise fails if a query
    /// fails.
    pub async fn agree_to_ai(&self, scope: &Scope, origin: &AiAddress) -> Result<(), DbError> {
        retry(|| self.agree_to_ai_once(scope, origin)).await
    }

    async fn agree_to_ai_once(&self, scope: &Scope, origin: &AiAddress) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        // Somebody who is made a guest at this moment has waited for that, and has nothing to agree to any more.
        tx.require(WorkspaceRole::Member)?;
        let now = in_use(tx.conn(), scope.workspace_id()).await?;
        if now.is_none_or(|now| now.origin != *origin) {
            return Err(ELSEWHERE_BY_NOW.into());
        }
        sqlx::query(
            "INSERT INTO ai_agreements (workspace_id, user_id, origin) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(origin.as_str())
        .execute(tx.conn())
        .await?;
        tx.commit().await
    }

    /// Takes back everything that the caller has agreed to in this workspace, wherever it would go.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest, who has agreed to nothing. Otherwise fails if a query fails.
    pub async fn withdraw_from_ai(&self, scope: &Scope) -> Result<(), DbError> {
        retry(|| self.withdraw_from_ai_once(scope)).await
    }

    async fn withdraw_from_ai_once(&self, scope: &Scope) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        sqlx::query("DELETE FROM ai_agreements WHERE workspace_id = $1 AND user_id = $2")
            .bind(scope.workspace_id().0)
            .bind(scope.user_id().0)
            .execute(tx.conn())
            .await?;
        tx.commit().await
    }
}

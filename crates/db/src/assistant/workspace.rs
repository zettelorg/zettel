//! The assistant of one workspace: which connection it uses, and who has agreed.

use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AiAddress, AiChoice, AiConnectionId, AiConnectionName, AiModel, ApiErrorCode, Timestamp,
    UserId, WorkspaceId, WorkspaceRole,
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

/// What the workspace `$1` uses, if it may use it, with more columns and joins. Whoever takes a connection away
/// from a workspace takes its choice away as well (`told.rs`), and this still asks each time: nothing goes
/// anywhere by a row alone.
macro_rules! in_use {
    ($columns:literal, $joins:literal) => {
        concat!(
            "SELECT w.connection_id, w.model, c.origin",
            $columns,
            " FROM ai_workspaces w JOIN ai_connections c ON c.id = w.connection_id ",
            $joins,
            " WHERE w.workspace_id = $1 AND ",
            is_offered!("$1")
        )
    };
}

const IN_USE: &str = in_use!("", "");

/// The same, with what the person `$2` is in the workspace, and when they agreed that their text goes where it
/// goes now. An agreement is for one origin, so a connection that moved has none.
const FOR_PERSON: &str = in_use!(
    ", m.role, a.agreed_at",
    "LEFT JOIN memberships m ON m.workspace_id = w.workspace_id AND m.user_id = $2
     LEFT JOIN ai_agreements a
       ON a.workspace_id = w.workspace_id AND a.user_id = $2 AND a.origin = c.origin"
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantInUse {
    pub choice: AiChoice,
    pub origin: AiAddress,
}

/// Whether the assistant works for one person in one workspace, at one moment. Nothing of theirs goes to a
/// provider, and the assistant reads nothing for them, unless this is [`AssistantFor::Agreed`].
#[derive(Debug, Clone)]
pub enum AssistantFor {
    /// The workspace has no assistant, or may not use its connection any more.
    Off,
    /// It has one, and not for this person: they are a guest, or not in the workspace. What a guest agreed
    /// to before they were one does not count.
    NotForGuests,
    /// It has one, and the person has not agreed that their text goes where it goes now.
    NotAgreed {
        used: AssistantInUse,
    },
    Agreed {
        used: AssistantInUse,
        at: Timestamp,
    },
}

/// The one answer to whether the assistant works for `person` in `workspace`. Whoever is about to read
/// for them, or to send something of theirs to a provider, asks this first and each time: a switch, an offer,
/// a role and an agreement can all be taken back in between.
///
/// One statement says all four. Whoever is made a guest loses their agreement as well (`withdraw_all`), so one
/// who is a member again is asked anew; this does not rely on that.
pub(crate) async fn assistant_for(
    conn: impl PgExecutor<'_>,
    workspace: WorkspaceId,
    person: UserId,
) -> Result<AssistantFor, DbError> {
    let row: Option<ForPersonRow> = sqlx::query_as(FOR_PERSON)
        .bind(workspace.0)
        .bind(person.0)
        .fetch_optional(conn)
        .await?;
    let Some(row) = row else {
        return Ok(AssistantFor::Off);
    };
    let role: Option<WorkspaceRole> = row.role.as_deref().map(decode).transpose()?;
    match role {
        None | Some(WorkspaceRole::Guest) => return Ok(AssistantFor::NotForGuests),
        Some(WorkspaceRole::Member | WorkspaceRole::Admin | WorkspaceRole::Owner) => {}
    }
    let used = used(row.connection_id, row.model, row.origin)?;
    Ok(match row.agreed_at {
        Some(at) => AssistantFor::Agreed {
            used,
            at: at.into(),
        },
        None => AssistantFor::NotAgreed { used },
    })
}

#[derive(sqlx::FromRow)]
struct ForPersonRow {
    connection_id: Uuid,
    model: String,
    origin: String,
    role: Option<String>,
    agreed_at: Option<OffsetDateTime>,
}

impl Refusal {
    /// For the assistant, in a workspace that has none or may not use its connection any more.
    pub const ASSISTANT_OFF: Self = Self::new(
        ApiErrorCode::Forbidden,
        "the assistant is off in this workspace",
    );

    /// For the assistant, for a guest of the workspace. It works for members only.
    pub const ASSISTANT_FOR_MEMBERS: Self = Self::new(
        ApiErrorCode::Forbidden,
        "the assistant is not for guests of this workspace",
    );

    /// For the assistant, for a person who has not agreed that their text goes where it goes now.
    pub const ASSISTANT_NOT_AGREED: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this person has not agreed to where the assistant sends their text",
    );
}

/// Refuses the assistant unless it works for `person` in `workspace` right now: see [`assistant_for`]. A
/// `Scope` of the assistant is made and held through this and no other way.
pub(crate) async fn assistant_may_ask(
    conn: impl PgExecutor<'_>,
    workspace: WorkspaceId,
    person: UserId,
) -> Result<(), DbError> {
    match assistant_for(conn, workspace, person).await? {
        AssistantFor::Off => Err(Refusal::ASSISTANT_OFF.into()),
        AssistantFor::NotForGuests => Err(Refusal::ASSISTANT_FOR_MEMBERS.into()),
        AssistantFor::NotAgreed { .. } => Err(Refusal::ASSISTANT_NOT_AGREED.into()),
        AssistantFor::Agreed { .. } => Ok(()),
    }
}

fn used(connection: Uuid, model: String, origin: String) -> Result<AssistantInUse, DbError> {
    Ok(AssistantInUse {
        choice: AiChoice {
            connection_id: AiConnectionId(connection),
            model: decode(model)?,
        },
        origin: decode(origin)?,
    })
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
    let in_use = row.map(|(connection, model, origin)| used(connection, model, origin));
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

    /// Whether the assistant works for the caller here, and with what: see [`AssistantFor`].
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn assistant_for(&self, scope: &Scope) -> Result<AssistantFor, DbError> {
        assistant_for(&self.pool, scope.workspace_id(), scope.user_id()).await
    }

    /// Whether there is a connection with a model that the workspace may choose.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn is_assistant_offered(&self, scope: &Scope) -> Result<bool, DbError> {
        let sql = concat!(
            "SELECT EXISTS (SELECT 1 FROM ai_connections c
                              JOIN ai_models m ON m.connection_id = c.id AND m.tools <> 'no'
                             WHERE ",
            is_offered!("$1"),
            ")"
        );
        let offered = sqlx::query_scalar(sql).bind(scope.workspace_id().0);
        Ok(offered.fetch_one(&self.pool).await?)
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

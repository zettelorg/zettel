//! API tokens. Everybody sees and revokes their own only.

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, ApiToken, ApiTokenId, ApiTokenSecret, CurrentToken, Made, McpWrites,
    NewApiToken, Person, SpaceId, TokenReach, TokenScope, UserId, WorkspaceRole,
};

use super::read_all;
use crate::codec::decode;
use crate::principal::stored_reach;
use crate::write::{WorkspaceTx, retry};
use crate::{
    Authority, Credential, Db, DbError, Principal, Refusal, Scope, SecretHash, WorkspaceAudit,
    WorkspaceSignal,
};

impl Refusal {
    /// For a new API token whose reach does not fit its scope.
    pub const WRONG_REACH: Self = Self::new(
        ApiErrorCode::BadRequest,
        "this scope does not go with this reach",
    );
}

/// The columns of a [`TokenRow`].
macro_rules! with_token_columns {
    ($before:literal, $after:literal) => {
        concat!(
            $before,
            " id, name, scope, space_id, mcp_writes_everywhere, last_four, created_at, last_used_at, expires_at ",
            $after
        )
    };
}

#[derive(sqlx::FromRow)]
struct TokenRow {
    id: Uuid,
    name: String,
    scope: String,
    space_id: Option<Uuid>,
    mcp_writes_everywhere: bool,
    last_four: String,
    created_at: OffsetDateTime,
    last_used_at: Option<OffsetDateTime>,
    expires_at: OffsetDateTime,
}

impl TryFrom<TokenRow> for ApiToken {
    type Error = DbError;

    fn try_from(row: TokenRow) -> Result<Self, DbError> {
        Ok(Self {
            id: ApiTokenId(row.id),
            name: decode(row.name)?,
            scope: decode(row.scope.as_str())?,
            reach: stored_reach(row.space_id, row.mcp_writes_everywhere),
            last_four: row.last_four,
            created_at: row.created_at.into(),
            last_used_at: row.last_used_at.map(Into::into),
            expires_at: row.expires_at.into(),
        })
    }
}

/// How a [`TokenReach`] is stored: its space, and whether an AI client may write everywhere.
fn reach_columns(reach: TokenReach) -> (Option<Uuid>, bool) {
    match reach {
        TokenReach::Space { space_id } => (Some(space_id.0), false),
        TokenReach::Workspace { mcp } => (None, mcp == McpWrites::Allowed),
    }
}

/// The least role somebody needs to make a token with `scope`.
fn role_for(scope: TokenScope) -> WorkspaceRole {
    match scope {
        TokenScope::Read | TokenScope::Write | TokenScope::Full => WorkspaceRole::Member,
        TokenScope::Admin => WorkspaceRole::Admin,
    }
}

/// Whose API tokens end, when something else does that they rest on.
#[derive(Debug, Clone, Copy)]
pub(crate) enum TokensOf {
    /// Those of a member, who leaves.
    Member(UserId),
    /// Those that may only go into a space, whoever has them.
    Space(SpaceId),
}

/// Deletes API tokens and announces it. A foreign key would delete them as well, but unseen, and what was
/// opened with them would stay open.
pub(crate) async fn end_tokens(tx: &mut WorkspaceTx, of: TokensOf) -> Result<(), DbError> {
    let (delete, whose) = match of {
        TokensOf::Member(user) => (
            "DELETE FROM api_tokens WHERE workspace_id = $1 AND user_id = $2 RETURNING id",
            user.0,
        ),
        TokensOf::Space(space) => (
            "DELETE FROM api_tokens WHERE workspace_id = $1 AND space_id = $2 RETURNING id",
            space.0,
        ),
    };
    let ended: Vec<Uuid> = sqlx::query_scalar(delete)
        .bind(tx.scope().workspace_id().0)
        .bind(whose)
        .fetch_all(tx.conn())
        .await?;
    for token in ended {
        tx.signal(WorkspaceSignal::TokenEnded(ApiTokenId(token)));
    }
    Ok(())
}

impl Db {
    /// The caller's own API tokens for the workspace, newest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn api_tokens(&self, scope: &Scope) -> Result<Vec<ApiToken>, DbError> {
        let rows: Vec<TokenRow> = sqlx::query_as(with_token_columns!(
            "SELECT",
            "FROM api_tokens WHERE workspace_id = $1 AND user_id = $2
              ORDER BY created_at DESC, id DESC"
        ))
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }

    /// What a program is told about itself: its token, the workspace it is for, and its owner.
    ///
    /// # Errors
    ///
    /// `unauthenticated` for somebody who has no API token, or whose token has ended meanwhile. Otherwise
    /// fails if a query fails.
    pub async fn current_token(&self, program: &Principal) -> Result<CurrentToken, DbError> {
        let Credential::Token {
            id, workspace_id, ..
        } = program.credential()
        else {
            return Err(Refusal::SIGN_IN_FIRST.into());
        };
        let scope = self.enter(program, *workspace_id).await?;
        let token = sqlx::query_as::<_, TokenRow>(with_token_columns!(
            "SELECT",
            "FROM api_tokens WHERE workspace_id = $1 AND id = $2"
        ))
        .bind(workspace_id.0)
        .bind(id.0)
        .fetch_optional(&self.pool);
        let owner = sqlx::query_scalar::<_, String>("SELECT display_name FROM users WHERE id = $1")
            .bind(program.user_id().0)
            .fetch_one(&self.pool);
        let (token, owner) = tokio::try_join!(token, owner)?;
        Ok(CurrentToken {
            token: token.ok_or(Refusal::SIGN_IN_FIRST)?.try_into()?,
            workspace: self.workspace(&scope).await?,
            user: Person {
                user_id: program.user_id(),
                display_name: decode(owner)?,
            },
        })
    }

    /// Makes an API token with the given secret, in the caller's name.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest, for the `admin` scope below admin, and for an API token.
    /// `bad_request` for a reach that does not fit the scope, `not_found` for one to a space that the
    /// caller cannot open. Otherwise fails if a query fails.
    pub async fn create_api_token(
        &self,
        scope: &Scope,
        new: &NewApiToken,
        secret: &ApiTokenSecret,
    ) -> Result<ApiToken, DbError> {
        retry(|| self.create_api_token_once(scope, new, secret)).await
    }

    async fn create_api_token_once(
        &self,
        scope: &Scope,
        new: &NewApiToken,
        secret: &ApiTokenSecret,
    ) -> Result<ApiToken, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(role_for(new.scope))?;
        // A password reset looks for tokens once, after it has waited for sessions. One that another
        // token made meanwhile would survive it.
        if tx.scope().authority() != Authority::Session {
            return Err(Refusal::TOKEN_TOO_WEAK.into());
        }
        if !new.reach.fits(new.scope) {
            return Err(Refusal::WRONG_REACH.into());
        }
        if let TokenReach::Space { space_id } = new.reach {
            tx.space(space_id, AccessLevel::View).await?;
        }
        let (space, mcp_writes_everywhere) = reach_columns(new.reach);
        let id = ApiTokenId::generate();
        let row: TokenRow = sqlx::query_as(with_token_columns!(
            "INSERT INTO api_tokens
                (workspace_id, id, user_id, name, token_sha256, last_four, scope, expires_at,
                 space_id, mcp_writes_everywhere)
             VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(days => $8), $9, $10)
             RETURNING",
            ""
        ))
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(scope.user_id().0)
        .bind(new.name.as_str())
        .bind(SecretHash::of(secret).as_bytes())
        .bind(secret.last_four())
        .bind(new.scope.as_str())
        .bind(i32::from(new.lifetime.days()))
        .bind(space)
        .bind(mcp_writes_everywhere)
        .fetch_one(tx.conn())
        .await?;
        let entry = WorkspaceAudit::TokenCreated {
            token: id,
            scope: new.scope,
        };
        tx.audit(&entry).await?;
        tx.tell_made(Made::Token { token_id: id });
        tx.commit().await?;
        row.try_into()
    }

    /// Revokes one of the caller's own API tokens.
    ///
    /// # Errors
    ///
    /// `not_found` for a token that does not exist or is somebody else's. Otherwise fails if a query
    /// fails.
    pub async fn revoke_api_token(&self, scope: &Scope, id: ApiTokenId) -> Result<(), DbError> {
        retry(|| self.revoke_api_token_once(scope, id)).await
    }

    async fn revoke_api_token_once(&self, scope: &Scope, id: ApiTokenId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let deleted = sqlx::query(
            "DELETE FROM api_tokens WHERE workspace_id = $1 AND id = $2 AND user_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        if deleted.rows_affected() == 0 {
            return Err(Refusal::new(ApiErrorCode::NotFound, "no such API token").into());
        }
        tx.audit(&WorkspaceAudit::TokenRevoked { token: id })
            .await?;
        tx.signal(WorkspaceSignal::TokenEnded(id));
        tx.commit().await
    }
}

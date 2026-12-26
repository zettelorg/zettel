//! Membership in one workspace.

use sqlx::PgConnection;
use zettel_api::{AccessLevel, ApiErrorCode, TokenScope, UserId, WorkspaceId, WorkspaceRole};

use crate::codec::decode;
use crate::{Credential, Db, DbError, Principal, Refusal};

/// What kind of credential a request came with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// A person at a browser.
    Session,
    /// A program.
    Token,
}

/// A member of a workspace. Its fields are private and only [`Db::enter`] makes one, so holding it
/// proves the membership. Every function that touches a workspace's rows takes one.
#[derive(Debug, Clone)]
pub struct Scope {
    workspace_id: WorkspaceId,
    user_id: UserId,
    role: WorkspaceRole,
    ceiling: AccessLevel,
    via: Via,
}

impl Scope {
    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.workspace_id
    }

    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub fn role(&self) -> WorkspaceRole {
        self.role
    }

    /// The highest level the credential allows on any page, whatever the person may do.
    #[must_use]
    pub fn ceiling(&self) -> AccessLevel {
        self.ceiling
    }

    #[must_use]
    pub fn via(&self) -> Via {
        self.via
    }

    pub(crate) fn with_role(self, role: WorkspaceRole) -> Self {
        Self { role, ..self }
    }
}

impl Refusal {
    /// For a workspace that does not exist and for one the caller is not in: the two must not be
    /// told apart.
    pub const NO_WORKSPACE: Self = Self::new(ApiErrorCode::NotFound, "no such workspace");

    /// For a member whose role does not allow something.
    pub const ROLE_TOO_LOW: Self = Self::new(
        ApiErrorCode::Forbidden,
        "your role in this workspace does not allow this",
    );
}

impl Db {
    /// Lets a caller into a workspace.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_WORKSPACE`] if there is no such workspace, the caller is not a member, or the
    /// caller is an API token for another one. Otherwise fails if the query fails.
    pub async fn enter(
        &self,
        principal: &Principal,
        workspace: WorkspaceId,
    ) -> Result<Scope, DbError> {
        let (ceiling, via) = match principal.credential() {
            Credential::Session { .. } => (AccessLevel::Full, Via::Session),
            Credential::Token { workspace_id, .. } if *workspace_id != workspace => {
                return Err(Refusal::NO_WORKSPACE.into());
            }
            Credential::Token { scope, .. } => (ceiling(*scope), Via::Token),
        };
        let mut conn = self.pool.acquire().await?;
        Ok(Scope {
            workspace_id: workspace,
            user_id: principal.user_id(),
            role: role_in(&mut conn, workspace, principal.user_id()).await?,
            ceiling,
            via,
        })
    }
}

fn ceiling(scope: TokenScope) -> AccessLevel {
    match scope {
        TokenScope::Read => AccessLevel::View,
        TokenScope::Write | TokenScope::Admin => AccessLevel::Full,
    }
}

/// The role `user` has now, or [`Refusal::NO_WORKSPACE`].
pub(crate) async fn role_in(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
) -> Result<WorkspaceRole, DbError> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2",
    )
    .bind(workspace.0)
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    decode(role.ok_or(Refusal::NO_WORKSPACE)?.as_str())
}

//! Membership in one workspace.

use sqlx::PgConnection;
use zettel_api::{AccessLevel, ApiErrorCode, TokenScope, UserId, WorkspaceId, WorkspaceRole};

use crate::codec::decode;
use crate::{Credential, Db, DbError, Principal, Refusal};

/// How far the credential of a request goes, whatever the person behind it may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// A person at a browser, who may do all they may do.
    Session,
    /// A program, with the scope of its API token.
    Token(TokenScope),
}

/// A member of a workspace. Its fields are private and only [`Db::enter`] makes one, so holding it
/// proves the membership. Every function that touches a workspace's rows takes one.
#[derive(Debug, Clone)]
pub struct Scope {
    workspace_id: WorkspaceId,
    user_id: UserId,
    role: WorkspaceRole,
    authority: Authority,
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

    /// The role to show to people. Not for decisions: it says nothing about the credential, and an
    /// API token of an owner may do less than an owner. Use [`Scope::require`], or
    /// [`Scope::acting_role`] where a rule compares roles.
    #[must_use]
    pub fn shown_role(&self) -> WorkspaceRole {
        self.role
    }

    /// The role the caller acts with: their own, or a lower one if the credential does not go that
    /// far. Managing the workspace takes a token with the `admin` scope, and what only owners do
    /// takes a person at a browser.
    #[must_use]
    pub fn acting_role(&self) -> WorkspaceRole {
        let highest = match self.authority {
            Authority::Session => WorkspaceRole::Owner,
            Authority::Token(TokenScope::Admin) => WorkspaceRole::Admin,
            Authority::Token(TokenScope::Read | TokenScope::Write) => WorkspaceRole::Member,
        };
        self.role.min(highest)
    }

    #[must_use]
    pub fn authority(&self) -> Authority {
        self.authority
    }

    /// The highest level the credential allows on any page.
    #[must_use]
    pub fn ceiling(&self) -> AccessLevel {
        match self.authority {
            Authority::Token(TokenScope::Read) => AccessLevel::View,
            Authority::Session | Authority::Token(TokenScope::Write | TokenScope::Admin) => {
                AccessLevel::Full
            }
        }
    }

    /// Whether the caller acts with `role` or more: see [`Scope::acting_role`].
    ///
    /// # Errors
    ///
    /// [`Refusal::ROLE_TOO_LOW`] or [`Refusal::TOKEN_TOO_WEAK`].
    pub fn require(&self, role: WorkspaceRole) -> Result<(), Refusal> {
        if self.role < role {
            Err(Refusal::ROLE_TOO_LOW)
        } else if self.acting_role() < role {
            Err(Refusal::TOKEN_TOO_WEAK)
        } else {
            Ok(())
        }
    }

    /// Whether the credential may change anything. `write_in` asks this itself; a write that needs no
    /// lock has to.
    pub(crate) fn may_write(&self) -> Result<(), Refusal> {
        match self.authority {
            Authority::Token(TokenScope::Read) => Err(Refusal::TOKEN_TOO_WEAK),
            Authority::Session | Authority::Token(TokenScope::Write | TokenScope::Admin) => Ok(()),
        }
    }

    /// Someone who becomes a member right now, at a browser. Only `LockedTx::join` may call this.
    pub(crate) fn newcomer(
        workspace_id: WorkspaceId,
        user_id: UserId,
        role: WorkspaceRole,
    ) -> Self {
        Self {
            workspace_id,
            user_id,
            role,
            authority: Authority::Session,
        }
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

    /// For an API token whose scope does not allow something its owner may do.
    pub const TOKEN_TOO_WEAK: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this API token does not allow this",
    );

    /// For someone who would join a workspace twice.
    pub const ALREADY_A_MEMBER: Self =
        Self::new(ApiErrorCode::Conflict, "already a member of this workspace");

    /// For somebody who is signed in, and is no admin of this server.
    pub const NOT_AN_ADMIN: Self = Self::new(
        ApiErrorCode::Forbidden,
        "only an admin of this server may do this",
    );

    /// For the right password of an account that has to sign in through the provider. A wrong one stays
    /// `invalid_credentials`, so this tells nobody anything about somebody else's account.
    pub const PASSWORD_SIGN_IN_OFF: Self = Self::new(
        ApiErrorCode::PasswordSignInOff,
        "this account signs in through the provider, not with a password",
    );

    /// For a setup, invite or reset link that cannot be used. One answer for all of them, so that it
    /// does not tell whether there ever was such a link.
    pub const LINK_INVALID: Self =
        Self::new(ApiErrorCode::LinkInvalid, "this link is not valid any more");

    /// For someone who shows no valid credential.
    pub const SIGN_IN_FIRST: Self = Self::new(ApiErrorCode::Unauthenticated, "sign in first");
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
        let authority = match principal.credential() {
            Credential::Session { .. } => Authority::Session,
            Credential::Token { workspace_id, .. } if *workspace_id != workspace => {
                return Err(Refusal::NO_WORKSPACE.into());
            }
            Credential::Token { scope, .. } => Authority::Token(*scope),
        };
        let mut conn = self.pool.acquire().await?;
        Ok(Scope {
            workspace_id: workspace,
            user_id: principal.user_id(),
            role: role_in(&mut conn, workspace, principal.user_id()).await?,
            authority,
        })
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

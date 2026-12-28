//! Membership in one workspace.

use std::sync::Arc;

use sqlx::PgConnection;
use zettel_api::{
    AccessLevel, ApiErrorCode, ApiTokenId, PublicConsent, PublicLinksSwitch, SessionId, TokenScope,
    TokenVia, UserId, WorkspaceId, WorkspaceRole,
};
use zettel_collab::Through;

use crate::approval::{Approver, Deed};
use crate::audit::via_of;
use crate::codec::decode;
use crate::tenancy::ActivityLine;
use crate::{Channel, Credential, Db, DbError, NamedChange, Principal, Reach, Refusal};

/// How far the credential of a request goes, whatever the person behind it may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// A person at a browser, who may do all they may do.
    Session,
    /// A program, with the scope of its API token.
    Token(TokenScope),
}

impl Authority {
    /// The highest level that it allows on any page.
    pub(crate) fn ceiling(self) -> AccessLevel {
        match self {
            Self::Token(TokenScope::Read) => AccessLevel::View,
            Self::Token(TokenScope::Write) => AccessLevel::Edit,
            Self::Session | Self::Token(TokenScope::Full | TokenScope::Admin) => AccessLevel::Full,
        }
    }
}

/// A member of a workspace. Its fields are private and only [`Db::enter`] makes one, so holding it
/// proves the membership. Every function that touches a workspace's rows takes one.
#[derive(Debug, Clone)]
pub struct Scope {
    workspace_id: WorkspaceId,
    user_id: UserId,
    role: WorkspaceRole,
    entered_with: EnteredWith,
    /// Who has to agree to what this caller changes, before it is committed.
    approver: Option<Arc<dyn Approver>>,
    /// How this caller names what they ask for.
    change: Option<NamedChange>,
    /// Whether public links open anything on this server.
    public_links: PublicLinksSwitch,
    /// What this caller says to a page that a public link would show after what they do.
    publishing: PublicConsent,
}

/// A session that is good still: the condition on the rows `s` of `sessions` and `u` of its account, for the
/// session with the id that `$id` is bound to. Whatever asks whether somebody is signed in still has it from
/// here.
macro_rules! session_is_good {
    ($id:literal) => {
        concat!(
            "s.id = ",
            $id,
            " AND s.expires_at > now() AND u.disabled_at IS NULL"
        )
    };
}

/// The same for an API token of the workspace `$1`: the rows `t` of `api_tokens` and `u` of its account.
macro_rules! token_is_good {
    ($id:literal) => {
        concat!(
            "t.workspace_id = $1 AND t.id = ",
            $id,
            " AND t.expires_at > now() AND u.disabled_at IS NULL"
        )
    };
}

/// Whether what a caller came in with is good still, as one value of a statement that asks something else
/// too. `$session` and `$token` are bound by [`Scope::bind_entry`], and at most one of them is not `NULL`.
/// It locks nothing: [`Scope::hold`] is for a write.
macro_rules! is_let_in {
    ($session:literal, $token:literal) => {
        concat!(
            "(EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id WHERE ",
            $crate::scope::session_is_good!($session),
            ") OR EXISTS (SELECT 1 FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE ",
            $crate::scope::token_is_good!($token),
            "))"
        )
    };
}
pub(crate) use {is_let_in, session_is_good, token_is_good};

/// What a [`Scope`] rests on, and what has to be valid still when it writes.
#[derive(Debug, Clone, Copy)]
enum EnteredWith {
    Session(SessionId),
    Token {
        id: ApiTokenId,
        scope: TokenScope,
        reach: Reach,
        channel: Channel,
        /// What is written down about the change it is making.
        activity: Option<ActivityLine>,
    },
    /// Nothing: it is good in this very transaction, for which an invite is the reason. Such a scope opens no
    /// other one.
    Joining,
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
        let highest = match self.authority() {
            Authority::Session => WorkspaceRole::Owner,
            Authority::Token(TokenScope::Admin) => WorkspaceRole::Admin,
            Authority::Token(TokenScope::Read | TokenScope::Write | TokenScope::Full) => {
                WorkspaceRole::Member
            }
        };
        self.role.min(highest)
    }

    #[must_use]
    pub fn authority(&self) -> Authority {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => Authority::Session,
            EnteredWith::Token { scope, .. } => Authority::Token(scope),
        }
    }

    /// Where the credential may go. A person at a browser goes everywhere.
    #[must_use]
    pub fn reach(&self) -> Reach {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => Reach::Workspace,
            EnteredWith::Token { reach, .. } => reach,
        }
    }

    /// Whether the caller is a program that may only go into one space. What it gets must come through
    /// `readable_cte!`, which knows the reach, and nothing else about the workspace is for it.
    #[must_use]
    pub fn is_confined(&self) -> bool {
        match self.reach() {
            Reach::Workspace => false,
            Reach::Space(_) => true,
        }
    }

    /// The program that edits something for this person, if it is one.
    #[must_use]
    pub(crate) fn through(&self) -> Option<Through> {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => None,
            EnteredWith::Token { id, channel, .. } => Some(Through {
                via: match channel {
                    Channel::Rest => TokenVia::Rest,
                    Channel::Mcp => TokenVia::Mcp,
                },
                token: id,
            }),
        }
    }

    /// What the log says about how the caller came in, in the words of `audit_log.via`, and with which
    /// token.
    pub(crate) fn via(&self) -> (&'static str, Option<ApiTokenId>) {
        let through = self.through();
        (via_of(through), through.map(|it| it.token))
    }

    /// The line about what this caller is doing, if it is a program that is changing something.
    #[must_use]
    pub fn activity(&self) -> Option<ActivityLine> {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => None,
            EnteredWith::Token { activity, .. } => activity,
        }
    }

    /// The same caller, whose changes `approver` has to agree to.
    #[must_use]
    pub fn asking(self, approver: Arc<dyn Approver>) -> Self {
        Self {
            approver: Some(approver),
            ..self
        }
    }

    /// The same caller, with what they say to a page that a public link would show after what they do. A program
    /// cannot agree to that, whatever it says.
    #[must_use]
    pub fn publishing(self, consent: PublicConsent) -> Self {
        Self {
            publishing: consent,
            ..self
        }
    }

    /// Whether a person has said that anybody may read what they put below a page with a public link.
    pub(crate) fn agrees_to_publish(&self) -> bool {
        match self.authority() {
            Authority::Session => self.publishing == PublicConsent::Accept,
            Authority::Token(_) => false,
        }
    }

    pub(crate) fn public_links(&self) -> PublicLinksSwitch {
        self.public_links
    }

    pub(crate) fn change(&self) -> Option<NamedChange> {
        self.change
    }

    /// The same caller, for a transaction that is not the change that they ask for but comes before it: it
    /// takes room, or asks somebody. It must not store the name of the change, which may still fail.
    #[must_use]
    pub(crate) fn beforehand(&self) -> Self {
        Self {
            change: None,
            ..self.clone()
        }
    }

    /// Whether somebody has to agree to what this caller changes.
    #[must_use]
    pub fn needs_approval(&self) -> bool {
        self.approver.is_some()
    }

    /// See [`Approver::look_of_title`].
    pub(crate) fn look_of_title(&self, title: &str) -> String {
        let approver = self.approver.as_ref();
        approver.map_or_else(|| title.to_owned(), |it| it.look_of_title(title))
    }

    /// See [`Approver::look_of_name`].
    pub(crate) fn look_of_name(&self, name: &str) -> String {
        let approver = self.approver.as_ref();
        approver.map_or_else(|| name.to_owned(), |it| it.look_of_name(name))
    }

    /// Whether a transaction that did `deed` may be committed. Without a deed nobody can agree to it.
    pub(crate) fn approves(&self, deed: Option<&Deed>) -> Result<(), DbError> {
        let Some(approver) = &self.approver else {
            return Ok(());
        };
        let deed = deed.ok_or_else(|| {
            DbError::Internal(anyhow::anyhow!("a change does not say what it does"))
        })?;
        if approver.approves(deed) {
            Ok(())
        } else {
            Err(Refusal::NOT_APPROVED.into())
        }
    }

    /// The token a program came in with.
    #[must_use]
    pub fn token(&self) -> Option<ApiTokenId> {
        self.via().1
    }

    pub(crate) fn with_activity(mut self, line: ActivityLine) -> Self {
        match &mut self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => {}
            EnteredWith::Token { activity, .. } => *activity = Some(line),
        }
        self
    }

    /// The highest level the credential allows on any page.
    #[must_use]
    pub fn ceiling(&self) -> AccessLevel {
        self.authority().ceiling()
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
        match self.authority() {
            Authority::Token(TokenScope::Read) => Err(Refusal::TOKEN_TOO_WEAK),
            Authority::Session
            | Authority::Token(TokenScope::Write | TokenScope::Full | TokenScope::Admin) => Ok(()),
        }
    }

    /// Whether the credential goes as far as sharing something.
    ///
    /// # Errors
    ///
    /// [`Refusal::TOKEN_TOO_WEAK`].
    pub fn may_share(&self) -> Result<(), Refusal> {
        if self.ceiling() == AccessLevel::Full {
            Ok(())
        } else {
            Err(Refusal::TOKEN_TOO_WEAK)
        }
    }

    /// Someone who becomes a member right now, at a browser, or in whose name an invite is accepted. Only
    /// `LockedTx::join` and `LockedTx::go_on_as` may call this.
    pub(crate) fn newcomer(
        workspace_id: WorkspaceId,
        user_id: UserId,
        role: WorkspaceRole,
    ) -> Self {
        Self {
            workspace_id,
            user_id,
            role,
            entered_with: EnteredWith::Joining,
            approver: None,
            change: None,
            public_links: PublicLinksSwitch::On,
            publishing: PublicConsent::Ask,
        }
    }

    /// This scope as it is now, for a write. The workspace is locked already, so the role stays as it
    /// is, and this locks what the scope was entered with until the transaction ends.
    ///
    /// Whatever ends a session or a token, or disables the account, therefore either comes first, and
    /// the write is refused; or it waits for the write, and sees what that made.
    ///
    /// - A session's row is enough. Signing out, disabling and a password reset delete it, and the
    ///   lock is the weakest that a `DELETE` waits for: noting the last use does not.
    /// - A token outlives the disabling of its account, so there the account's row is locked, which a
    ///   disabling and a reset lock first. The token is read afterwards, by another statement: one that
    ///   waited for a lock sees the locked row as it is now, and every other row as it was before.
    ///   Revoking a token and leaving the workspace are writes in the workspace themselves.
    ///
    /// Refuses as [`Refusal::SIGN_IN_FIRST`] what is not valid any more, and as
    /// [`Refusal::NO_WORKSPACE`] someone who has left.
    pub(crate) async fn hold(&self, conn: &mut PgConnection) -> Result<Self, DbError> {
        let role = match self.entered_with {
            EnteredWith::Session(id) => hold_session(conn, self.workspace_id, id).await?,
            EnteredWith::Token { id, .. } => self.hold_token(conn, id).await?,
            EnteredWith::Joining => return Err(Refusal::SIGN_IN_FIRST.into()),
        };
        Ok(self.as_now(role)?)
    }

    /// This scope with the role that its account has now.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_WORKSPACE`] for someone who is no member any more.
    pub(crate) fn as_now(&self, role: Option<WorkspaceRole>) -> Result<Self, Refusal> {
        Ok(Self {
            role: role.ok_or(Refusal::NO_WORKSPACE)?,
            ..self.clone()
        })
    }

    /// Binds the session and the token that [`is_let_in`] asks about, in this order. Whoever came in with
    /// neither is let in by nothing.
    pub(crate) fn bind_entry<'q, T>(
        &self,
        query: sqlx::query::QueryAs<'q, sqlx::Postgres, T, sqlx::postgres::PgArguments>,
    ) -> sqlx::query::QueryAs<'q, sqlx::Postgres, T, sqlx::postgres::PgArguments> {
        let (session, token) = match self.entered_with {
            EnteredWith::Session(id) => (Some(id.0), None),
            EnteredWith::Token { id, .. } => (None, Some(id.0)),
            EnteredWith::Joining => (None, None),
        };
        query.bind(session).bind(token)
    }

    async fn hold_token(
        &self,
        conn: &mut PgConnection,
        id: ApiTokenId,
    ) -> Result<Option<WorkspaceRole>, DbError> {
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR SHARE")
            .bind(self.user_id.0)
            .execute(&mut *conn)
            .await?;
        let row = sqlx::query_scalar(concat!(
            "SELECT m.role FROM api_tokens t JOIN users u ON u.id = t.user_id
               LEFT JOIN memberships m ON m.workspace_id = t.workspace_id AND m.user_id = t.user_id
              WHERE ",
            token_is_good!("$2"),
        ))
        .bind(self.workspace_id.0)
        .bind(id.0)
        .fetch_optional(conn)
        .await?;
        held_role(row)
    }
}

/// Makes sure that a session is valid until the transaction ends (see [`Scope::hold`]), and returns
/// the role of its account in `workspace`, or `None` for someone who is no member.
pub(crate) async fn hold_session(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    id: SessionId,
) -> Result<Option<WorkspaceRole>, DbError> {
    let row = sqlx::query_scalar(concat!(
        "SELECT m.role FROM sessions s JOIN users u ON u.id = s.user_id
           LEFT JOIN memberships m ON m.workspace_id = $1 AND m.user_id = s.user_id
          WHERE ",
        session_is_good!("$2"),
        " FOR KEY SHARE OF s",
    ))
    .bind(workspace.0)
    .bind(id.0)
    .fetch_optional(conn)
    .await?;
    held_role(row)
}

/// Reads the answer of one of the two queries above: no row for a credential that is not valid, and
/// no role for someone who is no member.
fn held_role(row: Option<Option<String>>) -> Result<Option<WorkspaceRole>, DbError> {
    let role = row.ok_or(Refusal::SIGN_IN_FIRST)?;
    role.as_deref().map(decode).transpose()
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

    /// For a program that may only go into one space, and asks for something else.
    pub const CONFINED: Self =
        Self::new(ApiErrorCode::Forbidden, "this API token is for one space");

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

    /// For a change to the ways into an account, by a session that is older than 15 minutes.
    pub const REAUTHENTICATE: Self =
        Self::new(ApiErrorCode::Reauthenticate, "sign in again to do this");

    /// For a yes to a question that nobody asked, or too long ago.
    pub const NOTHING_TO_CONFIRM: Self = Self::new(
        ApiErrorCode::NotFound,
        "there is nothing to confirm, or it took too long",
    );

    /// For an account, or somebody at the provider, that is connected already.
    pub const CONNECTED_ALREADY: Self = Self::new(
        ApiErrorCode::Conflict,
        "one of the two is connected already",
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
        let entered_with = match principal.credential() {
            Credential::Session { id, .. } => EnteredWith::Session(*id),
            Credential::Token { workspace_id, .. } if *workspace_id != workspace => {
                return Err(Refusal::NO_WORKSPACE.into());
            }
            Credential::Token {
                id,
                scope,
                reach,
                channel,
                ..
            } => EnteredWith::Token {
                id: *id,
                scope: *scope,
                reach: *reach,
                channel: *channel,
                activity: None,
            },
        };
        let role: Option<String> = sqlx::query_scalar(
            "SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2",
        )
        .bind(workspace.0)
        .bind(principal.user_id().0)
        .fetch_optional(&self.pool)
        .await?;
        Ok(Scope {
            workspace_id: workspace,
            user_id: principal.user_id(),
            role: decode(role.ok_or(Refusal::NO_WORKSPACE)?.as_str())?,
            entered_with,
            approver: None,
            change: principal.change(),
            public_links: self.public_links,
            publishing: PublicConsent::Ask,
        })
    }

    /// The caller as they are in the workspace now. For what has been going on for a while, such as a download
    /// or an export: whoever was let in an hour ago may have left since.
    ///
    /// # Errors
    ///
    /// [`Refusal::SIGN_IN_FIRST`] for a session or a token that is not valid any more, and
    /// [`Refusal::NO_WORKSPACE`] for someone who has left. Otherwise fails if a query fails.
    pub async fn enter_again(&self, scope: &Scope) -> Result<Scope, DbError> {
        let mut conn = self.pool.acquire().await?;
        scope.hold(&mut conn).await
    }
}

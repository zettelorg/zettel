//! Membership in one workspace.

use std::sync::Arc;

use sqlx::PgConnection;
use zettel_api::{
    AccessLevel, ApiTokenId, PublicConsent, PublicLinksSwitch, SessionId, SpaceId, TokenScope,
    TokenVia, UserId, WorkspaceId, WorkspaceRole,
};
use zettel_collab::Through;

use crate::access::names_people;
use crate::assistant::assistant_may_ask;
use crate::audit::via_of;
use crate::codec::decode;
use crate::principal::{Arrival, Place, reach_of_token};
use crate::signal::{Author, Means};
use crate::tenancy::ActivityLine;
use crate::{Credential, Db, DbError, NamedChange, Principal, Reach, Refusal};

/// How far the credential of a request goes, whatever the person behind it may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// A person at a browser, who may do all they may do.
    Session,
    /// A program, with the scope of its API token.
    Token(TokenScope),
    /// The assistant of the server, which looks something up for the person who asked it. It reads, and
    /// nothing else: `Scope::may_write` says so to whatever would write.
    Assistant,
}

impl Authority {
    /// The highest level that it allows on any page.
    pub(crate) fn ceiling(self) -> AccessLevel {
        match self {
            Self::Token(TokenScope::Read) | Self::Assistant => AccessLevel::View,
            Self::Token(TokenScope::Write) => AccessLevel::Edit,
            Self::Session | Self::Token(TokenScope::Full | TokenScope::Admin) => AccessLevel::Full,
        }
    }

    /// What a credential is told that does not go as far as its person does.
    #[must_use]
    pub fn too_weak(self) -> Refusal {
        match self {
            // A person at a browser is held back by their role alone.
            Self::Session => Refusal::ROLE_TOO_LOW,
            Self::Token(_) => Refusal::TOKEN_TOO_WEAK,
            Self::Assistant => Refusal::ASSISTANT_ONLY_READS,
        }
    }
}

/// A member of a workspace. Its fields are private and only [`Db::enter`] and [`Db::let_in`] make one, so holding it
/// proves the membership. Every function that touches a workspace's rows takes one.
#[derive(Debug, Clone)]
pub struct Scope {
    workspace_id: WorkspaceId,
    user_id: UserId,
    role: WorkspaceRole,
    entered_with: EnteredWith,
    /// How this caller names what they ask for.
    change: Option<NamedChange>,
    /// Whether public links open anything on this server.
    public_links: PublicLinksSwitch,
    /// Where browsers find this server.
    origin: Arc<str>,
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
        space: Option<SpaceId>,
        via: TokenVia,
        /// What is written down about the change it is making.
        activity: Option<ActivityLine>,
    },
    /// The assistant, which looks something up for the person of this session. Only `Db::admit` makes this,
    /// after it has asked whether the assistant may work for them here.
    Assistant(SessionId),
    /// Nothing: it is good in this very transaction, for which an invite is the reason. Such a scope opens no
    /// other one.
    Joining,
}

/// What a caller came in with: one session or one token of theirs. Whatever goes on in its name is refused once it has ended,
/// also while the same person has another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameWith {
    Session(SessionId),
    Token(ApiTokenId),
    Assistant(SessionId),
    /// It is good in one transaction alone.
    AnInvite,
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
            Authority::Token(TokenScope::Read | TokenScope::Write | TokenScope::Full)
            | Authority::Assistant => WorkspaceRole::Member,
        };
        self.role.min(highest)
    }

    #[must_use]
    pub fn authority(&self) -> Authority {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => Authority::Session,
            EnteredWith::Token { scope, .. } => Authority::Token(scope),
            EnteredWith::Assistant(_) => Authority::Assistant,
        }
    }

    /// Where the credential may go. A person at a browser goes everywhere.
    #[must_use]
    pub fn reach(&self) -> Reach {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => Reach::Workspace,
            EnteredWith::Token { space, .. } => reach_of_token(space),
            EnteredWith::Assistant(_) => Reach::OpenToAssistant,
        }
    }

    /// Whether the caller may not go wherever its person may: a program for one space, or the assistant. What
    /// it gets must come through `readable_cte!`, which knows the reach, and nothing else about the workspace
    /// is for it.
    #[must_use]
    pub fn is_confined(&self) -> bool {
        match self.reach() {
            Reach::Workspace => false,
            Reach::Space(_) | Reach::OpenToAssistant => true,
        }
    }

    /// Whether an answer to this caller tells of people: by a name, or by the id of an account. One to the
    /// assistant does not, and says neither where this server is: what it is answered goes to a provider of
    /// language models, and nobody was asked about that but its person. In a statement `named!` is this rule.
    #[must_use]
    pub fn names_people(&self) -> bool {
        names_people(self.reach())
    }

    /// The program that edits something for this person, if it is one.
    #[must_use]
    pub(crate) fn through(&self) -> Option<Through> {
        match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining | EnteredWith::Assistant(_) => None,
            EnteredWith::Token { id, via, .. } => Some(Through { via, token: id }),
        }
    }

    /// The caller as whoever changes something here, or looks for what they have changed.
    pub(crate) fn author(&self) -> Author {
        let with = match self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining => Means::Browser,
            EnteredWith::Token { id, .. } => Means::Token(id),
            EnteredWith::Assistant(_) => Means::Assistant,
        };
        Author {
            account: self.user_id,
            with,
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
            EnteredWith::Session(_) | EnteredWith::Joining | EnteredWith::Assistant(_) => None,
            EnteredWith::Token { activity, .. } => activity,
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
            Authority::Token(_) | Authority::Assistant => false,
        }
    }

    pub(crate) fn public_links(&self) -> PublicLinksSwitch {
        self.public_links
    }

    /// What the address of a page begins with for this caller. Nothing for whoever is told of nobody, because they are not
    /// told either where this server is: a path leads to the page as well.
    pub(crate) fn origin(&self) -> &str {
        if self.names_people() {
            &self.origin
        } else {
            ""
        }
    }

    /// How this caller names what they ask for, if they do.
    #[must_use]
    pub fn change(&self) -> Option<NamedChange> {
        self.change
    }

    /// The same caller with this name for what they do.
    pub(crate) fn naming(self, change: Option<NamedChange>) -> Self {
        Self { change, ..self }
    }

    /// The same caller, for a transaction that is not the change that they ask for but comes before it: it
    /// takes room, for example. The change may still fail, so this must neither store its name nor say in the line
    /// about it that it was done.
    #[must_use]
    pub(crate) fn beforehand(&self) -> Self {
        let entered_with = match self.entered_with {
            EnteredWith::Token {
                id,
                scope,
                space,
                via,
                activity: _,
            } => EnteredWith::Token {
                id,
                scope,
                space,
                via,
                activity: None,
            },
            other
            @ (EnteredWith::Session(_) | EnteredWith::Joining | EnteredWith::Assistant(_)) => other,
        };
        Self {
            entered_with,
            change: None,
            ..self.clone()
        }
    }

    #[must_use]
    pub fn came_with(&self) -> CameWith {
        match self.entered_with {
            EnteredWith::Session(id) => CameWith::Session(id),
            EnteredWith::Token { id, .. } => CameWith::Token(id),
            EnteredWith::Assistant(id) => CameWith::Assistant(id),
            EnteredWith::Joining => CameWith::AnInvite,
        }
    }

    /// The token a program came in with.
    #[must_use]
    pub fn token(&self) -> Option<ApiTokenId> {
        self.via().1
    }

    pub(crate) fn with_activity(mut self, line: ActivityLine) -> Self {
        match &mut self.entered_with {
            EnteredWith::Session(_) | EnteredWith::Joining | EnteredWith::Assistant(_) => {}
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
    /// [`Refusal::ROLE_TOO_LOW`], or what [`Authority::too_weak`] says.
    pub fn require(&self, role: WorkspaceRole) -> Result<(), Refusal> {
        if self.role < role {
            Err(Refusal::ROLE_TOO_LOW)
        } else if self.acting_role() < role {
            Err(self.authority().too_weak())
        } else {
            Ok(())
        }
    }

    /// Whether a person at a browser asks. Public links are for nobody else: no program makes a page public,
    /// and none is handed the address of one.
    pub(crate) fn require_person(&self) -> Result<(), Refusal> {
        match self.authority() {
            Authority::Session => Ok(()),
            Authority::Token(_) | Authority::Assistant => Err(self.authority().too_weak()),
        }
    }

    /// Whether the credential may change anything. `write_in` asks this itself; a write that needs no
    /// lock has to. The assistant never may: whatever it would change, a person does at a browser.
    pub(crate) fn may_write(&self) -> Result<(), Refusal> {
        match self.authority() {
            Authority::Token(TokenScope::Read) | Authority::Assistant => {
                Err(self.authority().too_weak())
            }
            Authority::Session
            | Authority::Token(TokenScope::Write | TokenScope::Full | TokenScope::Admin) => Ok(()),
        }
    }

    /// Whether the credential goes as far as sharing something.
    ///
    /// # Errors
    ///
    /// What [`Authority::too_weak`] says.
    pub fn may_share(&self) -> Result<(), Refusal> {
        if self.ceiling() == AccessLevel::Full {
            Ok(())
        } else {
            Err(self.authority().too_weak())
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
            change: None,
            public_links: PublicLinksSwitch::On,
            // Nobody reads a page with it: that takes one from `Db::enter`.
            origin: Arc::default(),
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
    /// Refuses as [`Refusal::SIGN_IN_FIRST`] what is not valid any more, as [`Refusal::NO_WORKSPACE`] someone
    /// who has left, and the assistant as [`Db::enter`] does.
    pub(crate) async fn hold(&self, conn: &mut PgConnection) -> Result<Self, DbError> {
        let role = match self.entered_with {
            EnteredWith::Session(id) => hold_session(conn, self.workspace_id, id).await?,
            EnteredWith::Token { id, .. } => self.hold_token(conn, id).await?,
            EnteredWith::Joining => return Err(Refusal::SIGN_IN_FIRST.into()),
            // Not for a write, which `may_write` has refused before: for what it reads for a while.
            EnteredWith::Assistant(id) => {
                let role = hold_session(&mut *conn, self.workspace_id, id).await?;
                assistant_may_ask(&mut *conn, self.workspace_id, self.user_id).await?;
                role
            }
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
            // The assistant rests on more than the session of its person: the switch, the offer, their role
            // and their agreement, which that question does not ask. Nothing of it goes on for so long.
            EnteredWith::Joining | EnteredWith::Assistant(_) => (None, None),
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

impl Db {
    /// Lets a caller into a workspace.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_WORKSPACE`] if there is no such workspace, the caller is not a member, or the
    /// caller is an API token for another one. For the assistant also [`Refusal::ASSISTANT_OFF`] and
    /// [`Refusal::ASSISTANT_NOT_AGREED`]. Otherwise fails if the query fails.
    pub async fn enter(
        &self,
        principal: &Principal,
        workspace: WorkspaceId,
    ) -> Result<Scope, DbError> {
        let role: Option<String> = sqlx::query_scalar(
            "SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2",
        )
        .bind(workspace.0)
        .bind(principal.user_id().0)
        .fetch_optional(&self.pool)
        .await?;
        let place = Place::read(Some(workspace), role.as_deref())?;
        self.admit(principal, place).await
    }

    /// The same for a caller of whom it is known already what they are in the workspace that they ask for. Gives them back
    /// beside what they may do there.
    ///
    /// # Errors
    ///
    /// As [`Db::enter`].
    pub async fn let_in(&self, arrival: Arrival) -> Result<(Principal, Scope), DbError> {
        let scope = self.admit(arrival.caller(), arrival.place()).await?;
        Ok((arrival.into_caller(), scope))
    }

    /// The one way into a workspace for a credential.
    async fn admit(&self, principal: &Principal, place: Place) -> Result<Scope, DbError> {
        let Place::MemberOf(workspace, role) = place else {
            return Err(Refusal::NO_WORKSPACE.into());
        };
        let entered_with = match principal.credential() {
            Credential::Session { id, .. } => EnteredWith::Session(*id),
            Credential::Token { workspace_id, .. } if *workspace_id != workspace => {
                return Err(Refusal::NO_WORKSPACE.into());
            }
            Credential::Token {
                id,
                scope,
                space,
                via,
                ..
            } => EnteredWith::Token {
                id: *id,
                scope: *scope,
                space: *space,
                via: *via,
                activity: None,
            },
            Credential::Assistant { session } => {
                assistant_may_ask(&self.pool, workspace, principal.user_id()).await?;
                EnteredWith::Assistant(*session)
            }
        };
        Ok(Scope {
            workspace_id: workspace,
            user_id: principal.user_id(),
            role,
            entered_with,
            change: principal.change(),
            public_links: self.public_links,
            origin: Arc::clone(&self.origin),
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

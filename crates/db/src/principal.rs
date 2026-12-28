//! Who is calling: a session or an API token, looked up by its secret.

use std::collections::HashMap;
use std::net::IpAddr;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    ApiTokenId, ApiTokenSecret, InstanceRole, McpWrites, SessionId, SpaceId, TokenReach,
    TokenScope, TokenVia, UserId, WorkspaceId,
};

use crate::codec::decode;
use crate::last_used::{NOTE_USE_AFTER, Used};
use crate::{Authority, Db, DbError, NamedChange, Refusal, SecretHash, SessionSecret};

/// A person signed in with a browser, never an API token. Its fields are private and only a lookup
/// makes one, so holding it proves that the session was valid a moment ago.
///
/// Everything about the account itself takes this, and not a [`Principal`], so an API token that
/// leaks cannot act as the person.
#[derive(Debug, Clone)]
pub struct SessionPrincipal {
    user_id: UserId,
    session_id: SessionId,
    instance_role: InstanceRole,
    change: Option<NamedChange>,
}

impl SessionPrincipal {
    /// The same person, who gives what they ask for a name.
    #[must_use]
    pub fn naming(self, change: Option<NamedChange>) -> Self {
        Self { change, ..self }
    }

    pub(crate) fn change(&self) -> Option<NamedChange> {
        self.change
    }

    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    /// What the person may do on the whole server, in this session: an admin if another admin made
    /// them one, or if the session began at the provider and its group makes them one.
    #[must_use]
    pub fn instance_role(&self) -> InstanceRole {
        self.instance_role
    }

    /// The person as an admin of this server, if they are one.
    #[must_use]
    pub fn instance_admin(&self) -> Option<InstanceAdmin> {
        match self.instance_role {
            InstanceRole::Admin => Some(InstanceAdmin {
                user_id: self.user_id,
                session_id: self.session_id,
                change: self.change,
            }),
            InstanceRole::User => None,
        }
    }
}

/// Proves that the caller was a signed-in admin of this server when the request arrived. A change that
/// only admins may make asks `still_admin` again.
#[derive(Debug, Clone)]
pub struct InstanceAdmin {
    user_id: UserId,
    session_id: SessionId,
    change: Option<NamedChange>,
}

impl InstanceAdmin {
    /// The same person, for something that they did not ask for by itself.
    pub(crate) fn unnamed(&self) -> Self {
        Self {
            change: None,
            ..self.clone()
        }
    }

    pub(crate) fn change(&self) -> Option<NamedChange> {
        self.change
    }

    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }
}

/// Whoever sent a request, and what they proved it with.
#[derive(Debug, Clone)]
pub struct Principal {
    user_id: UserId,
    credential: Credential,
    change: Option<NamedChange>,
}

/// Where a credential may go, whatever the person behind it can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reach {
    Workspace,
    /// This space only, without its restricted pages.
    Space(SpaceId),
    /// The spaces that are open to the assistant, and no other.
    OpenToAssistant,
}

/// Which way a request came. Only the server says so: nothing in a request can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Rest,
    /// From an AI client. What it reads may tell it what to write.
    Mcp,
    /// From the server's own assistant, which looks something up for the person who asked it. It comes with the
    /// session of that person and with nothing else.
    Assistant,
}

impl Channel {
    /// How a program with an API token came, if one can come this way at all.
    fn of_token(self) -> Option<TokenVia> {
        match self {
            Self::Rest => Some(TokenVia::Rest),
            Self::Mcp => Some(TokenVia::Mcp),
            Self::Assistant => None,
        }
    }
}

/// What a caller showed.
#[derive(Debug, Clone)]
pub enum Credential {
    Session {
        id: SessionId,
        instance_role: InstanceRole,
    },
    Token {
        id: ApiTokenId,
        workspace_id: WorkspaceId,
        /// The one that counts on this way in, which may be less than the token's own.
        scope: TokenScope,
        /// The only space that the token is for.
        space: Option<SpaceId>,
        via: TokenVia,
    },
    /// The session of a person, as the assistant of the server shows it: good for reading what that person
    /// can read in the spaces that are open to it, and for nothing else.
    Assistant { session: SessionId },
}

impl Principal {
    /// See [`SessionPrincipal::naming`].
    #[must_use]
    pub fn naming(self, change: Option<NamedChange>) -> Self {
        Self { change, ..self }
    }

    pub(crate) fn change(&self) -> Option<NamedChange> {
        self.change
    }

    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub fn credential(&self) -> &Credential {
        &self.credential
    }

    pub(crate) fn authority(&self) -> Authority {
        match self.credential {
            Credential::Session { .. } => Authority::Session,
            Credential::Token { scope, .. } => Authority::Token(scope),
            Credential::Assistant { .. } => Authority::Assistant,
        }
    }

    pub(crate) fn reach(&self) -> Reach {
        match self.credential {
            Credential::Session { .. } => Reach::Workspace,
            Credential::Token { space, .. } => reach_of_token(space),
            Credential::Assistant { .. } => Reach::OpenToAssistant,
        }
    }
}

/// Where a token goes that is for `space`, or for no space by name.
pub(crate) fn reach_of_token(space: Option<SpaceId>) -> Reach {
    space.map_or(Reach::Workspace, Reach::Space)
}

impl From<SessionPrincipal> for Principal {
    fn from(session: SessionPrincipal) -> Self {
        Self {
            user_id: session.user_id,
            credential: Credential::Session {
                id: session.session_id,
                instance_role: session.instance_role,
            },
            change: session.change,
        }
    }
}

/// Where a request came from, as far as the server can tell.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClientInfo<'a> {
    pub ip: Option<IpAddr>,
    pub user_agent: Option<&'a str>,
}

/// How much of a user agent is kept.
const USER_AGENT_CHARS: usize = 400;

impl ClientInfo<'_> {
    pub(crate) fn ip_text(&self) -> Option<String> {
        self.ip.map(|ip| ip.to_string())
    }

    pub(crate) fn short_user_agent(&self) -> Option<String> {
        self.user_agent
            .map(|agent| agent.chars().take(USER_AGENT_CHARS).collect())
    }
}

/// Valid sessions. A session ends when `expires_at` is reached, after 30 days without use, and with
/// the account. `$1` is [`NOTE_USE_AFTER`]; callers bind their own from `$2` on.
///
/// The role is the one of this session. What the provider's group gives counts only while the session
/// belongs to that very connection: somebody signed in with a password is what other admins made them,
/// so that a password does not outlive the group.
macro_rules! session_where {
    ($which:literal) => {
        concat!(
            "SELECT s.id, s.user_id, s.last_seen_at < now() - $1 AS stale,
                    CASE WHEN u.instance_role = 'admin' OR i.admin_group IS NOT NULL
                         THEN 'admin' ELSE 'user' END AS instance_role
               FROM sessions s JOIN users u ON u.id = s.user_id
               LEFT JOIN sso_sessions o ON o.session_id = s.id
               LEFT JOIN identities i ON i.issuer = o.issuer AND i.subject = o.subject
                                     AND i.user_id = s.user_id
              WHERE s.expires_at > now() AND s.last_seen_at > now() - interval '30 days'
                AND u.disabled_at IS NULL AND ",
            $which
        )
    };
}

/// Valid API tokens, in the same way. Leaving the workspace deletes the row.
macro_rules! token_where {
    ($which:literal) => {
        concat!(
            "SELECT t.id, t.workspace_id, t.user_id, t.scope, t.space_id, t.mcp_writes_everywhere,
                    coalesce(t.last_used_at, '-infinity') < now() - $1 AS stale
               FROM api_tokens t JOIN users u ON u.id = t.user_id
              WHERE t.expires_at > now() AND u.disabled_at IS NULL AND ",
            $which
        )
    };
}

#[derive(Clone, sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    user_id: Uuid,
    instance_role: String,
    stale: bool,
}

/// Refuses somebody who has stopped being an admin since they were looked up: a body can take half a
/// minute to arrive, and meanwhile their session may have ended, or somebody may have disabled them or
/// taken the role away.
///
/// Holds the session until the transaction ends, so whatever ends it waits, and then sees what was done
/// with it.
///
/// Call it in the transaction of the change, after every lock that it takes: the one on
/// `instance_settings`, which everybody who changes admins takes, and that on the account's row. What is
/// asked before a lock may be over once the wait for it is. Decide only after this.
pub(crate) async fn still_admin(
    conn: &mut PgConnection,
    admin: &InstanceAdmin,
) -> Result<(), DbError> {
    match role_now(conn, admin.session_id).await? {
        Some(InstanceRole::Admin) => Ok(()),
        Some(InstanceRole::User) | None => Err(Refusal::NOT_AN_ADMIN.into()),
    }
}

/// The role that this session has now, or `None` if it is over. Everything that is said about
/// [`still_admin`] holds for this as well.
pub(crate) async fn role_now(
    conn: &mut PgConnection,
    session: SessionId,
) -> Result<Option<InstanceRole>, DbError> {
    let row: Option<SessionRow> = sqlx::query_as(session_where!("s.id = $2 FOR KEY SHARE OF s"))
        .bind(NOTE_USE_AFTER)
        .bind(session.0)
        .fetch_optional(conn)
        .await?;
    let session = row.map(SessionPrincipal::try_from).transpose()?;
    Ok(session.map(|session| session.instance_role))
}

#[derive(Clone, sqlx::FromRow)]
struct TokenRow {
    id: Uuid,
    workspace_id: Uuid,
    user_id: Uuid,
    scope: String,
    space_id: Option<Uuid>,
    mcp_writes_everywhere: bool,
    stale: bool,
}

impl TryFrom<SessionRow> for SessionPrincipal {
    type Error = DbError;

    fn try_from(row: SessionRow) -> Result<Self, DbError> {
        Ok(Self {
            user_id: UserId(row.user_id),
            session_id: SessionId(row.id),
            instance_role: decode(row.instance_role.as_str())?,
            change: None,
        })
    }
}

/// What a token's owner agreed to, from the columns `space_id` and `mcp_writes_everywhere`.
pub(crate) fn stored_reach(space_id: Option<Uuid>, mcp_writes_everywhere: bool) -> TokenReach {
    let mcp = if mcp_writes_everywhere {
        McpWrites::Allowed
    } else {
        McpWrites::Refused
    };
    space_id.map_or(TokenReach::Workspace { mcp }, |space| TokenReach::Space {
        space_id: SpaceId(space),
    })
}

impl TokenRow {
    /// Whoever sent a request with this token by `via`.
    ///
    /// An AI client reads what other people wrote, and may do what that says. So a token for the whole
    /// workspace only reads there, unless whoever made it agreed otherwise. This is the one place that
    /// says so: everything further down goes by the scope it finds.
    fn on(self, via: TokenVia) -> Result<Principal, DbError> {
        let agreed = stored_reach(self.space_id, self.mcp_writes_everywhere);
        let own_scope = decode(self.scope.as_str())?;
        let (space, scope) = match (agreed, via) {
            (TokenReach::Space { space_id }, TokenVia::Rest | TokenVia::Mcp) => {
                (Some(space_id), own_scope)
            }
            (
                TokenReach::Workspace {
                    mcp: McpWrites::Refused,
                },
                TokenVia::Mcp,
            ) => (None, TokenScope::Read),
            (TokenReach::Workspace { .. }, TokenVia::Rest | TokenVia::Mcp) => (None, own_scope),
        };
        Ok(Principal {
            user_id: UserId(self.user_id),
            credential: Credential::Token {
                id: ApiTokenId(self.id),
                workspace_id: WorkspaceId(self.workspace_id),
                scope,
                space,
                via,
            },
            change: None,
        })
    }
}

impl Db {
    /// The session with this secret, if it is valid. When and from where it was used is written down
    /// afterwards, at most once in 5 minutes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_session(
        &self,
        secret: &SecretHash<SessionSecret>,
        client: ClientInfo<'_>,
    ) -> Result<Option<SessionPrincipal>, DbError> {
        let Some(row) = self.session_row(secret).await? else {
            return Ok(None);
        };
        if row.stale {
            self.note_use(Used::Session(SessionId(row.id)), client);
        }
        row.try_into().map(Some)
    }

    /// The person of the session with this secret, as the assistant of the server asks for them: nobody if the
    /// session is not valid. Whoever makes the request says that it is the assistant's
    /// ([`Channel::Assistant`]). The person is at a browser meanwhile, and the server that asks for them does
    /// not use their session: nothing is written down about it, neither when nor from where.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn assistant_by_session(
        &self,
        secret: &SecretHash<SessionSecret>,
    ) -> Result<Option<Principal>, DbError> {
        let row = self.session_row(secret).await?;
        Ok(row.map(|row| Principal {
            user_id: UserId(row.user_id),
            credential: Credential::Assistant {
                session: SessionId(row.id),
            },
            // It changes nothing, so there is nothing to name.
            change: None,
        }))
    }

    async fn session_row(
        &self,
        secret: &SecretHash<SessionSecret>,
    ) -> Result<Option<SessionRow>, DbError> {
        let found = sqlx::query_as(session_where!("s.token_sha256 = $2"))
            .bind(NOTE_USE_AFTER)
            .bind(secret.as_bytes());
        Ok(found.fetch_optional(&self.pool).await?)
    }

    /// The API token with this secret, if it is valid, for a request that came by `channel`. When it was used is written down afterwards, at
    /// most once in 5 minutes. No token is anybody on the way of the assistant, which shows a session.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_token(
        &self,
        secret: &SecretHash<ApiTokenSecret>,
        channel: Channel,
    ) -> Result<Option<Principal>, DbError> {
        let Some(via) = channel.of_token() else {
            return Ok(None);
        };
        let row: Option<TokenRow> = sqlx::query_as(token_where!("t.token_sha256 = $2"))
            .bind(NOTE_USE_AFTER)
            .bind(secret.as_bytes())
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else { return Ok(None) };
        if row.stale {
            let used = Used::Token(WorkspaceId(row.workspace_id), ApiTokenId(row.id));
            self.note_use(used, ClientInfo::default());
        }
        row.on(via).map(Some)
    }

    /// Looks the same credential up again by its id, for a connection that outlives a request.
    /// `None` when the session or token has ended or expired, or the account is disabled, and always for the
    /// assistant: nothing of it outlives a request, and whether it may still read is asked by [`Db::enter`].
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn revalidate(&self, principal: &Principal) -> Result<Option<Principal>, DbError> {
        match principal.credential {
            Credential::Session { id, .. } => {
                let row: Option<SessionRow> = sqlx::query_as(session_where!("s.id = $2"))
                    .bind(NOTE_USE_AFTER)
                    .bind(id.0)
                    .fetch_optional(&self.pool)
                    .await?;
                Ok(row
                    .map(SessionPrincipal::try_from)
                    .transpose()?
                    .map(Principal::from))
            }
            Credential::Token {
                id,
                workspace_id,
                via,
                ..
            } => {
                let row: Option<TokenRow> =
                    sqlx::query_as(token_where!("t.id = $2 AND t.workspace_id = $3"))
                        .bind(NOTE_USE_AFTER)
                        .bind(id.0)
                        .bind(workspace_id.0)
                        .fetch_optional(&self.pool)
                        .await?;
                row.map(|row| row.on(via)).transpose()
            }
            Credential::Assistant { .. } => Ok(None),
        }
    }

    /// The same for many callers of one workspace together, in their order.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub(crate) async fn revalidate_all(
        &self,
        workspace: WorkspaceId,
        callers: &[&Principal],
    ) -> Result<Vec<Option<Principal>>, DbError> {
        let (mut sessions, mut tokens) = (Vec::new(), Vec::new());
        for caller in callers {
            match caller.credential {
                Credential::Session { id, .. } => sessions.push(id.0),
                Credential::Token { id, .. } => tokens.push(id.0),
                Credential::Assistant { .. } => {}
            }
        }
        let sessions = sqlx::query_as(session_where!("s.id = ANY($2)"))
            .bind(NOTE_USE_AFTER)
            .bind(sessions)
            .fetch_all(&self.pool);
        let tokens = sqlx::query_as(token_where!("t.id = ANY($2) AND t.workspace_id = $3"))
            .bind(NOTE_USE_AFTER)
            .bind(tokens)
            .bind(workspace.0)
            .fetch_all(&self.pool);
        let (sessions, tokens): (Vec<SessionRow>, Vec<TokenRow>) =
            tokio::try_join!(sessions, tokens)?;
        let sessions: HashMap<_, _> = sessions.into_iter().map(|row| (row.id, row)).collect();
        let tokens: HashMap<_, _> = tokens.into_iter().map(|row| (row.id, row)).collect();
        let still = callers.iter().map(|caller| match caller.credential {
            Credential::Session { id, .. } => {
                let row = sessions.get(&id.0).cloned();
                let person = row.map(SessionPrincipal::try_from).transpose()?;
                Ok(person.map(Principal::from))
            }
            Credential::Token { id, via, .. } => {
                let row = tokens.get(&id.0).cloned();
                row.map(|row| row.on(via)).transpose()
            }
            // As for `revalidate`.
            Credential::Assistant { .. } => Ok(None),
        });
        still.collect()
    }
}

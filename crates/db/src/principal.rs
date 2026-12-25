//! Who is calling: a session or an API token, looked up by its secret.

use std::net::IpAddr;

use uuid::Uuid;
use zettel_api::{ApiTokenId, InstanceRole, SessionId, TokenScope, UserId, WorkspaceId};

use crate::codec::decode;
use crate::{Db, DbError, SecretHash};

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
}

impl SessionPrincipal {
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    /// The person as an admin of this server, if they are one.
    #[must_use]
    pub fn instance_admin(&self) -> Option<InstanceAdmin> {
        match self.instance_role {
            InstanceRole::Admin => Some(InstanceAdmin {
                user_id: self.user_id,
            }),
            InstanceRole::User => None,
        }
    }
}

/// Proves that the caller is a signed-in admin of this server.
#[derive(Debug, Clone)]
pub struct InstanceAdmin {
    user_id: UserId,
}

impl InstanceAdmin {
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
        scope: TokenScope,
    },
}

impl Principal {
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub fn credential(&self) -> &Credential {
        &self.credential
    }
}

impl From<SessionPrincipal> for Principal {
    fn from(session: SessionPrincipal) -> Self {
        Self {
            user_id: session.user_id,
            credential: Credential::Session {
                id: session.session_id,
                instance_role: session.instance_role,
            },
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

/// Valid sessions. A session ends 180 days after signing in (`expires_at`), after 30 days without
/// use, and with the account.
macro_rules! session_where {
    ($which:literal) => {
        concat!(
            "SELECT s.id, s.user_id, u.instance_role,
                    s.last_seen_at < now() - interval '5 minutes' AS stale
               FROM sessions s JOIN users u ON u.id = s.user_id
              WHERE s.expires_at > now() AND s.last_seen_at > now() - interval '30 days'
                AND u.disabled_at IS NULL AND ",
            $which
        )
    };
}

/// Valid API tokens. Leaving the workspace deletes the row.
macro_rules! token_where {
    ($which:literal) => {
        concat!(
            "SELECT t.id, t.workspace_id, t.user_id, t.scope,
                    t.last_used_at IS NULL OR t.last_used_at < now() - interval '5 minutes' AS stale
               FROM api_tokens t JOIN users u ON u.id = t.user_id
              WHERE t.expires_at > now() AND u.disabled_at IS NULL AND ",
            $which
        )
    };
}

type SessionRow = (Uuid, Uuid, String, bool);
type TokenRow = (Uuid, Uuid, Uuid, String, bool);

fn read_session((id, user_id, role, _stale): SessionRow) -> Result<SessionPrincipal, DbError> {
    Ok(SessionPrincipal {
        user_id: UserId(user_id),
        session_id: SessionId(id),
        instance_role: decode(role.as_str())?,
    })
}

fn read_token((id, workspace_id, user_id, scope, _stale): TokenRow) -> Result<Principal, DbError> {
    Ok(Principal {
        user_id: UserId(user_id),
        credential: Credential::Token {
            id: ApiTokenId(id),
            workspace_id: WorkspaceId(workspace_id),
            scope: decode(scope.as_str())?,
        },
    })
}

impl Db {
    /// The session with this secret, if it is valid. Remembers when and from where it was used, at
    /// most once in 5 minutes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_session(
        &self,
        secret: &SecretHash,
        client: ClientInfo<'_>,
    ) -> Result<Option<SessionPrincipal>, DbError> {
        let row: Option<SessionRow> = sqlx::query_as(session_where!("s.token_sha256 = $1"))
            .bind(secret.as_bytes())
            .fetch_optional(&self.pool)
            .await?;
        if let Some((id, _, _, true)) = row {
            sqlx::query(
                "UPDATE sessions SET last_seen_at = now(), ip = coalesce($2::text::inet, ip),
                        user_agent = coalesce($3, user_agent)
                  WHERE id = $1 AND last_seen_at < now() - interval '5 minutes'",
            )
            .bind(id)
            .bind(client.ip_text())
            .bind(client.short_user_agent())
            .execute(&self.pool)
            .await?;
        }
        row.map(read_session).transpose()
    }

    /// The API token with this secret, if it is valid. Remembers when it was used, at most once in
    /// 5 minutes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_token(
        &self,
        secret: &SecretHash,
    ) -> Result<Option<Principal>, DbError> {
        let row: Option<TokenRow> = sqlx::query_as(token_where!("t.token_sha256 = $1"))
            .bind(secret.as_bytes())
            .fetch_optional(&self.pool)
            .await?;
        if let Some((id, workspace_id, _, _, true)) = row {
            sqlx::query(
                "UPDATE api_tokens SET last_used_at = now()
                  WHERE workspace_id = $1 AND id = $2
                    AND (last_used_at IS NULL OR last_used_at < now() - interval '5 minutes')",
            )
            .bind(workspace_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        }
        row.map(read_token).transpose()
    }

    /// Looks the same credential up again by its id, for a connection that outlives a request.
    /// `None` when the session or token has ended or expired, or the account is disabled.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn revalidate(&self, principal: &Principal) -> Result<Option<Principal>, DbError> {
        match principal.credential {
            Credential::Session { id, .. } => {
                let row: Option<SessionRow> = sqlx::query_as(session_where!("s.id = $1"))
                    .bind(id.0)
                    .fetch_optional(&self.pool)
                    .await?;
                Ok(row.map(read_session).transpose()?.map(Principal::from))
            }
            Credential::Token {
                id, workspace_id, ..
            } => {
                let row: Option<TokenRow> =
                    sqlx::query_as(token_where!("t.id = $1 AND t.workspace_id = $2"))
                        .bind(id.0)
                        .bind(workspace_id.0)
                        .fetch_optional(&self.pool)
                        .await?;
                row.map(read_token).transpose()
            }
        }
    }
}

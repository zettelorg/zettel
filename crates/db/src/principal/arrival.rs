//! Whoever shows a credential, by its secret. What they are in a workspace is read in the same statement, because almost
//! every request asks for something in one, and each statement is a way to the database and back.

use zettel_api::{ApiTokenId, ApiTokenSecret, SessionId, UserId, WorkspaceId, WorkspaceRole};

use super::{
    Channel, ClientInfo, Credential, Principal, SessionPrincipal, SessionRow, TokenRow,
    session_where, token_where,
};
use crate::codec::decode;
use crate::last_used::{NOTE_USE_AFTER, Used};
use crate::{Db, DbError, NamedChange, SecretHash, SessionSecret};

/// A caller, and what they are where they want to go, both of one moment. It lets nobody in: [`Db::let_in`] does, and takes
/// it away. So it is good once, for the request that was just sent: whoever goes on for a while enters again
/// ([`Db::enter`]), because they may have left since.
///
/// ```
/// # use zettel_db::{Arrival, Db};
/// async fn once(db: &Db, arrival: Arrival) {
///     let _ = db.let_in(arrival).await;
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use zettel_db::{Arrival, Db};
/// async fn twice(db: &Db, arrival: Arrival) {
///     let _ = db.let_in(arrival.clone()).await;
///     let _ = db.let_in(arrival).await;
/// }
/// ```
#[derive(Debug)]
pub struct Arrival {
    caller: Principal,
    place: Place,
}

/// What a caller is in the workspace that they ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    MemberOf(WorkspaceId, WorkspaceRole),
    /// They are not in it, or there is no such workspace, or they named none. Nobody is told which.
    Outside,
}

impl Place {
    /// `role` is that of the membership in `asked`, if there is one.
    pub(crate) fn read(asked: Option<WorkspaceId>, role: Option<&str>) -> Result<Self, DbError> {
        Ok(match (asked, role) {
            (Some(workspace), Some(role)) => Self::MemberOf(workspace, decode(role)?),
            (Some(_) | None, None) | (None, Some(_)) => Self::Outside,
        })
    }
}

impl Arrival {
    #[must_use]
    pub fn caller(&self) -> &Principal {
        &self.caller
    }

    /// For whoever goes nowhere.
    #[must_use]
    pub fn into_caller(self) -> Principal {
        self.caller
    }

    pub(crate) fn place(&self) -> Place {
        self.place
    }

    /// See [`Principal::naming`].
    #[must_use]
    pub fn naming(self, change: Option<NamedChange>) -> Self {
        Self {
            caller: self.caller.naming(change),
            ..self
        }
    }
}

#[derive(sqlx::FromRow)]
struct SessionAtTheDoor {
    #[sqlx(flatten)]
    session: SessionRow,
    member_role: Option<String>,
}

#[derive(sqlx::FromRow)]
struct TokenAtTheDoor {
    #[sqlx(flatten)]
    token: TokenRow,
    member_role: Option<String>,
}

impl Db {
    /// The person of the session with this secret, if it is valid, on their way into `workspace`. When and from where it
    /// was used is written down afterwards, at most once in 5 minutes.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn session_arrives(
        &self,
        secret: &SecretHash<SessionSecret>,
        client: ClientInfo<'_>,
        workspace: Option<WorkspaceId>,
    ) -> Result<Option<Arrival>, DbError> {
        let found = self.session_used(secret, client, workspace).await?;
        Ok(found.map(|(person, place)| Arrival {
            caller: person.into(),
            place,
        }))
    }

    /// The same, for whoever goes nowhere.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_session(
        &self,
        secret: &SecretHash<SessionSecret>,
        client: ClientInfo<'_>,
    ) -> Result<Option<SessionPrincipal>, DbError> {
        let found = self.session_used(secret, client, None).await?;
        Ok(found.map(|(person, _)| person))
    }

    async fn session_used(
        &self,
        secret: &SecretHash<SessionSecret>,
        client: ClientInfo<'_>,
        workspace: Option<WorkspaceId>,
    ) -> Result<Option<(SessionPrincipal, Place)>, DbError> {
        let Some((row, place)) = self.session_row(secret, workspace).await? else {
            return Ok(None);
        };
        if row.stale {
            self.note_use(Used::Session(SessionId(row.id)), client);
        }
        Ok(Some((row.try_into()?, place)))
    }

    /// The person of the session with this secret, as the assistant of the server asks for them: nobody if the
    /// session is not valid. Whoever makes the request says that it is the assistant's
    /// ([`Channel::Assistant`]). The person is at a browser meanwhile, and the server that asks for them does
    /// not use their session: nothing is written down about it, neither when nor from where.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn assistant_arrives(
        &self,
        secret: &SecretHash<SessionSecret>,
        workspace: Option<WorkspaceId>,
    ) -> Result<Option<Arrival>, DbError> {
        let found = self.session_row(secret, workspace).await?;
        Ok(found.map(|(row, place)| Arrival {
            caller: Principal {
                user_id: UserId(row.user_id),
                credential: Credential::Assistant {
                    session: SessionId(row.id),
                },
                // It changes nothing, so there is nothing to name.
                change: None,
            },
            place,
        }))
    }

    /// The same, for whoever goes nowhere yet.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn assistant_by_session(
        &self,
        secret: &SecretHash<SessionSecret>,
    ) -> Result<Option<Principal>, DbError> {
        let found = self.assistant_arrives(secret, None).await?;
        Ok(found.map(Arrival::into_caller))
    }

    async fn session_row(
        &self,
        secret: &SecretHash<SessionSecret>,
        workspace: Option<WorkspaceId>,
    ) -> Result<Option<(SessionRow, Place)>, DbError> {
        let found: Option<SessionAtTheDoor> = sqlx::query_as(session_where!(
            ", m.role AS member_role",
            "LEFT JOIN memberships m ON m.workspace_id = $3 AND m.user_id = s.user_id",
            "s.token_sha256 = $2"
        ))
        .bind(NOTE_USE_AFTER)
        .bind(secret.as_bytes())
        .bind(workspace.map(|workspace| workspace.0))
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = found else { return Ok(None) };
        let place = Place::read(workspace, row.member_role.as_deref())?;
        Ok(Some((row.session, place)))
    }

    /// The API token with this secret, if it is valid, for a request that came by `channel` and asks for `workspace`,
    /// whichever the token is for. When it was used is written down afterwards, at most once in 5 minutes. No token is
    /// anybody on the way of the assistant, which shows a session.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn token_arrives(
        &self,
        secret: &SecretHash<ApiTokenSecret>,
        channel: Channel,
        workspace: Option<WorkspaceId>,
    ) -> Result<Option<Arrival>, DbError> {
        let Some(via) = channel.of_token() else {
            return Ok(None);
        };
        let found: Option<TokenAtTheDoor> = sqlx::query_as(token_where!(
            ", m.role AS member_role",
            "LEFT JOIN memberships m ON m.workspace_id = $3 AND m.user_id = t.user_id",
            "t.token_sha256 = $2"
        ))
        .bind(NOTE_USE_AFTER)
        .bind(secret.as_bytes())
        .bind(workspace.map(|workspace| workspace.0))
        .fetch_optional(&self.pool)
        .await?;
        let Some(TokenAtTheDoor { token, member_role }) = found else {
            return Ok(None);
        };
        if token.stale {
            let used = Used::Token(WorkspaceId(token.workspace_id), ApiTokenId(token.id));
            self.note_use(used, ClientInfo::default());
        }
        Ok(Some(Arrival {
            caller: token.on(via)?,
            place: Place::read(workspace, member_role.as_deref())?,
        }))
    }

    /// The same, for whoever goes nowhere yet.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn principal_by_token(
        &self,
        secret: &SecretHash<ApiTokenSecret>,
        channel: Channel,
    ) -> Result<Option<Principal>, DbError> {
        let found = self.token_arrives(secret, channel, None).await?;
        Ok(found.map(Arrival::into_caller))
    }
}

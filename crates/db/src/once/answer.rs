//! What is said to the second request of a change.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ChangeKey, Made, UserId, WorkspaceId};

use super::{NamedChange, hash_of};
use crate::access::{as_reader, goes_everywhere};
use crate::comments::{TO_READ_COMMENTS, readable_comments, readable_threads};
use crate::tags::seen_tags;
use crate::{Authority, Db, DbError, Principal, Refusal, Scope};

/// A change that was made before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoneAlready {
    /// What it made, as long as it is there and whoever asks can see it.
    pub made: Option<Made>,
}

/// Why nothing is done for a key that is stored already.
pub(super) async fn refusal(
    conn: &mut PgConnection,
    user: UserId,
    key: &[u8; 32],
    request: &[u8; 32],
) -> Result<Refusal, DbError> {
    let is_same: Option<bool> = sqlx::query_scalar(
        "SELECT request_sha256 = $3 FROM done_changes WHERE user_id = $1 AND key_sha256 = $2",
    )
    .bind(user.0)
    .bind(key.as_slice())
    .bind(request.as_slice())
    .fetch_optional(conn)
    .await?;
    match is_same {
        Some(true) => Ok(Refusal::DONE_ALREADY),
        Some(false) => Ok(Refusal::KEY_USED),
        // Its day was over at this very moment.
        None => Err(DbError::Unavailable(anyhow::anyhow!(
            "a key was cleaned up while somebody used it"
        ))),
    }
}

#[derive(sqlx::FromRow)]
struct DoneRow {
    made_kind: Option<String>,
    made_id: Option<Uuid>,
    made_in: Option<Uuid>,
    made_count: Option<i32>,
}

impl DoneRow {
    /// What is new, and in which workspace if it is in one.
    fn made(self) -> Option<(Made, Option<WorkspaceId>)> {
        let count = u32::try_from(self.made_count?).ok()?;
        let made = Made::read(&self.made_kind?, self.made_id?, count)?;
        Some((made, self.made_in.map(WorkspaceId)))
    }
}

impl Db {
    /// Whether the request that `caller` sends was done before. For a request that was refused: one that comes
    /// twice may be refused for what the first one did, and never get as far as its key.
    ///
    /// # Errors
    ///
    /// [`DbError::OutcomeUnknown`] if nobody knows it yet. Otherwise fails if a query fails.
    pub async fn done_already(&self, caller: &Principal) -> Result<Option<DoneAlready>, DbError> {
        let Some(change) = caller.change() else {
            return Ok(None);
        };
        let row = self.done_row(caller.user_id(), change).await?;
        let Some(row) = row else { return Ok(None) };
        let made = match row.made() {
            Some((made, workspace)) if self.can_see(caller, made, workspace).await? => Some(made),
            Some(_) | None => None,
        };
        Ok(Some(DoneAlready { made }))
    }

    /// The same for a request whose sender is not known: they are not signed in, or not any more. Whoever has
    /// the random key and the very same request, with the link or the password in it, is who sent the first
    /// one. All the same they only hear that it was done.
    ///
    /// # Errors
    ///
    /// As for [`Db::done_already`].
    pub async fn done_already_by_somebody(
        &self,
        change: NamedChange,
    ) -> Result<Option<DoneAlready>, DbError> {
        self.places.is_over(change)?;
        let NamedChange { key, request } = change;
        let is_done: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM done_changes
                             WHERE key_sha256 = $1 AND request_sha256 = $2)",
        )
        .bind(key.as_slice())
        .bind(request.as_slice())
        .fetch_one(&self.pool)
        .await?;
        Ok(is_done.then_some(DoneAlready { made: None }))
    }

    /// The same for a sender who is not known and whose request does not say all that tells it from another one, such as
    /// its workspace. The key alone has to do: nobody but them has it, and they have it for one change.
    ///
    /// # Errors
    ///
    /// As for [`Db::done_already`].
    pub async fn done_already_with_key(
        &self,
        key: ChangeKey,
    ) -> Result<Option<DoneAlready>, DbError> {
        self.places.is_key_over(key)?;
        let is_done: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM done_changes WHERE key_sha256 = $1)")
                .bind(hash_of(key).as_slice())
                .fetch_one(&self.pool)
                .await?;
        Ok(is_done.then_some(DoneAlready { made: None }))
    }

    async fn done_row(
        &self,
        user: UserId,
        change: NamedChange,
    ) -> Result<Option<DoneRow>, DbError> {
        self.places.is_over(change)?;
        let NamedChange { key, request } = change;
        let row = sqlx::query_as(
            "SELECT made_kind, made_id, made_in, made_count FROM done_changes
              WHERE user_id = $1 AND key_sha256 = $2 AND request_sha256 = $3",
        );
        let row = row.bind(user.0);
        let row = row.bind(key.as_slice()).bind(request.as_slice());
        Ok(row.fetch_optional(&self.pool).await?)
    }

    /// What was made under this name, whether or not it is still there: for whoever goes on with it, as after a step before a
    /// change ([`NamedChange::step`]).
    pub(crate) async fn made_by(
        &self,
        user: UserId,
        name: NamedChange,
    ) -> Result<Option<Made>, DbError> {
        let row = self.done_row(user, name).await?;
        Ok(row.and_then(DoneRow::made).map(|(made, _)| made))
    }

    async fn can_see(
        &self,
        caller: &Principal,
        made: Made,
        workspace: Option<WorkspaceId>,
    ) -> Result<bool, DbError> {
        let Some(workspace) = workspace else {
            // They made it as an admin of the server. If they are none any more, its id is of no use to them.
            let sql = "SELECT EXISTS (SELECT 1 FROM ai_connections WHERE id = $1)";
            let is_there = sqlx::query_scalar(sql).bind(made.id());
            return Ok(is_there.fetch_one(&self.pool).await?);
        };
        match self.enter(caller, workspace).await {
            Ok(scope) => self.sees(&scope, made).await,
            Err(DbError::Refused(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// By the rules of the lists that show such a thing. No two things have the same id, so it need not say
    /// what kind it looks for. `$6` is whether a person asks: no program sees an import, an invite, a public link,
    /// a token or a conversation with the assistant, and a guest has no such conversation to read. A thread and
    /// a comment are for whoever reads the comments of their page, and a view and a column for whoever reads their database.
    async fn sees(&self, scope: &Scope, made: Made) -> Result<bool, DbError> {
        let (is_visible,) = as_reader(
            concat!(
                seen_tags!(),
                "SELECT EXISTS (
                   SELECT 1 FROM pages p JOIN readable r ON r.id = p.access_list_id
                    WHERE p.workspace_id = $1 AND p.id = $5
                   UNION ALL
                   SELECT 1 FROM access_lists l JOIN readable r ON r.id = l.id
                    WHERE l.workspace_id = $1 AND l.space_id = $5 AND l.page_id IS NULL
                   UNION ALL
                   SELECT 1 FROM groups g CROSS JOIN me
                    WHERE g.workspace_id = $1 AND g.id = $5 AND me.role <> 'guest' AND ",
                goes_everywhere!(),
                "
                   UNION ALL
                   SELECT 1 FROM files f JOIN pages p ON p.workspace_id = $1 AND p.id = f.page_id
                     JOIN readable r ON r.id = p.access_list_id
                    WHERE f.workspace_id = $1 AND f.id = $5
                   UNION ALL
                   SELECT 1 FROM seen WHERE id = $5
                   UNION ALL
                   SELECT 1 FROM imports i
                    WHERE i.workspace_id = $1 AND i.id = $5 AND i.created_by = $2 AND $6
                   UNION ALL
                   SELECT 1 WHERE $1 = $5
                   UNION ALL
                   SELECT 1 FROM invites i CROSS JOIN me
                     LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = i.page_id
                     LEFT JOIN readable r ON r.id = p.access_list_id
                    WHERE i.workspace_id = $1 AND i.id = $5 AND $6
                      AND CASE WHEN i.page_id IS NULL THEN me.role IN ('owner', 'admin')
                               ELSE r.level = 40 END
                   UNION ALL
                   SELECT 1 FROM public_links l JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
                     JOIN readable r ON r.id = p.access_list_id AND r.level = 40
                    WHERE l.workspace_id = $1 AND l.id = $5 AND $6
                   UNION ALL
                   SELECT 1 FROM api_tokens t
                    WHERE t.workspace_id = $1 AND t.id = $5 AND t.user_id = $2 AND $6
                   UNION ALL
                   SELECT 1 FROM ai_conversations c CROSS JOIN me
                    WHERE c.workspace_id = $1 AND c.id = $5 AND c.user_id = $2 AND $6
                      AND me.role <> 'guest'
                   UNION ALL
                   SELECT 1 FROM ",
                readable_threads!("$7"),
                " WHERE p.workspace_id = $1 AND t.id = $5
                   UNION ALL
                   SELECT 1 FROM ",
                readable_comments!("$7"),
                " WHERE p.workspace_id = $1 AND c.id = $5
                   UNION ALL
                   SELECT 1 FROM properties q CROSS JOIN me
                     LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = q.database_id
                     LEFT JOIN readable r ON r.id = p.access_list_id
                    WHERE q.workspace_id = $1 AND q.deleted_at IS NULL
                      AND q.id IN (SELECT $5 UNION ALL SELECT o.property_id FROM property_options o
                                    WHERE o.workspace_id = $1 AND o.id = $5)
                      AND CASE WHEN q.database_id IS NOT NULL THEN r.id IS NOT NULL
                               ELSE me.role <> 'guest' AND ",
                goes_everywhere!(),
                " END
                   UNION ALL
                   SELECT 1 FROM database_views v
                     JOIN pages p ON p.workspace_id = $1 AND p.id = v.database_id
                     JOIN readable r ON r.id = p.access_list_id
                    WHERE v.workspace_id = $1 AND v.id = $5
                 )"
            ),
            scope,
        )
        .bind(made.id())
        .bind(scope.authority() == Authority::Session)
        .bind(TO_READ_COMMENTS.as_i16())
        .fetch_one(&self.pool)
        .await?;
        Ok(is_visible)
    }
}

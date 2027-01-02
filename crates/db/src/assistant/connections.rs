//! Connections to providers of language models. Only an admin of the server sees and changes them, because the
//! address of one can be in the network of the server.

use std::collections::HashMap;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AiAddress, AiConnectionId, AiConnectionName, AiMaker, AiModel, AiModelName, AiProvider,
    AiReach, AiWorkspace, ApiErrorCode, Made, WorkspaceId,
};

use super::reach;
use super::sealed::SealedKey;
use super::told::{lock, tell_workspaces, uses_of};
use crate::codec::decode;
use crate::meaning::forget_models_of;
use crate::principal::still_admin;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

impl Refusal {
    /// For an admin of the server who names a connection that does not exist.
    pub const NO_AI_CONNECTION: Self = Self::new(ApiErrorCode::NotFound, "no such connection");
    /// Somebody could otherwise have the key sent to an address of their own.
    pub const KEY_IS_FOR_ANOTHER_ADDRESS: Self = Self::new(
        ApiErrorCode::Conflict,
        "the key was entered for another address or another kind of provider: enter it again",
    );
}

/// A connection as it is stored.
#[derive(Debug, Clone)]
pub struct StoredConnection {
    pub id: AiConnectionId,
    pub name: AiConnectionName,
    pub provider: AiProvider,
    pub address: AiAddress,
    /// The beginning of the address.
    pub origin: AiAddress,
    pub key: Option<SealedKey>,
    pub models: Vec<AiModel>,
    pub reach: AiReach,
    pub person_daily_tokens: u32,
    pub workspace_daily_tokens: u32,
}

impl StoredConnection {
    /// Whether what is sent over this connection goes to the same place in the same way as over `other`: whatever
    /// was found out about the one is true for the other. A key that is entered again is sealed anew, and is
    /// another one here also if it is the same.
    #[must_use]
    pub fn is_the_way_of(&self, other: &Self) -> bool {
        let way = |it: &Self| (it.id, it.provider, it.address.clone(), it.key.clone());
        way(self) == way(other)
    }
}

/// What happens to the key that is stored.
#[derive(Debug, Clone, Copy)]
pub enum NewKey<'a> {
    /// The one that is there, if it is for the same provider at the same origin.
    Keep,
    None,
    Sealed(&'a SealedKey),
}

/// A connection as it shall be.
#[derive(Debug, Clone, Copy)]
pub struct WantedConnection<'a> {
    pub name: &'a AiConnectionName,
    pub provider: AiProvider,
    pub address: &'a AiAddress,
    /// The beginning of `address`.
    pub origin: &'a AiAddress,
    pub key: NewKey<'a>,
    pub models: &'a [AiModelName],
    pub reach: &'a AiReach,
    pub person_daily_tokens: u32,
    pub workspace_daily_tokens: u32,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    provider: String,
    address: String,
    origin: String,
    key_sealed: Option<Vec<u8>>,
    reach: String,
    person_daily_tokens: i64,
    workspace_daily_tokens: i64,
}

#[derive(sqlx::FromRow)]
pub(super) struct ModelRow {
    pub(super) connection_id: Uuid,
    model: String,
    tools: String,
    context_tokens: Option<i64>,
}

impl TryFrom<ModelRow> for AiModel {
    type Error = DbError;

    fn try_from(row: ModelRow) -> Result<Self, DbError> {
        Ok(Self {
            name: decode(row.model)?,
            tools: decode(row.tools.as_str())?,
            context_tokens: row.context_tokens.map(decode).transpose()?,
        })
    }
}

impl Row {
    fn with(
        self,
        models: Vec<AiModel>,
        chosen: Vec<WorkspaceId>,
    ) -> Result<StoredConnection, DbError> {
        Ok(StoredConnection {
            id: AiConnectionId(self.id),
            name: decode(self.name)?,
            provider: decode(self.provider.as_str())?,
            address: decode(self.address)?,
            origin: decode(self.origin)?,
            key: self.key_sealed.map(SealedKey::new),
            models,
            reach: reach::read(&self.reach, chosen)?,
            person_daily_tokens: decode(self.person_daily_tokens)?,
            workspace_daily_tokens: decode(self.workspace_daily_tokens)?,
        })
    }
}

/// The models of these connections, by connection.
pub(super) async fn models_of(
    conn: &mut PgConnection,
    connections: &[Uuid],
) -> Result<HashMap<Uuid, Vec<AiModel>>, DbError> {
    let rows: Vec<ModelRow> = sqlx::query_as(
        "SELECT connection_id, model, tools, context_tokens FROM ai_models
          WHERE connection_id = ANY($1) ORDER BY lower(model), model",
    )
    .bind(connections)
    .fetch_all(conn)
    .await?;
    let mut models = HashMap::<_, Vec<_>>::new();
    for row in rows {
        let connection = row.connection_id;
        models.entry(connection).or_default().push(row.try_into()?);
    }
    Ok(models)
}

/// Waits for whoever changes who is an admin, and makes everybody who changes connections take turns.
async fn begin(tx: &mut WriteTx, admin: &InstanceAdmin) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
        .execute(tx.conn())
        .await?;
    still_admin(tx.conn(), admin).await
}

/// Makes the models and the workspaces of a connection those that are wanted. What was found out about a model
/// stays, if `is_same` says that it is still the same provider that has it. A workspace that had chosen a model
/// that goes is without the assistant: `tell_workspaces` says so afterwards.
async fn store_lists(
    conn: &mut PgConnection,
    id: AiConnectionId,
    wanted: &WantedConnection<'_>,
    is_same: bool,
) -> Result<(), DbError> {
    let names: Vec<&str> = wanted.models.iter().map(AiModelName::as_str).collect();
    sqlx::query("DELETE FROM ai_models WHERE connection_id = $1 AND model <> ALL($2)")
        .bind(id.0)
        .bind(&names)
        .execute(&mut *conn)
        .await?;
    if !is_same {
        let forget = "UPDATE ai_models SET tools = 'unknown', context_tokens = NULL WHERE connection_id = $1";
        sqlx::query(forget).bind(id.0).execute(&mut *conn).await?;
    }
    sqlx::query(
        "INSERT INTO ai_models (connection_id, model, tools)
         SELECT $1, model, 'unknown' FROM unnest($2::text[]) AS wanted (model)
         ON CONFLICT DO NOTHING",
    )
    .bind(id.0)
    .bind(&names)
    .execute(&mut *conn)
    .await?;
    reach::store_chosen(conn, id, wanted.reach).await
}

async fn record(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    entry: InstanceAudit<'_>,
) -> Result<(), DbError> {
    let actor = Actor::Account(admin.user_id());
    entry.record(tx.conn(), actor).await
}

/// What is stored of the connections, by name: of all of them, or of `only`.
async fn stored(
    conn: &mut PgConnection,
    only: Option<AiConnectionId>,
) -> Result<Vec<StoredConnection>, DbError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, name, provider, address, origin, key_sealed, reach, person_daily_tokens,
                workspace_daily_tokens
           FROM ai_connections WHERE $1::uuid IS NULL OR id = $1 ORDER BY lower(name), id",
    )
    .bind(only.map(|id| id.0))
    .fetch_all(&mut *conn)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut models = models_of(conn, &ids).await?;
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT c.connection_id, w.id FROM ai_connection_workspaces c
           JOIN workspaces w ON w.id = c.workspace_id
          WHERE w.deleted_at IS NULL AND c.connection_id = ANY($1) ORDER BY lower(w.name), w.id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut chosen = HashMap::<_, Vec<_>>::new();
    for (connection, workspace) in pairs {
        chosen
            .entry(connection)
            .or_default()
            .push(WorkspaceId(workspace));
    }
    let connections = rows.into_iter().map(|row| {
        let models = models.remove(&row.id).unwrap_or_default();
        let chosen = chosen.remove(&row.id).unwrap_or_default();
        row.with(models, chosen)
    });
    connections.collect()
}

/// One connection as it is stored, for whoever is about to send something to it.
pub(crate) async fn connection_of(
    conn: &mut PgConnection,
    id: AiConnectionId,
) -> Result<Option<StoredConnection>, DbError> {
    Ok(stored(conn, Some(id)).await?.pop())
}

/// One connection as the transaction that has written it sees it, for its answer. Whoever answers with a
/// look after the `COMMIT` says that the database is gone, of a change that is stored.
async fn written(tx: &mut WriteTx, id: AiConnectionId) -> Result<StoredConnection, DbError> {
    let found = stored(tx.conn(), Some(id)).await?.pop();
    Ok(found.ok_or(Refusal::NO_AI_CONNECTION)?)
}

/// Whoever reads the log to learn until when the text of pages went somewhere finds it: with the connection of the model that
/// read them it is over.
async fn note_end(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    was_reading: bool,
) -> Result<(), DbError> {
    if was_reading {
        let by = admin.user_id();
        record(tx, admin, InstanceAudit::MeaningModelBuiltIn { by }).await?;
    }
    Ok(())
}

impl Db {
    /// Every connection, by name.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn ai_connections(
        &self,
        _: &InstanceAdmin,
    ) -> Result<Vec<StoredConnection>, DbError> {
        let mut conn = self.pool.acquire().await?;
        stored(&mut conn, None).await
    }

    /// One of them.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_AI_CONNECTION`] if it does not exist. Otherwise fails if a query fails.
    pub async fn ai_connection(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
    ) -> Result<StoredConnection, DbError> {
        // There are a handful.
        let all = self.ai_connections(admin).await?;
        let found = all.into_iter().find(|connection| connection.id == id);
        Ok(found.ok_or(Refusal::NO_AI_CONNECTION)?)
    }

    /// Every workspace of the server, by name, for the choice of who may use a connection.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspaces_for_ai(&self, _: &InstanceAdmin) -> Result<Vec<AiWorkspace>, DbError> {
        let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
            "SELECT id, name, made_by_admin FROM workspaces
              WHERE deleted_at IS NULL ORDER BY lower(name), id",
        )
        .fetch_all(&self.pool)
        .await?;
        let workspaces = rows.into_iter().map(|(id, name, by_admin)| {
            Ok(AiWorkspace {
                id: WorkspaceId(id),
                name: decode(name)?,
                maker: if by_admin {
                    AiMaker::ServerAdmin
                } else {
                    AiMaker::SomebodyElse
                },
            })
        });
        workspaces.collect()
    }

    /// Stores a new connection under `id`, for which its key was sealed, and says what is stored of it.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, `bad_request` for a workspace that does not exist, `conflict`
    /// for [`NewKey::Keep`]. Otherwise fails if a query fails.
    pub async fn add_ai_connection(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
        wanted: WantedConnection<'_>,
    ) -> Result<StoredConnection, DbError> {
        retry(|| self.add_ai_connection_once(admin, id, wanted)).await
    }

    async fn add_ai_connection_once(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
        wanted: WantedConnection<'_>,
    ) -> Result<StoredConnection, DbError> {
        let key = match wanted.key {
            NewKey::Keep => return Err(Refusal::KEY_IS_FOR_ANOTHER_ADDRESS.into()),
            NewKey::None => None,
            NewKey::Sealed(key) => Some(key.as_bytes()),
        };
        let mut tx = self.write(admin).await?;
        begin(&mut tx, admin).await?;
        sqlx::query(
            "INSERT INTO ai_connections (id, name, provider, address, origin, key_sealed, reach,
                                         person_daily_tokens, workspace_daily_tokens)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id.0)
        .bind(wanted.name.as_str())
        .bind(wanted.provider.as_str())
        .bind(wanted.address.as_str())
        .bind(wanted.origin.as_str())
        .bind(key)
        .bind(reach::stored(wanted.reach))
        .bind(i64::from(wanted.person_daily_tokens))
        .bind(i64::from(wanted.workspace_daily_tokens))
        .execute(tx.conn())
        .await?;
        store_lists(tx.conn(), id, &wanted, true).await?;
        let (name, origin) = (wanted.name, wanted.origin);
        let entry = InstanceAudit::AiConnectionAdded { id, name, origin };
        record(&mut tx, admin, entry).await?;
        tx.tell_made(Made::AiConnection { connection_id: id });
        let added = written(&mut tx, id).await?;
        tx.commit().await?;
        Ok(added)
    }

    /// Makes a connection what `wanted` says.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, [`Refusal::NO_AI_CONNECTION`] if it does not exist,
    /// [`Refusal::KEY_IS_FOR_ANOTHER_ADDRESS`] for a key that is kept while the provider or the origin
    /// changes, `bad_request` for a workspace that does not exist. Otherwise fails if a query fails.
    pub async fn change_ai_connection(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
        wanted: WantedConnection<'_>,
    ) -> Result<StoredConnection, DbError> {
        retry(|| self.change_ai_connection_once(admin, id, wanted)).await
    }

    async fn change_ai_connection_once(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
        wanted: WantedConnection<'_>,
    ) -> Result<StoredConnection, DbError> {
        let mut tx = self.write(admin).await?;
        begin(&mut tx, admin).await?;
        if !lock(tx.conn(), id).await? {
            return Err(Refusal::NO_AI_CONNECTION.into());
        }
        let used = uses_of(tx.conn(), id).await?;
        let (is_same, had_key): (bool, bool) = sqlx::query_as(
            "SELECT provider = $2 AND origin = $3, key_sealed IS NOT NULL FROM ai_connections WHERE id = $1",
        )
        .bind(id.0)
        .bind(wanted.provider.as_str())
        .bind(wanted.origin.as_str())
        .fetch_one(tx.conn())
        .await?;
        let (is_kept, key) = match wanted.key {
            NewKey::Keep if had_key && !is_same => {
                return Err(Refusal::KEY_IS_FOR_ANOTHER_ADDRESS.into());
            }
            NewKey::Keep => (true, None),
            NewKey::None => (false, None),
            NewKey::Sealed(key) => (false, Some(key.as_bytes())),
        };
        sqlx::query(
            "UPDATE ai_connections
                SET name = $2, provider = $3, address = $4, origin = $5,
                    key_sealed = CASE WHEN $6 THEN key_sealed ELSE $7 END, reach = $8,
                    person_daily_tokens = $9, workspace_daily_tokens = $10
              WHERE id = $1",
        )
        .bind(id.0)
        .bind(wanted.name.as_str())
        .bind(wanted.provider.as_str())
        .bind(wanted.address.as_str())
        .bind(wanted.origin.as_str())
        .bind(is_kept)
        .bind(key)
        .bind(reach::stored(wanted.reach))
        .bind(i64::from(wanted.person_daily_tokens))
        .bind(i64::from(wanted.workspace_daily_tokens))
        .execute(tx.conn())
        .await?;
        store_lists(tx.conn(), id, &wanted, is_same).await?;
        let was_reading = !is_same && forget_models_of(&mut tx, id).await?;
        tell_workspaces(&mut tx, id, used).await?;
        let (name, origin) = (wanted.name, wanted.origin);
        let entry = InstanceAudit::AiConnectionChanged { id, name, origin };
        record(&mut tx, admin, entry).await?;
        note_end(&mut tx, admin, was_reading).await?;
        if key.is_some() || (had_key && !is_kept) {
            let entry = InstanceAudit::AiConnectionKeyChanged { id, name };
            record(&mut tx, admin, entry).await?;
        }
        let changed = written(&mut tx, id).await?;
        tx.commit().await?;
        Ok(changed)
    }

    /// Deletes a connection with its key. Workspaces that used it are without the assistant, and are told.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, [`Refusal::NO_AI_CONNECTION`] if it does not exist. Otherwise
    /// fails if a query fails.
    pub async fn delete_ai_connection(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
    ) -> Result<(), DbError> {
        retry(|| self.delete_ai_connection_once(admin, id)).await
    }

    async fn delete_ai_connection_once(
        &self,
        admin: &InstanceAdmin,
        id: AiConnectionId,
    ) -> Result<(), DbError> {
        let mut tx = self.write(admin).await?;
        begin(&mut tx, admin).await?;
        if !lock(tx.conn(), id).await? {
            return Err(Refusal::NO_AI_CONNECTION.into());
        }
        let used = uses_of(tx.conn(), id).await?;
        let was_reading = forget_models_of(&mut tx, id).await?;
        let deleted = "DELETE FROM ai_connections WHERE id = $1 RETURNING name";
        let name: String = sqlx::query_scalar(deleted)
            .bind(id.0)
            .fetch_one(tx.conn())
            .await?;
        let name = decode(name)?;
        let entry = InstanceAudit::AiConnectionDeleted { id, name: &name };
        record(&mut tx, admin, entry).await?;
        note_end(&mut tx, admin, was_reading).await?;
        tell_workspaces(&mut tx, id, used).await?;
        tx.commit().await
    }

    /// Notes what a check has found out about models, and says whether it was about the connection as it is.
    /// `checked` is that connection as the check found it: if another provider, address or key is there by now,
    /// nothing is noted. Models that nobody may use are left out. What is unknown takes nothing away.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more. Otherwise fails if a query fails.
    pub async fn note_ai_models(
        &self,
        admin: &InstanceAdmin,
        checked: &StoredConnection,
        found: &[AiModel],
    ) -> Result<bool, DbError> {
        retry(|| self.note_ai_models_once(admin, checked, found)).await
    }

    async fn note_ai_models_once(
        &self,
        admin: &InstanceAdmin,
        checked: &StoredConnection,
        found: &[AiModel],
    ) -> Result<bool, DbError> {
        let names: Vec<&str> = found.iter().map(|model| model.name.as_str()).collect();
        let tools: Vec<&str> = found.iter().map(|model| model.tools.as_str()).collect();
        let context = found
            .iter()
            .map(|model| model.context_tokens.map(i64::from));
        let context: Vec<Option<i64>> = context.collect();
        let mut tx = self.write(&admin.unnamed()).await?;
        // Whoever changes the connection waits for this from here on.
        begin(&mut tx, admin).await?;
        let now = connection_of(tx.conn(), checked.id).await?;
        if !now.is_some_and(|now| now.is_the_way_of(checked)) {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE ai_models m
                SET tools = CASE f.tools WHEN 'unknown' THEN m.tools ELSE f.tools END,
                    context_tokens = coalesce(f.context_tokens, m.context_tokens)
               FROM unnest($2::text[], $3::text[], $4::bigint[]) AS f (model, tools, context_tokens)
              WHERE m.connection_id = $1 AND m.model = f.model",
        )
        .bind(checked.id.0)
        .bind(&names)
        .bind(&tools)
        .bind(&context)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(true)
    }
}

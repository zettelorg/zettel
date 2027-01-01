//! Making, changing, deleting and restoring properties. A property is at home in the workspace or in one database, and its
//! home says who may do what with it.

use sqlx::types::Uuid;
use sqlx::types::time::OffsetDateTime;
use sqlx::{FromRow, PgExecutor};
use zettel_api::{
    AccessLevel, ApiErrorCode, ChangeProperty, ChangedProperty, DeletedProperty, Made, OptionName,
    PageId, Property, PropertyDraft, PropertyId, PropertyKind, PropertyName, WorkspaceRole,
};

use super::known::{
    Here, KnownProperties, databases_showing, is_known_by_a_page, kind_of, known_to, knows_all,
    lists_showing, stored_kind,
};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::databases::{add_as_column, has_room_for};
use crate::tags::color_of;
use crate::tree::position::sequence;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

/// How many properties a workspace has at most, not counting the columns of its databases.
pub(crate) const MOST: i64 = 500;

impl Refusal {
    const TOO_MANY_PROPERTIES: Self = Self::new(
        ApiErrorCode::Conflict,
        "a workspace has at most 500 properties",
    );
    pub(crate) const PROPERTY_NAME_TAKEN: Self = Self::new(
        ApiErrorCode::Conflict,
        "there is a property with this name already",
    )
    .in_field("name");
    /// It says nothing of which database that is: whoever renames a property of the workspace may not see it.
    pub(crate) const IS_A_COLUMN: Self = Self::new(
        ApiErrorCode::Conflict,
        "a database would have two columns with this name",
    )
    .in_field("name");
    const PROPERTY_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "somebody has changed the property since: it is not what was expected",
    );
    /// For the property that holds the tags.
    pub(crate) const THESE_ARE_TAGS: Self = Self::new(
        ApiErrorCode::Conflict,
        "these are the tags of the workspace, which are changed with the calls for tags",
    );
    const NOT_A_RELATION: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the property is no relation, so it leads to no database",
    )
    .in_field("relates_to");
    const NO_DATABASE_THERE: Self =
        Self::new(ApiErrorCode::BadRequest, "you can see no such database").in_field("relates_to");
}

/// One property as it is stored, with the lock of the workspace held.
#[derive(Debug, Clone)]
pub(crate) struct StoredProperty {
    pub(crate) name: PropertyName,
    pub(crate) kind: PropertyKind,
    /// `None`: the workspace.
    pub(crate) home: Option<PageId>,
    is_deleted: bool,
}

#[derive(FromRow)]
struct StoredRow {
    name: String,
    r#type: String,
    role: Option<String>,
    database_id: Option<Uuid>,
    is_deleted: bool,
}

async fn stored(tx: &mut WorkspaceTx, id: PropertyId) -> Result<Option<StoredProperty>, DbError> {
    // One that was deleted more than 30 days ago is as good as gone, also if nobody has cleaned it away yet.
    let row: Option<StoredRow> = sqlx::query_as(
        "SELECT name, type, role, database_id, deleted_at IS NOT NULL AS is_deleted FROM properties
          WHERE workspace_id = $1 AND id = $2 AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days')",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(id.0)
    .fetch_optional(tx.conn())
    .await?;
    let property = row.map(|row| {
        Ok(StoredProperty {
            name: decode(row.name)?,
            kind: kind_of(&row.r#type, row.role.as_deref())?,
            home: row.database_id.map(PageId),
            is_deleted: row.is_deleted,
        })
    });
    property.transpose()
}

/// What somebody does with a property, or with an option of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Doing {
    /// Everybody who edits its database may, or for one of the workspace every member who is no guest.
    Changing,
    /// It takes full access to its database, or an admin. It is on pages that they may not even see.
    Deleting,
}

/// Finds a property of which the caller may do this.
///
/// # Errors
///
/// [`Refusal::NO_PROPERTY`] for one that is not there or that they do not know. `forbidden` if they know it and may not do
/// this. `page_trashed` for a column of a database in the trash.
async fn allowed(
    tx: &mut WorkspaceTx,
    id: PropertyId,
    doing: Doing,
) -> Result<StoredProperty, DbError> {
    let property = stored(tx, id).await?.ok_or(Refusal::NO_PROPERTY)?;
    let scope = tx.scope().clone();
    match property.home {
        Some(database) => {
            let level = match doing {
                Doing::Changing => AccessLevel::Edit,
                Doing::Deleting => AccessLevel::Full,
            };
            match tx.live_page(database, level).await {
                Ok(_) => {}
                Err(DbError::Refused(Refusal::NO_PAGE)) => {
                    return Err(Refusal::NO_PROPERTY.into());
                }
                Err(error) => return Err(error),
            }
        }
        None if knows_all(&scope) => match doing {
            Doing::Changing => {}
            Doing::Deleting => tx.require(WorkspaceRole::Admin)?,
        },
        None if property.is_deleted => return Err(Refusal::NO_PROPERTY.into()),
        None => {
            return Err(if is_known_by_a_page(tx.conn(), &scope, id).await? {
                Refusal::LEVEL_TOO_LOW.into()
            } else {
                Refusal::NO_PROPERTY.into()
            });
        }
    }
    if property.kind == PropertyKind::Tags {
        return Err(Refusal::THESE_ARE_TAGS.into());
    }
    Ok(property)
}

/// The same for one that is not deleted.
pub(crate) async fn property_to_change(
    tx: &mut WorkspaceTx,
    id: PropertyId,
    doing: Doing,
) -> Result<StoredProperty, DbError> {
    let property = allowed(tx, id, doing).await?;
    if property.is_deleted {
        return Err(Refusal::NO_PROPERTY.into());
    }
    Ok(property)
}

/// Tells everybody who knows of a property that something is new about it.
pub(crate) async fn tell_of(
    tx: &mut WorkspaceTx,
    (id, home): (PropertyId, Option<PageId>),
) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let lists = lists_showing(tx.conn(), workspace, id).await?;
    let databases = databases_showing(tx.conn(), workspace, id).await?;
    let known = known_to(home);
    tx.signal(WorkspaceSignal::PropertiesChanged {
        known,
        lists,
        databases,
    });
    Ok(())
}

/// Refuses a name that another property of the same home has, and "Tags" in the workspace, which its tags have from their
/// first one on. Nobody makes one meanwhile, because the transaction has the lock.
async fn name_is_free(
    tx: &mut WorkspaceTx,
    home: Option<PageId>,
    (name, but_for): (&PropertyName, Option<PropertyId>),
) -> Result<(), DbError> {
    let taken: bool = sqlx::query_scalar(
        "SELECT ($2::uuid IS NULL AND folded($3) = 'tags')
             OR EXISTS (SELECT 1 FROM properties
                         WHERE workspace_id = $1 AND database_id IS NOT DISTINCT FROM $2 AND deleted_at IS NULL
                           AND folded(name) = folded($3) AND id IS DISTINCT FROM $4)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(home.map(|page| page.0))
    .bind(name.as_str())
    .bind(but_for.map(|id| id.0))
    .fetch_one(tx.conn())
    .await?;
    if taken {
        return Err(Refusal::PROPERTY_NAME_TAKEN.into());
    }
    Ok(())
}

/// Refuses a transaction after which a database would have two columns that are called alike: a name would mean only one of them.
/// **The one place that says so**, for whatever gives a property a name or a database a column, after it has done that.
pub(crate) async fn columns_are_told_apart(
    tx: &mut WorkspaceTx,
    property: PropertyId,
) -> Result<(), DbError> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM database_columns mine
             JOIN properties t ON t.workspace_id = $1 AND t.id = $2
             JOIN database_columns other
               ON other.workspace_id = $1 AND other.database_id = mine.database_id AND other.property_id <> $2
             JOIN properties o ON o.workspace_id = $1 AND o.id = other.property_id
            WHERE mine.workspace_id = $1 AND mine.property_id = $2 AND folded(o.name) = folded(t.name))",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .fetch_one(tx.conn())
    .await?;
    if taken {
        return Err(Refusal::IS_A_COLUMN.into());
    }
    Ok(())
}

/// Whether the workspace can have one more property.
async fn workspace_has_room(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM properties WHERE workspace_id = $1 AND database_id IS NULL AND deleted_at IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .fetch_one(tx.conn())
    .await?;
    if count >= MOST {
        return Err(Refusal::TOO_MANY_PROPERTIES.into());
    }
    Ok(())
}

/// Refuses a page that is no database, or that the caller cannot open.
async fn leads_to(tx: &mut WorkspaceTx, page: PageId) -> Result<(), DbError> {
    let sql = concat!(
        readable_cte!(among crate::access::list_of!("$5")),
        "SELECT p.id FROM pages p JOIN databases d ON d.workspace_id = $1 AND d.page_id = p.id
          WHERE p.workspace_id = $1 AND p.id = $5 AND p.trashed_at IS NULL
            AND p.access_list_id IN (SELECT id FROM readable)"
    );
    let scope = tx.scope().clone();
    let found: Option<(Uuid,)> = as_reader(sql, &scope)
        .bind(page.0)
        .fetch_optional(tx.conn())
        .await?;
    found
        .map(drop)
        .ok_or_else(|| Refusal::NO_DATABASE_THERE.into())
}

/// Options in their order, after none.
async fn insert_options(
    tx: &mut WorkspaceTx,
    property: PropertyId,
    names: &[OptionName],
) -> Result<(), DbError> {
    if names.is_empty() {
        return Ok(());
    }
    let positions = sequence(names.len())?.into_iter().map(String::from);
    let ids = names.iter().map(|_| zettel_api::OptionId::generate().0);
    let colors = names.iter().map(|name| color_of(name.as_str()).as_str());
    sqlx::query(
        "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
         SELECT $1, $2, * FROM unnest($3::uuid[], $4::text[], $5::text[], $6::text[])",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .bind(ids.collect::<Vec<_>>())
    .bind(names.iter().map(OptionName::as_str).collect::<Vec<_>>())
    .bind(colors.collect::<Vec<_>>())
    .bind(positions.collect::<Vec<_>>())
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Makes a property at home there, with its options. The caller has established that whoever asks may do that, and
/// announces it.
pub(crate) async fn insert_property(
    tx: &mut WorkspaceTx,
    home: Option<PageId>,
    draft: &PropertyDraft,
) -> Result<PropertyId, DbError> {
    name_is_free(tx, home, (&draft.name, None)).await?;
    if let Some(database) = draft.relates_to {
        leads_to(tx, database).await?;
    }
    let id = PropertyId::generate();
    sqlx::query(
        "INSERT INTO properties (workspace_id, id, name, type, database_id, points_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(id.0)
    .bind(draft.name.as_str())
    .bind(stored_kind(draft.kind.into()))
    .bind(home.map(|page| page.0))
    .bind(draft.relates_to.map(|page| page.0))
    .execute(tx.conn())
    .await?;
    insert_options(tx, id, &draft.options).await?;
    Ok(id)
}

/// A property that the caller may have changed, as they know it now.
pub(crate) async fn read_again(
    tx: &mut WorkspaceTx,
    (id, home): (PropertyId, Option<PageId>),
) -> Result<Property, DbError> {
    let scope = tx.scope().clone();
    let here = Here {
        database: home,
        pages: &[],
        and_others: true,
    };
    let known = KnownProperties::here(tx.conn(), &scope, here).await?;
    let found = known.get(id).cloned();
    found.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a property is not where it was put")))
}

/// Refuses to put something back over what somebody has changed since. To ask for what is there already is no change.
fn is_as_expected(before: &Property, change: &ChangeProperty) -> Result<(), DbError> {
    let is_other = |new: bool, expected: bool| !new && !expected;
    let name = (
        change.name.as_ref().is_none_or(|it| *it == before.name),
        (change.expected_name.as_ref()).is_none_or(|it| *it == before.name),
    );
    let target = (
        (change.relates_to).is_none_or(|it| it.page_id() == before.relates_to),
        (change.expected_relates_to).is_none_or(|it| it.page_id() == before.relates_to),
    );
    if is_other(name.0, name.1) {
        return Err(Refusal::PROPERTY_CHANGED.in_field("expected_name").into());
    }
    if is_other(target.0, target.1) {
        let refusal = Refusal::PROPERTY_CHANGED.in_field("expected_relates_to");
        return Err(refusal.into());
    }
    Ok(())
}

#[derive(FromRow)]
struct DeletedRow {
    id: Uuid,
    name: String,
    r#type: String,
    deleted_at: OffsetDateTime,
    goes_at: OffsetDateTime,
}

/// The properties of one home that can be brought back, the newest first, for whoever can do that: those of a workspace for its
/// admins, and those of a database for whoever has full access to it. None for everybody else.
pub(crate) async fn deleted_of(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    home: Option<PageId>,
) -> Result<Vec<DeletedProperty>, DbError> {
    let may_admin = knows_all(scope) && scope.require(WorkspaceRole::Admin).is_ok();
    if home.is_none() && !may_admin {
        return Ok(Vec::new());
    }
    let sql = concat!(
        readable_cte!(among crate::access::list_of!("$5")),
        "SELECT t.id, t.name, t.type, t.deleted_at, t.deleted_at + interval '30 days' AS goes_at FROM properties t
          WHERE t.workspace_id = $1 AND t.database_id IS NOT DISTINCT FROM $5
            AND t.deleted_at > now() - interval '30 days'
            AND ($5::uuid IS NULL OR EXISTS (
                  SELECT 1 FROM pages p JOIN readable r ON r.id = p.access_list_id AND r.level = 40
                   WHERE p.workspace_id = $1 AND p.id = $5))
          ORDER BY t.deleted_at DESC, t.id"
    );
    let rows = as_reader::<DeletedRow>(sql, scope).bind(home.map(|page| page.0));
    let deleted = rows.fetch_all(conn).await?.into_iter().map(|row| {
        Ok(DeletedProperty {
            id: PropertyId(row.id),
            name: decode(row.name)?,
            // The tags are never deleted.
            kind: kind_of(&row.r#type, None)?,
            deleted_at: row.deleted_at.into(),
            goes_at: row.goes_at.into(),
        })
    });
    deleted.collect()
}

impl Db {
    /// Makes a property of the workspace, for members who are no guests.
    ///
    /// # Errors
    ///
    /// `Refusal::PROPERTY_NAME_TAKEN`, `conflict` if the workspace has 500 properties, and as for `Db::write_in`. Otherwise
    /// fails if a query fails.
    pub async fn create_property(
        &self,
        scope: &Scope,
        draft: &PropertyDraft,
    ) -> Result<Property, DbError> {
        retry(|| self.create_property_once(scope, draft)).await
    }

    async fn create_property_once(
        &self,
        scope: &Scope,
        draft: &PropertyDraft,
    ) -> Result<Property, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        workspace_has_room(&mut tx).await?;
        let property_id = insert_property(&mut tx, None, draft).await?;
        tell_of(&mut tx, (property_id, None)).await?;
        tx.tell_made(Made::Property { property_id });
        let made = read_again(&mut tx, (property_id, None)).await?;
        tx.commit().await?;
        Ok(made)
    }

    /// Gives a property another name, or has a relation offer the rows of another database.
    ///
    /// # Errors
    ///
    /// `not_found` for one that the caller does not know, `forbidden` if they may not change it, `conflict` for a name that is
    /// taken and for the tags, and `bad_request` for a database that is none. Otherwise fails if a query fails.
    pub async fn change_property(
        &self,
        scope: &Scope,
        id: PropertyId,
        change: &ChangeProperty,
    ) -> Result<ChangedProperty, DbError> {
        retry(|| self.change_property_once(scope, id, change)).await
    }

    async fn change_property_once(
        &self,
        scope: &Scope,
        id: PropertyId,
        change: &ChangeProperty,
    ) -> Result<ChangedProperty, DbError> {
        let mut tx = self.write_in(scope).await?;
        let property = property_to_change(&mut tx, id, Doing::Changing).await?;
        let before = read_again(&mut tx, (id, property.home)).await?;
        is_as_expected(&before, change)?;
        if let Some(name) = &change.name {
            name_is_free(&mut tx, property.home, (name, Some(id))).await?;
        }
        if change.relates_to.is_some() && property.kind != PropertyKind::Relation {
            return Err(Refusal::NOT_A_RELATION.into());
        }
        let target = change.relates_to.and_then(|to| to.page_id());
        if let Some(database) = target {
            leads_to(&mut tx, database).await?;
        }
        sqlx::query(
            "UPDATE properties SET name = coalesce($3, name), points_at = CASE WHEN $4 THEN $5 ELSE points_at END
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(change.name.as_ref().map(PropertyName::as_str))
        .bind(change.relates_to.is_some())
        .bind(target.map(|page| page.0))
        .execute(tx.conn())
        .await?;
        columns_are_told_apart(&mut tx, id).await?;
        tell_of(&mut tx, (id, property.home)).await?;
        let changed = read_again(&mut tx, (id, property.home)).await?;
        tx.commit().await?;
        Ok(ChangedProperty::new(&before, changed))
    }

    /// Deletes a property: no page shows it any more, and no database has a column of it. For 30 days it can be brought back
    /// with all of its values.
    ///
    /// # Errors
    ///
    /// `not_found` for one that the caller does not know or that is deleted already, `forbidden` for whoever knows it and may not
    /// delete it, and `conflict` for the tags. Otherwise fails if a query fails.
    pub async fn delete_property(&self, scope: &Scope, id: PropertyId) -> Result<(), DbError> {
        retry(|| self.delete_property_once(scope, id)).await
    }

    async fn delete_property_once(&self, scope: &Scope, id: PropertyId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let property = property_to_change(&mut tx, id, Doing::Deleting).await?;
        tell_of(&mut tx, (id, property.home)).await?;
        sqlx::query(
            "WITH gone AS (DELETE FROM database_columns WHERE workspace_id = $1 AND property_id = $2)
             UPDATE properties SET deleted_at = now() WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let (home, name) = (property.home, &property.name);
        tx.audit(&WorkspaceAudit::PropertyDeleted { home, name })
            .await?;
        tx.commit().await
    }

    /// Brings a deleted property back, with the values that pages had of it. A column of a database is its last one then.
    ///
    /// # Errors
    ///
    /// `not_found` if it was not deleted in the last 30 days or the caller does not know it, `forbidden` as for deleting it, and
    /// `conflict` if its name is taken by now, or its home has as many as it can have. Otherwise fails if a query fails.
    pub async fn restore_property(
        &self,
        scope: &Scope,
        id: PropertyId,
    ) -> Result<Property, DbError> {
        retry(|| self.restore_property_once(scope, id)).await
    }

    async fn restore_property_once(
        &self,
        scope: &Scope,
        id: PropertyId,
    ) -> Result<Property, DbError> {
        let mut tx = self.write_in(scope).await?;
        let property = allowed(&mut tx, id, Doing::Deleting).await?;
        let home = property.home;
        if !property.is_deleted {
            let there = read_again(&mut tx, (id, home)).await?;
            tx.commit().await?;
            return Ok(there);
        }
        name_is_free(&mut tx, home, (&property.name, None)).await?;
        match home {
            Some(database) => has_room_for(&mut tx, database, 1).await?,
            None => workspace_has_room(&mut tx).await?,
        }
        sqlx::query("UPDATE properties SET deleted_at = NULL WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        if let Some(database) = home {
            add_as_column(&mut tx, database, id, zettel_api::ListPlace::Last).await?;
        }
        tell_of(&mut tx, (id, home)).await?;
        let restored = read_again(&mut tx, (id, home)).await?;
        tx.commit().await?;
        Ok(restored)
    }
}

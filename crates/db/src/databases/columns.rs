//! The columns of a database: its own properties, and those of the workspace that it shows as well.

use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, ColumnAndPlace, ColumnDraft, Database, DatabaseParts, ListPlace,
    Made, MovedColumn, Page, PageId, Property, PropertyId, PropertyRef,
};

use super::read::{Structure, read_parts};
use crate::properties::{
    Here, KnownProperties, columns_are_told_apart, fold_names, insert_property, knows_all,
};
use crate::tags::make_property;
use crate::tree::{ListInOrder, read_page};
use crate::write::{WorkspaceTx, retry};
use crate::{Constraint, Db, DbError, Named, Refusal, Scope};

impl Refusal {
    const TOO_MANY_COLUMNS: Self =
        Self::new(ApiErrorCode::Conflict, "a database has at most 100 columns");
    const NO_COLUMN: Self = Self::new(ApiErrorCode::NotFound, "the database has no such column");
    const NOT_AFTER_THIS_COLUMN: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the database has no such column to go after",
    )
    .in_field("after_property_id");
    const IS_ITS_OWN: Self = Self::new(
        ApiErrorCode::Conflict,
        "the property belongs to this database: `delete_property` deletes it with its values",
    );
}

/// The columns of a database, in their order.
async fn columns_of(
    tx: &mut WorkspaceTx,
    database: PageId,
) -> Result<ListInOrder<PropertyId>, DbError> {
    let sql = (
        "SELECT property_id, position FROM database_columns
          WHERE workspace_id = $1 AND database_id = $2 ORDER BY position, property_id",
        "UPDATE database_columns c SET position = new.position
           FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
          WHERE c.workspace_id = $1 AND c.database_id = $2 AND c.property_id = new.id",
    );
    ListInOrder::read(tx, database.0, sql).await
}

/// Refuses more columns than a database can have.
pub(crate) async fn has_room_for(
    tx: &mut WorkspaceTx,
    database: PageId,
    more: usize,
) -> Result<(), DbError> {
    if columns_of(tx, database).await?.len() + more > Database::MAX_COLUMNS {
        return Err(Refusal::TOO_MANY_COLUMNS.into());
    }
    Ok(())
}

/// Makes a property a column of a database.
///
/// # Errors
///
/// `conflict` if it is one already, or if another one is called so. `bad_request` for one to go after that is none.
pub(crate) async fn add_as_column(
    tx: &mut WorkspaceTx,
    database: PageId,
    property: PropertyId,
    to: ListPlace<PropertyId>,
) -> Result<(), DbError> {
    let others = columns_of(tx, database).await?;
    if others.has(property) {
        return Err(Refusal::IS_A_COLUMN.into());
    }
    let position = others.find(tx, to, Refusal::NOT_AFTER_THIS_COLUMN).await?;
    sqlx::query(
        "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
         SELECT $1, $2, id, home, $4 FROM properties WHERE workspace_id = $1 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(database.0)
    .bind(property.0)
    .bind(position.as_str())
    .execute(tx.conn())
    .await?;
    columns_are_told_apart(tx, property).await
}

/// The property of the workspace that somebody wants as a column.
async fn of_the_workspace(
    tx: &mut WorkspaceTx,
    (known, property): (&KnownProperties, &PropertyRef),
) -> Result<Property, DbError> {
    let folded = fold_names(tx.conn(), [property].into_iter()).await?;
    let folded = folded.get(property.as_str()).map_or("", String::as_str);
    let found = known.meant((property, folded, "property"))?.clone();
    // One of another database is known here by nothing but its id, and stays there.
    if found.database_id.is_some() {
        let named = Named::Said {
            words: format!("\"{}\"", found.name.as_str()),
            field: "property",
            choices: Vec::new(),
        };
        return Err(Refusal::IS_A_COLUMN.about(named));
    }
    Ok(found)
}

impl Db {
    /// Gives a database a column: a new property of its own, or one of the workspace.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, `not_found` if the page is no database, `conflict` if it
    /// has a column with this name or 100 of them, and `bad_request` for a property that the caller does not know. Otherwise
    /// fails if a query fails.
    pub async fn add_column(
        &self,
        scope: &Scope,
        database: PageId,
        new: &ColumnAndPlace,
    ) -> Result<Property, DbError> {
        retry(|| self.add_column_once(scope, database, new)).await
    }

    async fn add_column_once(
        &self,
        scope: &Scope,
        database: PageId,
        new: &ColumnAndPlace,
    ) -> Result<Property, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        tx.tell_subject(database.0);
        let scope = tx.scope().clone();
        Structure::read(tx.conn(), &scope, database).await?;
        has_room_for(&mut tx, database, 1).await?;
        let here = Here {
            database: Some(database),
            pages: &[],
            and_others: true,
        };
        let property_id = match &new.column {
            ColumnDraft::New(draft) => {
                let id = insert_property(&mut tx, Some(database), draft).await?;
                tx.tell_made(Made::Property { property_id: id });
                id
            }
            ColumnDraft::Existing(property) => {
                if property.as_str().eq_ignore_ascii_case("tags") && knows_all(&scope) {
                    make_property(&mut tx).await?;
                }
                let known = KnownProperties::here(tx.conn(), &scope, here).await?;
                of_the_workspace(&mut tx, (&known, property)).await?.id
            }
        };
        add_as_column(&mut tx, database, property_id, new.place).await?;
        tell_database(&mut tx, database).await?;
        let known = KnownProperties::here(tx.conn(), &scope, here).await?;
        let made = known.get(property_id).cloned();
        tx.commit().await?;
        made.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a new column is not there")))
    }

    /// Moves a column among the others, for everybody.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, `not_found` if the page is no database or has no such
    /// column, and `bad_request` for one to go after that is none. Otherwise fails if a query fails.
    pub async fn move_column(
        &self,
        scope: &Scope,
        (database, property): (PageId, PropertyId),
        to: ListPlace<PropertyId>,
    ) -> Result<MovedColumn, DbError> {
        retry(|| self.move_column_once(scope, (database, property), to)).await
    }

    async fn move_column_once(
        &self,
        scope: &Scope,
        (database, property): (PageId, PropertyId),
        to: ListPlace<PropertyId>,
    ) -> Result<MovedColumn, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let mut others = columns_of(&mut tx, database).await?;
        let stood = others.take(property).ok_or(Refusal::NO_COLUMN)?;
        let position = others.find(&mut tx, to, Refusal::NOT_AFTER_THIS_COLUMN);
        let position = position.await?;
        sqlx::query(
            "UPDATE database_columns SET position = $4
              WHERE workspace_id = $1 AND database_id = $2 AND property_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(property.0)
        .bind(position.as_str())
        .execute(tx.conn())
        .await?;
        let stands = columns_of(&mut tx, database).await?.take(property);
        let was = Some(stood).filter(|stood| Some(*stood) != stands);
        let (page, parts) = self.end_with_columns(tx, database).await?;
        Ok(MovedColumn::new(page, parts, was))
    }

    /// Takes a property of the workspace out of the columns. The pages keep their values of it.
    ///
    /// # Errors
    ///
    /// As for [`Db::move_column`], so `not_found` also for a column that was taken out before, and `conflict` for a property of the
    /// database itself.
    pub async fn remove_column(
        &self,
        scope: &Scope,
        column: (PageId, PropertyId),
    ) -> Result<Database, DbError> {
        retry(|| self.remove_column_once(scope, column)).await
    }

    async fn remove_column_once(
        &self,
        scope: &Scope,
        (database, property): (PageId, PropertyId),
    ) -> Result<Database, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let is_its_own: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM properties
                             WHERE workspace_id = $1 AND id = $3 AND database_id = $2 AND deleted_at IS NULL)",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(property.0)
        .fetch_one(tx.conn())
        .await?;
        if is_its_own {
            return Err(Refusal::IS_ITS_OWN.into());
        }
        let gone = sqlx::query(
            "DELETE FROM database_columns WHERE workspace_id = $1 AND database_id = $2 AND property_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(property.0)
        .execute(tx.conn())
        .await?;
        if gone.rows_affected() == 0 {
            return Err(Refusal::NO_COLUMN.into());
        }
        let (page, parts) = self.end_with_columns(tx, database).await?;
        Ok(Database::new(page, parts))
    }

    /// The end of a change to the columns that nobody but the database shows.
    async fn end_with_columns(
        &self,
        mut tx: WorkspaceTx,
        database: PageId,
    ) -> Result<(Page, DatabaseParts), DbError> {
        tell_database(&mut tx, database).await?;
        let scope = tx.scope().clone();
        let page = read_page(tx.conn(), &scope, database).await?;
        let parts = read_parts(tx.conn(), &scope, database).await?;
        tx.commit().await?;
        Ok((page, parts))
    }
}

/// Tells whoever reads a database that its columns or views are other ones.
pub(super) async fn tell_database(tx: &mut WorkspaceTx, database: PageId) -> Result<(), DbError> {
    let list: Option<Uuid> =
        sqlx::query_scalar("SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = $2")
            .bind(tx.scope().workspace_id().0)
            .bind(database.0)
            .fetch_optional(tx.conn())
            .await?;
    let list = list.ok_or(Constraint::PageUnknown.refusal())?;
    let list = zettel_api::AccessListId(list);
    tx.signal(crate::WorkspaceSignal::PropertiesChanged {
        known: crate::KnownTo::Readers,
        lists: vec![list],
        databases: vec![(database, list)],
    });
    Ok(())
}

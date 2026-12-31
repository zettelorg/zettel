//! The columns of a database: its own properties, and those of the workspace that it shows as well.

use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, ColumnAndPlace, ColumnDraft, Database, ListPlace, Made, PageId,
    Position, Property, PropertyId, PropertyRef,
};

use super::read::{Structure, read_database};
use crate::codec::decode;
use crate::properties::{Here, KnownProperties, insert_property, knows_all, tell_of};
use crate::tags::make_property;
use crate::tree::{Other, Place, place, read_page};
use crate::write::{WorkspaceTx, retry};
use crate::{Constraint, Db, DbError, Named, Refusal, Scope};

impl Refusal {
    const TOO_MANY_COLUMNS: Self =
        Self::new(ApiErrorCode::Conflict, "a database has at most 100 columns");
    const IS_A_COLUMN: Self = Self::new(
        ApiErrorCode::Conflict,
        "the database has a column with this name already",
    );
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

/// The columns of a database with their places. Nobody else changes them before the end of the transaction.
async fn columns_of(
    tx: &mut WorkspaceTx,
    database: PageId,
) -> Result<Vec<Other<PropertyId>>, DbError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT property_id, position FROM database_columns
          WHERE workspace_id = $1 AND database_id = $2 ORDER BY position, property_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(database.0)
    .fetch_all(tx.conn())
    .await?;
    let columns = rows.into_iter().map(|(id, position)| {
        Ok(Other {
            id: PropertyId(id),
            position: decode(position)?,
            is_shown: true,
        })
    });
    columns.collect()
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

/// Where a column goes among the others, which get new places if there is no room.
async fn find_place(
    tx: &mut WorkspaceTx,
    database: PageId,
    (others, to): (&[Other<PropertyId>], ListPlace<PropertyId>),
) -> Result<Position, DbError> {
    let Place {
        position,
        renumbered,
    } = place(others, to, Refusal::NOT_AFTER_THIS_COLUMN)?;
    if !renumbered.is_empty() {
        let (ids, positions): (Vec<Uuid>, Vec<String>) = renumbered
            .into_iter()
            .map(|(id, position)| (id.0, String::from(position)))
            .unzip();
        sqlx::query(
            "UPDATE database_columns c SET position = new.position
               FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
              WHERE c.workspace_id = $1 AND c.database_id = $2 AND c.property_id = new.id",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(database.0)
        .bind(ids)
        .bind(positions)
        .execute(tx.conn())
        .await?;
    }
    Ok(position)
}

/// Makes a property a column of a database, which has it not.
pub(crate) async fn add_as_column(
    tx: &mut WorkspaceTx,
    database: PageId,
    property: PropertyId,
    to: ListPlace<PropertyId>,
) -> Result<(), DbError> {
    let others = columns_of(tx, database).await?;
    let position = find_place(tx, database, (&others, to)).await?;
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
    Ok(())
}

/// The property of the workspace that somebody wants as a column.
async fn of_the_workspace(
    tx: &mut WorkspaceTx,
    (known, property): (&KnownProperties, &PropertyRef),
) -> Result<Property, DbError> {
    let said = [(property, "property")];
    let found = known.meant_by(tx.conn(), &said).await?;
    let found = found.first().copied().cloned();
    let found = found.ok_or(Refusal::UNKNOWN_PROPERTY.in_field("property"))?;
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
        self.names_differ(&mut tx, database, property_id).await?;
        add_as_column(&mut tx, database, property_id, new.place).await?;
        tell_of(&mut tx, (property_id, Some(database))).await?;
        let known = KnownProperties::here(tx.conn(), &scope, here).await?;
        let made = known.get(property_id).cloned();
        tx.commit().await?;
        made.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a new column is not there")))
    }

    /// Refuses a column that is called as one that is there, itself included: of two that are called alike, a name would mean
    /// only one.
    async fn names_differ(
        &self,
        tx: &mut WorkspaceTx,
        database: PageId,
        property: PropertyId,
    ) -> Result<(), DbError> {
        let taken: Option<bool> = sqlx::query_scalar(
            "SELECT t.id = $3 FROM database_columns c
               JOIN properties t ON t.workspace_id = $1 AND t.id = c.property_id
              WHERE c.workspace_id = $1 AND c.database_id = $2
                AND folded(t.name) = (SELECT folded(name) FROM properties WHERE workspace_id = $1 AND id = $3) LIMIT 1",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(database.0)
        .bind(property.0)
        .fetch_optional(tx.conn())
        .await?;
        match taken {
            None => Ok(()),
            Some(_) => Err(Refusal::IS_A_COLUMN.in_field("name").into()),
        }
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
    ) -> Result<Database, DbError> {
        retry(|| self.move_column_once(scope, (database, property), to)).await
    }

    async fn move_column_once(
        &self,
        scope: &Scope,
        (database, property): (PageId, PropertyId),
        to: ListPlace<PropertyId>,
    ) -> Result<Database, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let mut others = columns_of(&mut tx, database).await?;
        let at = others.iter().position(|column| column.id == property);
        others.remove(at.ok_or(Refusal::NO_COLUMN)?);
        let position = find_place(&mut tx, database, (&others, to)).await?;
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
        self.end_with_columns(tx, database).await
    }

    /// Takes a property of the workspace out of the columns. The pages keep their values of it. A column that is not there
    /// stays away.
    ///
    /// # Errors
    ///
    /// As for [`Db::move_column`], and `conflict` for a property of the database itself.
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
        self.end_with_columns(tx, database).await
    }

    /// The end of a change to the columns that nobody but the database shows.
    async fn end_with_columns(
        &self,
        mut tx: WorkspaceTx,
        database: PageId,
    ) -> Result<Database, DbError> {
        tell_database(&mut tx, database).await?;
        let scope = tx.scope().clone();
        let page = read_page(tx.conn(), &scope, database).await?;
        let now = read_database(tx.conn(), &scope, page).await?;
        tx.commit().await?;
        Ok(now)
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
    tx.signal(crate::WorkspaceSignal::PropertiesChanged {
        known: crate::KnownTo::Readers,
        lists: vec![zettel_api::AccessListId(list)],
    });
    Ok(())
}

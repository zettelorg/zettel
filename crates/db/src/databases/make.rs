//! Making a database, from nothing or from a page that is there.

use zettel_api::{
    AccessLevel, Database, DatabaseDraft, Made, PageDraft, PageId, PropertyId, ViewId, ViewSetup,
    ViewVersion,
};

use super::columns::tell_database;
use super::read::read_database;
use crate::properties::insert_property;
use crate::tree::position::sequence;
use crate::tree::{announce_changed, make_page, read_page};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// What the first view of a database is called.
pub(crate) const FIRST_VIEW: &str = "Table";

/// Makes a page a database, with one view: a table of all rows and all columns. `false` if it is one already.
async fn turn(tx: &mut WorkspaceTx, page: PageId) -> Result<bool, DbError> {
    let workspace = tx.scope().workspace_id().0;
    let made = sqlx::query(
        "INSERT INTO databases (workspace_id, page_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(workspace)
    .bind(page.0)
    .execute(tx.conn())
    .await?;
    if made.rows_affected() == 0 {
        return Ok(false);
    }
    insert_view(
        tx,
        page,
        (ViewId::generate(), FIRST_VIEW),
        (&ViewSetup::default(), "a0"),
    )
    .await?;
    Ok(true)
}

/// Stores a view, and says which version it has.
pub(crate) async fn insert_view(
    tx: &mut WorkspaceTx,
    database: PageId,
    (id, name): (ViewId, &str),
    (setup, position): (&ViewSetup, &str),
) -> Result<ViewVersion, DbError> {
    let version = ViewVersion::generate();
    sqlx::query(
        "INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, $7)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(id.0)
    .bind(database.0)
    .bind(name)
    .bind(position)
    .bind(stored(setup)?)
    .bind(version.0)
    .execute(tx.conn())
    .await?;
    Ok(version)
}

/// A setup as it is stored.
pub(super) fn stored(setup: &ViewSetup) -> Result<String, DbError> {
    serde_json::to_string(setup).map_err(|error| DbError::Internal(error.into()))
}

/// Puts new properties in the order of the draft: a database that is new has no other columns.
async fn first_columns(
    tx: &mut WorkspaceTx,
    database: PageId,
    draft: &DatabaseDraft,
) -> Result<(), DbError> {
    if draft.columns.is_empty() {
        return Ok(());
    }
    let mut ids: Vec<PropertyId> = Vec::with_capacity(draft.columns.len());
    for column in &draft.columns {
        ids.push(insert_property(tx, Some(database), column).await?);
    }
    let positions = sequence(ids.len())?.into_iter().map(String::from);
    sqlx::query(
        "INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
         SELECT $1, $2, new.id, $2, new.position FROM unnest($3::uuid[], $4::text[]) AS new (id, position)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(database.0)
    .bind(ids.iter().map(|id| id.0).collect::<Vec<_>>())
    .bind(positions.collect::<Vec<_>>())
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// Makes a database with its columns: all of it, or nothing.
    ///
    /// # Errors
    ///
    /// As for `Db::create_page`, `conflict` if two of its columns have the same name, and `bad_request` for a relation to a
    /// database that the caller cannot open. Otherwise fails if a query fails.
    pub async fn create_database(
        &self,
        scope: &Scope,
        draft: &DatabaseDraft,
    ) -> Result<Database, DbError> {
        retry(|| self.create_database_once(scope, draft)).await
    }

    async fn create_database_once(
        &self,
        scope: &Scope,
        draft: &DatabaseDraft,
    ) -> Result<Database, DbError> {
        let mut tx = self.write_in(scope).await?;
        let page = PageDraft {
            place: draft.place,
            title: draft.title.clone(),
            icon: draft.icon.clone(),
            tags: Vec::new(),
        };
        let page_id = make_page(&mut tx, &page).await?;
        turn(&mut tx, page_id).await?;
        first_columns(&mut tx, page_id, draft).await?;
        tx.tell_made(Made::Page { page_id });
        let scope = tx.scope().clone();
        let page = read_page(tx.conn(), &scope, page_id).await?;
        let made = read_database(tx.conn(), &scope, page).await?;
        tx.commit().await?;
        Ok(made)
    }

    /// Makes a page a database: the pages right below it are its rows from then on. One that is a database already stays as it
    /// is.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `full`. Otherwise fails if a query fails.
    pub async fn turn_into_database(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<Database, DbError> {
        retry(|| self.turn_into_database_once(scope, page)).await
    }

    async fn turn_into_database_once(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<Database, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Full).await?;
        if turn(&mut tx, page).await? {
            let list = live.list().effective();
            tell_database(&mut tx, page).await?;
            // The tree leaves its rows out from now on. Everybody who has it asks for the pages that changed again.
            let rows = rows_of(&mut tx, page).await?;
            announce_changed(&mut tx, [(page, list)].into_iter().chain(rows));
        }
        let scope = tx.scope().clone();
        let found = read_page(tx.conn(), &scope, page).await?;
        let now = read_database(tx.conn(), &scope, found).await?;
        tx.commit().await?;
        Ok(now)
    }
}

/// The live pages right below one, with their access lists.
async fn rows_of(
    tx: &mut WorkspaceTx,
    page: PageId,
) -> Result<Vec<(PageId, zettel_api::AccessListId)>, DbError> {
    let rows: Vec<(sqlx::types::Uuid, sqlx::types::Uuid)> = sqlx::query_as(
        "SELECT id, access_list_id FROM pages WHERE workspace_id = $1 AND parent_id = $2 AND trashed_at IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_all(tx.conn())
    .await?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(page, list)| (PageId(page), zettel_api::AccessListId(list)))
        .collect())
}

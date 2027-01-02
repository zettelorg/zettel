//! What a database is made of, as its reader knows it.

use sqlx::types::Uuid;
use sqlx::{FromRow, PgConnection};
use zettel_api::{
    ApiErrorCode, Database, DatabaseParts, Page, PageId, View, ViewId, ViewSeen, ViewSetup,
    ViewVersion,
};

use super::setup::{Resolved, Resolver};
use crate::codec::decode;
use crate::properties::{Here, KnownProperties, deleted_of};
use crate::public::{Visitor, as_visitor, shown_cte};
use crate::{Db, DbError, PageAccess, Refusal, Scope};

impl Refusal {
    /// For a page that is there and is none.
    pub(crate) const NO_DATABASE: Self =
        Self::new(ApiErrorCode::NotFound, "this page is no database");
    pub(crate) const NO_VIEW: Self =
        Self::new(ApiErrorCode::NotFound, "the database has no such view");
}

#[derive(FromRow)]
struct ViewRow {
    id: Uuid,
    name: String,
    setup: String,
    version: Uuid,
}

/// A view as it is stored.
#[derive(Debug, Clone)]
pub(crate) struct StoredView {
    pub(crate) id: ViewId,
    pub(crate) name: zettel_api::ViewName,
    pub(crate) setup: ViewSetup,
    pub(crate) version: ViewVersion,
}

/// What the setup of a view is as JSON.
pub(crate) fn read_setup(json: &str) -> Result<ViewSetup, DbError> {
    serde_json::from_str(json).map_err(|error| {
        DbError::Internal(anyhow::Error::from(error).context("a stored view cannot be read"))
    })
}

/// The columns and the views of a database that its reader can open.
#[derive(Debug, Clone)]
pub(crate) struct Structure {
    /// Its columns, and nothing else.
    pub(crate) columns: KnownProperties,
    pub(crate) views: Vec<StoredView>,
}

impl Structure {
    /// The caller has established that `scope` can open the page.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_DATABASE`] if it is none. Otherwise fails if a query fails.
    pub(crate) async fn read(
        conn: &mut PgConnection,
        scope: &Scope,
        database: PageId,
    ) -> Result<Self, DbError> {
        let here = Here {
            database: Some(database),
            pages: &[],
            and_others: false,
        };
        let columns = KnownProperties::here(&mut *conn, scope, here).await?;
        let rows: Vec<ViewRow> = sqlx::query_as(
            "SELECT id, name, setup::text, version FROM database_views
              WHERE workspace_id = $1 AND database_id = $2 ORDER BY position, id",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .fetch_all(&mut *conn)
        .await?;
        // A database always has a view.
        if rows.is_empty() {
            return Err(Refusal::NO_DATABASE.into());
        }
        Self::of(columns, rows)
    }

    /// The same for somebody with a public link. `None` if the page is no database, or the link shows no values or not this page.
    pub(crate) async fn visited(
        conn: &mut PgConnection,
        visitor: &Visitor,
        database: PageId,
    ) -> Result<Option<Self>, DbError> {
        if !visitor.shows().has_values() {
            return Ok(None);
        }
        let sql = concat!(
            shown_cte!("ARRAY[$7::uuid]"),
            "SELECT v.id, v.name, v.setup::text, v.version FROM shown JOIN link ON link.has_values
               JOIN database_views v ON v.workspace_id = $1 AND v.database_id = shown.id
              ORDER BY v.position, v.id"
        );
        let rows = as_visitor::<ViewRow>(sql, visitor).bind(database.0);
        let rows = rows.fetch_all(&mut *conn).await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let columns = KnownProperties::visited(conn, visitor, database).await?;
        Self::of(columns, rows).map(Some)
    }

    fn of(columns: KnownProperties, rows: Vec<ViewRow>) -> Result<Self, DbError> {
        let views = rows.into_iter().map(|row| {
            Ok(StoredView {
                id: ViewId(row.id),
                name: decode(row.name)?,
                setup: read_setup(&row.setup)?,
                version: ViewVersion(row.version),
            })
        });
        Ok(Self {
            views: views.collect::<Result<_, DbError>>()?,
            columns,
        })
    }

    pub(crate) fn view(&self, id: ViewId) -> Result<&StoredView, DbError> {
        let found = self.views.iter().find(|view| view.id == id);
        found.ok_or_else(|| Refusal::NO_VIEW.into())
    }

    /// The views as `scope` may know them. Whatever they name is asked for all of them at once.
    pub(crate) async fn shown_views(
        &self,
        conn: &mut PgConnection,
        scope: &Scope,
    ) -> Result<Vec<View>, DbError> {
        let setups = self.views.iter().map(|view| &view.setup);
        let resolver = Resolver::of_stored(conn, scope, &self.columns, setups).await?;
        let views = self.views.iter().map(|view| {
            let resolved = resolver.stored(&view.setup);
            shown(view, &resolved)
        });
        Ok(views.collect())
    }
}

/// A view as somebody may know it for whom `resolved` is its setup.
pub(super) fn shown(view: &StoredView, resolved: &Resolved) -> View {
    let seen = ViewSeen {
        version: view.version,
        missing: resolved.missing(),
        in_part: resolved.in_part,
    };
    View::new(view.id, view.name.clone(), resolved.said(), seen)
}

/// What a database is made of, in one transaction with whatever was changed.
pub(super) async fn read_parts(
    conn: &mut PgConnection,
    scope: &Scope,
    database: PageId,
) -> Result<DatabaseParts, DbError> {
    let structure = Structure::read(&mut *conn, scope, database).await?;
    let views = structure.shown_views(&mut *conn, scope).await?;
    let deleted = deleted_of(&mut *conn, scope, Some(database)).await?;
    Ok(DatabaseParts {
        columns: structure.columns.into_properties(),
        views,
        deleted,
    })
}

/// `page` as an answer about a database has it, in one transaction with whatever was changed.
pub(super) async fn read_database(
    conn: &mut PgConnection,
    scope: &Scope,
    page: Page,
) -> Result<Database, DbError> {
    let parts = read_parts(conn, scope, page.id).await?;
    Ok(Database::new(page, parts))
}

impl Db {
    /// The columns and the views of a database, with its page.
    ///
    /// # Errors
    ///
    /// `not_found` if the page is no database, or the caller cannot open it any more. Otherwise fails if a query fails.
    pub async fn database(&self, page: &PageAccess) -> Result<Database, DbError> {
        let scope = page.scope();
        let mut now = self.one_moment().await?;
        let found = crate::tree::read_page(&mut *now, scope, page.page_id()).await?;
        let database = read_database(&mut now, scope, found).await?;
        now.commit().await?;
        Ok(database)
    }
}

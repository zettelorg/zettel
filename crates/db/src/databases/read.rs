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

    /// The views as `scope` may know them.
    pub(crate) async fn shown_views(
        &self,
        conn: &mut PgConnection,
        scope: &Scope,
    ) -> Result<Vec<View>, DbError> {
        let mut views = Vec::with_capacity(self.views.len());
        for view in &self.views {
            views.push(self.shown(&mut *conn, scope, view).await?);
        }
        Ok(views)
    }

    /// One of them.
    pub(crate) async fn shown(
        &self,
        conn: &mut PgConnection,
        scope: &Scope,
        view: &StoredView,
    ) -> Result<View, DbError> {
        let resolved = self.resolved(conn, scope, &view.setup).await?;
        let seen = ViewSeen {
            version: view.version,
            in_part: resolved.in_part,
        };
        Ok(View::new(view.id, view.name.clone(), resolved.said(), seen))
    }

    /// A stored setup without whatever of it is gone, or unknown to `scope`.
    pub(crate) async fn resolved(
        &self,
        conn: &mut PgConnection,
        scope: &Scope,
        setup: &ViewSetup,
    ) -> Result<Resolved, DbError> {
        let resolver = Resolver::new(scope, &self.columns);
        resolver.stored(conn, setup).await
    }
}

/// `page` as an answer about a database has it, in one transaction with whatever was changed.
pub(super) async fn read_database(
    conn: &mut PgConnection,
    scope: &Scope,
    page: Page,
) -> Result<Database, DbError> {
    let structure = Structure::read(&mut *conn, scope, page.id).await?;
    let views = structure.shown_views(&mut *conn, scope).await?;
    let deleted = deleted_of(&mut *conn, scope, Some(page.id)).await?;
    let parts = DatabaseParts {
        columns: structure.columns.into_properties(),
        views,
        deleted,
    };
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

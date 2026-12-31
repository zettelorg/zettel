//! All rows of a view for a file, some hundred at a time: a file can be longer than what anybody should keep in memory.

use zettel_api::{Day, NamedValue, PageId, PageTitle, Property, SaidSetup, ViewId};

use super::list::{asked_for, every_row};
use crate::databases::Structure;
use crate::properties::Values;
use crate::tree::read_nodes;
use crate::{Db, DbError, PageAccess, Scope};

/// How many rows are read at once.
const AT_ONCE: usize = 200;

/// Which rows go into a file, found once, and how far it has come.
#[derive(Debug, Clone)]
pub struct RowsToSave {
    scope: Scope,
    columns: Vec<Property>,
    rows: Vec<PageId>,
    next: usize,
}

impl RowsToSave {
    /// The columns of the file beside the title.
    #[must_use]
    pub fn columns(&self) -> &[Property] {
        &self.columns
    }
}

/// One line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRow {
    pub title: PageTitle,
    /// Without those columns that it has no value of.
    pub values: Vec<NamedValue>,
}

impl Db {
    /// Finds the rows of a view that go into a file, or all rows of the database. `today` is the day that a filter means by it, or
    /// else that in UTC.
    ///
    /// # Errors
    ///
    /// `not_found` if the page is no database, or has no such view. Otherwise fails if a query fails.
    pub async fn rows_to_save(
        &self,
        page: &PageAccess,
        (view, today): (Option<ViewId>, Option<Day>),
    ) -> Result<RowsToSave, DbError> {
        let (scope, database) = (page.scope(), page.page_id());
        let mut now = self.one_moment().await?;
        let structure = Structure::read(&mut now, scope, database).await?;
        let nothing = SaidSetup::default();
        let setup = asked_for(&mut now, scope, &structure, (view, &nothing)).await?;
        let rows = every_row(&mut now, (scope, database), &structure, (&setup, today)).await?;
        now.commit().await?;
        let columns = setup.columns(&structure.columns).into_iter().cloned();
        Ok(RowsToSave {
            columns: columns.collect(),
            scope: scope.clone(),
            rows,
            next: 0,
        })
    }

    /// The next lines of a file. None after the last one. A row that has gone since, or that the caller cannot open any
    /// more, is left out.
    ///
    /// # Errors
    ///
    /// As for `Db::enter_again` if whoever asks has lost what they came in with. Otherwise fails if a query fails.
    pub async fn next_rows_to_save(
        &self,
        file: &mut RowsToSave,
    ) -> Result<Option<Vec<SavedRow>>, DbError> {
        let rest = file.rows.get(file.next..).unwrap_or_default();
        let ids: Vec<PageId> = rest.iter().take(AT_ONCE).copied().collect();
        if ids.is_empty() {
            return Ok(None);
        }
        file.next += ids.len();
        let scope = self.enter_again(&file.scope).await?;
        let pages = read_nodes(&self.pool, &scope, crate::codec::uuids(&ids));
        let values = Values::read(&self.pool, &scope, &ids, &file.columns);
        let (pages, values) = tokio::try_join!(pages, values)?;
        let lines = ids.iter().filter_map(|id| {
            let at = pages.binary_search_by_key(id, |page| page.id).ok()?;
            let page = pages.get(at)?;
            Some(SavedRow {
                title: page.title.clone(),
                values: values.of_page(*id, &file.columns),
            })
        });
        Ok(Some(lines.collect()))
    }
}

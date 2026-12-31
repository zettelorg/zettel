//! Making rows, dragging them, and changing many at once.

use zettel_api::{
    AccessLevel, ApiErrorCode, ChangedRows, Made, Page, PageDraft, PageId, RowDraft, RowMove,
    RowPage, RowWas, ValueEdit,
};

use crate::databases::Structure;
use crate::one_of_several::all_or_none;
use crate::properties::{PageChange, SaidIn, Values, change_values};
use crate::tenancy::note_old_place;
use crate::tree::{LivePage, make_page, read_page, reorder};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Refusal, Scope};

impl Refusal {
    /// For a page that is there and is no row of this database.
    pub(crate) const NOT_A_ROW: Self = Self::new(
        ApiErrorCode::NotFound,
        "this page is no row of this database",
    );
}

/// Refuses a page that is not directly in the database.
fn is_row(page: &LivePage, database: PageId) -> Result<(), DbError> {
    if page.parent_id() == Some(database) {
        Ok(())
    } else {
        Err(Refusal::NOT_A_ROW.into())
    }
}

/// The page of a row with its values in all columns, as the caller sees them now.
async fn answer(
    tx: &mut WorkspaceTx,
    (database, row): (PageId, PageId),
    was: Option<RowWas>,
) -> Result<RowPage, DbError> {
    let scope = tx.scope().clone();
    let page: Page = read_page(tx.conn(), &scope, row).await?;
    let structure = Structure::read(tx.conn(), &scope, database).await?;
    let columns = || structure.columns.columns();
    let values = Values::read(tx.conn(), &scope, &[row], columns()).await?;
    Ok(RowPage::new(page, values.of_page(row, columns()), was))
}

impl Db {
    /// Makes a row with its values: all of it, or nothing.
    ///
    /// # Errors
    ///
    /// As for `Db::create_page`, `not_found` if the page is no database, and as for `Db::change_page_values`.
    pub async fn create_row(
        &self,
        scope: &Scope,
        database: PageId,
        draft: &RowDraft,
    ) -> Result<RowPage, DbError> {
        retry(|| self.create_row_once(scope, database, draft)).await
    }

    async fn create_row_once(
        &self,
        scope: &Scope,
        database: PageId,
        draft: &RowDraft,
    ) -> Result<RowPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let scope = tx.scope().clone();
        Structure::read(tx.conn(), &scope, database).await?;
        let page = PageDraft {
            place: draft.place,
            title: draft.title.clone(),
            icon: draft.icon.clone(),
            tags: Vec::new(),
        };
        let page_id = make_page(&mut tx, &page).await?;
        if !draft.values.is_empty() {
            let row = tx.live_page(page_id, AccessLevel::Edit).await?;
            let change = PageChange {
                page: &row,
                edits: &draft.values,
            };
            change_values(&mut tx, Some(database), &[change], SaidIn::Fields).await?;
        }
        tx.tell_made(Made::Page { page_id });
        let made = answer(&mut tx, (database, page_id), None).await?;
        tx.commit().await?;
        Ok(made)
    }

    /// Moves a row among the others and changes its values, as one change.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit` on the row, and for another place on the database too.
    /// `not_found` if the page is no row of the database, and as for `Db::change_page_values`.
    pub async fn move_row(
        &self,
        scope: &Scope,
        row: (PageId, PageId),
        to: &RowMove,
    ) -> Result<RowPage, DbError> {
        retry(|| self.move_row_once(scope, row, to)).await
    }

    async fn move_row_once(
        &self,
        scope: &Scope,
        (database, row): (PageId, PageId),
        to: &RowMove,
    ) -> Result<RowPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::View).await?;
        let live = tx.live_page(row, AccessLevel::Edit).await?;
        is_row(&live, database)?;
        let edits: &[ValueEdit] = &to.values;
        let change = [PageChange { page: &live, edits }];
        let values = change_values(&mut tx, Some(database), &change, SaidIn::Fields);
        let values = values.await?.pop().and_then(|changed| changed.was);
        let place = match to.place {
            Some(place) => {
                note_old_place(&mut tx, live.space_id(), live.parent_id()).await?;
                Some(reorder(&mut tx, live, place).await?)
            }
            None => None,
        };
        let was = RowWas::new(values, place);
        let moved = answer(&mut tx, (database, row), was).await?;
        tx.tell_subject(row.0);
        tx.commit().await?;
        Ok(moved)
    }

    /// Changes values of several rows of a database: all of them, or none.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_pages`, where the caller needs `edit` on each row, `not_found` about the pages that are no row
    /// of the database, and as for `Db::change_page_values`.
    pub async fn change_rows(
        &self,
        scope: &Scope,
        database: PageId,
        rows: &[(PageId, Vec<ValueEdit>)],
    ) -> Result<ChangedRows, DbError> {
        retry(|| self.change_rows_once(scope, database, rows)).await
    }

    async fn change_rows_once(
        &self,
        scope: &Scope,
        database: PageId,
        rows: &[(PageId, Vec<ValueEdit>)],
    ) -> Result<ChangedRows, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::View).await?;
        let scope = tx.scope().clone();
        Structure::read(tx.conn(), &scope, database).await?;
        let ids: Vec<PageId> = rows.iter().map(|(page, _)| *page).collect();
        let live = tx.live_pages(&ids, AccessLevel::Edit).await?;
        let each = live.iter().map(|page| (page.page_id(), page));
        all_or_none(each, Named::Unfit, |page| is_row(page, database))?;
        let changes = live.iter().zip(rows);
        let changes: Vec<PageChange<'_>> = changes
            .map(|(page, (_, edits))| PageChange { page, edits })
            .collect();
        let rows = change_values(&mut tx, Some(database), &changes, SaidIn::Rows).await?;
        tx.commit().await?;
        Ok(ChangedRows::from(rows))
    }
}

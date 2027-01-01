//! The views of a database, which everybody sees alike.

use zettel_api::{
    AccessLevel, ApiErrorCode, ChangeView, ChangedView, Database, ListPlace, Made, NewView, PageId,
    SaidSetup, View, ViewId, ViewSeen, ViewSetup, ViewVersion,
};

use super::columns::tell_database;
use super::make::{insert_view, stored};
use super::read::{StoredView, Structure, shown};
use super::setup::{Resolved, Resolver};
use crate::tree::ListInOrder;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

impl Refusal {
    const TOO_MANY_VIEWS: Self =
        Self::new(ApiErrorCode::Conflict, "a database has at most 50 views");
    const THE_ONLY_VIEW: Self = Self::new(
        ApiErrorCode::Conflict,
        "this is the only view of the database, which always has one",
    );
    const VIEW_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "somebody has changed the view since you read it",
    );
    const SEEN_IN_PART: Self = Self::new(
        ApiErrorCode::Conflict,
        "the filters of this view name something that you cannot see: save yours as a new view",
    );
    const NOT_AFTER_THIS_VIEW: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the database has no such view to go after",
    )
    .in_field("after_view_id");
}

/// The views of a database, in their order.
async fn places_of(tx: &mut WorkspaceTx, database: PageId) -> Result<ListInOrder<ViewId>, DbError> {
    let sql = (
        "SELECT id, position FROM database_views WHERE workspace_id = $1 AND database_id = $2 ORDER BY position, id",
        "UPDATE database_views v SET position = new.position
           FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
          WHERE v.workspace_id = $1 AND v.database_id = $2 AND v.id = new.id",
    );
    ListInOrder::read(tx, database.0, sql).await
}

/// What a setup had, of all that is another one now, in the words of a request.
fn setup_was(was: &ViewSetup, now: &ViewSetup) -> ChangeView {
    fn before<T: Clone + PartialEq>(was: &T, now: &T) -> Option<T> {
        (was != now).then(|| was.clone())
    }
    let property = |id: Option<zettel_api::PropertyId>| {
        // An id is always one, and so is nothing.
        let text = id.map(|id| id.0.to_string()).unwrap_or_default();
        zettel_api::PropertyOrNone::try_from(text).ok()
    };
    ChangeView {
        layout: before(&was.layout, &now.layout),
        group_by: before(&was.group_by, &now.group_by).and_then(property),
        date_property: before(&was.date_property, &now.date_property).and_then(property),
        fits: before(&was.fits, &now.fits),
        filters: before(&was.filters, &now.filters),
        filter_groups: before(&was.filter_groups, &now.filter_groups),
        sorts: before(&was.sorts, &now.sorts),
        column_order: before(&was.column_order, &now.column_order),
        hidden: before(&was.hidden, &now.hidden),
        widths: before(&was.widths, &now.widths),
        folded: before(&was.folded, &now.folded),
        ..ChangeView::default()
    }
}

/// Refuses other filters from somebody who does not see all of those that they would replace.
fn sees_the_filters(before: &Resolved, change: &ChangeView) -> Result<(), DbError> {
    let changes_them = change.filters.is_some() || change.filter_groups.is_some();
    if before.in_part && changes_them {
        return Err(Refusal::SEEN_IN_PART.into());
    }
    Ok(())
}

/// A setup as it is stored after a change: what the request names is as it says, and everything else is as it was, also what
/// nobody sees at the moment because it is about a column that was deleted.
fn to_store(before: &ViewSetup, now: &ViewSetup, said: &SaidSetup) -> ViewSetup {
    fn one<T: Clone, S>(before: &T, now: &T, said: Option<&S>) -> T {
        said.map_or(before, |_| now).clone()
    }
    let rows = &said.rows;
    ViewSetup {
        layout: one(&before.layout, &now.layout, said.layout.as_ref()),
        group_by: one(&before.group_by, &now.group_by, rows.group_by.as_ref()),
        date_property: one(
            &before.date_property,
            &now.date_property,
            rows.date_property.as_ref(),
        ),
        fits: one(&before.fits, &now.fits, rows.fits.as_ref()),
        filters: one(&before.filters, &now.filters, rows.filters.as_ref()),
        filter_groups: one(
            &before.filter_groups,
            &now.filter_groups,
            rows.filter_groups.as_ref(),
        ),
        sorts: one(&before.sorts, &now.sorts, rows.sorts.as_ref()),
        column_order: one(
            &before.column_order,
            &now.column_order,
            said.column_order.as_ref(),
        ),
        hidden: one(&before.hidden, &now.hidden, said.hidden.as_ref()),
        widths: one(&before.widths, &now.widths, said.widths.as_ref()),
        folded: one(&before.folded, &now.folded, said.folded.as_ref()),
    }
}

impl Db {
    /// Makes a view, for everybody who can open the database.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, `not_found` if the page is no database, `bad_request` for
    /// whatever in it is not there or does not fit, and `conflict` for more than 50 views. Otherwise fails if a query fails.
    pub async fn create_view(
        &self,
        scope: &Scope,
        database: PageId,
        (new, to): (&NewView, ListPlace<ViewId>),
    ) -> Result<View, DbError> {
        retry(|| self.create_view_once(scope, database, (new, to))).await
    }

    async fn create_view_once(
        &self,
        scope: &Scope,
        database: PageId,
        (new, to): (&NewView, ListPlace<ViewId>),
    ) -> Result<View, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let scope = tx.scope().clone();
        let structure = Structure::read(tx.conn(), &scope, database).await?;
        if structure.views.len() >= Database::MAX_VIEWS {
            return Err(Refusal::TOO_MANY_VIEWS.into());
        }
        let said = new.said_setup();
        let what = (std::iter::empty(), &said);
        let resolver = Resolver::find(tx.conn(), &scope, &structure.columns, what).await?;
        let setup = resolver.said(Resolved::default(), &said)?.said();
        let others = places_of(&mut tx, database).await?;
        let position = others.find(&mut tx, to, Refusal::NOT_AFTER_THIS_VIEW);
        let position = position.await?;
        let id = ViewId::generate();
        let named = (id, new.name.as_str());
        let version = insert_view(&mut tx, database, named, (&setup, position.as_str())).await?;
        tell_database(&mut tx, database).await?;
        tx.tell_made(Made::View { view_id: id });
        tx.tell_subject(database.0);
        tx.commit().await?;
        let seen = ViewSeen {
            version,
            missing: None,
            in_part: false,
        };
        Ok(View::new(id, new.name.clone(), setup, seen))
    }

    /// Changes a view, for everybody: all that is said, or nothing.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_view`], `not_found` for a view that the database does not have, `value_changed` if somebody has
    /// changed it since the version that was expected, and `conflict` for other filters from somebody who does not see all of
    /// those that are there. Otherwise fails if a query fails.
    pub async fn change_view(
        &self,
        scope: &Scope,
        view: (PageId, ViewId),
        (change, to): (&ChangeView, Option<ListPlace<ViewId>>),
    ) -> Result<ChangedView, DbError> {
        retry(|| self.change_view_once(scope, view, (change, to))).await
    }

    async fn change_view_once(
        &self,
        scope: &Scope,
        (database, id): (PageId, ViewId),
        (change, to): (&ChangeView, Option<ListPlace<ViewId>>),
    ) -> Result<ChangedView, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let scope = tx.scope().clone();
        let structure = Structure::read(tx.conn(), &scope, database).await?;
        let before = structure.view(id)?;
        if change
            .expected_version
            .is_some_and(|version| version != before.version)
        {
            return Err(Refusal::VIEW_CHANGED.in_field("expected_version").into());
        }
        let said = change.said_setup();
        let what = (std::iter::once(&before.setup), &said);
        let resolver = Resolver::find(tx.conn(), &scope, &structure.columns, what).await?;
        let seen = resolver.stored(&before.setup);
        sees_the_filters(&seen, change)?;
        let now = resolver.said(seen.clone(), &said)?;
        let name = change.name.as_ref().unwrap_or(&before.name).clone();
        let mut others = places_of(&mut tx, database).await?;
        let stood = others.take(id);
        let position = match to {
            Some(to) => Some(
                others
                    .find(&mut tx, to, Refusal::NOT_AFTER_THIS_VIEW)
                    .await?,
            ),
            None => None,
        };
        let was = setup_was(&seen.said(), &now.said());
        let is_seen = was != ChangeView::default() || name != before.name;
        // What is stored can become another one although it looks the same: a board whose groups are gone is shown as a table.
        let setup = to_store(&before.setup, &now.said(), &said);
        let is_other = is_seen || setup != before.setup;
        let after = StoredView {
            id,
            name,
            setup,
            version: if is_other {
                ViewVersion::generate()
            } else {
                before.version
            },
        };
        // Whoever moves a view among the others says nothing about what it shows.
        let setup = if said.is_empty() {
            None
        } else {
            Some(stored(&after.setup)?)
        };
        sqlx::query(
            "UPDATE database_views
                SET name = $4, setup = coalesce($5::jsonb, setup), version = $6, position = coalesce($7, position)
              WHERE workspace_id = $1 AND database_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(id.0)
        .bind(after.name.as_str())
        .bind(setup)
        .bind(after.version.0)
        .bind(position.map(String::from))
        .execute(tx.conn())
        .await?;
        let stands = places_of(&mut tx, database).await?.take(id);
        let place = stood.filter(|stood| Some(*stood) != stands);
        if is_other || place.is_some() {
            tell_database(&mut tx, database).await?;
        }
        tx.commit().await?;
        let (position, after_view_id) = ListPlace::said(place);
        let was = (is_seen || place.is_some()).then(|| ChangeView {
            name: (after.name != before.name).then(|| before.name.clone()),
            position,
            after_view_id,
            expected_version: Some(after.version),
            ..was
        });
        let view = shown(&after, &now);
        Ok(ChangedView { view, was })
    }

    /// Deletes a view, for everybody. No row is changed. Whoever deletes one twice is not told.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and `conflict` for the only view. Otherwise fails if a
    /// query fails.
    pub async fn delete_view(&self, scope: &Scope, view: (PageId, ViewId)) -> Result<(), DbError> {
        retry(|| self.delete_view_once(scope, view)).await
    }

    async fn delete_view_once(
        &self,
        scope: &Scope,
        (database, id): (PageId, ViewId),
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.live_page(database, AccessLevel::Edit).await?;
        let views = places_of(&mut tx, database).await?;
        if !views.has(id) {
            return Ok(());
        }
        if views.len() == 1 {
            return Err(Refusal::THE_ONLY_VIEW.into());
        }
        sqlx::query(
            "DELETE FROM database_views WHERE workspace_id = $1 AND database_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        tell_database(&mut tx, database).await?;
        tx.commit().await
    }
}

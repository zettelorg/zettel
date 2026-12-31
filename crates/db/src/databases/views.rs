//! The views of a database, which everybody sees alike.

use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, ChangeView, ChangedView, Database, ListPlace, Made, NewView, PageId,
    Position, ShownColumn, View, ViewId, ViewSeen, ViewSetup, ViewVersion,
};

use super::columns::tell_database;
use super::make::{insert_view, stored};
use super::read::{StoredView, Structure};
use super::setup::{Resolved, Resolver};
use crate::codec::decode;
use crate::tree::{Other, Place, place};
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

/// The views of a database with their places. Nobody else changes them before the end of the transaction.
async fn places_of(tx: &mut WorkspaceTx, database: PageId) -> Result<Vec<Other<ViewId>>, DbError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, position FROM database_views WHERE workspace_id = $1 AND database_id = $2 ORDER BY position, id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(database.0)
    .fetch_all(tx.conn())
    .await?;
    let views = rows.into_iter().map(|(id, position)| {
        Ok(Other {
            id: ViewId(id),
            position: decode(position)?,
            is_shown: true,
        })
    });
    views.collect()
}

/// Where a view goes among the others, which get new places if there is no room.
async fn find_place(
    tx: &mut WorkspaceTx,
    database: PageId,
    (others, to): (&[Other<ViewId>], ListPlace<ViewId>),
) -> Result<Position, DbError> {
    let Place {
        position,
        renumbered,
    } = place(others, to, Refusal::NOT_AFTER_THIS_VIEW)?;
    if !renumbered.is_empty() {
        let (ids, positions): (Vec<Uuid>, Vec<String>) = renumbered
            .into_iter()
            .map(|(id, position)| (id.0, String::from(position)))
            .unzip();
        sqlx::query(
            "UPDATE database_views v SET position = new.position
               FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
              WHERE v.workspace_id = $1 AND v.database_id = $2 AND v.id = new.id",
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
        columns: before::<Vec<ShownColumn>>(&was.columns, &now.columns),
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

/// Filters as they are stored: whoever sees only a part of them keeps the others.
fn to_store(before: &StoredView, seen: &Resolved, now: ViewSetup) -> ViewSetup {
    if seen.in_part {
        ViewSetup {
            filters: before.setup.filters.clone(),
            filter_groups: before.setup.filter_groups.clone(),
            ..now
        }
    } else {
        now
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
        let resolver = Resolver::new(&scope, &structure.columns);
        let said = new.said_setup();
        let setup = resolver.said(tx.conn(), Resolved::default(), &said);
        let setup = setup.await?.said();
        let others = places_of(&mut tx, database).await?;
        let position = find_place(&mut tx, database, (&others, to)).await?;
        let id = ViewId::generate();
        let named = (id, new.name.as_str());
        let version = insert_view(&mut tx, database, named, (&setup, position.as_str())).await?;
        tell_database(&mut tx, database).await?;
        tx.tell_made(Made::View { view_id: id });
        tx.tell_subject(database.0);
        tx.commit().await?;
        let seen = ViewSeen {
            version,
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
        let seen = structure.resolved(tx.conn(), &scope, &before.setup).await?;
        sees_the_filters(&seen, change)?;
        let resolver = Resolver::new(&scope, &structure.columns);
        let said = change.said_setup();
        let now = resolver.said(tx.conn(), seen.clone(), &said);
        let now = now.await?.said();
        let name = change.name.as_ref().unwrap_or(&before.name).clone();
        let mut others = places_of(&mut tx, database).await?;
        others.retain(|other| other.id != id);
        let position = match to {
            Some(to) => Some(find_place(&mut tx, database, (&others, to)).await?),
            None => None,
        };
        let was = setup_was(&seen.said(), &now);
        let is_other = was != ChangeView::default() || name != before.name;
        let version = if is_other {
            ViewVersion::generate()
        } else {
            before.version
        };
        sqlx::query(
            "UPDATE database_views SET name = $4, setup = $5::jsonb, version = $6, position = coalesce($7, position)
              WHERE workspace_id = $1 AND database_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(database.0)
        .bind(id.0)
        .bind(name.as_str())
        .bind(stored(&to_store(before, &seen, now.clone()))?)
        .bind(version.0)
        .bind(position.map(String::from))
        .execute(tx.conn())
        .await?;
        if is_other || to.is_some() {
            tell_database(&mut tx, database).await?;
        }
        tx.commit().await?;
        let was = is_other.then(|| ChangeView {
            name: (name != before.name).then(|| before.name.clone()),
            expected_version: Some(version),
            ..was
        });
        let in_part = seen.in_part;
        let view = View::new(id, name, now, ViewSeen { version, in_part });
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
        if views.iter().all(|view| view.id != id) {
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

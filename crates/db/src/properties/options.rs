//! The options of a select, in an order that people give them.

use sqlx::PgConnection;
use sqlx::types::Uuid;
use sqlx::types::time::OffsetDateTime;
use zettel_api::{
    ApiErrorCode, BlockColor, ChangedOption, DeletedOption, ListPlace, Made, NewOption, OptionEdit,
    OptionId, OptionName, Position, Property, PropertyDetails, PropertyHome, PropertyId,
    PropertyKind, PropertyOption, WorkspaceRole,
};

use super::known::{KnownProperties, knows_all};
use super::manage::{Doing, StoredProperty, property_to_change, tell_of};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tags::color_of;
use crate::tree::ListInOrder;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, WorkspaceAudit};

/// How many options a property has at most.
pub const MOST: usize = 500;

impl Refusal {
    const NO_OPTIONS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "only a `select` and a `multi_select` have options, and this property is of another kind",
    )
    .in_field("property_id");
    const TOO_MANY_OPTIONS: Self =
        Self::new(ApiErrorCode::Conflict, "a property has at most 500 options");
    const OPTION_NAME_TAKEN: Self = Self::new(
        ApiErrorCode::Conflict,
        "the property has an option with this name already",
    )
    .in_field("name");
    const NO_OPTION_THERE: Self = Self::new(ApiErrorCode::NotFound, "no such option");
    const OPTION_CHANGED: Self = Self::new(
        ApiErrorCode::ValueChanged,
        "somebody has changed the option since: it is not what was expected",
    );
    const NOT_AFTER_THIS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the property has no such option to go after",
    )
    .in_field("after_option_id");
}

/// The options of a property, in their order.
async fn options_of(
    tx: &mut WorkspaceTx,
    property: PropertyId,
) -> Result<ListInOrder<OptionId>, DbError> {
    let sql = (
        "SELECT id, position FROM property_options WHERE workspace_id = $1 AND property_id = $2 ORDER BY position, id",
        "UPDATE property_options o SET position = new.position
           FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
          WHERE o.workspace_id = $1 AND o.property_id = $2 AND o.id = new.id",
    );
    ListInOrder::read(tx, property.0, sql).await
}

/// One of them as it is stored.
async fn stored(
    tx: &mut WorkspaceTx,
    (property, option): (PropertyId, OptionId),
) -> Result<Option<PropertyOption>, DbError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT name, color FROM property_options WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .bind(option.0)
    .fetch_optional(tx.conn())
    .await?;
    row.map(|(name, color)| option_of(option, name, &color))
        .transpose()
}

fn option_of(id: OptionId, name: String, color: &str) -> Result<PropertyOption, DbError> {
    Ok(PropertyOption {
        id,
        name: decode(name)?,
        color: decode(color)?,
    })
}

async fn insert(
    tx: &mut WorkspaceTx,
    property: PropertyId,
    (option, position): (&PropertyOption, &Position),
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .bind(option.id.0)
    .bind(option.name.as_str())
    .bind(option.color.as_str())
    .bind(position.as_str())
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Whether another option is called so, as the key of the table compares names.
async fn name_is_free(
    tx: &mut WorkspaceTx,
    property: PropertyId,
    (name, but_for): (&OptionName, Option<OptionId>),
) -> Result<(), DbError> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM property_options
                         WHERE workspace_id = $1 AND property_id = $2 AND lower(name) = lower($3)
                           AND id IS DISTINCT FROM $4)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .bind(name.as_str())
    .bind(but_for.map(|id| id.0))
    .fetch_one(tx.conn())
    .await?;
    if taken {
        return Err(Refusal::OPTION_NAME_TAKEN.into());
    }
    Ok(())
}

/// A property that has options, for somebody who may do this with them.
async fn select(
    tx: &mut WorkspaceTx,
    property: PropertyId,
    doing: Doing,
) -> Result<StoredProperty, DbError> {
    let found = property_to_change(tx, property, doing).await?;
    match found.kind {
        PropertyKind::Select | PropertyKind::MultiSelect => Ok(found),
        PropertyKind::Text
        | PropertyKind::Number
        | PropertyKind::Checkbox
        | PropertyKind::Date
        | PropertyKind::Tags
        | PropertyKind::Person
        | PropertyKind::Relation
        | PropertyKind::Url => Err(Refusal::NO_OPTIONS.into()),
    }
}

/// Refuses to put something back over what somebody has changed since. To ask for what is there already is no change.
fn is_as_expected(before: &PropertyOption, edit: &OptionEdit) -> Result<(), DbError> {
    let is_same = |name: &Option<OptionName>| name.as_ref().is_none_or(|it| *it == before.name);
    if !is_same(&edit.name) && !is_same(&edit.expected_name) {
        return Err(Refusal::OPTION_CHANGED.in_field("expected_name").into());
    }
    let is_same = |color: Option<BlockColor>| color.is_none_or(|it| it == before.color);
    if !is_same(edit.color) && !is_same(edit.expected_color) {
        return Err(Refusal::OPTION_CHANGED.in_field("expected_color").into());
    }
    Ok(())
}

impl Db {
    /// Gives a select one more option.
    ///
    /// # Errors
    ///
    /// As for `Db::change_property`, `bad_request` for a property without options, and `conflict` if the name is taken or the
    /// property has 500. Otherwise fails if a query fails.
    pub async fn create_option(
        &self,
        scope: &Scope,
        property: PropertyId,
        (new, to): (&NewOption, ListPlace<OptionId>),
    ) -> Result<PropertyOption, DbError> {
        retry(|| self.create_option_once(scope, property, (new, to))).await
    }

    async fn create_option_once(
        &self,
        scope: &Scope,
        property: PropertyId,
        (new, to): (&NewOption, ListPlace<OptionId>),
    ) -> Result<PropertyOption, DbError> {
        let mut tx = self.write_in(scope).await?;
        let found = select(&mut tx, property, Doing::Changing).await?;
        name_is_free(&mut tx, property, (&new.name, None)).await?;
        let others = options_of(&mut tx, property).await?;
        if others.len() >= MOST {
            return Err(Refusal::TOO_MANY_OPTIONS.into());
        }
        let position = others.find(&mut tx, to, Refusal::NOT_AFTER_THIS).await?;
        let option = PropertyOption {
            id: OptionId::generate(),
            name: new.name.clone(),
            color: new.color.unwrap_or_else(|| color_of(new.name.as_str())),
        };
        insert(&mut tx, property, (&option, &position)).await?;
        tell_of(&mut tx, (property, found.home)).await?;
        tx.tell_made(Made::Option {
            option_id: option.id,
        });
        tx.commit().await?;
        Ok(option)
    }

    /// Gives an option another name, another colour or another place, on every page that has it.
    ///
    /// # Errors
    ///
    /// As for [`Db::create_option`], `not_found` for one that the property does not have, and `value_changed` if it is not what was
    /// expected.
    pub async fn change_option(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
        edit: &OptionEdit,
    ) -> Result<ChangedOption, DbError> {
        retry(|| self.change_option_once(scope, (property, option), edit)).await
    }

    async fn change_option_once(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
        edit: &OptionEdit,
    ) -> Result<ChangedOption, DbError> {
        let mut tx = self.write_in(scope).await?;
        let found = select(&mut tx, property, Doing::Changing).await?;
        let before = stored(&mut tx, (property, option)).await?;
        let before = before.ok_or(Refusal::NO_OPTION_THERE)?;
        is_as_expected(&before, edit)?;
        if let Some(name) = &edit.name {
            name_is_free(&mut tx, property, (name, Some(option))).await?;
        }
        let mut others = options_of(&mut tx, property).await?;
        let stood = others.take(option);
        let position = match edit.place {
            Some(to) => Some(others.find(&mut tx, to, Refusal::NOT_AFTER_THIS).await?),
            None => None,
        };
        let after = PropertyOption {
            id: option,
            name: edit.name.clone().unwrap_or(before.name.clone()),
            color: edit.color.unwrap_or(before.color),
        };
        sqlx::query(
            "UPDATE property_options SET name = $4, color = $5, position = coalesce($6, position)
              WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(property.0)
        .bind(option.0)
        .bind(after.name.as_str())
        .bind(after.color.as_str())
        .bind(position.map(String::from))
        .execute(tx.conn())
        .await?;
        let stands = options_of(&mut tx, property).await?.take(option);
        tell_of(&mut tx, (property, found.home)).await?;
        tx.commit().await?;
        let place = stood.filter(|stood| Some(*stood) != stands);
        Ok(ChangedOption::new(&before, after, place))
    }

    /// Deletes an option and takes it off every page. For 30 days it can be brought back. Whoever deletes one twice is not told.
    ///
    /// # Errors
    ///
    /// `not_found` for a property that the caller does not know, `forbidden` if they may not delete from it, and `conflict` for a
    /// tag. Otherwise fails if a query fails.
    pub async fn delete_option(
        &self,
        scope: &Scope,
        option: (PropertyId, OptionId),
    ) -> Result<(), DbError> {
        retry(|| self.delete_option_once(scope, option)).await
    }

    async fn delete_option_once(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let found = property_to_change(&mut tx, property, Doing::Deleting).await?;
        let Some(gone) = stored(&mut tx, (property, option)).await? else {
            return tx.commit().await;
        };
        // Before its values go: the pages that have them say who is to be told.
        tell_of(&mut tx, (property, found.home)).await?;
        for step in SET_ASIDE {
            sqlx::query(step)
                .bind(scope.workspace_id().0)
                .bind(property.0)
                .bind(option.0)
                .execute(tx.conn())
                .await?;
        }
        let (home, of, name) = (found.home, &found.name, &gone.name);
        tx.audit(&WorkspaceAudit::OptionDeleted { home, of, name })
            .await?;
        tx.commit().await
    }

    /// Brings a deleted option back, as the last one of its property, to every page that had it: but for those of a `select`
    /// that have another one by now.
    ///
    /// # Errors
    ///
    /// `not_found` if it was not deleted in the last 30 days or the caller does not know the property, `forbidden` as for deleting
    /// it, and `conflict` if its name is taken by now, or the property has 500. Otherwise fails if a query fails.
    pub async fn restore_option(
        &self,
        scope: &Scope,
        option: (PropertyId, OptionId),
    ) -> Result<PropertyOption, DbError> {
        retry(|| self.restore_option_once(scope, option)).await
    }

    async fn restore_option_once(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
    ) -> Result<PropertyOption, DbError> {
        let mut tx = self.write_in(scope).await?;
        let found = select(&mut tx, property, Doing::Deleting).await?;
        if let Some(there) = stored(&mut tx, (property, option)).await? {
            tx.commit().await?;
            return Ok(there);
        }
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT name, color FROM deleted_options
              WHERE workspace_id = $1 AND property_id = $2 AND id = $3 AND deleted_at > now() - interval '30 days'",
        )
        .bind(scope.workspace_id().0)
        .bind(property.0)
        .bind(option.0)
        .fetch_optional(tx.conn())
        .await?;
        let (name, color) = row.ok_or(Refusal::NO_OPTION_THERE)?;
        let back = option_of(option, name, &color)?;
        name_is_free(&mut tx, property, (&back.name, None)).await?;
        let others = options_of(&mut tx, property).await?;
        if others.len() >= MOST {
            return Err(Refusal::TOO_MANY_OPTIONS.into());
        }
        let last = others.find(&mut tx, ListPlace::Last, Refusal::NOT_AFTER_THIS);
        let position = last.await?;
        insert(&mut tx, property, (&back, &position)).await?;
        for step in PUT_BACK {
            sqlx::query(step)
                .bind(scope.workspace_id().0)
                .bind(property.0)
                .bind(option.0)
                .execute(tx.conn())
                .await?;
        }
        tell_of(&mut tx, (property, found.home)).await?;
        tx.commit().await?;
        Ok(back)
    }

    /// A property by itself, with those of its options that the caller can bring back.
    ///
    /// # Errors
    ///
    /// `not_found` for one that is not there or that the caller does not know. Otherwise fails if a query fails.
    pub async fn property(
        &self,
        scope: &Scope,
        id: PropertyId,
    ) -> Result<PropertyDetails, DbError> {
        let mut now = self.one_moment().await?;
        let property = KnownProperties::one(&mut *now, scope, id).await?;
        let property = property.ok_or(Refusal::NO_PROPERTY)?;
        let deleted = deleted_options(&mut now, scope, &property).await?;
        now.commit().await?;
        Ok(PropertyDetails::new(property, deleted))
    }
}

/// Puts the option `$3` of `$2` aside with the pages that have it, and takes it off them: its values go with it.
const SET_ASIDE: [&str; 3] = [
    "INSERT INTO deleted_options (workspace_id, id, property_id, name, color)
     SELECT workspace_id, id, property_id, name, color FROM property_options
      WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
    "INSERT INTO deleted_option_pages (workspace_id, option_id, page_id)
     SELECT workspace_id, option_id, page_id FROM property_values WHERE workspace_id = $1 AND property_id = $2 AND option_id = $3",
    "DELETE FROM property_options WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
];

/// The other way round. A cell that has something else by now, or as many things as it can hold, stays as it is.
const PUT_BACK: [&str; 2] = [
    "INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, option_id)
     SELECT $1, had.page_id, $2, CASE t.type WHEN 'select' THEN '00000000-0000-0000-0000-000000000000' ELSE $3 END, t.type, $3
       FROM deleted_option_pages had
       JOIN properties t ON t.workspace_id = $1 AND t.id = $2
      WHERE had.workspace_id = $1 AND had.option_id = $3
        AND (SELECT count(*) FROM property_values v
              WHERE v.workspace_id = $1 AND v.page_id = had.page_id AND v.property_id = $2) < CASE t.type WHEN 'select' THEN 1 ELSE 100 END",
    "DELETE FROM deleted_options WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
];

/// The options of a property that can be brought back, the newest first, for whoever can do that: as `deleted_of` says it of
/// properties.
async fn deleted_options(
    conn: &mut PgConnection,
    scope: &Scope,
    property: &Property,
) -> Result<Vec<DeletedOption>, DbError> {
    let may_admin = knows_all(scope) && scope.require(WorkspaceRole::Admin).is_ok();
    match property.home {
        PropertyHome::Database => {}
        PropertyHome::Workspace if may_admin => {}
        PropertyHome::Workspace | PropertyHome::NotTold => return Ok(Vec::new()),
    }
    let sql = concat!(
        readable_cte!(among crate::access::list_of!("$5")),
        "SELECT o.id, o.name, o.color, o.deleted_at, o.deleted_at + interval '30 days' FROM deleted_options o
          WHERE o.workspace_id = $1 AND o.property_id = $6 AND o.deleted_at > now() - interval '30 days'
            AND ($5::uuid IS NULL OR EXISTS (
                  SELECT 1 FROM pages p JOIN readable r ON r.id = p.access_list_id AND r.level = 40
                   WHERE p.workspace_id = $1 AND p.id = $5))
          ORDER BY o.deleted_at DESC, o.id"
    );
    let rows = as_reader::<(Uuid, String, String, OffsetDateTime, OffsetDateTime)>(sql, scope)
        .bind(property.database_id.map(|page| page.0))
        .bind(property.id.0);
    let rows = rows.fetch_all(conn).await?.into_iter();
    let deleted = rows.map(|(id, name, color, deleted_at, goes_at)| {
        let PropertyOption { id, name, color } = option_of(OptionId(id), name, &color)?;
        Ok(DeletedOption {
            id,
            name,
            color,
            deleted_at: deleted_at.into(),
            goes_at: goes_at.into(),
        })
    });
    deleted.collect()
}

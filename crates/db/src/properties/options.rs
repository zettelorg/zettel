//! The options of a select, in an order that people give them.

use sqlx::FromRow;
use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, BlockColor, ListPlace, Made, NewOption, OptionEdit, OptionId, OptionName,
    Position, PropertyId, PropertyKind, PropertyOption,
};

use super::manage::{Doing, StoredProperty, property_to_change, tell_of};
use crate::codec::decode;
use crate::tags::color_of;
use crate::tree::{Order, Other, Place, place};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// How many options a property has at most.
const MOST: usize = 500;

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
    const NOT_AFTER_THIS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the property has no such option to go after",
    )
    .in_field("after_option_id");
}

impl<Id> From<ListPlace<Id>> for Order<Id> {
    fn from(place: ListPlace<Id>) -> Self {
        match place {
            ListPlace::First => Self::First,
            ListPlace::Last => Self::Last,
            ListPlace::After(id) => Self::After(id),
        }
    }
}

#[derive(FromRow)]
struct OptionRow {
    id: Uuid,
    name: String,
    color: String,
    position: String,
}

/// An option with its place.
#[derive(Debug, Clone)]
struct Placed {
    option: PropertyOption,
    position: Position,
}

/// All options of a property, in their order. Nobody else changes them before the end of the transaction.
async fn options_of(tx: &mut WorkspaceTx, property: PropertyId) -> Result<Vec<Placed>, DbError> {
    let rows: Vec<OptionRow> = sqlx::query_as(
        "SELECT id, name, color, position FROM property_options
          WHERE workspace_id = $1 AND property_id = $2 ORDER BY position, id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(property.0)
    .fetch_all(tx.conn())
    .await?;
    let options = rows.into_iter().map(|row| {
        Ok(Placed {
            option: PropertyOption {
                id: OptionId(row.id),
                name: decode(row.name)?,
                color: decode(row.color.as_str())?,
            },
            position: decode(row.position)?,
        })
    });
    options.collect()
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

/// Where an option goes among the `others`, which get new places if there is no room.
async fn find_place(
    tx: &mut WorkspaceTx,
    property: PropertyId,
    (others, to): (&[Placed], ListPlace<OptionId>),
) -> Result<Position, DbError> {
    let others: Vec<Other<OptionId>> = others
        .iter()
        .map(|it| Other {
            id: it.option.id,
            position: it.position.clone(),
            is_shown: true,
        })
        .collect();
    let Place {
        position,
        renumbered,
    } = place(&others, to, Refusal::NOT_AFTER_THIS)?;
    if !renumbered.is_empty() {
        let (ids, positions): (Vec<Uuid>, Vec<String>) = renumbered
            .into_iter()
            .map(|(id, position)| (id.0, String::from(position)))
            .unzip();
        sqlx::query(
            "UPDATE property_options o SET position = new.position
               FROM unnest($3::uuid[], $4::text[]) AS new (id, position)
              WHERE o.workspace_id = $1 AND o.property_id = $2 AND o.id = new.id",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(property.0)
        .bind(ids)
        .bind(positions)
        .execute(tx.conn())
        .await?;
    }
    Ok(position)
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
        let position = find_place(&mut tx, property, (&others, to)).await?;
        let option = PropertyOption {
            id: OptionId::generate(),
            name: new.name.clone(),
            color: new.color.unwrap_or_else(|| color_of(new.name.as_str())),
        };
        sqlx::query(
            "INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(scope.workspace_id().0)
        .bind(property.0)
        .bind(option.id.0)
        .bind(option.name.as_str())
        .bind(option.color.as_str())
        .bind(position.as_str())
        .execute(tx.conn())
        .await?;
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
    /// As for [`Db::create_option`], and `not_found` for one that the property does not have.
    pub async fn change_option(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
        edit: &OptionEdit,
    ) -> Result<PropertyOption, DbError> {
        retry(|| self.change_option_once(scope, (property, option), edit)).await
    }

    async fn change_option_once(
        &self,
        scope: &Scope,
        (property, option): (PropertyId, OptionId),
        edit: &OptionEdit,
    ) -> Result<PropertyOption, DbError> {
        let mut tx = self.write_in(scope).await?;
        let found = select(&mut tx, property, Doing::Changing).await?;
        let mut others = options_of(&mut tx, property).await?;
        let at = others.iter().position(|it| it.option.id == option);
        let before = others.remove(at.ok_or(Refusal::NO_OPTION_THERE)?);
        if let Some(name) = &edit.name {
            name_is_free(&mut tx, property, (name, Some(option))).await?;
        }
        let position = match edit.place {
            Some(to) => find_place(&mut tx, property, (&others, to)).await?,
            None => before.position,
        };
        let color: BlockColor = edit.color.unwrap_or(before.option.color);
        let after = PropertyOption {
            id: option,
            name: edit.name.clone().unwrap_or(before.option.name),
            color,
        };
        sqlx::query(
            "UPDATE property_options SET name = $4, color = $5, position = $6
              WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(property.0)
        .bind(option.0)
        .bind(after.name.as_str())
        .bind(after.color.as_str())
        .bind(position.as_str())
        .execute(tx.conn())
        .await?;
        tell_of(&mut tx, (property, found.home)).await?;
        tx.commit().await?;
        Ok(after)
    }

    /// Deletes an option and takes it off every page. Whoever deletes one twice is not told.
    ///
    /// # Errors
    ///
    /// `forbidden` for whoever knows the property and may not delete from it, and `conflict` for a tag. Otherwise fails if a
    /// query fails.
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
        // It goes off the pages with it.
        let gone = sqlx::query(
            "DELETE FROM property_options WHERE workspace_id = $1 AND property_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(property.0)
        .bind(option.0)
        .execute(tx.conn())
        .await?;
        if gone.rows_affected() > 0 {
            tell_of(&mut tx, (property, found.home)).await?;
        }
        tx.commit().await
    }
}

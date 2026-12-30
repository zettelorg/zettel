//! From columns to wire types. The wire types do not know sqlx, so a row is read into plain
//! columns first, and every column is checked again on its way into a type.

use anyhow::{Context as _, anyhow};
use uuid::Uuid;
use zettel_api::{PageId, SpaceKind, UserId};

use crate::DbError;

/// Pages as a statement takes several of them.
pub(crate) fn uuids(pages: &[PageId]) -> Vec<Uuid> {
    pages.iter().map(|page| page.0).collect()
}

/// Reads a column into its wire type. The schema's checks make a failure impossible unless the two
/// have drifted apart, which is a bug, so it is [`DbError::Internal`].
pub(crate) fn decode<Column, T>(column: Column) -> Result<T, DbError>
where
    T: TryFrom<Column>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    T::try_from(column)
        .with_context(|| format!("a stored value is not a {}", std::any::type_name::<T>()))
        .map_err(DbError::Internal)
}

/// Reads the two columns of `spaces` that say who a space is for.
pub(crate) fn space_kind(kind: &str, owner: Option<Uuid>) -> Result<SpaceKind, DbError> {
    match kind {
        "team" => Ok(SpaceKind::Team),
        "private" => Ok(SpaceKind::Private {
            owner: owner.map(UserId),
        }),
        _ => Err(DbError::Internal(anyhow!(
            "{kind:?} is not a kind of space"
        ))),
    }
}

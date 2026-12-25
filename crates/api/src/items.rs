//! The example `items` resource: the smallest thing that exercises the
//! database end to end (`GET`/`POST /api/items`).
//!
//! The newtypes [`ItemId`] and [`ItemName`] deliberately derive neither
//! `ToSchema` nor `TS`: on the wire they are plain strings, so the DTO fields
//! that hold them say so (`#[schema(value_type = ...)]`, `#[ts(type = ...)]`).
//! That keeps the OpenAPI components and the TypeScript exports one-to-one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

/// Database identity of an [`Item`]: a UUID, assigned by Postgres
/// (`gen_random_uuid()`). A string on the wire, never a 64-bit integer that
/// JavaScript's `number` cannot hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub Uuid);

/// A validated item name: surrounding whitespace is trimmed, and the result
/// must be 1 to [`ItemName::MAX_CHARS`] characters long.
///
/// Validation runs in `Deserialize` (via `try_from`), so a handler that
/// receives an `ItemName` never has to check it again.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ItemName(String);

/// Why a string is not a valid [`ItemName`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ItemNameError {
    #[error("item name must not be empty")]
    Empty,
    #[error("item name must be at most {max} characters", max = ItemName::MAX_CHARS)]
    TooLong,
}

impl ItemName {
    /// Upper bound, in characters (Unicode scalar values). The `items` table's
    /// CHECK constraint enforces the same bound.
    pub const MAX_CHARS: usize = 200;

    /// The validated name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ItemName {
    type Error = ItemNameError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ItemNameError::Empty);
        }
        if trimmed.chars().count() > Self::MAX_CHARS {
            return Err(ItemNameError::TooLong);
        }
        Ok(Self(trimmed.to_owned()))
    }
}

impl From<ItemName> for String {
    fn from(name: ItemName) -> Self {
        name.0
    }
}

/// A stored item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Item {
    #[schema(value_type = String, format = "uuid")]
    #[ts(type = "string")]
    pub id: ItemId,
    #[schema(value_type = String, min_length = 1, max_length = 200)]
    #[ts(type = "string")]
    pub name: ItemName,
}

/// Request body of `POST /api/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewItem {
    /// Trimmed, then 1 to 200 characters.
    #[schema(value_type = String, min_length = 1, max_length = 200)]
    #[ts(type = "string")]
    pub name: ItemName,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_name_is_trimmed() {
        let name = ItemName::try_from("  widget \n".to_owned()).unwrap();
        assert_eq!(name.as_str(), "widget");
    }

    #[test]
    fn item_name_rejects_blank_and_overlong() {
        assert_eq!(ItemName::try_from(String::new()), Err(ItemNameError::Empty));
        assert_eq!(
            ItemName::try_from(" \t ".to_owned()),
            Err(ItemNameError::Empty)
        );
        let long = "x".repeat(ItemName::MAX_CHARS + 1);
        assert_eq!(ItemName::try_from(long), Err(ItemNameError::TooLong));
        let max = "é".repeat(ItemName::MAX_CHARS);
        assert!(ItemName::try_from(max).is_ok());
    }

    #[test]
    fn new_item_deserialization_validates_the_name() {
        let ok: NewItem = serde_json::from_str(r#"{"name":" a "}"#).unwrap();
        assert_eq!(ok.name.as_str(), "a");
        let err = serde_json::from_str::<NewItem>(r#"{"name":"  "}"#).unwrap_err();
        assert!(err.to_string().contains("must not be empty"), "{err}");
    }

    #[test]
    fn item_id_is_a_json_string() {
        let id = ItemId(Uuid::nil());
        assert_eq!(
            serde_json::to_string(&id).unwrap(),
            r#""00000000-0000-0000-0000-000000000000""#
        );
    }
}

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

use crate::newtypes::wire_name;

/// Database identity of an [`Item`]: a UUID, assigned by Postgres
/// (`gen_random_uuid()`). A string on the wire, never a 64-bit integer that
/// JavaScript's `number` cannot hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub Uuid);

wire_name! {
    /// A validated item name. The `items` table's CHECK constraint enforces the same length.
    ItemName, "item name", max = 200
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
    /// Trimmed, then 1 to 200 characters, none of them a control character.
    #[schema(value_type = String, min_length = 1, max_length = 200)]
    #[ts(type = "string")]
    pub name: ItemName,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_item_deserialization_validates_the_name() {
        let ok: NewItem = serde_json::from_str(r#"{"name":" a "}"#).unwrap();
        assert_eq!(ok.name.as_str(), "a");
        let err = serde_json::from_str::<NewItem>(r#"{"name":"  "}"#).unwrap_err();
        assert!(err.to_string().contains("must not be empty"), "{err}");
    }

    /// Postgres refuses a NUL in `text`, so it has to be a bad request before it is a query.
    #[test]
    fn new_item_deserialization_refuses_a_nul_in_the_name() {
        let err = serde_json::from_str::<NewItem>(r#"{"name":"a\u0000b"}"#).unwrap_err();
        assert!(err.to_string().contains("control characters"), "{err}");
    }
}

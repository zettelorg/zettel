//! The example `items` resource: the smallest thing that exercises the
//! database end to end (`GET`/`POST /api/items`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::{wire_id, wire_name};

wire_id! {
    /// Identity of an item: a UUID, assigned by the server.
    ItemId
}

wire_name! {
    /// What an item is called: a single line. White space around it is removed.
    ItemName, "item name", max = 200
}

/// A stored item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Item {
    pub id: ItemId,
    pub name: ItemName,
}

/// Request body of `POST /api/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewItem {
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

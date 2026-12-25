//! `GET`/`POST /api/items`: the example resource backed by Postgres.
//!
//! Queries use sqlx's runtime API (`query_as`), not the compile-time-checked
//! `query!` macros, so building never needs a live database or an offline
//! query cache. The integration tests are what check the SQL.

use anyhow::Context as _;
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use uuid::Uuid;
use zettel_api::{ApiErrorBody, Item, ItemId, ItemName, NewItem};

use crate::AppState;
use crate::app_error::AppError;

/// Every stored item, oldest first.
#[utoipa::path(
    get,
    path = "/api/items",
    tag = "items",
    responses(
        (status = 200, description = "All items, oldest first", body = [Item]),
        (status = 500, description = "Unexpected server error", body = ApiErrorBody),
        (status = 503, description = "The database is unavailable", body = ApiErrorBody),
    )
)]
pub(crate) async fn list_items(State(state): State<AppState>) -> Result<Json<Vec<Item>>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM items ORDER BY position")
        .fetch_all(state.db())
        .await?;
    let items = rows
        .into_iter()
        .map(|(id, name)| item_from_row(id, name))
        .collect::<Result<_, _>>()?;
    Ok(Json(items))
}

/// Creates an item. The name is trimmed and must be 1 to 200 characters.
#[utoipa::path(
    post,
    path = "/api/items",
    tag = "items",
    request_body = NewItem,
    responses(
        (status = 201, description = "The created item", body = Item),
        (status = 400, description = "The body is not a valid `NewItem`", body = ApiErrorBody),
        (status = 500, description = "Unexpected server error", body = ApiErrorBody),
        (status = 503, description = "The database is unavailable", body = ApiErrorBody),
    )
)]
pub(crate) async fn create_item(
    State(state): State<AppState>,
    body: Result<Json<NewItem>, JsonRejection>,
) -> Result<(StatusCode, Json<Item>), AppError> {
    let Json(new) = body?;
    let (id, name): (Uuid, String) =
        sqlx::query_as("INSERT INTO items (name) VALUES ($1) RETURNING id, name")
            .bind(new.name.as_str())
            .fetch_one(state.db())
            .await?;
    Ok((StatusCode::CREATED, Json(item_from_row(id, name)?)))
}

/// Re-validates a stored name. The table's CHECK makes failure impossible
/// unless the schema and `ItemName` drift apart, which is a server bug (500).
fn item_from_row(id: Uuid, name: String) -> Result<Item, AppError> {
    let name = ItemName::try_from(name)
        .with_context(|| format!("item {id} has a name that violates ItemName"))
        .map_err(AppError::Internal)?;
    Ok(Item {
        id: ItemId(id),
        name,
    })
}

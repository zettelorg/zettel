//! `GET`/`POST /api/items`: the example resource. Its SQL is in
//! `zettel_db::items`.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use zettel_api::{ApiErrorBody, Item, NewItem};
use zettel_db::items;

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
    Ok(Json(items::list(state.db()).await?))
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
    let item = items::create(state.db(), &new.name).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

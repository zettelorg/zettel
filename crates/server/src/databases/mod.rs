//! Databases: pages whose subpages are their rows, with columns and views.

mod change;
mod columns;
mod csv;
mod manage;
mod many;
mod rows;
mod views;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{PageId, PropertyId, ViewId};

use crate::AppState;

/// `{page_id}` in the path: the page that is the database.
#[derive(Debug, Deserialize)]
pub(crate) struct DatabasePath {
    page_id: PageId,
}

/// A row of a database.
#[derive(Debug, Deserialize)]
pub(crate) struct RowPath {
    page_id: PageId,
    row_page_id: PageId,
}

/// A column of a database.
#[derive(Debug, Deserialize)]
pub(crate) struct ColumnPath {
    page_id: PageId,
    property_id: PropertyId,
}

/// A view of a database.
#[derive(Debug, Deserialize)]
pub(crate) struct ViewPath {
    page_id: PageId,
    view_id: ViewId,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::create_database))
        .routes(routes!(manage::get_database))
        .routes(routes!(manage::change_page_to_database))
        .routes(routes!(rows::search_rows))
        .routes(routes!(rows::get_row_count))
        .routes(routes!(change::create_row, many::change_rows))
        .routes(routes!(change::move_row))
        .routes(routes!(columns::add_column))
        .routes(routes!(columns::move_column, columns::remove_column))
        .routes(routes!(views::create_view))
        .routes(routes!(views::change_view, views::delete_view))
        .routes(routes!(csv::download_rows))
}

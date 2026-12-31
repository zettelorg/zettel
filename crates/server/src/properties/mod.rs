//! Properties, their options, and what pages have of them.

mod manage;
mod options;
mod values;

use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{OptionId, PropertyId};

use crate::AppState;

/// `{property_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct PropertyPath {
    property_id: PropertyId,
}

/// An option of a property.
#[derive(Debug, Deserialize)]
pub(crate) struct OptionPath {
    property_id: PropertyId,
    option_id: OptionId,
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::list_properties, manage::create_property))
        .routes(routes!(
            manage::get_property,
            manage::change_property,
            manage::delete_property
        ))
        .routes(routes!(manage::restore_property))
        .routes(routes!(options::create_option))
        .routes(routes!(options::change_option, options::delete_option))
        .routes(routes!(options::restore_option))
        .routes(routes!(
            values::list_page_properties,
            values::change_page_properties
        ))
}

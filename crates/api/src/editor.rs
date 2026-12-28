//! Who has written something, and through what.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{Person, TokenName};

/// Somebody who has edited a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Editor {
    pub person: Person,
    /// `null` for somebody at a browser, and for what was edited before this was written down.
    pub through: Option<EditedThrough>,
}

/// What has edited a page for somebody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditedThrough {
    /// A script, or the command line.
    Rest {
        /// What its owner called the API token then. `null` for a reader who may not edit the page, and if the token
        /// was gone already when the edit was stored.
        token: Option<TokenName>,
    },
    /// An AI client.
    Mcp {
        /// As for `rest`.
        token: Option<TokenName>,
    },
    /// The page was made by an import, and nobody has edited it since.
    Import,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Editor::export_all(config)
}

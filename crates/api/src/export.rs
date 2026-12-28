//! Pages as files, for people and for other programs.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;

/// What the pages of an export are written as. The archive has the files that Zettel reads back with either.
///
/// - `markdown`: for other programs, and for people who edit.
/// - `html`: to read in a browser, without any program.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Markdown,
    Html,
}
words!(ExportFormat {
    Markdown = "markdown",
    Html = "html",
});

impl ExportFormat {
    /// What the name of a page ends with.
    #[must_use]
    pub const fn ending(self) -> &'static str {
        match self {
            Self::Markdown => ".md",
            Self::Html => ".html",
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ExportFormat::export_all(config)
}

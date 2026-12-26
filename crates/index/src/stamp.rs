//! Which version of the programs wrote an index.

use serde::{Deserialize, Serialize};
use zettel_text::ANALYZER_VERSION;

use crate::schema::INDEX_FORMAT;

/// It is stored with every commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    format: u32,
    analyzer: i16,
}

impl Stamp {
    pub(crate) const OURS: Self = Self {
        format: INDEX_FORMAT,
        analyzer: ANALYZER_VERSION.get(),
    };

    pub(crate) fn written(self) -> serde_json::Result<String> {
        serde_json::to_string(&self)
    }

    pub(crate) fn read(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }
}

//! How many people read something, and who has come and gone with a change.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{ChangedPeople, SpaceName};

/// Who reads a page, or a space, as numbers: enough to notice that a program is about to write where
/// others read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Audience {
    /// The space it is in; `null` if the caller cannot open that.
    pub space: Option<SpaceName>,
    /// Everybody who can read it, the caller included. Also somebody whose account is disabled now.
    pub readers: u32,
    /// How many of `readers` are guests.
    pub guests: u32,
    /// Whether a public link shows it: then anybody who has the address reads it as well, without an account.
    /// Never for a space.
    pub is_public: bool,
}

/// What a change has done to who reads a page. A page below it with a list of its own can have others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadersChange {
    /// How many people read it before. Whoever has the address of a public link is not counted.
    pub before: u32,
    /// How many read it now.
    pub after: u32,
    /// Whoever reads it now and did not before.
    pub gained: ChangedPeople,
    /// Whoever read it before and does not now.
    pub lost: ChangedPeople,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Audience::export_all(config)?;
    ReadersChange::export_all(config)
}

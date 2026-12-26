//! Who can do what with a page.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::UnknownWord;

/// What someone may do with a page, from least to most. Each level includes the ones before it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    View,
    Comment,
    Edit,
    /// Also shares, restricts and deletes for good.
    Full,
}

impl AccessLevel {
    /// The number stored in the database, where levels are compared.
    #[must_use]
    pub const fn as_i16(self) -> i16 {
        match self {
            Self::View => 10,
            Self::Comment => 20,
            Self::Edit => 30,
            Self::Full => 40,
        }
    }
}

impl TryFrom<i16> for AccessLevel {
    type Error = UnknownWord;

    fn try_from(stored: i16) -> Result<Self, Self::Error> {
        [Self::View, Self::Comment, Self::Edit, Self::Full]
            .into_iter()
            .find(|level| level.as_i16() == stored)
            .ok_or_else(|| UnknownWord {
                what: "AccessLevel",
                word: stored.to_string(),
            })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AccessLevel::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_sorts_like_its_number() {
        let levels = [10, 20, 30, 40].map(|stored| AccessLevel::try_from(stored).unwrap());
        assert!(levels.is_sorted());
        assert_eq!(levels.map(AccessLevel::as_i16), [10, 20, 30, 40]);
        for unknown in [0, 15, 50, -10] {
            assert!(AccessLevel::try_from(unknown).is_err(), "{unknown}");
        }
    }
}

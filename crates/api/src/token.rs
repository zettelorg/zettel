//! API tokens: access to one workspace for a program, in one member's name.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{ApiTokenId, ApiTokenSecret, Timestamp, TokenName};

/// What a token may do, from least to most, within what its owner may do.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum TokenScope {
    Read,
    /// Makes and changes pages, moves them and puts them in the trash.
    Write,
    /// Also shares pages and spaces, and deletes them for good.
    Full,
    /// Also manages the workspace.
    Admin,
}

words! { TokenScope { Read = "read", Write = "write", Full = "full", Admin = "admin" } }

/// How long a token stays valid. Every token expires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TokenLifetime {
    /// 7 days.
    Week,
    /// 30 days.
    Month,
    /// 90 days.
    Quarter,
    /// 365 days.
    Year,
}

impl TokenLifetime {
    #[must_use]
    pub const fn days(self) -> u16 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
            Self::Year => 365,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ApiToken {
    pub id: ApiTokenId,
    pub name: TokenName,
    pub scope: TokenScope,
    /// The end of the secret, to tell tokens apart.
    pub last_four: String,
    pub created_at: Timestamp,
    pub last_used_at: Option<Timestamp>,
    pub expires_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewApiToken {
    pub name: TokenName,
    pub scope: TokenScope,
    pub lifetime: TokenLifetime,
}

/// The only answer that ever holds the secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedApiToken {
    pub token: ApiToken,
    pub secret: ApiTokenSecret,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewApiToken::export_all(config)?;
    CreatedApiToken::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_are_ordered_by_what_they_allow() {
        assert!(TokenScope::Read < TokenScope::Write);
        assert!(TokenScope::Write < TokenScope::Full);
        assert!(TokenScope::Full < TokenScope::Admin);
    }
}

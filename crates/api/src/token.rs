//! API tokens: access to one workspace for a program, in one member's name.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{ApiTokenId, ApiTokenSecret, Person, SpaceId, Timestamp, TokenName, WorkspaceSummary};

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

/// Where a token may go. Chosen when it is made, and never changed.
///
/// A program that reads everything and writes somewhere can carry a private page to where other
/// people read it. One for a single space cannot: whoever reads what it writes can also read
/// everything it reads.
///
/// A field that does not belong to the kind is refused: whoever names a space next to `workspace`
/// must not get a token for everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenReach {
    /// This space only, without its restricted pages. The token ends with the space.
    Space { space_id: SpaceId },
    /// Everything that its owner can reach.
    Workspace { mcp: McpWrites },
}

impl TokenReach {
    /// Whether a token with `scope` can have this reach. Sharing changes who reads the pages of a
    /// space, and managing is not about pages, so neither fits into one. And whoever agrees to
    /// writing has to ask for it.
    #[must_use]
    pub fn fits(self, scope: TokenScope) -> bool {
        match (self, scope) {
            (Self::Space { .. }, TokenScope::Read | TokenScope::Write)
            | (
                Self::Workspace {
                    mcp: McpWrites::Allowed,
                },
                TokenScope::Write | TokenScope::Full | TokenScope::Admin,
            )
            | (
                Self::Workspace {
                    mcp: McpWrites::Refused,
                },
                TokenScope::Read | TokenScope::Write | TokenScope::Full | TokenScope::Admin,
            ) => true,
            (Self::Space { .. }, TokenScope::Full | TokenScope::Admin)
            | (
                Self::Workspace {
                    mcp: McpWrites::Allowed,
                },
                TokenScope::Read,
            ) => false,
        }
    }
}

/// What an AI client may do with a token for the whole workspace. `refused`: it only reads, whatever
/// the scope. `allowed`: it writes wherever the token's owner may, which they agreed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum McpWrites {
    Refused,
    Allowed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ApiToken {
    pub id: ApiTokenId,
    pub name: TokenName,
    pub scope: TokenScope,
    pub reach: TokenReach,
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
    pub reach: TokenReach,
    pub lifetime: TokenLifetime,
}

/// The only answer that ever holds the secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedApiToken {
    pub token: ApiToken,
    pub secret: ApiTokenSecret,
}

/// The API token that a request came with, for a program that wants to know what it may do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CurrentToken {
    pub token: ApiToken,
    pub workspace: WorkspaceSummary,
    /// In whose name the program acts.
    pub user: Person,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewApiToken::export_all(config)?;
    CreatedApiToken::export_all(config)?;
    CurrentToken::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reach_fits_the_scopes_that_make_sense_with_it() {
        let space_id = SpaceId::generate();
        let workspace = |mcp| TokenReach::Workspace { mcp };
        for (reach, fitting) in [
            (TokenReach::Space { space_id }, "read write"),
            (workspace(McpWrites::Allowed), "write full admin"),
            (workspace(McpWrites::Refused), "read write full admin"),
        ] {
            let fits: Vec<_> = TokenScope::ALL
                .iter()
                .filter(|scope| reach.fits(**scope))
                .map(|scope| scope.as_str())
                .collect();
            assert_eq!(fits.join(" "), fitting, "{reach:?}");
        }
    }

    #[test]
    fn a_new_token_has_to_say_where_it_may_go() {
        let new = |reach| {
            serde_json::from_value::<NewApiToken>(serde_json::json!({
                "name": "Backup", "scope": "read", "lifetime": "week", "reach": reach,
            }))
        };
        let everywhere = new(serde_json::json!({ "kind": "workspace", "mcp": "refused" }));
        let mcp = McpWrites::Refused;
        assert_eq!(everywhere.unwrap().reach, TokenReach::Workspace { mcp });
        for unclear in [
            serde_json::json!(null),
            serde_json::json!({ "kind": "workspace" }),
            serde_json::json!({ "kind": "space" }),
            // Somebody who names a space means that space, whatever else they say.
            serde_json::json!({ "kind": "workspace", "mcp": "allowed", "space_id": SpaceId::generate() }),
            serde_json::json!({ "kind": "space", "space_id": SpaceId::generate(), "mcp": "allowed" }),
        ] {
            assert!(new(unclear.clone()).is_err(), "{unclear}");
        }
    }

    #[test]
    fn scopes_are_ordered_by_what_they_allow() {
        assert!(TokenScope::Read < TokenScope::Write);
        assert!(TokenScope::Write < TokenScope::Full);
        assert!(TokenScope::Full < TokenScope::Admin);
    }
}

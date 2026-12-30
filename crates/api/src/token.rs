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
/// A field that does not belong to the kind is refused: whoever names a space next to `workspace`
/// must not get a token for everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenReach {
    /// This space only, without its restricted pages. The token ends with the space.
    Space { space_id: SpaceId },
    /// Everything that its owner can reach. The scope alone says what the token may do there.
    Workspace {
        /// Says nothing any more, and will go: leave it out. An answer has `allowed` here, for older programs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        mcp: Option<McpWrites>,
    },
}

impl TokenReach {
    /// The whole workspace, as every answer says it: an older `ztl` cannot read one without `mcp`.
    pub const EVERYWHERE: Self = Self::Workspace {
        mcp: Some(McpWrites::Allowed),
    };

    /// Whether a token with `scope` can have this reach. Sharing changes who reads the pages of a
    /// space, and managing is not about pages, so neither fits into one.
    #[must_use]
    pub fn fits(self, scope: TokenScope) -> bool {
        match (self, scope) {
            (Self::Space { .. }, TokenScope::Read | TokenScope::Write)
            | (Self::Workspace { .. }, _) => true,
            (Self::Space { .. }, TokenScope::Full | TokenScope::Admin) => false,
        }
    }
}

/// What used to be said about AI clients beside the whole workspace. Both words are read, and neither changes
/// anything.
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
        for (reach, fitting) in [
            (TokenReach::Space { space_id }, "read write"),
            (TokenReach::EVERYWHERE, "read write full admin"),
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
        for (reach, mcp) in [
            (serde_json::json!({ "kind": "workspace" }), None),
            // An older program still says one of these.
            (
                serde_json::json!({ "kind": "workspace", "mcp": "refused" }),
                Some(McpWrites::Refused),
            ),
            (
                serde_json::json!({ "kind": "workspace", "mcp": "allowed" }),
                Some(McpWrites::Allowed),
            ),
        ] {
            assert_eq!(new(reach).unwrap().reach, TokenReach::Workspace { mcp });
        }
        for unclear in [
            serde_json::json!(null),
            serde_json::json!({ "kind": "space" }),
            // Somebody who names a space means that space, whatever else they say.
            serde_json::json!({ "kind": "workspace", "space_id": SpaceId::generate() }),
            serde_json::json!({ "kind": "workspace", "mcp": "allowed", "space_id": SpaceId::generate() }),
            serde_json::json!({ "kind": "space", "space_id": SpaceId::generate(), "mcp": "allowed" }),
        ] {
            assert!(new(unclear.clone()).is_err(), "{unclear}");
        }
    }

    #[test]
    fn an_answer_says_what_an_older_program_cannot_do_without() {
        let said = serde_json::to_value(TokenReach::EVERYWHERE).unwrap();
        assert_eq!(
            said,
            serde_json::json!({ "kind": "workspace", "mcp": "allowed" })
        );
    }

    #[test]
    fn scopes_are_ordered_by_what_they_allow() {
        assert!(TokenScope::Read < TokenScope::Write);
        assert!(TokenScope::Write < TokenScope::Full);
        assert!(TokenScope::Full < TokenScope::Admin);
    }
}

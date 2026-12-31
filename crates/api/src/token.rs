//! API tokens: access to one workspace for a program, in one member's name.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::openapi::{Deprecated, RefOr, Schema};
use utoipa::{PartialSchema as _, ToSchema};

use crate::parts::wire_list;
use crate::words::words;
use crate::{
    ApiTokenId, ApiTokenSecret, Person, SpaceId, Timestamp, TokenName, TokenVia, WorkspaceSummary,
};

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
// By the document, as in every request. `a_space_beside_the_whole_workspace_is_refused` in the tests of the server holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TokenReach {
    /// This space only, without its restricted pages. The token ends with the space.
    Space { space_id: SpaceId },
    /// Everything that its owner can reach. The scope says what a new token may do there.
    Workspace {
        /// Leave it out of a request: a token for AI clients that only read has the scope `read`. An answer always has it, and
        /// has `refused` for a token with which AI clients only read although its scope is more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(schema_with = no_longer_said)]
        #[ts(optional)]
        mcp: Option<McpWrites>,
    },
}

impl TokenReach {
    /// The whole workspace, as every answer says it: an older `ztl` cannot read one without `mcp`.
    pub const EVERYWHERE: Self = Self::Workspace {
        mcp: Some(McpWrites::Allowed),
    };

    /// Whether a new token with `scope` can have this reach. Sharing changes who reads the pages of a
    /// space, and managing is not about pages, so neither fits into one. And whoever asks that AI clients only read
    /// must not get a token with which they write.
    #[must_use]
    pub fn fits(self, scope: TokenScope) -> bool {
        match (self, scope) {
            (Self::Space { .. }, TokenScope::Read | TokenScope::Write)
            | (
                Self::Workspace {
                    mcp: Some(McpWrites::Refused),
                },
                TokenScope::Read,
            )
            | (
                Self::Workspace {
                    mcp: None | Some(McpWrites::Allowed),
                },
                _,
            ) => true,
            (Self::Space { .. }, TokenScope::Full | TokenScope::Admin)
            | (
                Self::Workspace {
                    mcp: Some(McpWrites::Refused),
                },
                TokenScope::Write | TokenScope::Full | TokenScope::Admin,
            ) => false,
        }
    }

    /// What a token with this reach and `scope` may do for a program that came by `via`. This is the one place that says
    /// what [`McpWrites::Refused`] comes to.
    #[must_use]
    pub fn power(self, scope: TokenScope, via: TokenVia) -> TokenPower {
        match (self, via) {
            (
                Self::Workspace {
                    mcp: Some(McpWrites::Refused),
                },
                TokenVia::Mcp,
            ) => TokenPower::HeldToReading,
            (Self::Space { .. } | Self::Workspace { .. }, TokenVia::Rest | TokenVia::Mcp) => {
                TokenPower::OfScope(scope)
            }
        }
    }
}

/// The schema of [`TokenReach::Workspace`]'s `mcp`: the words of [`McpWrites`], for older programs alone. It has them itself,
/// because a reference in the document cannot be marked as deprecated.
fn no_longer_said() -> RefOr<Schema> {
    let mut words = McpWrites::schema();
    if let RefOr::T(Schema::Object(words)) = &mut words {
        words.deprecated = Some(Deprecated::True);
        words.description = Some(
            "Leave it out of a request: a token for AI clients that only read has the scope `read`. An answer always has it, \
             and has `refused` for a token with which AI clients only read although its scope is more."
                .to_owned(),
        );
    }
    words
}

/// What a program may do with its token, on the way that it came. It is in no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenPower {
    /// What the scope says.
    OfScope(TokenScope),
    /// Reading alone, although the scope is more: see [`McpWrites::Refused`].
    HeldToReading,
}

impl TokenPower {
    /// The scope that it comes to.
    #[must_use]
    pub const fn scope(self) -> TokenScope {
        match self {
            Self::OfScope(scope) => scope,
            Self::HeldToReading => TokenScope::Read,
        }
    }
}

/// Whether AI clients may do with a token for the whole workspace what its scope says. `refused`: they only read. The token was
/// made when its owner was asked about that, and they did not agree. No new token with a scope above `read` can have it.
/// `allowed`: the scope alone counts.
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

wire_list! {
    /// The API tokens of the caller in a workspace, newest first.
    ApiTokenList of ApiToken, whole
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
    ApiTokenList::export_all(config)?;
    NewApiToken::export_all(config)?;
    CreatedApiToken::export_all(config)?;
    CurrentToken::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: TokenReach = TokenReach::Workspace {
        mcp: Some(McpWrites::Refused),
    };

    #[test]
    fn a_reach_fits_the_scopes_that_make_sense_with_it() {
        let space_id = SpaceId::generate();
        for (reach, fitting) in [
            (TokenReach::Space { space_id }, "read write"),
            (TokenReach::EVERYWHERE, "read write full admin"),
            (TokenReach::Workspace { mcp: None }, "read write full admin"),
            (HELD, "read"),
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
    fn only_a_token_that_was_refused_does_less_over_mcp_than_its_scope() {
        let space_id = SpaceId::generate();
        for scope in TokenScope::ALL.iter().copied() {
            let full = TokenPower::OfScope(scope);
            for reach in [
                TokenReach::Space { space_id },
                TokenReach::EVERYWHERE,
                TokenReach::Workspace { mcp: None },
            ] {
                for via in [TokenVia::Rest, TokenVia::Mcp] {
                    assert_eq!(reach.power(scope, via), full, "{reach:?} {via:?}");
                }
            }
            assert_eq!(HELD.power(scope, TokenVia::Rest), full);
            let held = HELD.power(scope, TokenVia::Mcp);
            assert_eq!(held, TokenPower::HeldToReading);
            assert_eq!(held.scope(), TokenScope::Read);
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

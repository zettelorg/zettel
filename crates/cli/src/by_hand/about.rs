//! What a token may do, in words.

use zettel_api::{CurrentToken, McpWrites, TokenReach, TokenScope};

use crate::value::Json;

/// Name and value of each thing to know about a token.
pub(super) fn token(current: &CurrentToken) -> Vec<(String, Json)> {
    let CurrentToken {
        token,
        workspace,
        user,
    } = current;
    let workspace = format!("{} ({})", workspace.name.as_str(), workspace.slug.as_str());
    let expires = serde_json::to_value(token.expires_at).ok();
    // `2027-01-01T10:00:00.000000Z`, as the server writes every time.
    let expires = expires.as_ref().and_then(|time| time.as_str());
    let expires = expires.and_then(|time| Some((time.get(..10)?, time.get(11..16)?)));
    let expires = expires.map(|(day, time)| format!("{day} {time} UTC"));
    [
        ("name", token.name.as_str()),
        ("of", user.display_name.as_str()),
        ("workspace", &workspace),
        ("scope", token.scope.as_str()),
        ("reach", &reach(token.reach)),
        ("over MCP", over_mcp(token.scope, token.reach)),
        ("expires", expires.as_deref().unwrap_or("unknown")),
    ]
    .map(|(name, value)| (name.to_owned(), Json::Text(value.to_owned())))
    .to_vec()
}

/// Where it may go.
pub(super) fn reach(reach: TokenReach) -> String {
    match reach {
        TokenReach::Space { space_id } => {
            format!("one space without its restricted pages, {}", space_id.0)
        }
        TokenReach::Workspace { .. } => "everything that its owner can open".to_owned(),
    }
}

/// What an AI client may do with it.
pub(super) fn over_mcp(scope: TokenScope, reach: TokenReach) -> &'static str {
    match (scope, reach) {
        (TokenScope::Read, TokenReach::Space { .. } | TokenReach::Workspace { .. })
        | (
            TokenScope::Write | TokenScope::Full | TokenScope::Admin,
            TokenReach::Workspace {
                mcp: McpWrites::Refused,
            },
        ) => "it only reads",
        (
            TokenScope::Write | TokenScope::Full | TokenScope::Admin,
            TokenReach::Space { .. }
            | TokenReach::Workspace {
                mcp: McpWrites::Allowed,
            },
        ) => "it reads and writes",
    }
}

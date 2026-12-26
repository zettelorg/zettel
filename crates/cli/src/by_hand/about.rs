//! What a token may do, in words. It may do less than they say: whatever its scope is, it never does more
//! than its owner may at that moment.

use zettel_api::{CurrentToken, McpWrites, TokenReach, TokenScope};

use crate::value::Json;

/// Name and value of each thing to know about a token.
pub(super) fn token(current: &CurrentToken) -> Vec<(String, Json)> {
    let CurrentToken {
        token, workspace, ..
    } = current;
    let workspace = format!("{} ({})", workspace.name.as_str(), workspace.slug.as_str());
    let expires = serde_json::to_value(token.expires_at).ok();
    // `2027-01-01T10:00:00.000000Z`, as the server writes every time.
    let expires = expires.as_ref().and_then(|time| time.as_str());
    let expires = expires.and_then(|time| Some((time.get(..10)?, time.get(11..16)?)));
    let expires = expires.map(|(day, time)| format!("{day} {time} UTC"));
    [
        ("name", token.name.as_str()),
        ("of", &owner(current)),
        ("workspace", &workspace),
        ("scope", token.scope.as_str()),
        ("may at most", may(token.scope)),
        ("over MCP at most", over_mcp(token.scope, token.reach)),
        ("where", &reach(token.reach)),
        ("expires", expires.as_deref().unwrap_or("unknown")),
    ]
    .map(|(name, value)| (name.to_owned(), Json::Text(value.to_owned())))
    .to_vec()
}

/// The same in one line, for the log of an AI client.
pub(super) fn line(current: &CurrentToken) -> String {
    let CurrentToken {
        token, workspace, ..
    } = current;
    format!(
        "the token {} of {}, workspace {}, scope {}. Over MCP it may at most {}, where its owner may do \
         that. Where: {}",
        token.name.as_str(),
        owner(current),
        workspace.slug.as_str(),
        token.scope.as_str(),
        over_mcp(token.scope, token.reach),
        reach(token.reach)
    )
}

/// The same for a question about two tokens: which one this is, and how far it goes.
pub(super) fn short(current: &CurrentToken) -> String {
    let token = &current.token;
    format!(
        "{} of {}, which may at most {}, over MCP at most {}. Where: {}",
        token.name.as_str(),
        owner(current),
        may(token.scope),
        over_mcp(token.scope, token.reach),
        reach(token.reach)
    )
}

/// Whose it is, with the role they have now. It may have been another one when the token was made.
fn owner(current: &CurrentToken) -> String {
    let (name, role) = (&current.user.display_name, current.workspace.role);
    format!("{}, now {}", name.as_str(), role.as_str())
}

fn reach(reach: TokenReach) -> String {
    match reach {
        TokenReach::Space { space_id } => {
            format!("one space without its restricted pages, {}", space_id.0)
        }
        TokenReach::Workspace { .. } => "whatever its owner can open".to_owned(),
    }
}

fn may(scope: TokenScope) -> &'static str {
    match scope {
        TokenScope::Read => "read",
        TokenScope::Write => "read and write",
        TokenScope::Full => "read, write, share and delete for good",
        TokenScope::Admin => "read, write, share, delete for good and manage the workspace",
    }
}

fn over_mcp(scope: TokenScope, reach: TokenReach) -> &'static str {
    match reach {
        TokenReach::Space { .. }
        | TokenReach::Workspace {
            mcp: McpWrites::Allowed,
        } => may(scope),
        TokenReach::Workspace {
            mcp: McpWrites::Refused,
        } => may(TokenScope::Read),
    }
}

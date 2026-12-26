//! Into a workspace, and through the gate of a route.

use std::marker::PhantomData;

use axum::extract::{FromRequestParts, Path};
use axum::http::Method;
use axum::http::request::Parts;
use serde::Deserialize;
use zettel_api::{ApiErrorCode, TokenScope, WorkspaceId, WorkspaceRole};
use zettel_db::{Credential, Principal, Refusal, Scope};

use super::principal::principal;
use crate::AppState;
use crate::app_error::AppError;

/// A member who passed the gate `G`. The workspace is the `{workspace_id}` in the path.
///
/// Refuses in this order: 401 without a valid credential; 404 for a workspace that does not exist
/// or that the caller is not in, always with the same body; 403 for a role or a token that is not
/// enough. List it before anything else that can fail, so that nobody learns more than that.
#[derive(Debug)]
pub(crate) struct Scoped<G>(pub(crate) Scope, pub(crate) PhantomData<G>);

/// What a route asks of a member.
pub(crate) trait Gate {
    const MIN_ROLE: WorkspaceRole;
    const TOKENS: TokenRule;
}

/// Which API tokens may use a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenRule {
    /// `read` for GET, `write` for everything else.
    ByMethod,
    Admin,
    /// None: this needs a person at a browser.
    Never,
}

macro_rules! gates {
    ($($(#[$meta:meta])* $name:ident = $role:ident, $tokens:ident;)+) => {
        $(
            $(#[$meta])*
            #[derive(Debug)]
            pub(crate) struct $name;

            impl Gate for $name {
                const MIN_ROLE: WorkspaceRole = WorkspaceRole::$role;
                const TOKENS: TokenRule = TokenRule::$tokens;
            }
        )+
    };
}

gates! {
    /// Everyone in the workspace, guests included.
    AnyMember = Guest, ByMethod;
    /// Everyone, but at a browser.
    AnyMemberSession = Guest, Never;
    /// Everyone but guests.
    FullMember = Member, ByMethod;
    /// Everyone but guests, at a browser.
    FullMemberSession = Member, Never;
    /// Admins and owners.
    WorkspaceAdmin = Admin, Admin;
    /// Admins and owners, at a browser.
    WorkspaceAdminSession = Admin, Never;
    /// Owners, at a browser.
    WorkspaceOwnerSession = Owner, Never;
}

/// Only this parameter; a route may have more.
#[derive(Deserialize)]
struct InWorkspace {
    workspace_id: WorkspaceId,
}

impl<G: Gate> FromRequestParts<AppState> for Scoped<G> {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let caller = principal(parts, state)
            .await?
            .ok_or_else(AppError::unauthenticated)?;
        // Something that is no id names no workspace.
        let Ok(Path(InWorkspace { workspace_id })) = Path::from_request_parts(parts, state).await
        else {
            return Err(Refusal::NO_WORKSPACE.into());
        };
        let scope = state.db().enter(&caller, workspace_id).await?;
        if scope.role() < G::MIN_ROLE {
            return Err(Refusal::ROLE_TOO_LOW.into());
        }
        if !token_may(G::TOKENS, &parts.method, &caller) {
            return Err(AppError::refused(
                ApiErrorCode::Forbidden,
                "this API token does not allow this",
            ));
        }
        Ok(Self(scope, PhantomData))
    }
}

/// Whether the credential of `caller` passes `rule`. A session always does.
fn token_may(rule: TokenRule, method: &Method, caller: &Principal) -> bool {
    let scope = match caller.credential() {
        Credential::Session { .. } => return true,
        Credential::Token { scope, .. } => *scope,
    };
    let needed = match rule {
        TokenRule::ByMethod if matches!(*method, Method::GET | Method::HEAD) => TokenScope::Read,
        TokenRule::ByMethod => TokenScope::Write,
        TokenRule::Admin => TokenScope::Admin,
        TokenRule::Never => return false,
    };
    scope >= needed
}

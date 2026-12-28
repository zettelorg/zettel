//! Into a workspace, and through the gate of a route.

use std::marker::PhantomData;

use axum::extract::{FromRequestParts, MatchedPath, Path};
use axum::http::Method;
use axum::http::request::Parts;
use serde::Deserialize;
use zettel_api::{ApiErrorCode, TokenScope, TokenVia, WorkspaceId, WorkspaceRole};
use zettel_db::{Authority, Credential, DbError, Principal, Reach, Refusal, Scope};
use zettel_ops::Effect;
use zettel_tools::Approval;

use super::principal::principal;
use crate::app_error::AppError;
use crate::openapi::operation;
use crate::{AppState, activity, http, mcp};

/// A member who passed the gate `G`. The workspace is the `{workspace_id}` in the path.
///
/// Refuses in this order: 401 without a valid credential; 404 for a workspace that does not exist
/// or that the caller is not in, always with the same body; 403 for a role or a token that is not
/// enough. List it before anything else that can fail, so that nobody learns more than that.
///
/// It also refuses an API token for one space, and the assistant of the server. A route for those takes
/// [`PageScoped`].
#[derive(Debug)]
pub(crate) struct Scoped<G>(pub(crate) Scope, pub(crate) PhantomData<G>);

/// The same for a route that an API token for one space may use, which the document says with
/// `x-in-space`. The assistant passes where such a token passes that only reads, and nowhere else.
///
/// Whatever its handler knows about pages and spaces has to come through `readable_cte!`, which leaves
/// out what is outside of the space, and it says nothing about the rest of the workspace. If you are
/// not sure, take [`Scoped`].
#[derive(Debug)]
pub(crate) struct PageScoped<G>(pub(crate) Scope, pub(crate) PhantomData<G>);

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
    /// Every one that gets into the workspace: for a POST that only asks.
    Read,
    /// For what a token that only writes must not do: share, or delete for good.
    Full,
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
    /// Everyone, for a POST that only asks. The document says `x-effect: read`.
    AnyMemberAsking = Guest, Read;
    /// Everyone, for what takes full access to a page.
    AnyMemberWithFull = Guest, Full;
    /// Everyone, but at a browser.
    AnyMemberSession = Guest, Never;
    /// Everyone but guests.
    FullMember = Member, ByMethod;
    /// Everyone but guests, for what takes full access to a page or a space.
    FullMemberWithFull = Member, Full;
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
        let scope = enter::<G>(parts, state, OneSpace::IsNotEnough).await?;
        Ok(Self(scope, PhantomData))
    }
}

impl<G: Gate> FromRequestParts<AppState> for PageScoped<G> {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let scope = enter::<G>(parts, state, OneSpace::IsEnough).await?;
        Ok(Self(scope, PhantomData))
    }
}

/// Whether a token for one space may use a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OneSpace {
    IsEnough,
    IsNotEnough,
}

/// Into the workspace in the path, and through the gate `G`. What a program is let in for is counted and
/// written down, unless it only reads. So is what it is not let in for: its owner wants to see that most.
async fn enter<G: Gate>(
    parts: &mut Parts,
    state: &AppState,
    one_space: OneSpace,
) -> Result<Scope, AppError> {
    let caller = principal(parts, state)
        .await?
        .ok_or(Refusal::SIGN_IN_FIRST)?;
    // The routes of the assistant are a list, and it holds here as well as in front of every route.
    if let Credential::Assistant { .. } = caller.credential() {
        http::on_its_list(&parts.method, &parts.extensions)?;
    }
    // Something that is no id names no workspace.
    let Ok(Path(InWorkspace { workspace_id })) = Path::from_request_parts(parts, state).await
    else {
        return Err(Refusal::NO_WORKSPACE.into());
    };
    let scope = state.db().enter(&caller, workspace_id).await?;
    let approval = parts.extensions.get::<Approval>();
    let standing = match approval {
        Some(approval) if approval.is_in_vain() => Standing::InVain,
        Some(_) | None => Standing::Open,
    };
    if let Err(refusal) = pass::<G>(&scope, &parts.method, one_space, standing) {
        return Err(not_let_in(&caller, &scope, parts, state, refusal.into()).await);
    }
    if let Err(error) = count_change(&caller, parts, state) {
        return Err(not_let_in(&caller, &scope, parts, state, error).await);
    }
    let scope = activity::begin(scope, parts, state).await?;
    Ok(match parts.extensions.get::<Approval>() {
        Some(approval) => mcp::asking(scope, approval),
        None => scope,
    })
}

/// Writes down that a program is not let in, and returns why. A change that it has made before, with the same
/// request, is none that it was refused: that one may have taken away what it would need now.
async fn not_let_in(
    caller: &Principal,
    scope: &Scope,
    parts: &mut Parts,
    state: &AppState,
    error: AppError,
) -> AppError {
    let code = match &error {
        AppError::Database(DbError::Refused(refusal)) => refusal.code,
        AppError::RateLimited { .. } => ApiErrorCode::RateLimited,
        AppError::Database(
            DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Constraint { .. }
            | DbError::Internal(_),
        )
        | AppError::BadRequest { .. }
        | AppError::PageBusy
        | AppError::SearchUnavailable(_)
        | AppError::Within { .. }
        | AppError::Internal(_) => return error,
    };
    if let Ok(Some(_)) = state.db().done_already(caller).await {
        return Refusal::DONE_ALREADY.into();
    }
    activity::refused(scope, parts, state, code).await;
    error
}

/// What the endpoint for AI clients knows of a call before the gate does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Open,
    /// The tool that was called takes more than the token of this caller, whatever the route takes: it
    /// agrees that other people read a page afterwards, which the route asks about only where that happens.
    InVain,
}

/// Whether somebody who is in the workspace gets through the gate `G`: by their role, by what their
/// credential may do, and by where it may go.
fn pass<G: Gate>(
    scope: &Scope,
    method: &Method,
    one_space: OneSpace,
    standing: Standing,
) -> Result<(), Refusal> {
    scope.require(G::MIN_ROLE)?;
    if standing == Standing::InVain {
        return Err(Refusal::TOKEN_TOO_WEAK);
    }
    if !goes_far_enough(scope.authority(), G::TOKENS, method) {
        return Err(scope.authority().too_weak());
    }
    match (one_space, held_back(scope.reach())) {
        (OneSpace::IsNotEnough, Some(refusal)) => Err(refusal),
        (OneSpace::IsEnough, Some(_)) | (OneSpace::IsEnough | OneSpace::IsNotEnough, None) => {
            Ok(())
        }
    }
}

/// What a caller is told who does not go everywhere, on a route that is about the whole workspace.
fn held_back(reach: Reach) -> Option<Refusal> {
    match reach {
        Reach::Workspace => None,
        Reach::Space(_) => Some(Refusal::CONFINED),
        Reach::OpenToAssistant => Some(Refusal::ASSISTANT_ONLY_READS),
    }
}

/// Counts what somebody is about to change, if there is a limit for that: for AI clients, whatever it is, and for
/// everybody, who may do what. Reading is free, also by a `POST` that only asks.
fn count_change(caller: &Principal, parts: &Parts, state: &AppState) -> Result<(), AppError> {
    let route = parts.extensions.get::<MatchedPath>();
    let route = route.map_or("", MatchedPath::as_str);
    let operation = operation(&parts.method, route)?;
    let effect = operation.map(|operation| operation.effect);
    if effect == Some(Effect::Share) {
        state.limits().share(caller.user_id())?;
    }
    if let Credential::Token {
        id,
        via: TokenVia::Mcp,
        ..
    } = caller.credential()
        && effect != Some(Effect::Read)
    {
        state.limits().change_by_ai(*id)?;
    }
    Ok(())
}

/// Whether a credential passes `rule`. A session always does, and the assistant where a token does that
/// only reads.
fn goes_far_enough(authority: Authority, rule: TokenRule, method: &Method) -> bool {
    let scope = match authority {
        Authority::Session => return true,
        Authority::Token(scope) => scope,
        Authority::Assistant => TokenScope::Read,
    };
    let needed = match rule {
        TokenRule::Read => TokenScope::Read,
        TokenRule::ByMethod if matches!(*method, Method::GET | Method::HEAD) => TokenScope::Read,
        TokenRule::ByMethod => TokenScope::Write,
        TokenRule::Full => TokenScope::Full,
        TokenRule::Admin => TokenScope::Admin,
        TokenRule::Never => return false,
    };
    scope >= needed
}

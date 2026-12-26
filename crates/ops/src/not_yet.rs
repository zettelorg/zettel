//! Routes from before the rules.

use crate::effect::Effect;
use crate::problem::Broken;

/// Each may break the rules about its name, its summary and its effect, and no others. The effect is
/// what the route does, and counts until it says so itself. The list can only get shorter:
/// [`outdated`](crate::outdated) finds a route that keeps the rules.
pub(crate) const NOT_YET: &[(&str, Effect)] = &[
    ("DELETE /api/auth/connect", Effect::Change),
    ("DELETE /api/me/sessions", Effect::Change),
    ("DELETE /api/me/sessions/{session_id}", Effect::Change),
    ("DELETE /api/me/sign-in/{provider}", Effect::Change),
    ("DELETE /api/workspaces/{workspace_id}", Effect::Destroy),
    (
        "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
        Effect::Destroy,
    ),
    (
        "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
        Effect::Share,
    ),
    (
        "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}",
        Effect::Share,
    ),
    (
        "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
        Effect::Share,
    ),
    (
        "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}",
        Effect::Share,
    ),
    ("GET /api/admin/audit", Effect::Read),
    ("GET /api/admin/sso", Effect::Read),
    ("GET /api/admin/users", Effect::Read),
    ("GET /api/auth/connect", Effect::Read),
    ("GET /api/auth/methods", Effect::Read),
    ("GET /api/auth/sso/{provider}/callback", Effect::Read),
    ("GET /api/health", Effect::Read),
    ("GET /api/info", Effect::Read),
    ("GET /api/me/sessions", Effect::Read),
    ("GET /api/me/sign-in", Effect::Read),
    ("GET /api/ready", Effect::Read),
    ("GET /api/session", Effect::Read),
    ("GET /api/workspaces/{workspace_id}", Effect::Read),
    ("GET /api/workspaces/{workspace_id}/audit", Effect::Read),
    ("GET /api/workspaces/{workspace_id}/groups", Effect::Read),
    ("GET /api/workspaces/{workspace_id}/invites", Effect::Read),
    ("GET /api/workspaces/{workspace_id}/members", Effect::Read),
    ("GET /api/workspaces/{workspace_id}/tokens", Effect::Read),
    ("PATCH /api/admin/users/{user_id}", Effect::Share),
    ("PATCH /api/me", Effect::Change),
    ("PATCH /api/workspaces/{workspace_id}", Effect::Change),
    (
        "PATCH /api/workspaces/{workspace_id}/groups/{group_id}",
        Effect::Change,
    ),
    (
        "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
        Effect::Share,
    ),
    ("POST /api/admin/users/{user_id}/reset-link", Effect::Share),
    ("POST /api/auth/connect", Effect::Change),
    ("POST /api/auth/invites/accept", Effect::Share),
    ("POST /api/auth/invites/preview", Effect::Read),
    ("POST /api/auth/login", Effect::Change),
    ("POST /api/auth/logout", Effect::Change),
    ("POST /api/auth/password-reset", Effect::Change),
    ("POST /api/auth/sso/{provider}/logout", Effect::Change),
    ("POST /api/auth/sso/{provider}/start", Effect::Change),
    ("POST /api/setup", Effect::Add),
    ("POST /api/workspaces", Effect::Add),
    ("POST /api/workspaces/{workspace_id}/groups", Effect::Add),
    ("POST /api/workspaces/{workspace_id}/invites", Effect::Share),
    (
        "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link",
        Effect::Share,
    ),
    ("POST /api/workspaces/{workspace_id}/tokens", Effect::Share),
    ("PUT /api/me/password", Effect::Change),
    (
        "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
        Effect::Share,
    ),
];

pub(crate) fn effect(route: &str) -> Option<Effect> {
    let mut listed = NOT_YET.iter();
    listed.find_map(|(name, effect)| (*name == route).then_some(*effect))
}

/// Whether `broken` is something that a listed route may still do.
pub(crate) fn excuses(route: &str, broken: &Broken) -> bool {
    effect(route).is_some() && matches!(broken, Broken::Name | Broken::Summary | Broken::NoEffect)
}

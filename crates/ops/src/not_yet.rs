//! Routes from before the rules.

use crate::effect::Effect;
use crate::problem::Broken;

/// A route that may still break some rules.
#[derive(Debug)]
pub(crate) struct NotYet {
    /// `GET /api/health`
    pub(crate) route: &'static str,
    lacks: Lacks,
}

#[derive(Debug, Clone, Copy)]
enum Lacks {
    /// Its name, its summary or its effect. This is the effect until the route says it itself.
    Words(Effect),
    /// `x-token: full`, a scope that does not exist yet.
    FullScope,
}

/// The list can only get shorter: [`outdated`](crate::outdated) finds a route that keeps the rules.
pub(crate) const NOT_YET: &[NotYet] = &[
    words("DELETE /api/auth/connect", Effect::Change),
    words("DELETE /api/me/sessions", Effect::Change),
    words("DELETE /api/me/sessions/{session_id}", Effect::Change),
    words("DELETE /api/me/sign-in/{provider}", Effect::Change),
    words("DELETE /api/workspaces/{workspace_id}", Effect::Destroy),
    words(
        "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
        Effect::Destroy,
    ),
    words(
        "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
        Effect::Share,
    ),
    words(
        "DELETE /api/workspaces/{workspace_id}/invites/{invite_id}",
        Effect::Share,
    ),
    words(
        "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
        Effect::Share,
    ),
    words(
        "DELETE /api/workspaces/{workspace_id}/tokens/{token_id}",
        Effect::Share,
    ),
    words("GET /api/admin/audit", Effect::Read),
    words("GET /api/admin/sso", Effect::Read),
    words("GET /api/admin/users", Effect::Read),
    words("GET /api/auth/connect", Effect::Read),
    words("GET /api/auth/methods", Effect::Read),
    words("GET /api/auth/sso/{provider}/callback", Effect::Read),
    words("GET /api/health", Effect::Read),
    words("GET /api/info", Effect::Read),
    words("GET /api/me/sessions", Effect::Read),
    words("GET /api/me/sign-in", Effect::Read),
    words("GET /api/ready", Effect::Read),
    words("GET /api/session", Effect::Read),
    words("GET /api/workspaces/{workspace_id}", Effect::Read),
    words("GET /api/workspaces/{workspace_id}/audit", Effect::Read),
    words("GET /api/workspaces/{workspace_id}/groups", Effect::Read),
    words("GET /api/workspaces/{workspace_id}/invites", Effect::Read),
    words("GET /api/workspaces/{workspace_id}/members", Effect::Read),
    words("GET /api/workspaces/{workspace_id}/tokens", Effect::Read),
    words("PATCH /api/admin/users/{user_id}", Effect::Share),
    words("PATCH /api/me", Effect::Change),
    words("PATCH /api/workspaces/{workspace_id}", Effect::Change),
    words(
        "PATCH /api/workspaces/{workspace_id}/groups/{group_id}",
        Effect::Change,
    ),
    words(
        "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
        Effect::Share,
    ),
    words("POST /api/admin/users/{user_id}/reset-link", Effect::Share),
    words("POST /api/auth/connect", Effect::Change),
    words("POST /api/auth/invites/accept", Effect::Share),
    words("POST /api/auth/invites/preview", Effect::Read),
    words("POST /api/auth/login", Effect::Change),
    words("POST /api/auth/logout", Effect::Change),
    words("POST /api/auth/password-reset", Effect::Change),
    words("POST /api/auth/sso/{provider}/logout", Effect::Change),
    words("POST /api/auth/sso/{provider}/start", Effect::Change),
    words("POST /api/setup", Effect::Add),
    words("POST /api/workspaces", Effect::Add),
    words("POST /api/workspaces/{workspace_id}/groups", Effect::Add),
    words("POST /api/workspaces/{workspace_id}/invites", Effect::Share),
    words(
        "POST /api/workspaces/{workspace_id}/invites/{invite_id}/link",
        Effect::Share,
    ),
    words("POST /api/workspaces/{workspace_id}/tokens", Effect::Share),
    words("PUT /api/me/password", Effect::Change),
    words(
        "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
        Effect::Share,
    ),
    scope("DELETE /api/workspaces/{workspace_id}/pages/{page_id}"),
    scope("PUT /api/workspaces/{workspace_id}/pages/{page_id}/access"),
    scope("POST /api/workspaces/{workspace_id}/pages/{page_id}/access/inherit"),
    scope("POST /api/workspaces/{workspace_id}/pages/{page_id}/access/restrict"),
    scope("DELETE /api/workspaces/{workspace_id}/spaces/{space_id}"),
    scope("PATCH /api/workspaces/{workspace_id}/spaces/{space_id}"),
    scope("PUT /api/workspaces/{workspace_id}/spaces/{space_id}/access"),
];

const fn words(route: &'static str, effect: Effect) -> NotYet {
    let lacks = Lacks::Words(effect);
    NotYet { route, lacks }
}

const fn scope(route: &'static str) -> NotYet {
    let lacks = Lacks::FullScope;
    NotYet { route, lacks }
}

impl NotYet {
    pub(crate) fn excuses(&self, route: &str, broken: &Broken) -> bool {
        self.route == route
            && match self.lacks {
                Lacks::Words(_) => {
                    matches!(broken, Broken::Name | Broken::Summary | Broken::NoEffect)
                }
                Lacks::FullScope => matches!(broken, Broken::FullLevel),
            }
    }
}

/// The effect of a listed route that does not say it.
pub(crate) fn effect(route: &str) -> Option<Effect> {
    let listed = NOT_YET.iter().filter(|entry| entry.route == route);
    listed.into_iter().find_map(|entry| match entry.lacks {
        Lacks::Words(effect) => Some(effect),
        Lacks::FullScope => None,
    })
}

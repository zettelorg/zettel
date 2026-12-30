//! `/api/admin/sso/rules`: the rules about groups of the provider that admins set in the browser.
//!
//! Every change is previewed first, and comes with what the preview said it was. So nobody loses a place because of a
//! change whose effect nobody has seen.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ChangeSsoRules, SsoRuleEdit, SsoRulePreview, StoredSsoRule};
use zettel_db::sso::GroupRules;

use super::SsoConfig;
use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;
use crate::http::Body;
use crate::{ApiError, AppState, scim};

/// Those of the settings. Without a provider there are none, and what is set here does nothing until there is one.
fn of_settings(state: &AppState) -> GroupRules<'_> {
    let config = state.sso().map(|sso| sso.config());
    config.map_or(
        GroupRules {
            issuer: "",
            workspaces: &[],
            groups: &[],
        },
        SsoConfig::group_rules,
    )
}

/// The rules about groups of the sign-in provider that were set in the browser.
///
/// Those in the settings of the server are in `GET /api/admin/sso`.
#[utoipa::path(
    get,
    path = "/api/admin/sso/rules",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The rules, by where they lead", body = Vec<StoredSsoRule>),
        Refusals,
    )
)]
pub(crate) async fn list_sso_rules(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<Vec<StoredSsoRule>>, AppError> {
    let rules = state.db().stored_sso_rules(&admin, of_settings(&state));
    Ok(Json(rules.await?))
}

/// Shows what a change of the rules would do, and changes nothing.
///
/// It goes by the groups that the provider named last for each person. `not_found`: there is no such rule.
/// `conflict`: there is a rule for the same group and place, here or in the settings, there are 200 rules, or the
/// change would do more than 500 things at once.
/// `slug_taken`: the workspace that is to be made is there.
#[utoipa::path(
    post,
    path = "/api/admin/sso/rules/preview",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("read")),
    ),
    request_body = SsoRuleEdit,
    responses(
        (status = 200, description = "What it would do", body = SsoRulePreview),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn preview_sso_rules(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(edit): Body<SsoRuleEdit>,
) -> Result<Json<SsoRulePreview>, AppError> {
    let settings = of_settings(&state);
    let preview = state.db().preview_sso_rules(&admin, settings, &edit);
    Ok(Json(preview.await?))
}

/// Changes the rules, after somebody has seen what that does.
///
/// With the change everybody gets or loses what the preview said, by the groups that the provider named last. After it
/// the provider is asked about everybody again, and what is newer there counts then. Refuses as the preview does, and
/// also with `conflict` if the change did something else by now than what `seen` is of: then nothing is changed.
#[utoipa::path(
    post,
    path = "/api/admin/sso/rules",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    request_body = ChangeSsoRules,
    responses(
        (status = 204, description = "The rules are changed"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_sso_rules(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(ChangeSsoRules { edit, seen }): Body<ChangeSsoRules>,
) -> Result<StatusCode, AppError> {
    let settings = of_settings(&state);
    let db = state.db();
    db.change_sso_rules(&admin, settings, &edit, &seen).await?;
    scim::soon(&state);
    Ok(StatusCode::NO_CONTENT)
}

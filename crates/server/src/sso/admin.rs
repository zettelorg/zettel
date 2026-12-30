//! `/api/admin/sso`: how single sign-on is set up, and whether it works.

use axum::Json;
use axum::extract::State;
use zettel_api::{ProviderChanges, ProviderCheck, SsoOverview, SsoSettings};
use zettel_db::InstanceAdmin;

use super::provider::SsoProviderState;
use super::{PROVIDER, SsoConfig, key};
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;

/// The settings for single sign-on, and the accounts that are not connected.
///
/// Asks the provider now whether it works, so this can take a while. The settings come from the
/// server's environment and cannot be changed here. The client secret is not among them.
#[utoipa::path(
    get,
    path = "/api/admin/sso",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "Single sign-on", body = SsoOverview),
        Refusals,
    )
)]
pub(crate) async fn get_sso_overview(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<SsoOverview>, AppError> {
    let password = state.config().password_sign_in;
    let Some(sso) = state.sso() else {
        return Ok(Json(SsoOverview {
            password,
            providers: Vec::new(),
            unlinked: Vec::new(),
        }));
    };
    let (checked, unlinked, changes) = tokio::join!(
        sso.client().check(),
        state.db().unlinked_accounts(&admin, &sso.config().issuer),
        changes(&state, sso, &admin),
    );
    let check = match checked {
        Ok(()) => ProviderCheck::Working,
        Err(error) => ProviderCheck::Failing {
            reason: error.to_string(),
        },
    };
    Ok(Json(SsoOverview {
        password,
        providers: vec![settings(&state, sso.config(), check, changes?)?],
        unlinked: unlinked?,
    }))
}

fn settings(
    state: &AppState,
    config: &SsoConfig,
    check: ProviderCheck,
    changes: ProviderChanges,
) -> Result<SsoSettings, AppError> {
    let public_url = &state.config().public_url;
    let route = |name: &str| public_url.link(&format!("/api/auth/sso/{PROVIDER}/{name}"));
    Ok(SsoSettings {
        key: key()?,
        name: config.name.clone(),
        issuer: config.issuer.clone(),
        client: config.client_id.clone(),
        redirect_uri: route("callback"),
        logout_uri: route("logout"),
        new_accounts: config.new_accounts,
        admin_group: config.admin_group.clone(),
        workspaces: config.workspaces.clone(),
        groups: config.groups.clone(),
        session_days: config.session_days,
        check,
        changes,
    })
}

async fn changes(
    state: &AppState,
    sso: &SsoProviderState,
    admin: &InstanceAdmin,
) -> Result<ProviderChanges, AppError> {
    let config = sso.config();
    if !config.settings.asks_to_ask_again() {
        return Ok(ProviderChanges::AtSignIn);
    }
    if sso.vault().is_none() {
        return Ok(ProviderChanges::WithoutSecretKey);
    }
    let asked = state.db().asked_about(admin, &config.issuer).await?;
    Ok(ProviderChanges::WithinMinutes {
        people: asked.people,
        heard_at: asked.heard_at.map(Into::into),
        trouble: sso.trouble.now(),
        others: asked.others,
    })
}

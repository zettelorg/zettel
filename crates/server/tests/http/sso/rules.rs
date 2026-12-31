//! Rules that admins set in the browser, over HTTP. What a preview and a change do is in `crates/db/tests/db/sso/rules`.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, NewAccounts, WorkspaceRole};
use zettel_oidc_mock::Persona;
use zettel_server::Config;

use super::join::{roles, workspaces};
use super::rig::{Browser, Rig, landed, sign_in};
use crate::support::Answer;

pub(super) const RULES: &str = "/api/admin/sso/rules";
const PREVIEW: &str = "/api/admin/sso/rules/preview";

pub(super) fn joins(group: &str, workspace: &str, role: &str, effect: &str) -> Value {
    json!({ "edit": "add", "rule": { "gives": "workspace", "group": group, "workspace": workspace,
            "role": role, "effect": effect, "make": null } })
}

/// Looks at what it would do, and says yes. What was shown, and the answer to the yes.
pub(super) async fn set(rig: &Rig, root: &mut Browser, edit: &Value) -> Result<(Value, Answer)> {
    let shown: Value = root
        .post(&rig.app, PREVIEW, edit.clone())
        .await?
        .json()
        .context("no preview")?;
    let yes = json!({ "edit": edit, "seen": shown["seen"] });
    let answer = root.post(&rig.app, RULES, yes).await?;
    Ok((shown, answer))
}

fn anyone(config: &mut Config) {
    if let Some(sso) = &mut config.sso {
        sso.new_accounts = NewAccounts::Anyone;
    }
}

/// Somebody new signs in once and is where the rule says. Then an admin changes it, sees whom that is about, and it is
/// so with their next sign-in.
#[tokio::test]
async fn a_rule_from_the_browser_counts_at_the_next_sign_in() -> Result<()> {
    let rig = Rig::with(anyone).await?;
    workspaces(&rig).await?;
    let mut root = Browser::of(&rig.root);
    let (shown, answer) = set(
        &rig,
        &mut root,
        &joins("family", "family", "member", "follow"),
    )
    .await?;
    assert_eq!(
        (&shown["place"], &shown["effect_count"]),
        (&json!("there"), &json!(0))
    );
    assert_eq!(answer.status.as_u16(), 204, "{answer:?}");

    let mut cy = Persona::new("cy");
    cy.groups = vec!["family".to_owned()];
    let arrives = async || {
        let mut browser = Browser::default();
        let answer = rig.go(&mut browser, sign_in("/"), &cy).await?;
        assert_eq!(landed(&answer)?, "/");
        let me = rig.me(&mut browser).await?.context("signed in")?;
        let found = roles(&me);
        anyhow::Ok(
            found
                .first()
                .map(|(slug, role)| ((*slug).to_owned(), *role)),
        )
    };
    let family = |role| Some(("family".to_owned(), role));
    assert_eq!(arrives().await?, family(WorkspaceRole::Member));

    let rules: Value = root.get(&rig.app, RULES).await?.json()?;
    let rules = &rules["items"];
    assert_eq!(rules[0]["standing"], "counts");
    assert_eq!(rules[0]["made_by"], "Root");
    let change =
        json!({ "edit": "change", "rule_id": rules[0]["id"], "role": "guest", "effect": "follow" });
    let (shown, _) = set(&rig, &mut root, &change).await?;
    assert_eq!(
        shown["effects"],
        json!([{ "user_id": shown["effects"][0]["user_id"], "display_name": "cy Example",
                 "outcome": { "what": "gets_role", "from": "member", "to": "guest" } }])
    );
    assert_eq!(arrives().await?, family(WorkspaceRole::Guest));
    rig.db.close().await
}

#[tokio::test]
async fn only_an_admin_of_the_server_sets_rules_and_no_rule_makes_an_owner() -> Result<()> {
    let rig = Rig::with(anyone).await?;
    workspaces(&rig).await?;
    let edit = joins("family", "family", "admin", "follow");
    let mut ana = Browser::of(&rig.ana);
    for (path, body) in [
        (PREVIEW, edit.clone()),
        (RULES, json!({ "edit": edit, "seen": "" })),
    ] {
        let answer = ana.post(&rig.app, path, body).await?;
        assert_eq!(answer.refused_as()?, (403, ApiErrorCode::Forbidden));
    }
    let mut root = Browser::of(&rig.root);
    let owner = joins("family", "family", "owner", "follow");
    let answer = root.post(&rig.app, PREVIEW, owner).await?;
    assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
    rig.db.close().await
}

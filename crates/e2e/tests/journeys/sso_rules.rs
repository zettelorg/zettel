//! Rules for the groups of the provider that an admin of the server sets in the browser.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, Grantee, SsoRuleList, SsoRulePreview, WorkspaceRole};
use zettel_e2e::{Member, Person, Provider, Settings, Stage};
use zettel_test_support::TestDb;

use super::sso::{me, sign_in};

const KEY: &str = "7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7";

/// Looks at what a change does, and says yes.
async fn agree(root: &Person, edit: Value) -> Result<SsoRulePreview> {
    let shown = root.call("preview_sso_rules", &[]).body(&edit);
    let shown: SsoRulePreview = shown.get().await?;
    let yes = json!({ "edit": edit, "seen": shown.seen });
    root.call("change_sso_rules", &[]).body(&yes).done().await?;
    Ok(shown)
}

/// The address of each workspace that somebody is in, and their role there.
async fn places(who: &Member) -> Result<Vec<(String, WorkspaceRole)>> {
    let me = me(who.person()).await?.context("signed out")?;
    let mut places: Vec<_> = me
        .workspaces
        .iter()
        .map(|it| (it.slug.as_str().to_owned(), it.role))
        .collect();
    places.sort_by(|one, other| one.0.cmp(&other.0));
    Ok(places)
}

/// A server that knows no rule when it starts. After three of them somebody new signs in once, and has both workspaces, the
/// group and the page that was shared with it. The rules outlive the server, and a change counts in a session that is
/// open.
#[tokio::test]
async fn somebody_new_has_all_that_the_rules_from_the_browser_give() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let provider = Provider::start(&settings, &["cleo:cooks,bakers"]).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_SECRET_KEY", KEY)
        .set("ZETTEL_OIDC_SCOPES", "openid profile email offline_access")
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone");
    let mut stage = Stage::with(db, &settings).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let bread = owner.write_page(stage.pages.empty.top(), "Bread").await?;
    let friends = Grantee::Group {
        group_id: stage.world.a.group,
    };
    owner.share(bread, friends, AccessLevel::Edit).await?;

    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let joins = |workspace: &str, make: Option<&str>| {
        json!({ "edit": "add", "rule": { "gives": "workspace", "group": "cooks", "workspace": workspace,
                "role": "member", "effect": "follow", "make": make } })
    };
    agree(&root, joins("a", None)).await?;
    agree(&root, joins("kitchen", Some("The kitchen"))).await?;
    let fills =
        json!({ "gives": "group", "group": "bakers", "workspace": "a", "fills": "Friends" });
    agree(&root, json!({ "edit": "add", "rule": fills })).await?;

    stage.server.kill().await?;
    let settings = stage.server.settings().clone();
    stage.server = settings.start().await?;
    let (browser, _) = sign_in(&provider, stage.server.url(), "cleo").await?;
    let cleo = browser.member_of(stage.world.a.id);
    let member = WorkspaceRole::Member;
    let both = [("a".to_owned(), member), ("kitchen".to_owned(), member)];
    assert_eq!(places(&cleo).await?, both);
    assert!(cleo.titles().await?.contains(&"Bread".to_owned()));

    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let rules = root
        .call("list_sso_rules", &[])
        .get::<SsoRuleList>()
        .await?
        .items;
    let kitchen = rules
        .iter()
        .find(|it| it.rule.to_string().contains("kitchen"));
    let rule = kitchen.context("no such rule")?.id;
    let guest = json!({ "edit": "change", "rule_id": rule, "role": "guest", "effect": "follow" });
    assert_eq!(agree(&root, guest).await?.effect_count, 1);
    let expected = [
        ("a".to_owned(), member),
        ("kitchen".to_owned(), WorkspaceRole::Guest),
    ];
    // It was done with the yes: nobody waits until the provider is asked.
    assert_eq!(places(&cleo).await?, expected);
    stage.end().await
}

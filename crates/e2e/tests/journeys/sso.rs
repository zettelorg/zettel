//! Signing in through a provider that is a program of its own.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    ApiErrorCode, InstanceRole, Me, NewWorkspace, NewWorkspaces, SessionState, SsoFailure,
    SsoRedirect, StartSso, WorkspaceRole, WorkspaceSummary,
};
use zettel_e2e::{Person, Provider, Settings, refused, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

/// What the provider's button does, up to the provider.
async fn press_the_button(browser: &Person) -> Result<String, zettel_e2e::CallError> {
    let return_to = typed("/w/a")?;
    let start = StartSso::SignIn { return_to };
    let start = browser.call("start_sso_sign_in", &[&"oidc"]).body(&start);
    Ok(start.get::<SsoRedirect>().await?.url)
}

/// Whoever the browser is signed in as.
pub(crate) async fn me(browser: &Person) -> Result<Option<Me>> {
    Ok(match browser.call("get_session", &[]).get().await? {
        SessionState::Authenticated { me } => Some(me),
        SessionState::Anonymous | SessionState::SetupRequired => None,
    })
}

/// At a new browser, by way of the provider. Where they end up, and at which browser.
pub(crate) async fn sign_in(
    provider: &Provider,
    server: String,
    name: &str,
) -> Result<(Person, String)> {
    let browser = Person::stranger(server.clone())?;
    let address = press_the_button(&browser).await?;
    let landed = provider.log_in(&browser, &address, name).await?;
    let path = landed.strip_prefix(&server);
    let path = path.with_context(|| format!("another server: {landed}"))?;
    Ok((browser, path.to_owned()))
}

#[tokio::test]
async fn people_come_in_through_the_provider_as_far_as_its_groups_go() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let settings = Settings::new(&db.url())?;
    let people = ["cleo:cooks", "root2:admins", "sam"];
    let mut provider = Provider::start(&settings, &people).await?;
    let settings = provider.known_to(settings);

    // Only somebody who was invited gets an account.
    let server = settings.start().await?;
    let (sam, landed) = sign_in(&provider, server.url(), "sam").await?;
    let no_account = SsoFailure::NoAccount.as_str();
    assert_eq!(landed, format!("/login?sso={no_account}"));
    assert_eq!(me(&sam).await?, None);
    server.stop().await?;

    let settings = settings
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_SCOPES", "openid profile email groups")
        .set("ZETTEL_OIDC_ADMIN_GROUP", "admins")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member")
        .set("ZETTEL_OIDC_SESSION_DAYS", "3");
    let server = settings.start().await?;
    let (cleo, landed) = sign_in(&provider, server.url(), "cleo").await?;
    assert_eq!(landed, "/w/a");
    let she = me(&cleo).await?.unwrap();
    assert_eq!(she.instance_role, InstanceRole::User);
    let [family] = &she.workspaces[..] else {
        panic!("{she:?}");
    };
    assert_eq!(
        (family.id, family.role),
        (world.a.id, WorkspaceRole::Member)
    );
    let days = "SELECT extract(day FROM expires_at - created_at)::text FROM sessions
                 WHERE user_id = $1::uuid";
    let days = db.texts(days, &[&she.user_id.0.to_string()]).await?;
    assert_eq!(days, [Some("3".to_owned())]);
    let (admin, _) = sign_in(&provider, server.url(), "root2").await?;
    let admin = me(&admin).await?.unwrap();
    assert_eq!(admin.instance_role, InstanceRole::Admin);
    assert_eq!(admin.workspaces, []);

    // The address that Cleo came back with is of no use to anybody else, nor a second time.
    let thief = Person::stranger(server.url())?;
    let address = press_the_button(&cleo).await?;
    let back = cleo.follow(&format!("{address}&login_hint=cleo")).await?;
    let landed = thief.follow(&back).await?;
    let expired = SsoFailure::Expired.as_str();
    assert!(landed.ends_with(&format!("?sso={expired}")), "{landed}");
    assert_eq!(me(&thief).await?, None);

    // She logs out at the provider, and is signed out here with the page open.
    let (cleo, _) = sign_in(&provider, server.url(), "cleo").await?;
    let cleo = cleo.member_of(world.a.id);
    let mut open = cleo.listen().await?;
    provider.log_out("cleo", &settings).await?;
    open.ends_with(4401).await?;
    drop(open);
    assert_eq!(refused(cleo.tree().await)?, ApiErrorCode::Unauthenticated);
    server.stop().await?;
    db.close().await
}

/// Somebody new, whom no invite and no group brings anywhere.
#[tokio::test]
async fn whoever_is_in_no_workspace_makes_one_and_writes_in_it() -> Result<()> {
    let db = TestDb::new().await?;
    World::create(&db).await?;
    let settings = Settings::new(&db.url())?;
    let provider = Provider::start(&settings, &["sam", "kim"]).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone");
    let new = NewWorkspace {
        name: typed("Sam's workspace")?,
        slug: typed("sams-workspace")?,
    };

    let server = settings.start().await?;
    let (sam, _) = sign_in(&provider, server.url(), "sam").await?;
    let before = me(&sam).await?.context("signed in")?;
    assert_eq!(before.workspaces, []);
    assert_eq!(before.new_workspaces, NewWorkspaces::Allowed);
    let made = sam.call("create_workspace", &[]).body(&new);
    let made: WorkspaceSummary = made.get().await?;
    assert_eq!(made.role, WorkspaceRole::Owner);
    assert_eq!(
        me(&sam).await?.context("signed in")?.workspaces,
        std::slice::from_ref(&made)
    );
    let sam = sam.member_of(made.id);
    assert_eq!(sam.titles().await?, Vec::<String>::new());
    server.stop().await?;

    // The admin of the server has changed their mind. What is there stays, and nobody makes another.
    let server = settings
        .set("ZETTEL_NEW_WORKSPACES", "admins")
        .start()
        .await?;
    let (kim, _) = sign_in(&provider, server.url(), "kim").await?;
    let told = me(&kim).await?.context("signed in")?.new_workspaces;
    assert_eq!(told, NewWorkspaces::OnlyAdmins);
    let new = NewWorkspace {
        slug: typed("kims-workspace")?,
        ..new
    };
    let answer = kim.call("create_workspace", &[]).body(&new);
    let answer = answer.get::<WorkspaceSummary>().await;
    assert_eq!(refused(answer)?, ApiErrorCode::WorkspacesByAdmins);
    let (sam, _) = sign_in(&provider, server.url(), "sam").await?;
    assert_eq!(me(&sam).await?.context("signed in")?.workspaces, [made]);
    server.stop().await?;
    db.close().await
}

#[tokio::test]
async fn without_its_provider_the_server_goes_on_with_passwords() -> Result<()> {
    let db = TestDb::new().await?;
    let root = Actor::create(db.pool(), "Root", InstanceRole::Admin).await?;
    let settings = Settings::new(&db.url())?;
    let provider = Provider::start(&settings, &["ana"]).await?;
    let settings = provider.known_to(settings);
    let server = settings.start().await?;
    let browser = Person::stranger(server.url())?;
    let address = press_the_button(&browser).await?;

    // It is gone between the login there and the way back.
    let back = browser.follow(&format!("{address}&login_hint=ana")).await?;
    provider.kill().await?;
    let landed = browser.follow(&back).await?;
    let unavailable = SsoFailure::ProviderUnavailable.as_str();
    ensure!(
        landed.ends_with(&format!("/login?sso={unavailable}")),
        "{landed}"
    );
    server.stop().await?;

    let server = settings.start().await?;
    let button = refused(press_the_button(&browser).await)?;
    assert_eq!(button, ApiErrorCode::Unavailable);
    let signed_in = Person::signed_in(server.url(), &root)?;
    assert!(me(&signed_in).await?.is_some());
    server.stop().await?;
    db.close().await
}

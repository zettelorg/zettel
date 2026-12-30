//! The sign-in provider keeps its own list of people and groups here (SCIM), and sends it as authentik does. It gives no
//! token to ask with, so whatever happens to anybody comes from the list.

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_api::{AccessLevel, ApiErrorCode, CreatedScimSecret, Grantee, ScimSettings, TokenScope};
use zettel_e2e::{Member, Person, Provider, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::Gone;
use zettel_test_support::socket::Heard;

use super::sso::{me, sign_in};
use super::sso_app::signs_in_to_the_app;
use super::sso_groups::hears_at_last;

/// 4401: they are nobody here any more. 4403: they may not be there any more.
const SIGNED_OUT: u16 = 4401;
const NOT_ALLOWED: u16 = 4403;

/// A server that gets the list, which has been sent once. Nobody gets an account by signing in.
async fn stage(people: &[&str]) -> Result<(Stage, Provider)> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let mut provider = Provider::start(&settings, people).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow")
        .set("ZETTEL_OIDC_GROUPS", "bakers=a:Friends");
    let stage = Stage::with(db, &settings).await?;
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    let made = root.call("create_scim_secret", &[]);
    let made = made.body(&json!({ "before": "ends_now" }));
    let CreatedScimSecret { secret } = made.get().await?;
    let settings: ScimSettings = root.call("get_scim_settings", &[]).get().await?;
    let what = format!("list {} {}", settings.address, secret.expose());
    provider.have_done(&what).await?;
    Ok((stage, provider))
}

async fn signs_in(stage: &Stage, provider: &Provider, name: &str) -> Result<Member> {
    let (browser, landed) = sign_in(provider, stage.server.url(), name).await?;
    assert_eq!(landed, "/w/a");
    Ok(browser.member_of(stage.world.a.id))
}

/// She signs in once, and has her workspace, her group and the page that was shared with it. Out of one group she loses that
/// page while she has it open, and deactivated she loses everything: her browser, the app and a program. Nobody does
/// anything in Zettel for any of it, and Sam, who is in the same groups, notices nothing.
#[tokio::test]
async fn somebody_comes_leaves_a_group_and_goes_as_the_list_says() -> Result<()> {
    let (stage, mut provider) = stage(&["cleo:cooks,bakers", "sam:cooks,bakers"]).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let bread = owner.write_page(stage.pages.empty.top(), "Bread").await?;
    let bakers = Grantee::Group {
        group_id: stage.world.a.group,
    };
    owner.share(bread, bakers, AccessLevel::Edit).await?;
    let sam = signs_in(&stage, &provider, "sam").await?;
    let cleo = signs_in(&stage, &provider, "cleo").await?;
    assert!(cleo.titles().await?.contains(&"Bread".to_owned()));
    let mut for_bakers = cleo.open_page(bread, 1).await?;
    let mut for_everyone = cleo.open_page(stage.pages.root, 2).await?;
    let mut of_sam = sam.open_page(bread, 3).await?;

    provider.change("cleo:cooks").await?;
    provider.have_done("sync").await?;
    assert_eq!(for_bakers.end().await?, Gone::Closed(NOT_ALLOWED));
    let gone = refused(cleo.call("get_page", &[&bread]).done().await)?;
    assert_eq!(gone, ApiErrorCode::NotFound);
    for_everyone.write("Still here").await?;
    for_everyone.saved().await?;

    let she = Actor {
        id: me(cleo.person()).await?.context("signed in")?.user_id,
        ..stage.world.a.member.clone()
    };
    let secret = stage.world.a.api_token(&stage.db, &she, TokenScope::Read);
    let program = Person::program(stage.server.url(), &secret.await?)?;
    let program = program.member_of(stage.world.a.id);
    let app = signs_in_to_the_app(stage.server.url(), (&provider, "cleo"), cleo.person()).await?;
    let app = app.member_of(stage.world.a.id);
    let (mut in_app, mut listening) = (app.listen().await?, program.listen().await?);
    provider.have_done("deactivate cleo").await?;
    provider.have_done("sync").await?;
    assert_eq!(for_everyone.end().await?, Gone::Closed(SIGNED_OUT));
    for of_hers in [&mut in_app, &mut listening] {
        hears_at_last(of_hers, |heard| *heard == Heard::Closed(SIGNED_OUT)).await?;
    }
    for who in [&cleo, &app, &program] {
        assert_eq!(refused(who.tree().await)?, ApiErrorCode::Unauthenticated);
    }
    of_sam.write("Wheat").await?;
    of_sam.saved().await?;
    drop((for_bakers, for_everyone, in_app, listening, of_sam));
    stage.end().await
}

/// The server is killed again and again while the list comes, and a change of the groups is under way. The next full
/// synchronisation finds everybody again, makes nobody twice, and all are where they belong, whoever was still to be
/// looked at.
#[tokio::test]
async fn a_list_that_was_torn_off_is_whole_with_the_next_one() -> Result<()> {
    let names = ["ana", "ben", "cleo", "dan", "eve", "finn"];
    let first = names.map(|name| format!("{name}:cooks"));
    let first: Vec<&str> = first.iter().map(String::as_str).collect();
    let (mut stage, mut provider) = stage(&first[..1]).await?;
    for (round, group) in ["cooks", "bakers", "cooks,bakers", "cooks"]
        .into_iter()
        .enumerate()
    {
        // Few enough that it does not look like a mistake: then an admin would have to decide.
        for (n, name) in names.iter().enumerate() {
            let group = if n < 3 { group } else { "cooks" };
            provider.change(&format!("{name}:{group}")).await?;
        }
        let settings = stage.server.settings().clone();
        let written = "SELECT person_id::text || group_id FROM scim_members ORDER BY 1";
        let before = stage.db.texts(written, &[]).await?;
        let mut sending = Box::pin(provider.keep_sending(12));
        let cut = until("something of it has come", async || {
            Ok(stage.db.texts(written, &[]).await? != before)
        });
        tokio::select! {
            sent = &mut sending => anyhow::bail!("round {round}: the list was not torn off: {sent:?}"),
            is_there = cut => {
                is_there?;
                stage.server.kill().await?;
                stage.server = settings.start().await?;
                sending.as_mut().await?;
            }
        }
        drop(sending);
        provider
            .have_done("sync")
            .await
            .with_context(|| format!("round {round}"))?;
    }
    let people = "SELECT user_name FROM scim_people";
    assert_eq!(stage.db.texts(people, &[]).await?.len(), names.len());
    until("everybody is where the last list says", async || {
        let members = "SELECT u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
                         JOIN identities i ON i.user_id = u.id JOIN workspaces w ON w.id = m.workspace_id
                        WHERE w.slug = 'a' AND i.provider_groups = '{cooks}' AND i.follow_due_at IS NULL
                          AND NOT EXISTS (SELECT 1 FROM group_members g WHERE g.user_id = u.id)";
        Ok(stage.db.texts(members, &[]).await?.len() == names.len())
    })
    .await?;
    stage.end().await
}

//! What somebody has open when their groups at the provider change.

use anyhow::Result;
use zettel_api::{AccessLevel, ApiErrorCode, AuditPage, Grantee, WorkspaceEvent};
use zettel_e2e::{Member, Provider, Settings, Stage, refused};
use zettel_test_support::TestDb;
use zettel_test_support::page_client::Gone;
use zettel_test_support::socket::{Client, Heard};

use super::sso::{me, sign_in};

/// 4403: they may not be there any more. A browser takes the page away then, and does not come back.
const NOT_ALLOWED: u16 = 4403;

/// Until `is_it`: other people do things in the workspace as well.
pub(crate) async fn hears_at_last(
    socket: &mut Client,
    is_it: impl Fn(&Heard) -> bool,
) -> Result<()> {
    loop {
        let heard = socket.next().await?;
        if is_it(&heard) {
            return Ok(());
        }
        anyhow::ensure!(matches!(heard, Heard::Event(_)), "{heard:?}");
    }
}

/// Cleo signs in at a browser of her own, as she does on another day.
async fn cleo_signs_in(stage: &Stage, provider: &Provider) -> Result<Member> {
    let (browser, landed) = sign_in(provider, stage.server.url(), "cleo").await?;
    assert_eq!(landed, "/w/a");
    Ok(browser.member_of(stage.world.a.id))
}

/// Her laptop has two pages open. She signs in on her phone, and what her groups no longer give is closed on
/// the laptop at that moment, where she stays signed in.
#[tokio::test]
async fn whoever_leaves_a_group_loses_the_pages_that_they_have_open() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let mut provider = Provider::start(&settings, &["cleo:cooks,bakers"]).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow")
        .set("ZETTEL_OIDC_GROUPS", "bakers=a:Friends");
    let stage = Stage::with(db, &settings).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let bread = owner.write_page(stage.pages.empty.top(), "Bread").await?;
    let bakers = Grantee::Group {
        group_id: stage.world.a.group,
    };
    owner.share(bread, bakers, AccessLevel::Edit).await?;

    let laptop = cleo_signs_in(&stage, &provider).await?;
    assert!(laptop.titles().await?.contains(&"Bread".to_owned()));
    let mut workspace = laptop.listen().await?;
    let mut for_bakers = laptop.open_page(bread, 1).await?;
    let mut for_everyone = laptop.open_page(stage.pages.root, 2).await?;
    for_bakers.write("Rye").await?;
    for_bakers.saved().await?;

    // Changing the groups at the provider does nothing by itself, and signing in does.
    provider.change("cleo:cooks").await?;
    for_bakers.write("Wheat").await?;
    for_bakers.saved().await?;
    let phone = cleo_signs_in(&stage, &provider).await?;
    assert_eq!(for_bakers.end().await?, Gone::Closed(NOT_ALLOWED));
    hears_at_last(&mut workspace, |heard| {
        *heard == Heard::Event(WorkspaceEvent::AccessChanged)
    })
    .await?;
    for who in [&laptop, &phone] {
        assert!(!who.titles().await?.contains(&"Bread".to_owned()));
        let gone = refused(who.call("get_page", &[&bread]).done().await)?;
        assert_eq!(gone, ApiErrorCode::NotFound);
    }
    for_everyone.write("Still here").await?;
    for_everyone.saved().await?;

    provider.change("cleo:gardeners").await?;
    let phone = cleo_signs_in(&stage, &provider).await?;
    assert_eq!(for_everyone.end().await?, Gone::Closed(NOT_ALLOWED));
    hears_at_last(&mut workspace, |heard| *heard == Heard::Closed(NOT_ALLOWED)).await?;
    for who in [&laptop, &phone] {
        let she = me(who.person()).await?.unwrap();
        assert_eq!(she.workspaces, []);
        assert_eq!(refused(who.tree().await)?, ApiErrorCode::NotFound);
    }

    // She is back, with all that the groups give. And the provider forgets to say which groups she is in.
    provider.change("cleo:bakers,cooks").await?;
    cleo_signs_in(&stage, &provider).await?;
    let mut again = laptop.open_page(bread, 3).await?;
    provider.change("cleo").await?;
    let phone = cleo_signs_in(&stage, &provider).await?;
    again.write("Spelt").await?;
    again.saved().await?;
    assert!(phone.titles().await?.contains(&"Bread".to_owned()));

    let log: AuditPage = owner.call("list_audit", &[]).get().await?;
    let by_rules = log.entries.iter().rev().filter_map(|line| {
        let detail = line.detail.as_deref()?;
        let is_by_a_rule = line.action.as_str().ends_with("_by_group");
        is_by_a_rule.then(|| format!("{} {detail}", line.action.as_str()))
    });
    let by_rules: Vec<String> = by_rules.collect();
    assert_eq!(
        by_rules,
        [
            "member_joined_by_group member (cooks=a:member:follow)",
            "group_member_added_by_group bakers=a:Friends",
            "group_member_removed_by_group bakers=a:Friends",
            "member_removed_by_group cooks=a:member:follow",
            "member_joined_by_group member (cooks=a:member:follow)",
            "group_member_added_by_group bakers=a:Friends",
        ]
    );
    drop((for_bakers, for_everyone, again, workspace));
    stage.end().await
}

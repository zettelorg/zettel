//! Ways to lose a right that nobody thinks of when they think of links. There is one rule for all of them, which is
//! applied where a transaction is committed, and not where the right goes.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, NewPassword, PartOf, PublicLinksSwitch, ResetToken, TakeoverReason, WorkspaceRole,
};
use zettel_db::sso::KnownGroups;
use zettel_db::{PasswordHash, SecretHash};
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::consent::is_public;
use super::kept::full;
use super::{log, publish, to, visitor};
use crate::support::{connect_everybody, group_rules, joins, refused_as, scope, world};

const LINKS: &str = "SELECT id::text FROM public_links";

/// An admin takes over the private space of a guest, publishes a page there, and has to give the space back.
#[tokio::test]
async fn a_link_in_a_space_that_is_given_back_never_works_again() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let page = Tree::new(&test_db, a)
        .page(pages.private.top(), "Letters")
        .await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let admin = scope(&db, &a.admin, a.id).await?;
    let why = TakeoverReason::try_from("Somebody is a guest now".to_owned())?;
    let becomes = async |role| db.change_role(&owner, a.member.id, role).await;

    becomes(WorkspaceRole::Guest).await?;
    db.take_over(&admin, pages.private.list, &why).await?;
    let (link, address) = publish(&db, &admin, page).await?;
    assert!(visitor(&db, &address).await?.is_some());
    becomes(WorkspaceRole::Member).await?;
    // Nobody has asked for it since.
    assert!(test_db.texts(LINKS, &[]).await?.is_empty());
    let line = "owner-a public_link_ended keeper_lost_access".to_owned();
    assert_eq!(log(&test_db).await?.pop(), Some(line));
    assert!(
        db.public_links(&owner, PartOf::default())
            .await?
            .items
            .is_empty()
    );

    becomes(WorkspaceRole::Guest).await?;
    db.take_over(&admin, pages.private.list, &why).await?;
    assert!(visitor(&db, &address).await?.is_none(), "it came back");
    becomes(WorkspaceRole::Member).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let kept = db
        .change_public_link(&member, (page, link.id), &to(&link.settings))
        .await;
    assert_eq!(refused_as(kept), Some(ApiErrorCode::NotFound));
    assert!(visitor(&db, &address).await?.is_none(), "it came back");
    test_db.close().await
}

/// Whatever takes the right away without a word to the rule, whoever comes next ends the link: a visitor, or somebody
/// who wants to change one. A list only leaves it out, and changes nothing.
#[tokio::test]
async fn whoever_finds_that_nobody_answers_for_a_link_ends_it() -> Result<()> {
    for next in ["a visitor", "the page", "the list", "a change", "a new one"] {
        let (test_db, world, db) = world().await?;
        let a = &world.a;
        let pages = PageWorld::create(&test_db, a).await?;
        let owner = scope(&db, &a.owner, a.id).await?;
        let member = scope(&db, &a.member, a.id).await?;
        let (page, list) = (pages.restricted, pages.restricted_list.0.to_string());
        let (link, address) = publish(&db, &member, page).await?;
        let (_, other) = publish(&db, &member, pages.diary).await?;
        let give = "UPDATE access_grants SET user_id = $1::uuid WHERE access_list_id = $2::uuid";
        let (to_owner, to_member) = (a.owner.id.0.to_string(), a.member.id.0.to_string());
        test_db.run(give, &[&to_owner, &list]).await?;
        match next {
            "a visitor" => assert!(visitor(&db, &address).await?.is_none()),
            "the page" => {
                let level = zettel_api::AccessLevel::Full;
                let page = db.page_access(&owner, page, level).await?;
                assert_eq!(db.page_public_links(&page).await?.items, []);
            }
            "the list" => assert_eq!(
                db.public_links(&owner, PartOf::default())
                    .await?
                    .items
                    .len(),
                1
            ),
            "a change" => {
                let it = (page, link.id);
                let kept = db.change_public_link(&owner, it, &to(&link.settings)).await;
                assert_eq!(refused_as(kept), Some(ApiErrorCode::NotFound));
            }
            _ => drop(publish(&db, &owner, page).await?),
        }
        if next.starts_with("the ") {
            assert_eq!(test_db.texts(LINKS, &[]).await?.len(), 2, "{next}");
            assert_eq!(log(&test_db).await?.len(), 2, "{next}");
            db.clean_up().await;
        }
        let ended = log(&test_db).await?.into_iter();
        let ended: Vec<_> = ended.filter(|line| line.contains("link_ended")).collect();
        assert_eq!(ended.len(), 1, "{next}: {ended:?}");
        assert!(
            ended[0].ends_with("keeper_lost_access"),
            "{next}: {ended:?}"
        );
        test_db.run(give, &[&to_member, &list]).await?;
        assert!(
            visitor(&db, &address).await?.is_none(),
            "{next}: it came back"
        );
        assert!(visitor(&db, &other).await?.is_some(), "{next}");
        test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_new_password_by_a_reset_link_ends_the_links_of_the_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    // The link is for `outsider`, who joins here.
    let ids = [a.id.0.to_string(), world.outsider.id.0.to_string()];
    let joins = "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'admin')";
    test_db.run(joins, &[&ids[0], &ids[1]]).await?;
    let tree = Tree::new(&test_db, a);
    let page = tree.page(pages.empty.top(), "Beds").await?;
    let theirs = scope(&db, &world.outsider, a.id).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    db.set_page_grant(&owner, page, full(&theirs)).await?;
    let (_, address) = publish(&db, &theirs, page).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let (_, other) = publish(&db, &member, pages.diary).await?;

    let token = SecretHash::of(&ResetToken::try_from(world.reset_token.clone())?);
    let new = NewPassword::try_from("battery staple".to_owned())?;
    db.reset_password(&token, &PasswordHash::of(&new), None)
        .await?;
    assert!(visitor(&db, &address).await?.is_none());
    assert!(visitor(&db, &other).await?.is_some());
    let last = log(&test_db).await?.pop().context("no line")?;
    assert!(last.ends_with("public_link_ended password_reset"), "{last}");
    test_db.close().await
}

/// The provider says at a sign-in that somebody is not in a group any more, and says later that they are.
#[tokio::test]
async fn a_rule_of_the_sign_on_ends_the_links_of_whoever_it_takes_out() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    connect_everybody(&test_db).await?;
    let page = Tree::new(&test_db, a)
        .page(pages.empty.top(), "Beds")
        .await?;
    let who = world.outsider.id;
    let rules = group_rules("board=a:admin:follow")?;
    let signs_in = async |groups: &[String]| {
        let done = db.follow_groups(who, joins(&rules), KnownGroups::new(groups));
        done.await.map(drop)
    };
    let board = ["board".to_owned()];
    signs_in(&board).await?;
    let theirs = scope(&db, &world.outsider, a.id).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    db.set_page_grant(&owner, page, full(&theirs)).await?;
    let (_, address) = publish(&db, &theirs, page).await?;
    signs_in(&board).await?;
    assert!(
        visitor(&db, &address).await?.is_some(),
        "nothing has changed"
    );
    // One group at least: if the provider names none, nothing is taken away.
    signs_in(&["others".to_owned()]).await?;
    assert!(test_db.texts(LINKS, &[]).await?.is_empty());
    signs_in(&board).await?;
    db.set_page_grant(&owner, page, full(&theirs)).await?;
    assert!(visitor(&db, &address).await?.is_none(), "it came back");
    test_db.close().await
}

/// While the server has none, they are kept and open nothing, and no page says that it is public.
#[tokio::test]
async fn links_rest_while_the_server_has_none() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let on = scope(&db, &a.owner, a.id).await?;
    let (_, address) = publish(&db, &on, pages.root).await?;
    let without = db.clone().with_public_links(PublicLinksSwitch::Off);
    let off = scope(&without, &a.owner, a.id).await?;
    for (db, scope, expected) in [(&without, &off, false), (&db, &on, true)] {
        assert_eq!(visitor(db, &address).await?.is_some(), expected);
        assert_eq!(is_public(db, scope, pages.child).await?, expected);
        let audience = db.page_audience(scope, pages.child).await?;
        assert_eq!(audience.is_public, expected);
    }
    let made = publish(&without, &off, pages.shared).await;
    assert!(made.is_err());
    test_db.close().await
}

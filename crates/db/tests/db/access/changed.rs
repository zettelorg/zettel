//! What a change of access answers, and who is meant by a name or an address.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChanged, AccessLevel, ApiErrorCode, GivenLevel, GrantChange, GrantWish, LevelsChange,
    RestrictKeep, Sharee, UserId,
};
use zettel_db::DbError;
use zettel_test_support::fixtures::{Actor, PageWorld};

use super::{person, remove, set};
use crate::support::{scope, world};
use crate::tenancy::{code, tenant_rows};

/// Whose level has changed, and from what to what.
type Change = (UserId, GivenLevel, GivenLevel);

fn told(changed: AccessChanged) -> Result<(LevelsChange, [Vec<Change>; 2])> {
    let readers = changed.readers.context("nothing about the readers")?;
    let lines = [&readers.more, &readers.less].map(|side| {
        let lines = side.people.iter();
        lines
            .map(|it| (it.person.user_id, it.before, it.after))
            .collect()
    });
    Ok((readers, lines))
}

fn wish(who: Sharee, level: AccessLevel) -> GrantWish {
    let change = GrantChange::Set { level };
    GrantWish { who, change }
}

fn by_email(actor: &Actor) -> Result<Sharee> {
    Ok(Sharee::Email(actor.email.clone().try_into()?))
}

fn by_name(name: &str) -> Result<Sharee> {
    Ok(Sharee::Person(name.to_owned().try_into()?))
}

#[tokio::test]
async fn a_change_says_who_can_do_more_and_who_can_do_less() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let guest = person(&world.a.guest);
    let (none, view, edit) = (GivenLevel::None, GivenLevel::View, GivenLevel::Edit);

    let shared = set(guest, AccessLevel::View);
    let shared = db.set_page_grant(&owner, pages.root, shared).await?;
    let (readers, lines) = told(shared)?;
    assert_eq!(readers.after, readers.before + 1);
    assert_eq!(lines, [vec![(world.a.guest.id, none, view)], vec![]]);
    // As many can open it as before, and one of them can do more.
    let raised = set(guest, AccessLevel::Edit);
    let raised = db.set_page_grant(&owner, pages.root, raised).await?;
    let (readers, lines) = told(raised)?;
    assert_eq!(readers.after, readers.before);
    assert_eq!(lines, [vec![(world.a.guest.id, view, edit)], vec![]]);
    // The same again changes nothing, and says so.
    let again = set(guest, AccessLevel::Edit);
    let again = db.set_page_grant(&owner, pages.root, again).await?;
    assert_eq!(told(again)?.1, [vec![], vec![]]);

    let alone = db.restrict_page(&owner, pages.root, RestrictKeep::OnlyMe);
    let (readers, [more, less]) = told(alone.await?)?;
    assert_eq!((readers.after, more), (1, vec![]));
    assert!(less.contains(&(world.a.guest.id, edit, none)), "{less:?}");
    assert!(less.contains(&(world.a.member.id, edit, none)), "{less:?}");
    let inherits = db.inherit_page_access(&owner, pages.root).await?;
    let (_, [more, less]) = told(inherits)?;
    assert!(more.contains(&(world.a.member.id, none, edit)), "{more:?}");
    assert_eq!(less, []);

    let in_space = set(guest, AccessLevel::View);
    let in_space = db.set_space_grant(&owner, pages.team.id, in_space).await?;
    let (_, lines) = told(in_space)?;
    assert_eq!(lines, [vec![(world.a.guest.id, none, view)], vec![]]);
    test_db.close().await
}

/// They are told that it is done, and nothing about something that they cannot open any more.
#[tokio::test]
async fn whoever_gives_up_their_own_access_hears_no_more_about_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let admin = person(&world.a.admin);
    let full = set(admin, AccessLevel::Full);
    db.set_page_grant(&member, pages.restricted, full).await?;
    let less = set(person(&world.a.member), AccessLevel::Full);
    let same = db.set_page_grant(&member, pages.restricted, less).await?;
    assert!(same.readers.is_some());
    let gone = remove(person(&world.a.member));
    let gone = db.set_page_grant(&member, pages.restricted, gone).await?;
    assert_eq!(gone, AccessChanged { readers: None });
    let page = db
        .page_access(&member, pages.restricted, AccessLevel::View)
        .await;
    assert_eq!(code(page), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

#[tokio::test]
async fn a_member_is_found_by_their_address_and_by_their_whole_name() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let rename = async |actor: &Actor, name: &str| {
        let sql = "UPDATE users SET display_name = $2 WHERE id = $1";
        let renamed = sqlx::query(sql).bind(actor.id.0).bind(name);
        renamed.execute(test_db.pool()).await
    };
    rename(&world.a.guest, "Gus Example").await?;
    rename(&world.outsider, "Olga").await?;
    let share = async |who| {
        db.set_page_grant(&owner, pages.root, wish(who, AccessLevel::View))
            .await
    };
    for who in [by_email(&world.a.guest)?, by_name("gus example")?] {
        db.set_page_grant(&owner, pages.root, remove(person(&world.a.guest)))
            .await?;
        let (_, [more, _]) = told(share(who.clone()).await?)?;
        assert_eq!(more.len(), 1, "{who:?}");
        assert_eq!(more[0].0, world.a.guest.id, "{who:?}");
    }

    let before = tenant_rows(&test_db, world.a.id).await?;
    let refused = async |who, field| {
        let Err(DbError::RefusedNamed { refusal, named }) = share(who).await else {
            anyhow::bail!("it was not refused by what it is called");
        };
        assert_eq!(named.field(), field, "{named:?}");
        anyhow::Ok((refusal.code, named.says(refusal)))
    };
    // Somebody who is not in the workspace looks like nobody.
    let (elsewhere, _) = refused(by_email(&world.outsider)?, "email").await?;
    assert_eq!(elsewhere, ApiErrorCode::NotFound);
    let (_, nobody) = refused(by_name("Olga")?, "person").await?;
    assert!(!nobody.contains('@'), "{nobody}");
    // A part of a name is not enough, and says who can be meant.
    let (part, listed) = refused(by_name("Gus")?, "person").await?;
    assert_eq!(part, ApiErrorCode::NotFound);
    assert!(listed.contains(&world.a.guest.email), "{listed}");
    // Two of the same name.
    rename(&world.a.admin, "gus example").await?;
    let (several, listed) = refused(by_name("Gus Example")?, "person").await?;
    assert_eq!(several, ApiErrorCode::BadRequest);
    for actor in [&world.a.guest, &world.a.admin] {
        assert!(listed.contains(&actor.email), "{listed}");
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);

    // Whoever may not share it learns nothing about names.
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let wish = wish(by_name("Nobody")?, AccessLevel::View);
    let refused = db.set_page_grant(&member, pages.root, wish).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}

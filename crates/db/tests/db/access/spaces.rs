//! Making, listing, changing and deleting spaces.

use anyhow::Result;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, ApiTokenId, Icon, IconOrNone, NewSpace, Space,
    SpaceEdit, SpaceId, SpaceKind, SpaceName, SpaceOrder, TokenScope,
};
use zettel_db::{Committed, Readers, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::{new_space, person, remove, reorder, sees, set, touches};
use crate::support::{program, scope, token_scope, world};
use crate::tenancy::{announced, code, log, tenant_rows};

pub(super) fn rename(name: &str) -> Result<SpaceEdit> {
    let name = SpaceName::try_from(name.to_owned())?;
    Ok(SpaceEdit {
        name: Some(name),
        ..SpaceEdit::default()
    })
}

/// `""` takes the icon away.
fn icon(text: &str) -> Result<SpaceEdit> {
    let icon = Some(IconOrNone::try_from(text.to_owned())?);
    Ok(SpaceEdit {
        icon,
        ..SpaceEdit::default()
    })
}

pub(super) fn names(spaces: &[Space]) -> Vec<&str> {
    spaces.iter().map(|space| space.name.as_str()).collect()
}

#[tokio::test]
async fn everybody_lists_the_spaces_they_can_open_and_no_others() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    PageWorld::create(&test_db, &world.b).await?;
    for (actor, expected) in [
        (
            &world.a.owner,
            vec![("General", "full"), ("Garden", "full")],
        ),
        // Nobody opens a space because of their role, and a private one least of all.
        (&world.a.admin, vec![("General", "edit"), ("Board", "full")]),
        (
            &world.a.member,
            vec![("General", "edit"), ("Private", "full")],
        ),
        (&world.a.guest, vec![]),
        (&world.both, vec![("General", "edit")]),
    ] {
        let reader = scope(&db, actor, world.a.id).await?;
        let seen = sees(&test_db, &db, &reader).await?;
        let spaces: Vec<_> = seen
            .iter()
            .filter(|line| line.starts_with("space"))
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(name, level)| format!("space {name} {level}"))
            .collect();
        assert_eq!(
            spaces,
            expected.iter().collect::<Vec<_>>(),
            "{}",
            actor.email
        );
    }
    // It has a position too, which says nothing: it is behind the team spaces in any case.
    test_db
        .run(
            "UPDATE spaces SET position = 'Zz' WHERE kind = 'private'",
            &[],
        )
        .await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let spaces = db.spaces(&member).await?;
    let owner = Some(world.a.member.id);
    assert_eq!(spaces[0].kind, SpaceKind::Team);
    assert_eq!(spaces[1].kind, SpaceKind::Private { owner });

    let tree = Tree::new(&test_db, &world.a);
    tree.grant(pages.team.list, person(&world.a.guest), AccessLevel::Full)
        .await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let spaces = db.spaces(&guest).await?;
    assert_eq!(
        (names(&spaces), spaces[0].level),
        (vec!["General"], AccessLevel::Edit)
    );
    test_db.close().await
}

/// `Board` is hidden from everybody but the admin, and is between the others.
#[tokio::test]
async fn a_list_of_spaces_does_not_tell_that_there_are_others() -> Result<()> {
    let (test_db, world, db) = world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    PageWorld::create(&test_db, &world.b).await?;
    let positions = async |scope: &Scope| -> Result<Vec<String>> {
        let spaces = db.spaces(scope).await?;
        let positions = spaces
            .iter()
            .map(|space| space.position.as_str().to_owned());
        Ok(positions.collect())
    };
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    assert_eq!(positions(&owner).await?, ["a0", "a1"], "General and Garden");
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let hidden = db.create_space(&admin, &new_space("Attic", None)?).await?;
    assert_eq!(hidden.position.as_str(), "a2");
    assert_eq!(positions(&owner).await?, ["a0", "a1"]);
    // Behind three others, of which its maker sees two.
    let made = db.create_space(&owner, &new_space("Cellar", None)?).await?;
    assert_eq!(made.position.as_str(), "a2");
    test_db.close().await
}

#[tokio::test]
async fn whoever_makes_a_space_has_full_access_and_the_others_what_they_say() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let mut signals = db.signals();
    let icon = Icon::try_from("🌱".to_owned())?;
    let new = NewSpace {
        icon: Some(icon.clone()),
        ..new_space("Kitchen", Some(AccessLevel::Comment))?
    };
    let made = db.create_space(&admin, &new).await?;
    assert_eq!((&made.name, &made.icon), (&new.name, &Some(icon)));
    assert_eq!(
        (made.kind, made.level),
        (SpaceKind::Team, AccessLevel::Full)
    );
    assert_eq!(db.spaces(&admin).await?.first(), Some(&made));
    assert_eq!(log(&test_db, world.a.id).await?, ["space_created Kitchen"]);
    let list = list_of(&test_db, made.id).await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::SpacesChanged(list),
            touches(&[&world.a.admin]),
            WorkspaceSignal::AccessChanged(Readers::Everyone),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);

    for (actor, level) in [
        (&world.a.owner, Some(AccessLevel::Comment)),
        (&world.a.member, Some(AccessLevel::Comment)),
        (&world.a.guest, None),
    ] {
        let spaces = db.spaces(&scope(&db, actor, world.a.id).await?).await?;
        assert_eq!(
            spaces.first().map(|space| space.level),
            level,
            "{}",
            actor.email
        );
    }
    test_db.close().await
}

/// Whether they own the workspace or not.
#[tokio::test]
async fn a_space_for_invited_people_is_hidden_from_everybody_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let made = db.create_space(&admin, &new_space("Gifts", None)?).await?;
    for actor in [&world.a.owner, &world.both, &world.a.member, &world.a.guest] {
        let other = scope(&db, actor, world.a.id).await?;
        assert_eq!(db.spaces(&other).await?, []);
        let sharing = db.space_sharing(&other, made.id).await;
        assert_eq!(code(sharing), Some(ApiErrorCode::NotFound));
        let edited = db.edit_space(&other, made.id, &icon("")?).await;
        assert_eq!(code(edited), Some(ApiErrorCode::NotFound));
        let deleted = db.delete_space(&other, made.id).await;
        assert_eq!(code(deleted), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

#[tokio::test]
async fn only_an_admin_makes_a_space_and_only_with_a_token_for_that() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let new = new_space("Mine", None)?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    for actor in [&world.a.member, &world.a.guest] {
        let made = db
            .create_space(&scope(&db, actor, world.a.id).await?, &new)
            .await;
        assert_eq!(code(made), Some(ApiErrorCode::Forbidden));
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    let admin = &world.a.admin;
    let weak = token_scope(&test_db, &db, &world.a, admin, TokenScope::Full).await?;
    let made = db.create_space(&weak, &new).await;
    assert_eq!(code(made), Some(ApiErrorCode::Forbidden));
    let strong = token_scope(&test_db, &db, &world.a, admin, TokenScope::Admin).await?;
    assert_eq!(
        db.create_space(&strong, &new).await?.level,
        AccessLevel::Full
    );
    test_db.close().await
}

#[tokio::test]
async fn a_space_is_renamed_and_gets_an_icon_with_full_access_only() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    let renamed = db
        .edit_space(&owner, pages.team.id, &rename("Family")?)
        .await?;
    assert_eq!((renamed.name.as_str(), &renamed.icon), ("Family", &None));
    let house = icon("🏠")?;
    let changed = db.edit_space(&owner, pages.team.id, &house).await?;
    assert_eq!(
        (changed.name.as_str(), &changed.icon),
        ("Family", &Some(Icon::try_from("🏠".to_owned())?))
    );
    let cleared = db.edit_space(&owner, pages.team.id, &icon("")?).await?;
    assert_eq!(cleared, renamed);
    assert_eq!(db.spaces(&owner).await?[0], renamed);
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::SpacesChanged(pages.team.list)],
    };
    assert_eq!(announced(&mut signals), [told.clone(), told.clone(), told]);
    assert_eq!(log(&test_db, world.a.id).await?, ["space_renamed Family"]);

    // The admin may edit pages there, and that is not enough.
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let last = SpaceOrder::Last;
    for edit in [rename("Mine")?, icon("")?, reorder(last)] {
        let refused = db.edit_space(&admin, pages.team.id, &edit).await;
        assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    }
    test_db.close().await
}

/// All that one request asks for, or nothing of it.
#[tokio::test]
async fn several_things_about_a_space_change_at_once() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let all = |order| {
        anyhow::Ok(SpaceEdit {
            order: Some(order),
            icon: icon("🏠")?.icon,
            ..rename("Family")?
        })
    };
    let changed = db
        .edit_space(&owner, pages.team.id, &all(SpaceOrder::Last)?)
        .await?;
    assert_eq!(changed.name.as_str(), "Family");
    assert!(changed.icon.is_some());
    let before = tenant_rows(&test_db, world.a.id).await?;
    let nowhere = SpaceOrder::After {
        space_id: SpaceId::generate(),
    };
    let edit = SpaceEdit {
        name: rename("Work")?.name,
        ..all(nowhere)?
    };
    let refused = db.edit_space(&owner, pages.team.id, &edit).await;
    assert_eq!(code(refused), Some(ApiErrorCode::BadRequest));
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    test_db.close().await
}

/// Its owner has full access to it, and still cannot.
#[tokio::test]
async fn a_private_space_stays_what_it_is() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    let (space, conflict) = (pages.private.id, Some(ApiErrorCode::Conflict));
    for order in [
        SpaceOrder::First,
        SpaceOrder::After {
            space_id: pages.team.id,
        },
    ] {
        let moved = db.edit_space(&member, space, &reorder(order)).await;
        assert_eq!(code(moved), conflict);
    }
    assert_eq!(
        code(db.edit_space(&member, space, &rename("Ours")?).await),
        conflict
    );
    let share = set(person(&world.a.admin), AccessLevel::View);
    assert_eq!(
        code(db.set_space_grant(&member, space, share).await),
        conflict
    );
    let sql = "DELETE FROM pages WHERE id = $1";
    sqlx::query(sql)
        .bind(pages.diary.0)
        .execute(test_db.pool())
        .await?;
    assert_eq!(code(db.delete_space(&member, space).await), conflict);
    let now = tenant_rows(&test_db, world.a.id).await?;
    let changed: Vec<_> = before.iter().zip(&now).filter(|(a, b)| a != b).collect();
    assert_eq!(changed.len(), 1, "only the page is gone: {changed:?}");

    let decorated = db.edit_space(&member, space, &icon("🔒")?).await?;
    assert_eq!(decorated.icon, Some(Icon::try_from("🔒".to_owned())?));
    // Nobody else learns that it is private, or that it is there.
    for actor in [&world.a.owner, &world.a.admin] {
        let other = scope(&db, actor, world.a.id).await?;
        let refused = db.edit_space(&other, space, &rename("Ours")?).await;
        assert_eq!(code(refused), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

#[tokio::test]
async fn only_an_empty_space_is_deleted_and_its_trash_counts() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let conflict = Some(ApiErrorCode::Conflict);
    assert_eq!(code(db.delete_space(&owner, pages.team.id).await), conflict);

    let left = tree.page(pages.empty.top(), "Seeds").await?;
    // A page that the owner cannot open counts as well.
    tree.restrict(left).await?;
    tree.trash(left).await?;
    assert_eq!(
        code(db.delete_space(&owner, pages.empty.id).await),
        conflict
    );
    sqlx::query("DELETE FROM pages WHERE id = $1")
        .bind(left.0)
        .execute(test_db.pool())
        .await?;

    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let hidden = db.delete_space(&admin, pages.empty.id).await;
    assert_eq!(code(hidden), Some(ApiErrorCode::NotFound));
    let readable = db.delete_space(&admin, pages.team.id).await;
    assert_eq!(code(readable), Some(ApiErrorCode::Forbidden));

    let mut signals = db.signals();
    db.delete_space(&owner, pages.empty.id).await?;
    assert_eq!(names(&db.spaces(&owner).await?), ["General"]);
    assert_eq!(log(&test_db, world.a.id).await?, ["space_deleted Garden"]);
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::SpacesChanged(pages.empty.list),
            WorkspaceSignal::AccessChanged(Readers::Of(vec![pages.empty.list])),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);
    let again = db.delete_space(&owner, pages.empty.id).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// A socket that was opened with one of them has to be closed, and nothing else says that it is over.
#[tokio::test]
async fn deleting_a_space_ends_the_tokens_for_it_and_says_so() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (a, owner) = (&world.a, &world.a.owner);
    for (actor, space) in [
        (owner, pages.empty.id),
        (&a.member, pages.empty.id),
        (owner, pages.team.id),
    ] {
        a.space_token(&test_db, actor, TokenScope::Read, space)
            .await?;
    }
    let tokens = async |space: SpaceId| -> Result<Vec<uuid::Uuid>> {
        let sql = "SELECT id FROM api_tokens WHERE space_id = $1";
        let found = sqlx::query_scalar(sql).bind(space.0);
        Ok(found.fetch_all(test_db.pool()).await?)
    };
    let doomed = tokens(pages.empty.id).await?;
    assert_eq!(doomed.len(), 2);
    let mut signals = db.signals();
    db.delete_space(&scope(&db, owner, a.id).await?, pages.empty.id)
        .await?;
    let told = announced(&mut signals);
    let Some(Committed::Workspace { signals: told, .. }) = told.first() else {
        anyhow::bail!("nothing was announced");
    };
    for token in doomed {
        let ended = WorkspaceSignal::TokenEnded(ApiTokenId(token));
        assert!(told.contains(&ended), "{told:?}");
    }
    assert_eq!(told.len(), 4, "two tokens, the space and its readers");
    let others = tokens(pages.team.id).await?;
    assert_eq!(others.len(), 1, "the one for another space stays");
    test_db.close().await
}

/// The level before the kind and the pages: nothing is told about a space to somebody who only reads it.
#[tokio::test]
async fn somebody_with_less_than_full_access_learns_nothing_from_a_refusal() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let admin = person(&world.a.admin);
    for list in [pages.private.list, pages.empty.list] {
        tree.grant(list, admin, AccessLevel::Edit).await?;
    }
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    for space in [pages.private.id, pages.empty.id, pages.team.id] {
        let refused = [
            code(db.edit_space(&admin, space, &rename("Mine")?).await),
            code(db.delete_space(&admin, space).await),
            code(
                db.set_space_grant(&admin, space, remove(person(&world.a.owner)))
                    .await,
            ),
        ];
        assert_eq!(refused, [Some(ApiErrorCode::Forbidden); 3]);
    }
    test_db.close().await
}

#[tokio::test]
async fn a_program_that_only_edits_does_not_change_a_space() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = &world.a.owner;
    let edits = token_scope(&test_db, &db, &world.a, owner, TokenScope::Write).await?;
    let refused = db.edit_space(&edits, pages.team.id, &rename("Mine")?).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    let shares = token_scope(&test_db, &db, &world.a, owner, TokenScope::Full).await?;
    db.edit_space(&shares, pages.team.id, &rename("Ours")?)
        .await?;
    test_db.close().await
}

#[tokio::test]
async fn a_space_of_another_workspace_does_not_exist() -> Result<()> {
    let (test_db, world, db) = world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    // Full access to everything of B, for somebody who is also in A.
    let all = "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
               SELECT workspace_id, id, $1, 40 FROM access_lists WHERE workspace_id = $2";
    sqlx::query(all)
        .bind(world.both.id.0)
        .bind(world.b.id.0)
        .execute(test_db.pool())
        .await?;
    let before = tenant_rows(&test_db, world.b.id).await?;
    let both = scope(&db, &world.both, world.a.id).await?;
    let not_found = Some(ApiErrorCode::NotFound);
    for space in [b.empty.id, SpaceId::generate()] {
        assert_eq!(
            code(db.edit_space(&both, space, &rename("Mine")?).await),
            not_found
        );
        assert_eq!(code(db.delete_space(&both, space).await), not_found);
        let share = set(person(&world.both), AccessLevel::View);
        assert_eq!(
            code(db.set_space_grant(&both, space, share).await),
            not_found
        );
        assert_eq!(code(db.space_sharing(&both, space).await), not_found);
    }
    assert_eq!(tenant_rows(&test_db, world.b.id).await?, before);
    test_db.close().await
}

#[tokio::test]
async fn a_token_for_one_space_is_told_about_its_own_space_only() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let secret = world.a.space_token(
        &test_db,
        &world.a.member,
        TokenScope::Write,
        pages.private.id,
    );
    let confined = program(&db, &world.a, secret.await?).await?;
    let spaces = db.spaces(&confined).await?;
    assert_eq!(names(&spaces), ["Private"]);
    assert_eq!(
        (spaces[0].position.as_str(), spaces[0].level),
        ("a0", AccessLevel::Edit)
    );
    let member = world.a.member.id.0.to_string();
    let remove = "DELETE FROM access_grants WHERE user_id = $1::uuid";
    test_db.run(remove, &[&member]).await?;
    assert_eq!(db.spaces(&confined).await?, []);
    test_db.close().await
}

async fn list_of(test_db: &TestDb, space: SpaceId) -> Result<AccessListId> {
    let sql = "SELECT id FROM access_lists WHERE space_id = $1 AND page_id IS NULL";
    let list = sqlx::query_scalar(sql)
        .bind(space.0)
        .fetch_one(test_db.pool())
        .await?;
    Ok(AccessListId(list))
}

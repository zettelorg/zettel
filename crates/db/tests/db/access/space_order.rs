//! The order of spaces.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiErrorCode, SpaceEdit, SpaceId, SpaceOrder};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Fixture, PageWorld, TestSpace, Tree};

use super::spaces::names;
use super::{new_space, person};
use crate::support::{scope, world};
use crate::tenancy::{announced, code};

/// Four team spaces: the owner opens the first and the last two, and the second is hidden from them.
async fn four(test_db: &TestDb, workspace: &Fixture) -> Result<[TestSpace; 4]> {
    let tree = Tree::new(test_db, workspace);
    let mut spaces = Vec::new();
    for (name, reader) in [
        ("A", &workspace.owner),
        ("hidden", &workspace.admin),
        ("C", &workspace.owner),
        ("D", &workspace.owner),
    ] {
        let space = tree.team_space(name).await?;
        tree.grant(space.list, person(reader), AccessLevel::Full)
            .await?;
        spaces.push(space);
    }
    spaces
        .try_into()
        .map_err(|made| anyhow::anyhow!("not four: {made:?}"))
}

/// All of them as they are stored, hidden ones included.
async fn stored(test_db: &TestDb) -> Result<Vec<(String, String)>> {
    let sql = "SELECT name, position FROM spaces WHERE kind = 'team' ORDER BY position";
    Ok(sqlx::query_as(sql).fetch_all(test_db.pool()).await?)
}

fn order_of(stored: &[(String, String)]) -> Vec<&str> {
    stored.iter().map(|(name, _)| name.as_str()).collect()
}

/// Otherwise nothing could be put between two of them. A private space is not in this order.
#[tokio::test]
async fn two_team_spaces_never_have_the_same_position() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let (a, b) = (Tree::new(&test_db, &world.a), Tree::new(&test_db, &world.b));
    let first = a.team_space("First").await?;
    let second = a.team_space("Second").await?;
    let private = a.private_space(&world.a.member).await?;
    let elsewhere = b.team_space("First").await?;
    let same = "UPDATE spaces s SET position = f.position FROM spaces f
                 WHERE s.id = $1 AND f.id = $2";
    for (space, is_refused) in [(second, true), (private, false), (elsewhere, false)] {
        let done = sqlx::query(same)
            .bind(space.id.0)
            .bind(first.id.0)
            .execute(test_db.pool())
            .await;
        assert_eq!(done.is_err(), is_refused, "{done:?}");
        if let Err(error) = done {
            let error = error.into_database_error().context("not from Postgres")?;
            assert_eq!(error.constraint(), Some("spaces_team_position_key"));
        }
    }
    test_db.close().await
}

#[tokio::test]
async fn a_space_goes_first_last_and_next_to_another() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let [a, _, c, d] = four(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let (first, last) = (SpaceOrder::First, SpaceOrder::Last);
    let before = |space: TestSpace| SpaceOrder::Before { space_id: space.id };
    let after = |space: TestSpace| SpaceOrder::After { space_id: space.id };
    for (space, order, seen, all) in [
        (d, first, ["D", "A", "C"], ["D", "A", "hidden", "C"]),
        (d, last, ["A", "C", "D"], ["A", "hidden", "C", "D"]),
        // Next to what was named, and not on the place of the hidden one.
        (d, after(a), ["A", "D", "C"], ["A", "D", "hidden", "C"]),
        (d, before(c), ["A", "D", "C"], ["A", "hidden", "D", "C"]),
        (a, after(c), ["D", "C", "A"], ["hidden", "D", "C", "A"]),
        (a, before(d), ["A", "D", "C"], ["hidden", "A", "D", "C"]),
        // Where it is already.
        (a, before(d), ["A", "D", "C"], ["hidden", "A", "D", "C"]),
    ] {
        let mut signals = db.signals();
        let moved = db
            .edit_space(&owner, space.id, &SpaceEdit::Reorder { order })
            .await?;
        let spaces = db.spaces(&owner).await?;
        assert_eq!(names(&spaces), seen);
        assert_eq!(order_of(&stored(&test_db).await?), all);
        // The same in every answer, and nothing in it hints at the hidden one.
        let positions: Vec<_> = spaces.iter().map(|space| space.position.as_str()).collect();
        assert_eq!(positions, ["a0", "a1", "a2"]);
        assert!(spaces.contains(&moved));
        let told = Committed::Workspace {
            id: world.a.id,
            signals: vec![WorkspaceSignal::SpacesChanged(space.list)],
        };
        assert_eq!(announced(&mut signals), [told]);
    }
    test_db.close().await
}

#[tokio::test]
async fn a_hidden_neighbour_and_an_unknown_one_are_the_same() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let elsewhere = PageWorld::create(&test_db, &world.b).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut answers = Vec::new();
    for space_id in [
        pages.closed.id,
        pages.private.id,
        elsewhere.team.id,
        SpaceId::generate(),
        // It cannot be next to itself.
        pages.team.id,
    ] {
        for order in [
            SpaceOrder::Before { space_id },
            SpaceOrder::After { space_id },
        ] {
            let moved = db
                .edit_space(&owner, pages.team.id, &SpaceEdit::Reorder { order })
                .await;
            answers.push(moved.err().context("it found the neighbour")?);
        }
    }
    let message = answers[0].to_string();
    for answer in answers {
        assert_eq!(answer.to_string(), message);
        assert_eq!(code::<()>(Err(answer)), Some(ApiErrorCode::BadRequest));
    }
    test_db.close().await
}

/// The position of the hidden space is taken, and only the index of Postgres would say so.
#[tokio::test]
async fn a_new_space_does_not_collide_with_a_hidden_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let [_, _, c, d] = four(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    db.delete_space(&owner, c.id).await?;
    db.delete_space(&owner, d.id).await?;
    // The admin sees only "hidden", which is the last one now, and the owner only "A".
    db.create_space(&owner, &new_space("E", None)?).await?;
    db.create_space(&admin, &new_space("F", None)?).await?;
    assert_eq!(
        order_of(&stored(&test_db).await?),
        ["A", "hidden", "E", "F"]
    );
    assert_eq!(names(&db.spaces(&owner).await?), ["A", "E"]);
    test_db.close().await
}

/// Positions get longer every time that something goes between the same two.
#[tokio::test]
async fn spaces_are_renumbered_before_positions_get_too_long() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let [a, hidden, c, d] = four(&test_db, &world.a).await?;
    let lists = [a.list, hidden.list, c.list, d.list];
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    let (mut renumbered, mut before) = (0, stored(&test_db).await?);
    // `c` and `d` take turns right behind `a`.
    for round in 0..800 {
        let (space, order) = (
            if round % 2 == 0 { c } else { d },
            SpaceOrder::After { space_id: a.id },
        );
        db.edit_space(&owner, space.id, &SpaceEdit::Reorder { order })
            .await?;
        let told = announced(&mut signals);
        let [Committed::Workspace { signals: told, .. }] = &told[..] else {
            anyhow::bail!("not one change: {told:?}");
        };
        if told.len() > 1 {
            renumbered += 1;
            let all = lists.map(WorkspaceSignal::SpacesChanged);
            assert!(all.iter().all(|list| told.contains(list)), "{told:?}");
        }
        let stored = stored(&test_db).await?;
        if told.len() > 1 {
            // Behind all the old ones. Otherwise it would depend on which row Postgres takes first
            // whether two of them meet.
            let (first, last) = (stored.first(), before.last());
            let is_behind = first
                .zip(last)
                .is_some_and(|(first, last)| first.1 > last.1);
            assert!(is_behind, "{before:?} became {stored:?}");
        }
        let expected = if round % 2 == 0 {
            ["A", "C", "D", "hidden"]
        } else {
            ["A", "D", "C", "hidden"]
        };
        if round > 0 {
            assert_eq!(order_of(&stored), expected);
        }
        assert!(
            stored.iter().all(|(_, position)| position.len() <= 64),
            "{stored:?}"
        );
        before = stored;
    }
    assert!(renumbered > 0, "it never got that far");
    test_db.close().await
}

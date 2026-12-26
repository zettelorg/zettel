//! Long chains of lists with many different grants, in two workspaces, against a walk from list to
//! list in Rust.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use zettel_api::{
    AccessLevel, AccessListId, Grantee, GroupId, PageId, ParentRef, TokenScope, UserId,
};
use zettel_db::{Db, Scope, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, Tree};

use crate::support::{scope, world};

/// One page in a random forest. Numbers are cut to what there is.
#[derive(Debug, Clone)]
struct Sketch {
    /// A page made before it, or the space.
    below: usize,
    extends: bool,
    grants: Vec<(usize, AccessLevel)>,
}

fn sketches(count: usize) -> Result<Vec<Sketch>> {
    let level = prop::sample::select(vec![
        AccessLevel::View,
        AccessLevel::Comment,
        AccessLevel::Edit,
        AccessLevel::Full,
    ]);
    let grants = prop::collection::vec((any::<usize>(), level), 0..3);
    // Three in four extend, so that chains get long.
    let sketch = (any::<usize>(), prop::bool::weighted(0.75), grants).prop_map(
        |(below, extends, grants)| Sketch {
            below,
            extends,
            grants,
        },
    );
    let all = prop::collection::vec(sketch, count);
    // The same every time.
    let tree = all.new_tree(&mut TestRunner::deterministic());
    Ok(tree
        .map_err(|reason| anyhow::anyhow!("{reason}"))?
        .current())
}

#[derive(Debug, Default)]
struct List {
    above: Option<AccessListId>,
    grants: HashMap<Grantee, AccessLevel>,
}

/// What the test knows about one workspace.
struct Forest {
    lists: HashMap<AccessListId, List>,
    pages: Vec<(PageId, AccessListId)>,
    members: HashMap<GroupId, Vec<UserId>>,
    guest: UserId,
}

impl Forest {
    async fn grow(db: &TestDb, workspace: &Fixture, second_owner: &Actor) -> Result<Self> {
        let Fixture {
            owner,
            admin,
            member,
            guest,
            ..
        } = workspace;
        let mut members = HashMap::new();
        for (name, people) in [
            ("Staff", vec![admin, member]),
            ("Friends of Gus", vec![guest, second_owner]),
        ] {
            let ids = people.iter().map(|actor| actor.id).collect();
            members.insert(workspace.group_of(db, name, &people).await?, ids);
        }
        let people = [owner, admin, member, guest, second_owner];
        let mut grantees: Vec<Grantee> = people
            .map(|actor| Grantee::User { user_id: actor.id })
            .into();
        let mut groups: Vec<_> = members.keys().copied().collect();
        groups.sort();
        grantees.extend(
            groups
                .into_iter()
                .map(|group_id| Grantee::Group { group_id }),
        );
        grantees.push(Grantee::Everyone);

        let tree = Tree::new(db, workspace);
        let space = tree.team_space("Forest").await?;
        let mut forest = Self {
            lists: HashMap::from([(space.list, List::default())]),
            pages: Vec::new(),
            members,
            guest: guest.id,
        };
        let mut places = vec![(space.top(), space.list)];
        for sketch in sketches(120)? {
            let (parent, above) = places[sketch.below % places.len()];
            let page_id = tree.page(parent, "tree").await?;
            let (own, above) = if sketch.extends {
                (tree.extend(page_id).await?, Some(above))
            } else {
                (tree.restrict(page_id).await?, None)
            };
            let mut list = List {
                above,
                ..List::default()
            };
            for (who, level) in sketch.grants {
                list.grants.insert(grantees[who % grantees.len()], level);
            }
            for (grantee, level) in &list.grants {
                tree.grant(own, *grantee, *level).await?;
            }
            forest.lists.insert(own, list);
            forest.pages.push((page_id, own));
            places.push((ParentRef::Page { page_id }, own));
        }
        Ok(forest)
    }

    /// From list to list, looking at every grant.
    fn level(&self, person: UserId, list: AccessListId) -> Option<AccessLevel> {
        let is_guest = person == self.guest;
        let mut best = None;
        let mut next = Some(list);
        while let Some(list) = next.and_then(|id| self.lists.get(&id)) {
            for (grantee, level) in &list.grants {
                let counts = match grantee {
                    Grantee::Everyone => !is_guest,
                    Grantee::User { user_id } => *user_id == person,
                    Grantee::Group { group_id } => self.members[group_id].contains(&person),
                };
                if counts {
                    best = best.max(Some(*level));
                }
            }
            next = list.above;
        }
        best.map(|level| {
            if is_guest {
                level.min(AccessLevel::Edit)
            } else {
                level
            }
        })
    }
}

/// `person` in `here`, against what they should see there and that they see nothing of `elsewhere`.
async fn compare(
    db: &Db,
    scope: &Scope,
    here: &Forest,
    elsewhere: &Forest,
    ceiling: AccessLevel,
) -> Result<usize> {
    let person = scope.user_id();
    let lists = db.readable_lists(scope).await?;
    let mut seen = 0;
    for list in here.lists.keys() {
        let expected = here.level(person, *list).map(|level| level.min(ceiling));
        assert_eq!(lists.level(*list), expected, "{person:?} on {list:?}");
        seen += usize::from(expected.is_some());
    }
    for list in elsewhere.lists.keys() {
        assert_eq!(lists.level(*list), None, "a list of another workspace");
    }
    for (page, list) in &here.pages {
        let found = db.page_access(scope, *page, AccessLevel::View).await;
        assert_eq!(found.ok().map(|page| page.level()), lists.level(*list));
    }
    for (page, _) in &elsewhere.pages {
        assert!(
            db.page_access(scope, *page, AccessLevel::View)
                .await
                .is_err()
        );
    }
    Ok(seen)
}

#[tokio::test]
async fn long_chains_give_what_a_walk_gives_and_nothing_of_another_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    for (workspace, here, elsewhere) in [(&world.a, &a, &b), (&world.b, &b, &a)] {
        let Fixture {
            owner,
            admin,
            member,
            guest,
            ..
        } = workspace;
        for actor in [owner, admin, member, guest, &world.both] {
            let scope = scope(&db, actor, workspace.id).await?;
            let seen = compare(&db, &scope, here, elsewhere, AccessLevel::Full).await?;
            assert!(
                (10..here.lists.len()).contains(&seen),
                "{seen} proves little"
            );
        }
    }
    test_db.close().await
}

#[tokio::test]
async fn a_token_that_can_only_read_never_gets_more_than_view() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    for (word, ceiling) in [
        (TokenScope::Read, AccessLevel::View),
        (TokenScope::Write, AccessLevel::Full),
    ] {
        let secret = world.a.api_token(&test_db, &world.a.member, word).await?;
        let secret = zettel_api::ApiTokenSecret::try_from(secret)?;
        let token = db.principal_by_token(&SecretHash::of(&secret)).await?;
        let scope = db.enter(&token.context("no token")?, world.a.id).await?;
        compare(&db, &scope, &a, &b, ceiling).await?;
    }
    test_db.close().await
}

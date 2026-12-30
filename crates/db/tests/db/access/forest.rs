//! Long chains of lists with many different grants, in two workspaces, against a walk from list to
//! list in Rust.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use zettel_api::{
    AccessLevel, AccessListId, Grantee, GroupId, PageId, ParentRef, SpaceId, TokenScope, UserId,
    WorkspaceRole,
};
use zettel_db::{Db, PagePlace, Principal, Reach, Refusal, Standing, Visit};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, AssistantWorld, Fixture, TestSpace, Tree};

use crate::support::{principal, refusal, session_hash, token_holder, world};

/// One page in a random forest. Numbers are cut to what there is.
#[derive(Debug, Clone)]
struct Sketch {
    /// A page made before it, or the space.
    below: usize,
    extends: bool,
    grants: Vec<(usize, AccessLevel)>,
}

fn sketches(count: usize) -> Result<Vec<Sketch>> {
    let level = prop::sample::select(AccessLevel::ALL.to_vec());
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
pub(super) struct List {
    pub(super) above: Option<AccessListId>,
    pub(super) grants: HashMap<Grantee, AccessLevel>,
    /// The space of what it is about, also if it starts afresh.
    space: Option<SpaceId>,
}

/// What the test knows about one workspace.
pub(super) struct Forest {
    pub(super) lists: HashMap<AccessListId, List>,
    /// The default list of each space.
    pub(super) spaces: Vec<TestSpace>,
    pub(super) people: Vec<UserId>,
    pub(super) pages: Vec<(PageId, AccessListId)>,
    pub(super) members: HashMap<GroupId, Vec<UserId>>,
    guests: Vec<UserId>,
    /// The spaces that the assistant may read.
    pub(super) open: Vec<SpaceId>,
}

impl Forest {
    pub(super) async fn grow(
        db: &TestDb,
        workspace: &Fixture,
        second_owner: &Actor,
    ) -> Result<Self> {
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
        let mut forest = Self {
            lists: HashMap::new(),
            spaces: Vec::new(),
            people: people.iter().map(|actor| actor.id).collect(),
            pages: Vec::new(),
            members,
            guests: vec![guest.id],
            open: Vec::new(),
        };
        let mut places = Vec::new();
        let some = Grantee::User { user_id: owner.id };
        for (name, who) in [
            ("Forest", [some, grantees[people.len()]]),
            ("Grove", [some, Grantee::Everyone]),
        ] {
            let space = tree.team_space(name).await?;
            let mut list = List {
                space: Some(space.id),
                ..List::default()
            };
            for grantee in who {
                tree.grant(space.list, grantee, AccessLevel::Edit).await?;
                list.grants.insert(grantee, AccessLevel::Edit);
            }
            forest.lists.insert(space.list, list);
            forest.spaces.push(space);
            places.push((space.top(), space.list));
        }
        for sketch in sketches(120)? {
            let (parent, above) = places[sketch.below % places.len()];
            let space = forest.lists[&above].space;
            let page_id = tree.page(parent, "tree").await?;
            let (own, above) = if sketch.extends {
                (tree.extend(page_id).await?, Some(above))
            } else {
                (tree.restrict(page_id).await?, None)
            };
            let mut list = List {
                above,
                space,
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

    pub(super) fn is_guest(&self, person: UserId) -> bool {
        self.guests.contains(&person)
    }

    /// From list to list, looking at every grant.
    fn level(&self, person: UserId, list: AccessListId) -> Option<AccessLevel> {
        let is_guest = self.is_guest(person);
        let best = self.granted(person, list);
        best.map(|level| {
            if is_guest {
                level.min(AccessLevel::Edit)
            } else {
                level
            }
        })
    }

    /// The highest level in the grants for this person, whatever they may have at most.
    pub(super) fn granted(&self, person: UserId, list: AccessListId) -> Option<AccessLevel> {
        let is_guest = self.is_guest(person);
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
        best
    }

    /// One more guest, who is given full access on every third list from `first` on: more than a guest ever has.
    pub(super) async fn generous_to(
        &mut self,
        db: &TestDb,
        workspace: &Fixture,
        (name, first): (&str, usize),
    ) -> Result<Actor> {
        let guest = workspace.person(db, name, WorkspaceRole::Guest).await?;
        let grantee = Grantee::User { user_id: guest.id };
        let tree = Tree::new(db, workspace);
        for (_, list) in self.pages.iter().skip(first).step_by(3) {
            tree.grant(*list, grantee, AccessLevel::Full).await?;
            let known = self.lists.get_mut(list).context("a list of a page")?;
            known.grants.insert(grantee, AccessLevel::Full);
        }
        self.people.push(guest.id);
        self.guests.push(guest.id);
        Ok(guest)
    }

    /// Who can read the pages of `written` and not those of a list in `read`, if anybody.
    fn told_something_new(
        &self,
        written: AccessListId,
        read: &[AccessListId],
    ) -> Vec<(UserId, AccessListId)> {
        let can_read = |person: &UserId, list| self.level(*person, list).is_some();
        let readers = self.people.iter().filter(|who| can_read(who, written));
        readers
            .flat_map(|who| read.iter().map(move |list| (*who, *list)))
            .filter(|(who, list)| !can_read(who, *list))
            .collect()
    }

    /// The same for a program that goes no further than `reach`. Up to the top: a list that starts
    /// afresh on the way is not in the space, and one below the space's own has more readers than that. The
    /// assistant has every list of a space that is open to it, also one that starts afresh.
    fn level_within(
        &self,
        reach: Reach,
        person: UserId,
        list: AccessListId,
    ) -> Option<AccessLevel> {
        let level = self.level(person, list)?;
        let space = match reach {
            Reach::Workspace => return Some(level),
            Reach::Space(space) => space,
            Reach::OpenToAssistant => {
                let space = self.lists[&list].space;
                return space
                    .is_some_and(|space| self.open.contains(&space))
                    .then_some(level);
            }
        };
        let mut top = list;
        while let Some(above) = self.lists[&top].above {
            top = above;
        }
        let default = self.spaces.iter().find(|known| known.id == space)?.list;
        match (top == default, list == default) {
            (false, _) => None,
            (true, true) => Some(level),
            (true, false) => Some(level.min(AccessLevel::View)),
        }
    }
}

/// `person` in `here`, against what they should see there and that they see nothing of `elsewhere`.
async fn compare(
    db: &Db,
    caller: &Principal,
    workspace: &Fixture,
    here: &Forest,
    elsewhere: &Forest,
    ceiling: AccessLevel,
) -> Result<usize> {
    let scope = &db.enter(caller, workspace.id).await?;
    let person = scope.user_id();
    let lists = db.readable_lists(scope).await?;
    let mut seen = 0;
    for list in here.lists.keys() {
        let expected = here.level_within(scope.reach(), person, *list);
        let expected = expected.map(|level| level.min(ceiling));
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
    let both = here.pages.iter().chain(&elsewhere.pages);
    let visits = both.map(|(page, _)| Visit {
        caller,
        page: *page,
    });
    let visits: Vec<_> = visits.collect();
    let standings = db.standings(scope.workspace_id(), &visits).await?;
    // The assistant keeps no page open: a connection that shows its credential is one of nobody.
    let (stays, gone) = match scope.reach() {
        Reach::Workspace | Reach::Space(_) => (true, Standing::NoPage),
        Reach::OpenToAssistant => (false, Standing::SignedOut),
    };
    for ((page, list), standing) in here.pages.iter().zip(&standings) {
        let level = lists.level(*list).filter(|_| stays);
        let expected = level.map_or(gone, |level| {
            let place = PagePlace::Live;
            Standing::May { level, place }
        });
        assert_eq!(*standing, expected, "{person:?} on {page:?}");
    }
    let foreign = &standings[here.pages.len()..];
    assert!(foreign.iter().all(|standing| *standing == gone));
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
            let caller = principal(&db, actor).await?;
            let full = AccessLevel::Full;
            let seen = compare(&db, &caller, workspace, here, elsewhere, full).await?;
            assert!(
                (10..here.lists.len()).contains(&seen),
                "{seen} proves little"
            );
        }
    }
    test_db.close().await
}

#[tokio::test]
async fn a_token_never_gets_more_than_its_scope_allows() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    for (word, ceiling) in [
        (TokenScope::Read, AccessLevel::View),
        (TokenScope::Write, AccessLevel::Edit),
        (TokenScope::Full, AccessLevel::Full),
    ] {
        let secret = world.a.api_token(&test_db, &world.a.member, word).await?;
        let caller = token_holder(&db, secret).await?;
        compare(&db, &caller, &world.a, &a, &b, ceiling).await?;
    }
    test_db.close().await
}

/// What a token for one space is for: a program that writes down what it reads tells nobody anything
/// they could not read before.
#[tokio::test]
async fn whoever_reads_what_a_confined_token_writes_can_read_all_that_it_reads() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    let people = [
        &world.a.owner,
        &world.a.admin,
        &world.a.member,
        &world.a.guest,
        &world.both,
    ];
    let (mut writable, mut read_only) = (0, 0);
    for actor in people {
        for space in &a.spaces {
            let secret = world
                .a
                .space_token(&test_db, actor, TokenScope::Write, space.id)
                .await?;
            let caller = token_holder(&db, secret).await?;
            compare(&db, &caller, &world.a, &a, &b, AccessLevel::Edit).await?;
            let scope = db.enter(&caller, world.a.id).await?;
            let lists = db.readable_lists(&scope).await?;
            let read = a.lists.keys().copied();
            let read: Vec<_> = read.filter(|list| lists.level(*list).is_some()).collect();
            for written in &read {
                if lists.level(*written) < Some(AccessLevel::Edit) {
                    read_only += 1;
                    continue;
                }
                writable += 1;
                let told = a.told_something_new(*written, &read);
                assert_eq!(told, [], "{} writes to {written:?}", actor.email);
            }
        }
    }
    assert!(
        writable > 3 && read_only > 20,
        "{writable} and {read_only} prove little"
    );
    test_db.close().await
}

/// The assistant reads what its person reads, in the spaces that are open to it, and no more than a reader.
/// Its person may do everything in a closed space: nothing of it is there.
#[tokio::test]
async fn the_assistant_reads_for_its_person_in_open_spaces_and_nowhere_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    let assistant = AssistantWorld::create(&test_db, &world.a).await?;
    let Fixture {
        owner,
        admin,
        member,
        guest,
        ..
    } = &world.a;
    let people = [owner, admin, member, &world.both];
    for person in &people[1..] {
        assistant.agree(&test_db, &world.a, person).await?;
    }
    let asking = async |actor: &Actor| {
        let found = db.assistant_by_session(&session_hash(actor)?).await?;
        found.context("not signed in")
    };
    let view = AccessLevel::View;
    for actor in people {
        let caller = asking(actor).await?;
        let seen = compare(&db, &caller, &world.a, &a, &b, view).await?;
        assert_eq!(seen, 0, "every space is closed");
    }
    let (forest, grove) = (a.spaces[0].id, a.spaces[1].id);
    for (open, least) in [
        (vec![forest], 5),
        (vec![forest, grove], 10),
        (vec![grove], 5),
    ] {
        for space in [forest, grove] {
            let word = if open.contains(&space) {
                "open"
            } else {
                "closed"
            };
            let sql = "UPDATE spaces SET assistant = $2 WHERE id = $1::uuid";
            test_db.run(sql, &[&space.0.to_string(), word]).await?;
        }
        a.open.clone_from(&open);
        for actor in people {
            let caller = asking(actor).await?;
            let seen = compare(&db, &caller, &world.a, &a, &b, view).await?;
            assert!(seen >= least, "{seen} of {open:?} prove little");
        }
    }
    // A guest has no assistant, and somebody who is not in the workspace is told that it is not there.
    let refused = db.enter(&asking(guest).await?, world.a.id).await;
    assert_eq!(refusal(refused)?, Refusal::ASSISTANT_FOR_MEMBERS);
    let refused = db.enter(&asking(&world.b.owner).await?, world.a.id).await;
    assert_eq!(refusal(refused)?, Refusal::NO_WORKSPACE);
    test_db.close().await
}

//! The rule about who can read what is asked in two forms: about every list of a workspace, and about the few that a
//! statement names (`readable_cte!`). They have to say the same of every page, to everybody.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, PageId, PageNode, PlaceNow, TokenScope};
use zettel_db::{Authority, Db, PageIds, Principal, Reach, Scope};
use zettel_test_support::fixtures::{Actor, AssistantWorld};

use super::forest::Forest;
use crate::support::{principal, session_hash, token_holder, world};

/// All pages of both workspaces as the first form gives them.
async fn by_all_lists(
    db: &Db,
    scope: &Scope,
    pages: &[PageId],
) -> Result<HashMap<PageId, PageNode>> {
    let mut nodes = HashMap::new();
    for some in pages.chunks(PageIds::MAX) {
        let found = db.pages_by_id(scope, &some.to_vec().try_into()?).await?;
        nodes.extend(found.into_iter().map(|node| (node.id, node)));
    }
    Ok(nodes)
}

/// Whatever is asked about one page or one space, against what is asked about many. Returns how many pages there were.
async fn compare(
    db: &Db,
    caller: &Principal,
    here: &Forest,
    elsewhere: &Forest,
    scope: &Scope,
) -> Result<usize> {
    let lists = db.readable_lists(scope).await?;
    let both = here.pages.iter().chain(&elsewhere.pages);
    let pages: Vec<_> = both.clone().map(|(page, _)| *page).collect();
    let nodes = by_all_lists(db, scope, &pages).await?;
    for (page, list) in both {
        let who = (caller.user_id(), scope.reach(), page);
        let node = nodes.get(page);
        assert_eq!(node.map(|node| node.level), lists.level(*list), "{who:?}");

        let access = db.page_access(scope, *page, AccessLevel::View).await.ok();
        let level = access.as_ref().map(|access| access.level());
        assert_eq!(level, lists.level(*list), "{who:?}");
        let alone = db.page_for(scope, *page).await.ok();
        assert_eq!(alone.map(PageNode::from).as_ref(), node, "{who:?}");
        // How many read it is told to whoever reads it, and what its space is called to whoever opens that.
        let audience = db.page_audience(scope, *page).await.ok();
        let space = audience.map(|audience| audience.space.is_some());
        assert_eq!(
            space,
            node.map(|node| node.in_space_id.is_some()),
            "{who:?}"
        );
        if scope.authority() != Authority::Assistant {
            let (_, again) = db.enter_again_at(scope, *page).await?;
            assert_eq!(again.map(|again| again.level()), level, "{who:?}");
        }
        let Some(access) = access else { continue };
        // Where it is, what is above it and what they may do there are all in this.
        let read = db.page(&access).await?;
        assert_eq!(Some(&PageNode::from(read.clone())), node, "{who:?}");
        // Each step of the way has a list, and this asks about all lists there are.
        let facts = db.page_facts(&access).await?;
        assert_eq!(read.path, facts.way.path, "{who:?}");
        let place = PlaceNow::new(read.placement(), read.in_space_id);
        assert_eq!(facts.place, place, "{who:?}");
        let said = (read.parent_page_id, read.space_id, read.detached);
        assert_eq!(
            (
                place.parent_page_id(),
                place.space_id(),
                place.is_detached()
            ),
            said
        );
        assert_eq!(Some(access.placement()), node.map(|node| node.placement()));
        assert_eq!(access.space_id(), node.and_then(|node| node.in_space_id));
    }
    for space in here.spaces.iter().chain(&elsewhere.spaces) {
        let audience = db.space_audience(scope, space.id).await;
        assert_eq!(
            audience.is_ok(),
            lists.level(space.list).is_some(),
            "{space:?}"
        );
    }
    Ok(nodes.len())
}

/// How many of the lists would give this guest full access, if a guest could have that.
fn held_back(here: &Forest, guest: &Actor) -> usize {
    let lists = here.lists.keys();
    let full = lists.filter(|list| here.granted(guest.id, **list) == Some(AccessLevel::Full));
    full.count()
}

#[tokio::test]
async fn a_few_lists_say_the_same_as_all_of_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut a = Forest::grow(&test_db, &world.a, &world.both).await?;
    let b = Forest::grow(&test_db, &world.b, &world.both).await?;
    let mut guests = vec![world.a.guest.clone()];
    for guest in [("Gil", 0), ("Gwen", 1), ("Gaspar", 2)] {
        let guest = a.generous_to(&test_db, &world.a, guest).await?;
        let full = held_back(&a, &guest);
        assert!(full >= 40, "{full} prove little");
        guests.push(guest);
    }
    let assistant = AssistantWorld::create(&test_db, &world.a).await?;
    let open = a.spaces[0].id;
    AssistantWorld::open(&test_db, open).await?;
    a.open.push(open);

    let mut callers = Vec::new();
    for actor in &guests {
        callers.push(principal(&db, actor).await?);
        let secret = world.a.api_token(&test_db, actor, TokenScope::Full).await?;
        callers.push(token_holder(&db, secret).await?);
        let secret = world
            .a
            .space_token(&test_db, actor, TokenScope::Write, open);
        callers.push(token_holder(&db, secret.await?).await?);
    }
    for actor in [&world.a.owner, &world.a.admin, &world.a.member, &world.both] {
        callers.push(principal(&db, actor).await?);
        for space in &a.spaces {
            let secret = world
                .a
                .space_token(&test_db, actor, TokenScope::Read, space.id);
            callers.push(token_holder(&db, secret.await?).await?);
        }
        if actor.id != world.a.owner.id {
            assistant.agree(&test_db, &world.a, actor).await?;
        }
        let found = db.assistant_by_session(&session_hash(actor)?).await?;
        callers.push(found.context("not signed in")?);
    }
    let (mut some, mut in_part) = (0, 0);
    for caller in &callers {
        let scope = db.enter(caller, world.a.id).await?;
        let seen = compare(&db, caller, &a, &b, &scope).await?;
        some += usize::from(seen > 5);
        in_part += usize::from(scope.reach() != Reach::Workspace && seen > 0);
    }
    assert!(
        some > 15 && in_part > 8,
        "{some} and {in_part} prove little"
    );
    test_db.close().await
}

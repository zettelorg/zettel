//! What a reader is told about the pages and people that a page names, and about the pages that name it.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_api::{AccessLevel, PageId, PageList, ParentRef, PartOf, TokenScope};
use zettel_db::Scope;
use zettel_test_support::fixtures::{Bodies, Tree};

use super::support::Server;
use crate::support::{program, scope};

async fn backlinks(
    server: &Server,
    who: &Scope,
    page: PageId,
    after: Option<PageId>,
) -> Result<PageList> {
    let page = server.db().page_access(who, page, AccessLevel::View);
    Ok(server
        .db()
        .backlinks(&page.await?, PartOf::behind(after))
        .await?)
}

fn ids(list: &PageList) -> Vec<PageId> {
    list.items.iter().map(|page| page.id).collect()
}

/// `child`, which everybody but the guest can read, and `restricted`, which the member alone can, link to
/// `extended`.
#[tokio::test]
async fn whoever_cannot_read_a_page_does_not_hear_that_it_links_here() -> Result<()> {
    let server = Server::start().await?;
    let (a, pages) = (&server.world.a, &server.pages);
    for (who, expected) in [
        (&a.member, vec![pages.child, pages.restricted]),
        (&a.owner, vec![pages.child]),
        (&a.guest, vec![]),
    ] {
        let who = scope(server.db(), who, a.id).await?;
        let mut found = backlinks(&server, &who, pages.extended, None).await?;
        found.items.sort_by_key(|page| page.id);
        assert_eq!(ids(&found), expected);
        // Nothing tells that there is more.
        assert_eq!(found.next, None);
    }
    // One in the trash is in no list.
    server.db().trash_page(&server.scope, pages.child).await?;
    let found = backlinks(&server, &server.scope, pages.extended, None).await?;
    assert_eq!(ids(&found), []);
    server.close().await
}

#[tokio::test]
async fn a_program_for_one_space_hears_of_that_space_only() -> Result<()> {
    let server = Server::start().await?;
    let (db, pages) = (server.db(), &server.pages);
    let bodies = Bodies::new(&server.test_db, &server.world.a).await?;
    bodies.link(pages.diary, &[pages.extended]).await?;
    let a = &server.world.a;
    let secret = a.space_token(&server.test_db, &a.member, TokenScope::Read, pages.team.id);
    let program = program(db, a, secret.await?).await?;
    let found = backlinks(&server, &program, pages.extended, None).await?;
    // Neither the page of another space, nor the one that stands alone.
    assert_eq!(ids(&found), [pages.child]);
    server.close().await
}

#[tokio::test]
async fn many_come_in_parts_without_those_that_are_hidden() -> Result<()> {
    let server = Server::start().await?;
    let (a, pages) = (&server.world.a, &server.pages);
    let tree = Tree::new(&server.test_db, a);
    let bodies = Bodies::new(&server.test_db, a).await?;
    let mut expected = BTreeSet::from([pages.child, pages.restricted]);
    for number in 0..150 {
        // Every third is the admin's, and the member must not find out from the length of a part.
        let is_hidden = number % 3 == 0;
        let parent = if is_hidden {
            pages.closed.top()
        } else {
            ParentRef::Page {
                page_id: pages.root,
            }
        };
        let page = tree.page(parent, &format!("Page {number}")).await?;
        bodies.link(page, &[pages.extended]).await?;
        if !is_hidden {
            expected.insert(page);
        }
    }
    let first = backlinks(&server, &server.scope, pages.extended, None).await?;
    assert_eq!(first.items.len(), 100);
    let second = backlinks(&server, &server.scope, pages.extended, first.next).await?;
    assert_eq!(second.next, None);
    let found: Vec<_> = [ids(&first), ids(&second)].concat();
    assert!(found.is_sorted(), "not by id");
    assert_eq!(found.iter().copied().collect::<BTreeSet<_>>(), expected);
    assert_eq!(found.len(), expected.len());
    server.close().await
}

#[tokio::test]
async fn names_are_those_that_the_reader_may_know() -> Result<()> {
    let server = Server::start().await?;
    let (db, world, pages) = (server.db(), &server.world, &server.pages);
    let elsewhere = Tree::new(&server.test_db, &world.b);
    let elsewhere = elsewhere.team_space("Other").await?;
    let elsewhere = Tree::new(&server.test_db, &world.b)
        .page(elsewhere.top(), "Theirs")
        .await?;
    let asked = BTreeSet::from([
        pages.child,
        pages.restricted,
        pages.trashed,
        elsewhere,
        PageId::generate(),
    ]);
    let people = BTreeSet::from([world.a.admin.id, world.outsider.id, world.b.member.id]);
    for (who, titles) in [
        (&world.a.member, vec!["Budget", "Old plan", "Salaries"]),
        (&world.a.owner, vec!["Budget", "Old plan"]),
        (&world.a.guest, vec![]),
        // In both workspaces, and asks in this one.
        (&world.both, vec!["Budget", "Old plan"]),
    ] {
        let who = scope(db, who, world.a.id).await?;
        let names = db.names(&who, &asked, &people).await?;
        let mut found: Vec<_> = names.pages.values().map(|title| title.as_str()).collect();
        found.sort_unstable();
        assert_eq!(found, titles);
        let known: Vec<_> = names.people.keys().copied().collect();
        assert_eq!(known, [world.a.admin.id], "somebody else's name is told");
    }
    let (no_pages, nobody) = (BTreeSet::new(), BTreeSet::new());
    let nothing = db.names(&server.scope, &no_pages, &nobody).await?;
    assert!(nothing.pages.is_empty() && nothing.people.is_empty());
    server.close().await
}

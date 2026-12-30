//! Who gets to see which result.

use anyhow::{Context as _, Result};
use time::{Duration, OffsetDateTime};
use zettel_api::{
    AccessChangeConsent, MovePage, PageId, PageOrder, PageTitle, PathStep, RestrictKeep, SpaceId,
    SpaceName, TagId, UserId,
};
use zettel_db::Scope;
use zettel_db::search::{FoundPage, PageFilters};

use super::{Library, ids, sorted};
use crate::tree::support::{below, new};

fn page(title: &str) -> Result<PathStep> {
    Ok(PathStep::Page {
        title: PageTitle::try_from(title.to_owned())?,
    })
}

fn space(name: &str) -> Result<PathStep> {
    Ok(PathStep::Space {
        name: SpaceName::try_from(name.to_owned())?,
    })
}

#[tokio::test]
async fn everybody_gets_what_they_can_open_and_nothing_from_the_trash() -> Result<()> {
    let library = Library::new().await?;
    let (stage, all) = (&library.stage, library.all());
    let p = &stage.pages;
    let team = stage.program_for(p.team.id).await?;
    let everyone = vec![p.root, p.child, p.extended];
    let private = vec![p.restricted, p.shared, p.diary];
    for (who, reads) in [
        (&stage.owner, everyone.clone()),
        (&stage.admin, [everyone.clone(), vec![p.shared]].concat()),
        (&stage.member, [everyone.clone(), private].concat()),
        (&stage.guest, vec![p.extended]),
        (&team, everyone),
    ] {
        let reads = sorted(reads);
        let confirmed = stage.db.confirm(who, &PageFilters::default(), &all).await;
        assert_eq!(ids(confirmed)?, reads);
        let shown = stage.db.found_pages(who, &all).await?;
        assert_eq!(sorted(shown.iter().map(|it| it.node.id)), reads);
        let count = stage.db.count_readable(who).await?;
        assert_eq!(usize::try_from(count)?, reads.len());
    }
    library.stage.close().await
}

/// An index has found a page, and before anybody looks something happens to it.
#[tokio::test]
async fn what_happened_since_the_index_was_asked_counts() -> Result<()> {
    let library = Library::new().await?;
    let stage = &library.stage;
    let (p, db, member) = (&stage.pages, &stage.db, &stage.member);
    let found = async |filters: &PageFilters, page: PageId| {
        let confirmed = db.confirm(member, filters, &[page]).await;
        anyhow::Ok(!ids(confirmed)?.is_empty())
    };
    let is_there = async |page: PageId| {
        let text = db.text_of_page(member, page).await?.is_some();
        let shown = db.found_pages(member, &[page]).await?.len();
        anyhow::Ok((text, shown))
    };
    library.write(p.root, &["A plan"]).await?;
    library.write(p.diary, &["Dear diary"]).await?;
    let anywhere = PageFilters::default();
    assert!(found(&anywhere, p.root).await? && found(&anywhere, p.diary).await?);
    assert_eq!(is_there(p.root).await?, (true, 1));
    assert_eq!(is_there(p.diary).await?, (true, 1));

    // Out of what the search is about.
    let below_root = PageFilters {
        below: vec![p.root],
        ..PageFilters::default()
    };
    let in_team = PageFilters {
        spaces: vec![p.team.id],
        ..PageFilters::default()
    };
    let tagged = PageFilters {
        tags: vec![library.tags.internal],
        ..PageFilters::default()
    };
    for filters in [&below_root, &in_team, &tagged] {
        assert!(found(filters, p.child).await?, "{filters:?}");
    }
    let untagged = db.untag_page(member, p.child, library.tags.internal);
    untagged.await?;
    assert!(!found(&tagged, p.child).await?);
    assert!(found(&below_root, p.extended).await?);
    let up = MovePage {
        parent: p.team.top(),
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    db.move_page(&stage.owner, p.extended, &up).await?;
    assert!(!found(&below_root, p.extended).await?);
    db.restrict_page(&stage.owner, p.root, RestrictKeep::OnlyMe)
        .await?;
    // The page is gone for the member, and so is the question what is below it.
    assert!(!found(&anywhere, p.root).await?);
    assert!(!found(&below_root, p.child).await?);
    assert_eq!(is_there(p.root).await?, (false, 0));

    db.trash_page(member, p.diary).await?;
    assert!(!found(&anywhere, p.diary).await?);
    assert_eq!(is_there(p.diary).await?, (false, 0));
    library.stage.close().await
}

#[tokio::test]
async fn filters_narrow_and_one_about_something_hidden_leaves_nothing() -> Result<()> {
    let library = Library::new().await?;
    let (stage, all) = (&library.stage, library.all());
    let (p, tags) = (&stage.pages, &library.tags);
    let (mia, olga) = (stage.world.a.member.id, stage.world.a.owner.id);
    let now = OffsetDateTime::now_utc();
    library
        .run(
            "UPDATE pages SET updated_at = now() - interval '9 days', created_at = now() - interval '40 days'
              WHERE id = $1::uuid",
            p.child,
        )
        .await?;
    let days = |from: i64, to: i64| now - Duration::days(from)..now - Duration::days(to);
    let of = |below: &[PageId], spaces: &[SpaceId], with: &[TagId], by: &[UserId]| PageFilters {
        below: below.to_vec(),
        spaces: spaces.to_vec(),
        tags: with.to_vec(),
        authors: by.to_vec(),
        ..PageFilters::default()
    };
    let (guest, member) = (&stage.guest, &stage.member);
    let cases: Vec<(&Scope, PageFilters, Vec<PageId>)> = vec![
        (
            member,
            of(&[p.root], &[], &[], &[]),
            vec![p.child, p.restricted, p.extended],
        ),
        (
            member,
            of(&[p.child, p.root], &[], &[], &[]),
            vec![p.child, p.restricted, p.extended],
        ),
        (
            member,
            of(&[p.child, p.diary], &[], &[], &[]),
            vec![p.restricted],
        ),
        // The admin cannot open `restricted`, and nobody can open `orphaned`.
        (&stage.admin, of(&[p.restricted], &[], &[], &[]), vec![]),
        // The guest reads `extended`, and not what it is below, nor the space.
        (guest, of(&[p.root], &[], &[], &[]), vec![]),
        (guest, of(&[], &[p.team.id], &[], &[]), vec![]),
        // The member reads `shared`, and not its space.
        (member, of(&[], &[p.closed.id], &[], &[]), vec![]),
        (
            member,
            of(&[], &[p.closed.id, p.private.id], &[], &[]),
            vec![p.diary],
        ),
        (
            member,
            of(&[], &[], &[tags.read_me], &[]),
            vec![p.child, p.extended],
        ),
        (
            member,
            of(&[], &[], &[tags.personnel, tags.unused], &[]),
            vec![p.restricted],
        ),
        (&stage.owner, of(&[], &[], &[tags.personnel], &[]), vec![]),
        (member, of(&[], &[], &[], &[mia]), vec![p.diary]),
        (
            member,
            of(&[p.root], &[p.team.id], &[tags.read_me], &[olga]),
            vec![p.child, p.extended],
        ),
        (member, of(&[p.root], &[], &[], &[mia]), vec![]),
        (
            member,
            PageFilters {
                edited: vec![days(10, 8), days(30, 20)],
                ..PageFilters::default()
            },
            vec![p.child],
        ),
        (
            member,
            PageFilters {
                created: vec![days(10, 8)],
                ..PageFilters::default()
            },
            vec![],
        ),
        (
            member,
            PageFilters {
                created: vec![days(41, 39)],
                ..PageFilters::default()
            },
            vec![p.child],
        ),
    ];
    for (who, filters, expected) in cases {
        let confirmed = stage.db.confirm(who, &filters, &all).await;
        assert_eq!(ids(confirmed)?, sorted(expected), "{filters:?}");
    }
    library.stage.close().await
}

/// `pages_below` is what the index is limited to, and the database has the last word. So they have to agree.
#[tokio::test]
async fn what_is_below_a_page_is_the_same_before_and_after_the_index() -> Result<()> {
    let library = Library::new().await?;
    let (stage, all) = (&library.stage, library.all());
    let everybody = [&stage.owner, &stage.admin, &stage.member, &stage.guest];
    let anywhere = PageFilters::default();
    for who in everybody {
        for root in &all {
            let filters = PageFilters {
                below: vec![*root],
                ..PageFilters::default()
            };
            let ids_below = stage.db.pages_below(who, &filters.below).await?;
            let read = ids(stage.db.confirm(who, &anywhere, &ids_below).await)?;
            assert_eq!(ids(stage.db.confirm(who, &filters, &all).await)?, read);
        }
    }
    let p = &stage.pages;
    let two = [p.root, p.child];
    let below_two = stage.db.pages_below(&stage.member, &two).await?;
    let expected = sorted([p.child, p.extended, p.restricted]);
    assert_eq!(sorted(below_two), expected);
    assert_eq!(stage.db.pages_below(&stage.member, &[]).await?, []);
    library.stage.close().await
}

#[tokio::test]
async fn a_path_does_not_name_what_its_reader_cannot_open() -> Result<()> {
    let library = Library::new().await?;
    let (stage, p) = (&library.stage, &library.stage.pages);
    let anywhere = PageFilters::default();
    let path = async |who: &Scope, page: PageId| {
        let mut shown = stage.db.found_pages(who, &[page]).await?;
        let found: FoundPage = shown.pop().context("not found")?;
        let confirmed = stage.db.confirm(who, &anywhere, &[page]).await?;
        let depth = confirmed.first().context("not found")?.depth();
        anyhow::Ok((found.way.path, depth))
    };
    let (member, guest) = (&stage.member, &stage.guest);
    let whole = vec![space("General")?, page("Plan")?, page("Budget")?];
    assert_eq!(path(member, p.restricted).await?, (whole, 2));
    assert_eq!(path(member, p.root).await?, (vec![space("General")?], 0));
    assert_eq!(path(guest, p.extended).await?, (vec![PathStep::Hidden], 0));
    assert_eq!(path(member, p.shared).await?, (vec![PathStep::Hidden], 0));

    // Everything above goes, one after the other, and it does not show how much that is.
    let (keep, db) = (RestrictKeep::OnlyMe, &stage.db);
    db.restrict_page(&stage.owner, p.child, keep).await?;
    let some = vec![space("General")?, page("Plan")?, PathStep::Hidden];
    assert_eq!(path(member, p.restricted).await?, (some, 1));
    db.restrict_page(&stage.owner, p.root, keep).await?;
    let none = vec![space("General")?, PathStep::Hidden];
    assert_eq!(path(member, p.restricted).await?, (none, 0));

    let deep = new(below(p.restricted), PageOrder::Last, "Deep")?;
    let deep = db.create_page(member, &deep).await?.page.node.id;
    let mixed = vec![space("General")?, PathStep::Hidden, page("Salaries")?];
    assert_eq!(path(member, deep).await?, (mixed, 1));
    library.stage.close().await
}

#[tokio::test]
async fn a_search_knows_the_names_of_members_only_for_members() -> Result<()> {
    let library = Library::new().await?;
    let stage = &library.stage;
    let (p, a) = (&stage.pages, &stage.world.a);
    let team = stage.program_for(p.team.id).await?;
    for (who, knows) in [(&stage.member, true), (&stage.guest, false), (&team, false)] {
        let searcher = stage.db.searcher(who).await?;
        let names = searcher
            .people
            .iter()
            .filter(|(user, _)| *user == a.member.id);
        assert_eq!(names.count(), usize::from(knows));
        let read = stage.db.readable_lists(who).await?;
        assert_eq!(searcher.lists, read);
    }
    // The guest has marked `extended`, and visited it.
    let own = stage.db.searcher(&stage.guest).await?.own;
    let own = own.first().filter(|_| own.len() == 1).context("not one")?;
    assert_eq!((own.page, own.is_favorite), (p.extended, true));
    assert!(own.visits.is_some_and(|(score, _)| score == 1.0));
    stage.db.record_visit(&stage.owner, p.root).await?;
    stage
        .db
        .set_favorite(&stage.owner, p.child, PageOrder::Last)
        .await?;
    let own = stage.db.searcher(&stage.owner).await?.own.into_iter();
    let mut own: Vec<_> = own
        .map(|own| (own.page, own.visits.is_some(), own.is_favorite))
        .collect();
    own.sort_unstable();
    let mut expected = [(p.root, true, false), (p.child, false, true)];
    expected.sort_unstable();
    assert_eq!(own, expected);
    library.stage.close().await
}

//! Whoever reads a page is told when a public link begins to show it, or stops: by the signal for pages that are to
//! be read again, for the access list of each, so that nobody else hears of them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use zettel_api::{
    AccessChangeConsent, AccessListId, NewPlace, PageId, PageMove, ParentRef, PartOf,
    PublicConsent, PublicLinkSettings, PublicLinksSwitch,
};
use zettel_db::{Committed, Db, PageIds, PageSet, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::Tree;

use super::{ALONE, FOR_EVER, address, end_all, publish, publish_as};
use crate::tree::support::Stage;

pub(super) type Told = BTreeMap<AccessListId, BTreeSet<PageId>>;

/// The pages that each list's readers were told to read again and that keep their list, by all commits since the
/// last time. Whatever else was announced is not in here.
pub(super) fn told(signals: &mut Receiver<Arc<Committed>>) -> Told {
    let mut told = Told::new();
    for (list, pages) in told_by_each(signals).into_iter().flatten() {
        told.entry(list).or_default().extend(pages);
    }
    told
}

/// The same for each of those commits that told anybody, the first one first.
pub(super) fn told_by_each(signals: &mut Receiver<Arc<Committed>>) -> Vec<Told> {
    let mut each = Vec::new();
    while let Ok(committed) = signals.try_recv() {
        let Committed::Workspace { signals, .. } = committed.as_ref() else {
            continue;
        };
        let mut told = Told::new();
        for signal in signals {
            if let WorkspaceSignal::Pages(PageSet::Changed {
                before,
                after,
                page_ids,
            }) = signal
                && before == after
            {
                told.entry(*before).or_default().extend(page_ids);
            }
        }
        if !told.is_empty() {
            each.push(told);
        }
    }
    each
}

/// Whether somebody was told to read this page again.
pub(super) fn names(told: &Told, page: PageId) -> bool {
    told.values().any(|pages| pages.contains(&page))
}

pub(super) fn lists<const N: usize>(lists: [(AccessListId, &[PageId]); N]) -> Told {
    let lists = lists.map(|(list, pages)| (list, pages.iter().copied().collect()));
    lists.into()
}

/// The pages that `who` sees marked as public. The tree goes down from the links, like the rule for who is told, so
/// what counts here is what each page says by itself.
async fn marked(db: &Db, who: &Scope) -> Result<BTreeSet<PageId>> {
    let tree = db.tree_page(who, PartOf::default()).await?;
    anyhow::ensure!(tree.next.is_none(), "more pages than one part has");
    let ids: Vec<PageId> = tree.items.iter().map(|page| page.id).collect();
    let pages = db.pages_by_id(who, &PageIds::try_from(ids)?).await?;
    assert_eq!(pages, tree.items);
    let marked = pages.into_iter().filter(|page| page.is_public);
    Ok(marked.map(|page| page.id).collect())
}

#[tokio::test]
async fn a_link_that_comes_shows_other_pages_or_goes_is_told_to_the_readers_of_those_pages()
-> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    // Not `restricted`, which is below `child`: no link above it shows it.
    let all = lists([
        (pages.team.list, &[pages.root, pages.child]),
        (pages.extended_list, &[pages.extended]),
    ]);
    let dated = PublicLinkSettings {
        ends_at: Some(serde_json::from_value("2126-12-25T00:00:00Z".into())?),
        ..ALONE
    };
    let mut signals = db.signals();

    let (link, _) = publish(db, owner, pages.root).await?;
    let it = (pages.root, link.id);
    assert_eq!(told(&mut signals), all, "made");
    // The pages below lose it, and get it back.
    db.change_public_link(owner, it, &ALONE).await?;
    assert_eq!(told(&mut signals), all, "for the page alone");
    // Neither another day nor another address changes what the link shows.
    db.change_public_link(owner, it, &dated).await?;
    let another = address(owner, link.id).0;
    db.renew_public_link(owner, pages.root, &another).await?;
    assert_eq!(told(&mut signals), lists([]), "the same pages as before");
    db.change_public_link(owner, it, &FOR_EVER).await?;
    assert_eq!(told(&mut signals), all, "with the pages below again");

    db.change_public_link(owner, it, &ALONE).await?;
    told(&mut signals);
    end_all(db, owner, pages.root).await?;
    let only_the_page = lists([(pages.team.list, &[pages.root])]);
    assert_eq!(told(&mut signals), only_the_page, "ended");
    end_all(db, owner, pages.root).await?;
    assert_eq!(told(&mut signals), lists([]), "there was none to end");
    stage.close().await
}

/// The rule for who is told goes down from the link, and the rule for what is public goes up from the page. They
/// have to say the same.
#[tokio::test]
async fn everybody_is_told_of_exactly_the_pages_that_they_see_marked_otherwise() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let people = [&stage.owner, &stage.admin, &stage.member, &stage.guest];
    let mut signals = db.signals();
    let mut seen_marked = 0;
    for (keeper, page, settings) in [
        (&stage.owner, pages.root, FOR_EVER),
        (&stage.owner, pages.child, ALONE),
        // Restricted, below a page whose link shows what is below it, with a link of its own.
        (&stage.member, pages.restricted, FOR_EVER),
        (&stage.member, pages.diary, FOR_EVER),
    ] {
        for is_made in [true, false] {
            let mut before = Vec::new();
            for who in people {
                before.push(marked(db, who).await?);
            }
            if is_made {
                publish_as(db, keeper, page, &settings).await?;
            } else {
                end_all(db, keeper, page).await?;
            }
            let told = told(&mut signals);
            for (who, before) in people.into_iter().zip(before) {
                let now = marked(db, who).await?;
                let differs: BTreeSet<PageId> =
                    before.symmetric_difference(&now).copied().collect();
                let readable = db.readable_lists(who).await?;
                let heard = told
                    .iter()
                    .filter(|(list, _)| readable.level(**list).is_some());
                let heard: BTreeSet<PageId> = heard.flat_map(|(_, pages)| pages).copied().collect();
                assert_eq!(heard, differs, "{who:?} when {page:?} is public: {is_made}");
                seen_marked += differs.len();
            }
        }
    }
    assert!(seen_marked > 12, "hardly anybody saw a mark: {seen_marked}");
    stage.close().await
}

/// No change leaves a live page below one in the trash. If one were there, every rule would say that it is not public.
#[tokio::test]
async fn nothing_is_public_by_a_page_in_the_trash() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    publish(db, owner, pages.root).await?;
    let extended = PageIds::try_from(vec![pages.extended])?;
    let is_public = async || -> Result<bool> {
        let [page] = db
            .pages_by_id(owner, &extended)
            .await?
            .try_into()
            .ok()
            .context("not one")?;
        // This compares what the page says with what the tree says of it.
        assert_eq!(marked(db, owner).await?.contains(&page.id), page.is_public);
        Ok(page.is_public)
    };
    assert!(is_public().await?);
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid";
    stage
        .test_db
        .run(trash, &[&pages.root.0.to_string()])
        .await?;
    assert!(!is_public().await?);
    stage.close().await
}

#[tokio::test]
async fn a_page_that_comes_below_a_public_one_or_leaves_takes_what_is_below_it_along() -> Result<()>
{
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let moved = tree.page(pages.team.top(), "Beside").await?;
    let inside = tree
        .page(ParentRef::Page { page_id: moved }, "Inside")
        .await?;
    publish(db, &stage.owner, pages.root).await?;
    let owner = stage.owner.clone().publishing(PublicConsent::Accept);
    let to = |parent| PageMove {
        place: NewPlace::last_in(parent),
        access_change: AccessChangeConsent::Ask,
    };
    let both = lists([(pages.team.list, &[moved, inside])]);
    let mut signals = db.signals();

    let there = ParentRef::Page {
        page_id: pages.root,
    };
    assert!(
        db.move_page(&owner, moved, &to(there))
            .await?
            .node
            .is_public
    );
    assert_eq!(told(&mut signals), both, "in");
    // From one public place to another: only the page that moved is somewhere else.
    let further = ParentRef::Page {
        page_id: pages.child,
    };
    db.move_page(&owner, moved, &to(further)).await?;
    assert_eq!(told(&mut signals), lists([(pages.team.list, &[moved])]));
    assert!(
        !db.move_page(&owner, moved, &to(pages.team.top()))
            .await?
            .node
            .is_public
    );
    assert_eq!(told(&mut signals), both, "out");
    stage.close().await
}

#[tokio::test]
async fn links_that_are_turned_off_for_the_workspace_are_told_like_each_that_ends() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    publish(db, &stage.owner, pages.root).await?;
    publish(db, &stage.member, pages.diary).await?;
    let mut signals = db.signals();
    db.set_public_links(&stage.owner, PublicLinksSwitch::Off)
        .await?;
    let all = lists([
        (pages.team.list, &[pages.root, pages.child]),
        (pages.extended_list, &[pages.extended]),
        (pages.private.list, &[pages.diary]),
    ]);
    assert_eq!(told(&mut signals), all);
    let marked = marked(db, &stage.member).await?;
    assert_eq!(marked, BTreeSet::new());
    // Nothing is left to end, and nobody is told anything.
    db.set_public_links(&stage.owner, PublicLinksSwitch::Off)
        .await?;
    assert!(signals.try_recv().is_err());
    let context = "the member reads the diary";
    db.readable_lists(&stage.member)
        .await?
        .level(pages.private.list)
        .context(context)?;
    stage.close().await
}
